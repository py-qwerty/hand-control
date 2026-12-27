//! Detección de ojos: contorno y pupila de cada uno.

use objc2::rc::{Retained, autoreleasepool};
use objc2_vision::*;

use crate::{Frame, Point, request::perform};

#[derive(Debug, Clone, PartialEq)]
pub struct Eye {
    pub contour: Vec<Point>,
    pub pupil: Option<Point>,
    /// Alto / ancho del ojo: baja al cerrarlo.
    pub openness: f32,
}

impl Eye {
    fn new(contour: Vec<Point>, pupil: Option<Point>, aspect: f32) -> Self {
        let openness = openness(&contour, aspect);
        Self {
            contour,
            pupil,
            openness,
        }
    }

    pub fn center(&self) -> Point {
        let n = self.contour.len() as f32;
        let sum = |f: fn(&Point) -> f32| self.contour.iter().map(f).sum::<f32>() / n;
        Point::new(sum(|p| p.x), sum(|p| p.y))
    }
}

/// Los ojos de una cara. Izquierdo y derecho son los de la persona.
#[derive(Debug, Clone, PartialEq)]
pub struct Eyes {
    pub left: Eye,
    pub right: Eye,
    /// Confianza en los puntos de la cara.
    pub confidence: f32,
}

pub struct EyeDetector {
    request: Retained<VNDetectFaceLandmarksRequest>,
}

impl Default for EyeDetector {
    fn default() -> Self {
        Self::new()
    }
}

impl EyeDetector {
    pub fn new() -> Self {
        // SAFETY: objeto recién creado, sin compartir.
        let request = unsafe {
            let request = VNDetectFaceLandmarksRequest::new();
            // La variante de 76 puntos es la que sitúa bien las pupilas.
            request.setConstellation(VNRequestFaceLandmarksConstellation::Constellation76Points);
            request
        };
        Self { request }
    }

    /// Los ojos de cada cara visible, primero la más grande.
    pub fn detect(&mut self, frame: &Frame) -> Result<Vec<Eyes>, String> {
        autoreleasepool(|_| {
            perform(frame, &self.request)?;
            // SAFETY: la petición ya ha terminado.
            let results = unsafe { self.request.results() };
            let mut faces: Vec<(f64, Eyes)> = results
                .iter()
                .flat_map(|results| results.iter())
                .filter_map(|face| read_eyes(&face, frame.aspect()))
                .collect();
            faces.sort_by(|a, b| b.0.total_cmp(&a.0));
            Ok(faces.into_iter().map(|(_, eyes)| eyes).collect())
        })
    }
}

/// Área de la cara y sus ojos.
fn read_eyes(face: &VNFaceObservation, aspect: f32) -> Option<(f64, Eyes)> {
    // SAFETY: lecturas de un resultado inmutable.
    unsafe {
        let landmarks = face.landmarks()?;
        let bounds = face.boundingBox();
        let points = |region: Option<Retained<VNFaceLandmarkRegion2D>>| -> Vec<Point> {
            let Some(region) = region else { return vec![] };
            let (points, count) = (region.normalizedPoints(), region.pointCount());
            if points.is_null() {
                return vec![];
            }
            // SAFETY: Vision garantiza `count` puntos mientras viva `region`.
            std::slice::from_raw_parts(points, count)
                .iter()
                .map(|p| {
                    Point::from_vision(
                        bounds.origin.x + p.x * bounds.size.width,
                        bounds.origin.y + p.y * bounds.size.height,
                    )
                })
                .collect()
        };
        let a = points(landmarks.leftEye());
        let b = points(landmarks.rightEye());
        if a.is_empty() || b.is_empty() {
            return None;
        }
        let a = Eye::new(a, points(landmarks.leftPupil()).first().copied(), aspect);
        let b = Eye::new(b, points(landmarks.rightPupil()).first().copied(), aspect);
        // Sin espejo, el ojo derecho de la persona queda a la izquierda.
        let (right, left) = if a.center().x < b.center().x {
            (a, b)
        } else {
            (b, a)
        };
        let eyes = Eyes {
            left,
            right,
            confidence: landmarks.confidence(),
        };
        Some((bounds.size.width * bounds.size.height, eyes))
    }
}

/// Alto / ancho del contorno, medido sobre el eje del ojo para que no dependa
/// de la inclinación de la cabeza.
fn openness(contour: &[Point], aspect: f32) -> f32 {
    let points: Vec<(f32, f32)> = contour.iter().map(|p| (p.x * aspect, p.y)).collect();
    let mut axis = (0.0, 0.0);
    let mut width = 0.0;
    for (i, a) in points.iter().enumerate() {
        for b in &points[i + 1..] {
            let d = (b.0 - a.0, b.1 - a.1);
            let length = d.0.hypot(d.1);
            if length > width {
                width = length;
                axis = (d.0 / length, d.1 / length);
            }
        }
    }
    if width == 0.0 {
        return 0.0;
    }
    let across = points.iter().map(|p| p.1 * axis.0 - p.0 * axis.1);
    let (min, max) = across.fold((f32::MAX, f32::MIN), |(lo, hi), v| (lo.min(v), hi.max(v)));
    (max - min) / width
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn openness_ignores_head_tilt() {
        // Rombo de 0.4 × 0.1, recto y girado 30°.
        let flat = [(-0.2, 0.0), (0.0, 0.05), (0.2, 0.0), (0.0, -0.05)];
        let (sin, cos) = 30f32.to_radians().sin_cos();
        let shape = |turn: bool| -> Vec<Point> {
            flat.iter()
                .map(|&(x, y)| match turn {
                    true => Point::new(x * cos - y * sin, x * sin + y * cos),
                    false => Point::new(x, y),
                })
                .collect()
        };
        assert!((openness(&shape(false), 1.0) - 0.25).abs() < 1e-4);
        assert!((openness(&shape(true), 1.0) - 0.25).abs() < 1e-4);
    }

    #[test]
    fn finds_nothing_in_a_blank_image() {
        let frame = Frame::from_rgba(640, 360, &[128; 640 * 360 * 4]).unwrap();
        assert_eq!(EyeDetector::new().detect(&frame), Ok(vec![]));
    }
}
