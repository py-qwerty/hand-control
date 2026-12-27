#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// Desde las coordenadas de Vision, que tienen el origen abajo.
    pub(crate) fn from_vision(x: f64, y: f64) -> Self {
        Self::new(x as f32, (1.0 - y) as f32)
    }
}
