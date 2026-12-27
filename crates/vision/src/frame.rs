//! Una imagen BGRA, de la cámara o de un archivo.

use std::path::Path;
use std::ptr::{self, NonNull};

use objc2_core_foundation::CFRetained;
use objc2_core_video::{
    CVPixelBuffer, CVPixelBufferCreate, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow,
    CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress, kCVPixelFormatType_32BGRA,
    kCVReturnSuccess,
};

pub struct Frame {
    buffer: CFRetained<CVPixelBuffer>,
}

// SAFETY: CVPixelBuffer se puede retener y liberar desde cualquier hilo, y nadie
// escribe en él una vez construido el `Frame`.
unsafe impl Send for Frame {}

impl Frame {
    /// `buffer` tiene que ser BGRA de 32 bits.
    pub(crate) fn from_bgra(buffer: CFRetained<CVPixelBuffer>) -> Self {
        Self { buffer }
    }

    /// Copia píxeles RGBA sin relleno entre filas.
    pub fn from_rgba(width: usize, height: usize, rgba: &[u8]) -> Result<Self, String> {
        if width == 0 || height == 0 || rgba.len() != width * height * 4 {
            return Err("el tamaño no coincide con los píxeles".into());
        }
        let mut raw = ptr::null_mut();
        // SAFETY: `raw` es un puntero de salida válido durante la llamada.
        let status = unsafe {
            CVPixelBufferCreate(
                None,
                width,
                height,
                kCVPixelFormatType_32BGRA,
                None,
                NonNull::from(&mut raw),
            )
        };
        let buffer = match NonNull::new(raw) {
            // SAFETY: la función devuelve el búfer ya retenido.
            Some(raw) if status == kCVReturnSuccess => unsafe { CFRetained::from_raw(raw) },
            _ => return Err(format!("no se pudo crear la imagen ({status})")),
        };
        let frame = Self { buffer };
        frame.with_rows(CVPixelBufferLockFlags(0), |base, stride| {
            for (y, row) in rgba.chunks_exact(width * 4).enumerate() {
                // SAFETY: cada fila del búfer mide `stride >= width * 4` bytes, y
                // aún no se ha compartido con nadie.
                let out =
                    unsafe { std::slice::from_raw_parts_mut(base.add(y * stride), width * 4) };
                swap_red_and_blue(row, out);
            }
        })?;
        Ok(frame)
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let image = image::open(path)
            .map_err(|e| format!("{}: {e}", path.display()))?
            .into_rgba8();
        Self::from_rgba(
            image.width() as usize,
            image.height() as usize,
            image.as_raw(),
        )
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let (width, height) = (self.width() as u32, self.height() as u32);
        image::RgbaImage::from_raw(width, height, self.to_rgba()?)
            .ok_or("imagen incompleta")?
            .save(path)
            .map_err(|e| format!("{}: {e}", path.display()))
    }

    pub fn to_rgba(&self) -> Result<Vec<u8>, String> {
        let row_bytes = self.width() * 4;
        let mut rgba = vec![0; row_bytes * self.height()];
        self.with_rows(CVPixelBufferLockFlags::ReadOnly, |base, stride| {
            for (y, out) in rgba.chunks_exact_mut(row_bytes).enumerate() {
                // SAFETY: cada fila del búfer mide `stride >= width * 4` bytes.
                let row = unsafe { std::slice::from_raw_parts(base.add(y * stride), row_bytes) };
                swap_red_and_blue(row, out);
            }
        })?;
        Ok(rgba)
    }

    pub fn width(&self) -> usize {
        CVPixelBufferGetWidth(&self.buffer)
    }

    pub fn height(&self) -> usize {
        CVPixelBufferGetHeight(&self.buffer)
    }

    /// Ancho / alto.
    pub fn aspect(&self) -> f32 {
        self.width() as f32 / self.height() as f32
    }

    pub(crate) fn buffer(&self) -> &CVPixelBuffer {
        &self.buffer
    }

    /// Llama a `f` con la dirección de los píxeles y los bytes por fila.
    fn with_rows(
        &self,
        flags: CVPixelBufferLockFlags,
        f: impl FnOnce(*mut u8, usize),
    ) -> Result<(), String> {
        // SAFETY: se desbloquea abajo con las mismas opciones.
        let status = unsafe { CVPixelBufferLockBaseAddress(&self.buffer, flags) };
        if status != kCVReturnSuccess {
            return Err(format!("no se pudo leer la imagen ({status})"));
        }
        f(
            CVPixelBufferGetBaseAddress(&self.buffer).cast(),
            CVPixelBufferGetBytesPerRow(&self.buffer),
        );
        // SAFETY: bloqueado arriba.
        unsafe { CVPixelBufferUnlockBaseAddress(&self.buffer, flags) };
        Ok(())
    }
}

/// RGBA ↔ BGRA.
fn swap_red_and_blue(from: &[u8], to: &mut [u8]) {
    let to = to.as_chunks_mut::<4>().0;
    for (&[r, g, b, a], to) in from.as_chunks::<4>().0.iter().zip(to) {
        *to = [b, g, r, a];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_pixels() {
        let rgba: Vec<u8> = (0..3 * 2 * 4).collect();
        let frame = Frame::from_rgba(3, 2, &rgba).unwrap();
        assert_eq!((frame.width(), frame.height()), (3, 2));
        assert_eq!(frame.to_rgba().unwrap(), rgba);
    }

    #[test]
    fn rejects_a_wrong_size() {
        assert!(Frame::from_rgba(3, 2, &[0; 4]).is_err());
    }
}
