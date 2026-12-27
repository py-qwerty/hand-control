//! Captura de la cámara. Guarda solo la última imagen, para no acumular retraso.

use std::fmt;
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::time::Duration;

use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool, ProtocolObject};
use objc2::{AnyThread, DefinedClass, define_class, msg_send};
use objc2_av_foundation::*;
use objc2_core_media::CMSampleBuffer;
use objc2_core_video::{kCVPixelBufferPixelFormatTypeKey, kCVPixelFormatType_32BGRA};
use objc2_foundation::{
    NSActivityOptions, NSDictionary, NSNumber, NSObject, NSObjectProtocol, NSProcessInfo,
    NSQualityOfService, NSString, NSThread, ns_string,
};

use crate::Frame;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CameraError {
    /// El usuario o el sistema no permiten usar la cámara.
    Denied,
    NotFound,
    Other(String),
}

impl fmt::Display for CameraError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Denied => write!(
                f,
                "Sin permiso para usar la cámara. Actívalo en Ajustes del Sistema > \
                 Privacidad y seguridad > Cámara, para la app desde la que lo ejecutas."
            ),
            Self::NotFound => write!(f, "No se encuentra ninguna cámara."),
            Self::Other(message) => write!(f, "Error de la cámara: {message}"),
        }
    }
}

#[derive(Default)]
struct Slot {
    frame: Mutex<Option<Frame>>,
    ready: Condvar,
}

define_class!(
    // SAFETY: NSObject no impone requisitos y la clase no implementa Drop.
    #[unsafe(super(NSObject))]
    #[ivars = Arc<Slot>]
    struct FrameReceiver;

    unsafe impl NSObjectProtocol for FrameReceiver {}

    unsafe impl AVCaptureVideoDataOutputSampleBufferDelegate for FrameReceiver {
        #[unsafe(method(captureOutput:didOutputSampleBuffer:fromConnection:))]
        fn did_output(
            &self,
            _output: &AVCaptureOutput,
            sample: &CMSampleBuffer,
            _connection: &AVCaptureConnection,
        ) {
            // SAFETY: `sample` es válido durante la llamada y su imagen se retiene.
            if let Some(buffer) = unsafe { sample.image_buffer() } {
                let slot = self.ivars();
                *slot.frame.lock().unwrap_or_else(PoisonError::into_inner) =
                    Some(Frame::from_bgra(buffer));
                slot.ready.notify_one();
            }
        }
    }
);

impl FrameReceiver {
    fn new(slot: Arc<Slot>) -> Retained<Self> {
        let this = Self::alloc().set_ivars(slot);
        // SAFETY: `init` de NSObject.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Camera {
    session: Retained<AVCaptureSession>,
    // La salida no retiene a su delegado.
    _receiver: Retained<FrameReceiver>,
    activity: Retained<ProtocolObject<dyn NSObjectProtocol>>,
    slot: Arc<Slot>,
}

impl Camera {
    /// Abre la cámara predeterminada a 1280×720. Si hace falta, espera a que el
    /// usuario responda al aviso de permiso: no llamar desde el hilo principal.
    ///
    /// Da prioridad alta al hilo que la abre, que debe ser el que procesa las
    /// imágenes, y evita que macOS frene la app cuando no está delante.
    pub fn open() -> Result<Self, CameraError> {
        // SAFETY: llamadas a AVFoundation con argumentos válidos, en un solo hilo.
        unsafe {
            let video = AVMediaTypeVideo.ok_or(CameraError::NotFound)?;
            request_access(video)?;
            let device =
                AVCaptureDevice::defaultDeviceWithMediaType(video).ok_or(CameraError::NotFound)?;
            let input = AVCaptureDeviceInput::deviceInputWithDevice_error(&device)
                .map_err(|e| CameraError::Other(e.localizedDescription().to_string()))?;

            let output = AVCaptureVideoDataOutput::new();
            let key: &NSString = kCVPixelBufferPixelFormatTypeKey.as_ref();
            let format = NSNumber::new_u32(kCVPixelFormatType_32BGRA);
            output.setVideoSettings(Some(&NSDictionary::from_slices::<NSString>(
                &[key],
                &[format.as_ref() as &AnyObject],
            )));
            output.setAlwaysDiscardsLateVideoFrames(true);
            let slot = Arc::new(Slot::default());
            let receiver = FrameReceiver::new(slot.clone());
            output.setSampleBufferDelegate_queue(
                Some(ProtocolObject::from_ref(&*receiver)),
                Some(&DispatchQueue::new("hand-vision.camera", None)),
            );

            let session = AVCaptureSession::new();
            if !session.canAddInput(&input) || !session.canAddOutput(&output) {
                return Err(CameraError::Other("no admite la captura de vídeo".into()));
            }
            session.addInput(&input);
            session.addOutput(&output);
            if session.canSetSessionPreset(AVCaptureSessionPreset1280x720) {
                session.setSessionPreset(AVCaptureSessionPreset1280x720);
            }
            // En espejo, Vision confundiría la mano izquierda con la derecha.
            if let Some(connection) = output.connectionWithMediaType(video)
                && connection.isVideoMirroringSupported()
            {
                connection.setAutomaticallyAdjustsVideoMirroring(false);
                connection.setVideoMirrored(false);
            }
            session.startRunning();
            NSThread::currentThread().setQualityOfService(NSQualityOfService::UserInteractive);
            let activity = NSProcessInfo::processInfo().beginActivityWithOptions_reason(
                NSActivityOptions::UserInitiated | NSActivityOptions::LatencyCritical,
                ns_string!("Seguimiento de la mano en vivo"),
            );
            Ok(Self {
                session,
                _receiver: receiver,
                activity,
                slot,
            })
        }
    }

    /// La última imagen que no se haya entregado ya, o `None` si no llega
    /// ninguna en `timeout`.
    pub fn next_frame(&mut self, timeout: Duration) -> Option<Frame> {
        let frame = self
            .slot
            .frame
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let (mut frame, _) = self
            .slot
            .ready
            .wait_timeout_while(frame, timeout, |frame| frame.is_none())
            .unwrap_or_else(PoisonError::into_inner);
        frame.take()
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        // SAFETY: la sesión sigue viva y la actividad solo se termina aquí.
        unsafe {
            self.session.stopRunning();
            NSProcessInfo::processInfo().endActivity(&self.activity);
        }
    }
}

fn request_access(video: &AVMediaType) -> Result<(), CameraError> {
    // SAFETY: `video` es un tipo de medio válido.
    let status = unsafe { AVCaptureDevice::authorizationStatusForMediaType(video) };
    let granted = match status {
        AVAuthorizationStatus::Authorized => true,
        AVAuthorizationStatus::NotDetermined => {
            let (sender, receiver) = mpsc::channel();
            let handler = RcBlock::new(move |granted: Bool| {
                let _ = sender.send(granted.as_bool());
            });
            // SAFETY: el bloque se copia y solo usa un canal, válido en otro hilo.
            unsafe {
                AVCaptureDevice::requestAccessForMediaType_completionHandler(video, &handler);
            }
            receiver.recv().unwrap_or(false)
        }
        _ => false,
    };
    granted.then_some(()).ok_or(CameraError::Denied)
}
