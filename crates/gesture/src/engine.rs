//! De la pinza a las acciones del ratón.
//!
//! Al juntar los dedos aparece alrededor de la mano un recuadro que equivale a la
//! pantalla, colocado de forma que el cursor siga donde estaba. Si la mano se sale,
//! arrastra el recuadro. Así vale cualquier postura y el cursor nunca da saltos.

use hand_vision::Point;

use crate::filter::PointFilter;
use crate::pinch::distance;
use crate::{Config, Pinch};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub enum Phase {
    /// Dedos separados: no hace nada.
    #[default]
    Open,
    /// Dedos ligeramente juntos: mueve el cursor.
    Near,
    /// Dedos tocándose: botón pulsado.
    Touch,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Action {
    /// Posición en la pantalla, de 0 a 1 desde arriba a la izquierda.
    MoveTo(Point),
    Press,
    Release,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Update {
    pub phase: Phase,
    /// Mano que controla, como índice de la lista recibida.
    pub hand: Option<usize>,
    pub actions: Vec<Action>,
    /// Esquinas del recuadro que equivale a la pantalla, de 0 a 1 sobre la imagen
    /// vista en un espejo.
    pub area: Option<(Point, Point)>,
}

#[derive(Default)]
pub struct Engine {
    phase: Phase,
    /// Imágenes seguidas que piden separar los dedos.
    opening: u8,
    /// Última vez que se vio la mano que controla, y dónde.
    seen: Option<(Point, f64)>,
    filter: PointFilter,
    /// Cursor, de 0 a 1.
    cursor: Point,
    /// Esquina superior izquierda del recuadro.
    origin: Point,
    /// Posición de la mano al hacer clic, hasta que se convierte en arrastre.
    held_at: Option<Point>,
}

/// Lo que no cambia de una imagen a otra.
#[derive(Debug, Clone, Copy)]
pub struct Geometry {
    /// Ancho / alto de la imagen.
    pub image_aspect: f32,
    /// Ancho / alto de la pantalla.
    pub screen_aspect: f32,
}

impl Engine {
    /// Una detección suelta fallida no debe soltar el botón.
    const RELEASE_FRAMES: u8 = 2;
    /// Ni unas pocas, el cursor.
    const DROP_FRAMES: u8 = 4;
    /// Segundos que se espera a una mano que deja de verse.
    const LOST_AFTER: f64 = 0.2;
    /// Distancia máxima entre dos imágenes para que sea la misma mano, en palmas.
    const SAME_HAND: f32 = 1.5;
    /// Cuánto hay que mover la mano para arrastrar, en palmas. Evita que el
    /// cursor se desplace al hacer clic.
    const DRAG_AFTER: f32 = 0.12;

    /// Procesa las manos de una imagen. `cursor` es su posición actual, de 0 a 1, y
    /// `now` va en segundos.
    pub fn update(
        &mut self,
        hands: &[Option<Pinch>],
        geometry: Geometry,
        cursor: Point,
        config: &Config,
        now: f64,
    ) -> Update {
        let Some((index, pinch)) = self.choose(hands, config) else {
            let lost = self.seen.is_none_or(|(_, at)| now - at > Self::LOST_AFTER);
            let actions = if lost { self.stop() } else { vec![] };
            return Update {
                phase: self.phase,
                hand: None,
                actions,
                area: None,
            };
        };
        self.seen = Some((pinch.anchor, now));

        let before = self.phase;
        self.phase = self.next_phase(&pinch, config);
        let mut actions = vec![];
        if before == Phase::Touch && self.phase != Phase::Touch {
            actions.push(Action::Release);
        }
        let mut area = None;
        if self.phase == Phase::Open {
            self.filter.reset();
            self.held_at = None;
        } else {
            let filtered = self.filter.update(pinch.anchor, config.cutoff, now);
            // En espejo: la imagen tiene a su izquierda lo que tú ves a tu derecha.
            let hand = Point::new(geometry.image_aspect - filtered.x, filtered.y);
            let width = config.reach * geometry.image_aspect;
            let size = Point::new(width, width / geometry.screen_aspect);
            if before == Phase::Open {
                self.cursor = cursor;
                self.place_area(hand, size);
            }
            if before != Phase::Touch && self.phase == Phase::Touch {
                self.held_at = Some(hand);
                // El clic va donde está el cursor, aunque lo haya movido el trackpad.
                actions.push(Action::MoveTo(self.cursor));
                actions.push(Action::Press);
            }
            if let Some(held) = self.held_at {
                // Quieto en el sitio del clic, aunque la mano se mueva un poco.
                self.place_area(hand, size);
                let drags = distance(hand, held) > Self::DRAG_AFTER * pinch.palm;
                if drags || self.phase == Phase::Near {
                    self.held_at = None;
                }
            } else {
                let along =
                    |hand: f32, origin: f32, size: f32| ((hand - origin) / size).clamp(0.0, 1.0);
                self.cursor = Point::new(
                    along(hand.x, self.origin.x, size.x),
                    along(hand.y, self.origin.y, size.y),
                );
                self.place_area(hand, size);
                actions.push(Action::MoveTo(self.cursor));
            }
            let corner = |x: f32, y: f32| Point::new(x / geometry.image_aspect, y);
            area = Some((
                corner(self.origin.x, self.origin.y),
                corner(self.origin.x + size.x, self.origin.y + size.y),
            ));
        }
        Update {
            phase: self.phase,
            hand: Some(index),
            actions,
            area,
        }
    }

    /// Coloca el recuadro para que a la mano le corresponda el cursor actual.
    fn place_area(&mut self, hand: Point, size: Point) {
        self.origin = Point::new(
            hand.x - self.cursor.x * size.x,
            hand.y - self.cursor.y * size.y,
        );
    }

    /// Suelta el cursor. Devuelve lo necesario para no dejar el botón pulsado.
    pub fn stop(&mut self) -> Vec<Action> {
        let pressed = self.phase == Phase::Touch;
        *self = Self::default();
        if pressed {
            vec![Action::Release]
        } else {
            vec![]
        }
    }

    /// Mientras controla, sigue a la misma mano; si no, la primera que haga la
    /// pinza o, en su defecto, la primera visible.
    fn choose(&self, hands: &[Option<Pinch>], config: &Config) -> Option<(usize, Pinch)> {
        let visible = || {
            hands
                .iter()
                .enumerate()
                .filter_map(|(i, hand)| hand.map(|pinch| (i, pinch)))
        };
        if let (true, Some((last, _))) = (self.phase != Phase::Open, self.seen) {
            return visible()
                .map(|(i, pinch)| (distance(pinch.anchor, last), i, pinch))
                .filter(|(d, _, pinch)| *d < Self::SAME_HAND * pinch.palm)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .map(|(_, i, pinch)| (i, pinch));
        }
        visible()
            .find(|(_, pinch)| target(pinch, config) != Phase::Open)
            .or_else(|| visible().next())
    }

    fn next_phase(&mut self, pinch: &Pinch, config: &Config) -> Phase {
        let t = &config.thresholds;
        let wanted = match self.phase {
            Phase::Open => target(pinch, config),
            Phase::Near if pinch.gap < t.press => Phase::Touch,
            Phase::Near if pinch.gap > t.drop => Phase::Open,
            Phase::Near => Phase::Near,
            Phase::Touch if pinch.gap > t.drop => Phase::Open,
            Phase::Touch if pinch.gap > t.release => Phase::Near,
            Phase::Touch => Phase::Touch,
        };
        if wanted >= self.phase {
            self.opening = 0;
            return wanted;
        }
        self.opening += 1;
        let needed = match self.phase {
            Phase::Touch => Self::RELEASE_FRAMES,
            _ => Self::DROP_FRAMES,
        };
        if self.opening < needed {
            return self.phase;
        }
        self.opening = 0;
        wanted
    }
}

/// Fase en la que entra una mano que aún no controla.
fn target(pinch: &Pinch, config: &Config) -> Phase {
    let t = &config.thresholds;
    if pinch.curled || pinch.gap >= t.grab {
        Phase::Open
    } else if pinch.gap >= t.press {
        Phase::Near
    } else {
        Phase::Touch
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OPEN: f32 = 1.2;
    const NEAR: f32 = 0.5;
    const TOUCH: f32 = 0.1;
    const GEOMETRY: Geometry = Geometry {
        image_aspect: 16.0 / 9.0,
        screen_aspect: 1.5,
    };

    /// `x` es la posición en la imagen, de 0 a 1.
    fn pinch(gap: f32, x: f32) -> Option<Pinch> {
        Some(Pinch {
            gap,
            anchor: Point::new(x * GEOMETRY.image_aspect, 0.5),
            palm: 0.2,
            curled: false,
        })
    }

    /// Pasa las imágenes a 30 por segundo y junta las acciones.
    fn play(engine: &mut Engine, start: usize, frames: &[Option<Pinch>]) -> Vec<Action> {
        let config = Config::default();
        let center = Point::new(0.5, 0.5);
        frames
            .iter()
            .enumerate()
            .flat_map(|(i, hand)| {
                let now = (start + i) as f64 / 30.0;
                engine
                    .update(&[*hand], GEOMETRY, center, &config, now)
                    .actions
            })
            .collect()
    }

    fn positions(actions: &[Action]) -> Vec<f32> {
        let x = |a: &Action| match a {
            Action::MoveTo(p) => Some(p.x),
            _ => None,
        };
        actions.iter().filter_map(x).collect()
    }

    fn buttons(actions: &[Action]) -> Vec<Action> {
        let is_button = |a: &&Action| !matches!(a, Action::MoveTo(_));
        actions.iter().filter(is_button).copied().collect()
    }

    /// La mano se desplaza `by` en 20 imágenes y se queda quieta otras 40.
    fn slide(gap: f32, from: f32, by: f32) -> Vec<Option<Pinch>> {
        (0..60)
            .map(|i| pinch(gap, from + by * (i as f32 / 20.0).min(1.0)))
            .collect()
    }

    #[test]
    fn a_short_gesture_reaches_the_edge_from_anywhere() {
        let half = Config::default().reach / 2.0;
        for from in [0.3, 0.5, 0.7] {
            let xs = positions(&play(&mut Engine::default(), 0, &slide(NEAR, from, -half)));
            // Empieza donde estaba el cursor y, en espejo, va a la derecha.
            assert!((xs[0] - 0.5).abs() < 1e-4, "{xs:?}");
            assert!(xs[59] > 0.97, "{xs:?}");
        }
    }

    #[test]
    fn turning_back_at_the_edge_responds_at_once() {
        let mut engine = Engine::default();
        play(&mut engine, 0, &slide(NEAR, 0.9, -0.5));
        let xs = positions(&play(&mut engine, 60, &slide(NEAR, 0.4, 0.05)));
        assert!(xs[59] < 0.85, "{xs:?}");
    }

    #[test]
    fn does_nothing_with_the_fingers_apart() {
        let frames = slide(OPEN, 0.2, 0.5);
        assert_eq!(play(&mut Engine::default(), 0, &frames), []);
    }

    #[test]
    fn touching_clicks_without_moving_the_cursor() {
        let mut engine = Engine::default();
        let start = positions(&play(&mut engine, 0, &[pinch(NEAR, 0.5)]))[0];
        let frames = [
            pinch(TOUCH, 0.5),
            pinch(TOUCH, 0.505),
            pinch(TOUCH, 0.51),
            pinch(NEAR, 0.51),
            pinch(NEAR, 0.51),
        ];
        let actions = play(&mut engine, 1, &frames);
        assert_eq!(buttons(&actions), [Action::Press, Action::Release]);
        for x in positions(&actions) {
            assert!((x - start).abs() < 1e-4, "{x} {start}");
        }
    }

    #[test]
    fn moving_while_touching_drags_without_jumps() {
        let mut engine = Engine::default();
        let frames: Vec<_> = (0..30)
            .map(|i| pinch(TOUCH, 0.6 - i as f32 * 0.003))
            .collect();
        let actions = play(&mut engine, 0, &frames);
        assert_eq!(buttons(&actions), [Action::Press]);
        let xs = positions(&actions);
        assert!((xs[0] - 0.5).abs() < 0.05, "{xs:?}");
        assert!(xs[xs.len() - 1] > 0.7, "{xs:?}");
    }

    #[test]
    fn a_single_bad_frame_does_not_release() {
        let mut engine = Engine::default();
        let frames = [
            pinch(TOUCH, 0.5),
            pinch(OPEN, 0.5),
            pinch(TOUCH, 0.5),
            None,
            pinch(TOUCH, 0.5),
        ];
        let actions = play(&mut engine, 0, &frames);
        assert_eq!(buttons(&actions), [Action::Press]);
    }

    #[test]
    fn releases_when_the_hand_disappears() {
        let mut engine = Engine::default();
        play(&mut engine, 0, &[pinch(TOUCH, 0.5)]);
        assert_eq!(play(&mut engine, 1, &[None; 10]), [Action::Release]);
    }

    #[test]
    fn a_fist_does_not_click() {
        let mut engine = Engine::default();
        let fist = pinch(TOUCH, 0.5).map(|p| Pinch { curled: true, ..p });
        assert_eq!(play(&mut engine, 0, &[fist; 5]), []);
    }
}
