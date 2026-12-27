//! Calibración guiada: mide los dedos separados, ligeramente juntos y tocándose,
//! y coloca los umbrales entre esas tres medidas.

use crate::{Pinch, Thresholds};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Open,
    Near,
    Touch,
}

impl Step {
    pub const ALL: [Self; 3] = [Self::Open, Self::Near, Self::Touch];
}

#[derive(Debug)]
pub struct Calibration {
    step: usize,
    /// Momento en que empezó la preparación del paso actual.
    started: Option<f64>,
    gaps: [Vec<f32>; 3],
}

impl Default for Calibration {
    fn default() -> Self {
        Self::new()
    }
}

impl Calibration {
    /// Tiempo para colocar la mano antes de medir, en segundos.
    const PREPARE: f64 = 3.0;
    /// Unos dos segundos de imágenes con la mano visible.
    const SAMPLES: usize = 60;
    /// Diferencia mínima entre «juntos» y «tocándose», en palmas.
    const MIN_TOUCH_GAP: f32 = 0.08;
    /// Y entre «separados» y «juntos». Con menos, el cursor se suelta solo.
    const MIN_OPEN_GAP: f32 = 0.25;

    pub fn new() -> Self {
        Self {
            step: 0,
            started: None,
            gaps: Default::default(),
        }
    }

    pub fn step(&self) -> Step {
        Step::ALL[self.step]
    }

    /// Segundos que faltan para empezar a medir, o `None` si ya mide.
    pub fn countdown(&self, now: f64) -> Option<f64> {
        let left = Self::PREPARE - (now - self.started.unwrap_or(now));
        (left > 0.0).then_some(left)
    }

    /// Parte medida del paso actual, de 0 a 1.
    pub fn progress(&self) -> f32 {
        self.gaps[self.step].len() as f32 / Self::SAMPLES as f32
    }

    /// Añade una imagen. Devuelve el resultado al acabar el último paso. Si la
    /// mano no se ve, espera.
    pub fn update(
        &mut self,
        pinch: Option<&Pinch>,
        now: f64,
    ) -> Option<Result<Thresholds, String>> {
        self.started.get_or_insert(now);
        if self.countdown(now).is_some() {
            return None;
        }
        let gaps = &mut self.gaps[self.step];
        gaps.extend(pinch.map(|p| p.gap));
        if gaps.len() < Self::SAMPLES {
            return None;
        }
        if self.step + 1 < Step::ALL.len() {
            self.step += 1;
            self.started = Some(now);
            return None;
        }
        Some(self.finish())
    }

    fn finish(&mut self) -> Result<Thresholds, String> {
        // Sin el 10 % de cada extremo, que suelen ser fallos de detección.
        let [open, near, touch] = self.gaps.each_mut().map(|gaps| {
            gaps.sort_by(f32::total_cmp);
            let cut = gaps.len() / 10;
            (gaps[cut], gaps[gaps.len() - 1 - cut])
        });
        if near.0 - touch.1 < Self::MIN_TOUCH_GAP {
            return Err(
                "«Ligeramente juntos» y «tocándose» se parecen demasiado. Repite \
                 separando un poco más los dedos en el segundo paso."
                    .into(),
            );
        }
        if open.0 - near.1 < Self::MIN_OPEN_GAP {
            return Err(
                "«Separados» y «ligeramente juntos» se parecen demasiado. Repite \
                 abriendo más la mano en el primer paso."
                    .into(),
            );
        }
        let between = |low: f32, high: f32, t: f32| low + (high - low) * t;
        Ok(Thresholds {
            press: between(touch.1, near.0, 0.3),
            release: between(touch.1, near.0, 0.6),
            grab: between(near.1, open.0, 0.35),
            drop: between(near.1, open.0, 0.7),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hand_vision::Point;

    /// Calibra a 30 imágenes por segundo con un poco de temblor.
    fn calibrate(open: f32, near: f32, touch: f32) -> Result<Thresholds, String> {
        let mut calibration = Calibration::new();
        for i in 0..2000 {
            let gap = match calibration.step() {
                Step::Open => open,
                Step::Near => near,
                Step::Touch => touch,
            };
            let pinch = Pinch {
                gap: gap + if i % 2 == 0 { 0.02 } else { -0.02 },
                anchor: Point::default(),
                palm: 0.2,
                curled: false,
            };
            if let Some(result) = calibration.update(Some(&pinch), f64::from(i) / 30.0) {
                return result;
            }
        }
        panic!("no termina");
    }

    #[test]
    fn puts_the_thresholds_between_the_poses() {
        let t = calibrate(1.2, 0.5, 0.12).unwrap();
        assert!(0.12 < t.press && t.press < t.release && t.release < 0.5);
        assert!(0.5 < t.grab && t.grab < t.drop && t.drop < 1.2);
    }

    #[test]
    fn rejects_poses_that_look_the_same() {
        assert!(calibrate(1.2, 0.15, 0.12).is_err());
        assert!(calibrate(0.55, 0.5, 0.12).is_err());
    }

    #[test]
    fn waits_while_the_hand_is_not_visible() {
        let mut calibration = Calibration::new();
        for i in 0..1000 {
            assert_eq!(calibration.update(None, f64::from(i)), None);
        }
        assert_eq!(calibration.step(), Step::Open);
    }
}
