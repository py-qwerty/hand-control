//! Cámara y detección de manos y ojos, con AVFoundation y Apple Vision.
//!
//! Todos los puntos van en coordenadas de imagen normalizadas (0..1), con el
//! origen arriba a la izquierda y sin espejo.

mod camera;
mod eyes;
mod frame;
mod geometry;
mod hands;
mod request;

pub use camera::{Camera, CameraError};
pub use eyes::{Eye, EyeDetector, Eyes};
pub use frame::Frame;
pub use geometry::Point;
pub use hands::{BONES, Hand, HandDetector, Joint, JointPoint, Side};
