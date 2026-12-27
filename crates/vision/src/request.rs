use objc2::AnyThread;
use objc2_foundation::{NSArray, NSDictionary};
use objc2_vision::{VNImageRequestHandler, VNRequest};

use crate::Frame;

/// Ejecuta una petición de Vision; los resultados quedan en `request`.
pub(crate) fn perform(frame: &Frame, request: &VNRequest) -> Result<(), String> {
    // SAFETY: las opciones van vacías y nadie modifica la imagen.
    let handler = unsafe {
        VNImageRequestHandler::initWithCVPixelBuffer_options(
            VNImageRequestHandler::alloc(),
            frame.buffer(),
            &NSDictionary::new(),
        )
    };
    handler
        .performRequests_error(&NSArray::from_slice(&[request]))
        .map_err(|e| e.localizedDescription().to_string())
}
