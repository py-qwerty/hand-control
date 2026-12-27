//! Filtro One Euro: quita el temblor cuando la mano va despacio y no añade
//! retraso cuando va rápido.

use hand_vision::Point;

use crate::pinch::distance;

#[derive(Debug, Default)]
pub struct PointFilter {
    last: Option<(Point, Point, f64)>,
}

impl PointFilter {
    const SPEED_GAIN: f32 = 25.0;
    /// Alto, para reaccionar en cuanto la mano arranca.
    const SPEED_CUTOFF: f32 = 5.0;

    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `cutoff` en Hz: cuanto más bajo, más suave. `now` en segundos.
    pub fn update(&mut self, raw: Point, cutoff: f32, now: f64) -> Point {
        let Some((last, last_speed, at)) = self.last else {
            self.last = Some((raw, Point::default(), now));
            return raw;
        };
        let dt = ((now - at) as f32).max(1e-3);
        let speed = Point::new((raw.x - last.x) / dt, (raw.y - last.y) / dt);
        let speed = mix(last_speed, speed, weight(Self::SPEED_CUTOFF, dt));
        let cutoff = cutoff + Self::SPEED_GAIN * distance(speed, Point::default());
        let point = mix(last, raw, weight(cutoff, dt));
        self.last = Some((point, speed, now));
        point
    }
}

fn weight(cutoff: f32, dt: f32) -> f32 {
    let r = std::f32::consts::TAU * cutoff * dt;
    r / (r + 1.0)
}

fn mix(a: Point, b: Point, t: f32) -> Point {
    Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_a_moving_hand_closely() {
        let mut filter = PointFilter::default();
        // Media imagen por segundo.
        let at = |i: i32| Point::new(0.5 * i as f32 / 30.0, 0.5);
        for i in 0..15 {
            filter.update(at(i), 1.0, f64::from(i) / 30.0);
        }
        let p = filter.update(at(15), 1.0, 0.5);
        let delay = (at(15).x - p.x) / 0.5;
        assert!(delay < 0.02, "{delay} s");
    }

    #[test]
    fn reduces_tremor() {
        let mut filter = PointFilter::default();
        let mut range = (f32::MAX, f32::MIN);
        for i in 0..90 {
            let raw = Point::new(if i % 2 == 0 { 0.501 } else { 0.499 }, 0.5);
            let p = filter.update(raw, 1.0, f64::from(i) / 30.0);
            if i > 30 {
                range = (range.0.min(p.x), range.1.max(p.x));
            }
        }
        assert!(range.1 - range.0 < 0.001, "{range:?}");
    }
}
