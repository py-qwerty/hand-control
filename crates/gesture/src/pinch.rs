//! Medida de la pinza en una imagen.

use hand_vision::{Hand, Joint, Point};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pinch {
    /// Distancia entre las puntas de índice y pulgar, en palmas. Así no depende
    /// de lo lejos que esté la mano.
    pub gap: f32,
    /// Nudillo del índice, que apenas se mueve al cerrar los dedos. Las dos
    /// coordenadas van en altos de imagen.
    pub anchor: Point,
    /// Tamaño de la palma, en altos de imagen.
    pub palm: f32,
    /// El índice está doblado sobre la palma, como en un puño.
    pub curled: bool,
}

impl Pinch {
    /// Mano demasiado lejana o mal detectada para medirla.
    const MIN_PALM: f32 = 0.03;
    const CURLED_BELOW: f32 = 0.45;
    /// La palma es más larga que ancha: iguala las dos medidas.
    const WIDTH_TO_LENGTH: f32 = 1.3;

    /// `aspect` es ancho / alto de la imagen.
    pub fn measure(hand: &Hand, aspect: f32) -> Option<Self> {
        let at = |joint| {
            let p = hand.joint(joint)?.position;
            Some(Point::new(p.x * aspect, p.y))
        };
        let between = |a, b| Some(distance(at(a)?, at(b)?));
        // Según se gire la mano, unas medidas se acortan por la perspectiva: la
        // mayor es la que menos.
        let palm = [
            between(Joint::Wrist, Joint::IndexMcp),
            between(Joint::Wrist, Joint::MiddleMcp),
            between(Joint::IndexMcp, Joint::LittleMcp).map(|d| d * Self::WIDTH_TO_LENGTH),
        ]
        .into_iter()
        .flatten()
        .fold(0.0, f32::max);
        if palm < Self::MIN_PALM {
            return None;
        }
        Some(Self {
            gap: between(Joint::ThumbTip, Joint::IndexTip)? / palm,
            anchor: at(Joint::IndexMcp)?,
            palm,
            curled: between(Joint::IndexTip, Joint::IndexMcp)? / palm < Self::CURLED_BELOW,
        })
    }
}

pub(crate) fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}
