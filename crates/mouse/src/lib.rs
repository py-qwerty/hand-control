//! Control del ratón del sistema. Necesita el permiso de Accesibilidad.

use std::time::{Duration, Instant};

use objc2_core_foundation::{CGPoint, CGRect};
use objc2_core_graphics::*;

/// macOS cuenta dos clics como doble si van tan seguidos.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);
/// Y si el cursor no se aleja más de estos puntos.
const DOUBLE_CLICK_DISTANCE: f64 = 10.0;

/// Si la app desde la que se ejecuta puede mover el ratón.
pub fn has_permission() -> bool {
    CGPreflightPostEventAccess()
}

/// Muestra el aviso de macOS para dar permiso, si aún no lo tiene.
pub fn request_permission() -> bool {
    CGRequestPostEventAccess()
}

/// Tamaño de la pantalla principal, en puntos.
pub fn screen_size() -> (f32, f32) {
    let size = CGDisplayBounds(CGMainDisplayID()).size;
    (size.width as f32, size.height as f32)
}

#[derive(Default)]
pub struct Mouse {
    /// Último sitio al que se ha movido: macOS tarda un poco en reflejarlo.
    at: Option<CGPoint>,
    pressed: bool,
    clicks: i64,
    last_press: Option<(Instant, CGPoint)>,
}

impl Mouse {
    /// Lleva el cursor a un punto de la pantalla principal, de 0 a 1 desde arriba
    /// a la izquierda.
    pub fn move_to(&mut self, x: f32, y: f32) {
        let kind = if self.pressed {
            CGEventType::LeftMouseDragged
        } else {
            CGEventType::MouseMoved
        };
        self.at = Some(on_screen(CGDisplayBounds(CGMainDisplayID()), x, y));
        self.post(kind, self.position());
    }

    /// Dónde está ahora el cursor, de 0 a 1 en la pantalla principal, aunque se
    /// haya movido con el trackpad.
    pub fn current(&self) -> (f32, f32) {
        let screen = CGDisplayBounds(CGMainDisplayID());
        let at = CGEvent::location(CGEvent::new(None).as_deref());
        let along = |v: f64, origin: f64, size: f64| ((v - origin) / size).clamp(0.0, 1.0) as f32;
        (
            along(at.x, screen.origin.x, screen.size.width),
            along(at.y, screen.origin.y, screen.size.height),
        )
    }

    pub fn press(&mut self) {
        let at = self.position();
        let repeated = self.last_press.is_some_and(|(time, place)| {
            time.elapsed() < DOUBLE_CLICK_TIME
                && (at.x - place.x).hypot(at.y - place.y) < DOUBLE_CLICK_DISTANCE
        });
        self.clicks = if repeated { self.clicks + 1 } else { 1 };
        self.last_press = Some((Instant::now(), at));
        self.pressed = true;
        self.post(CGEventType::LeftMouseDown, at);
    }

    pub fn release(&mut self) {
        if self.pressed {
            self.post(CGEventType::LeftMouseUp, self.position());
            self.pressed = false;
        }
    }

    fn position(&self) -> CGPoint {
        self.at
            .unwrap_or_else(|| CGEvent::location(CGEvent::new(None).as_deref()))
    }

    fn post(&self, kind: CGEventType, at: CGPoint) {
        let event = CGEvent::new_mouse_event(None, kind, at, CGMouseButton::Left);
        if self.pressed {
            CGEvent::set_integer_value_field(
                event.as_deref(),
                CGEventField::MouseEventClickState,
                self.clicks,
            );
        }
        CGEvent::post(CGEventTapLocation::HIDEventTap, event.as_deref());
    }
}

impl Drop for Mouse {
    /// No dejar nunca el botón pulsado.
    fn drop(&mut self) {
        self.release();
    }
}

fn on_screen(screen: CGRect, x: f32, y: f32) -> CGPoint {
    let place = |origin: f64, size: f64, t: f32| {
        origin + (f64::from(t) * size).clamp(0.0, (size - 1.0).max(0.0))
    };
    CGPoint::new(
        place(screen.origin.x, screen.size.width, x),
        place(screen.origin.y, screen.size.height, y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use objc2_core_foundation::CGSize;

    #[test]
    fn reaches_every_corner_without_leaving_the_screen() {
        let screen = CGRect::new(CGPoint::new(10.0, 0.0), CGSize::new(100.0, 50.0));
        assert_eq!(on_screen(screen, 0.0, 0.0), CGPoint::new(10.0, 0.0));
        assert_eq!(on_screen(screen, 1.0, 1.0), CGPoint::new(109.0, 49.0));
    }
}
