//! Hilo que captura, detecta y mueve el ratón, para no frenar la ventana.

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};
use hand_gesture::{Action, Calibration, Config, Engine, Geometry, Pinch, Update};
use hand_mouse::Mouse;
use hand_vision::{Camera, EyeDetector, Eyes, Frame, Hand, HandDetector, Point};

/// Imágenes que se usan para calcular los porcentajes y los FPS.
const WINDOW: usize = 60;
/// Ajustes y calibración, en la carpeta desde la que se ejecuta.
pub const CONFIG_PATH: &str = "hand-control.toml";

pub struct Latest {
    pub frame: Frame,
    /// Se la queda la ventana al dibujarla.
    pub image: Option<ColorImage>,
    pub hands: Vec<Hand>,
    pub pinches: Vec<Option<Pinch>>,
    pub gesture: Update,
    pub eyes: Vec<Eyes>,
    pub hands_time: Duration,
    pub eyes_time: Duration,
    pub delay: Duration,
}

pub struct State {
    pub latest: Option<Latest>,
    pub error: Option<String>,
    pub config: Config,
    pub calibration: Option<Calibration>,
    /// Resultado de la última calibración o de guardar los ajustes.
    pub message: String,
    /// Mover el ratón de verdad, y no solo el cursor simulado.
    pub control: bool,
    /// Buscar también los ojos, que aún no se usan para nada.
    pub detect_eyes: bool,
    /// Cursor simulado, de 0 a 1.
    pub cursor: (f32, f32),
    pub screen: (f32, f32),
    pub clicks: u32,
    started: Instant,
    quit: bool,
    history: VecDeque<Sample>,
}

struct Sample {
    at: Instant,
    hands: bool,
    eyes: bool,
    /// Desde que llega la imagen hasta que se mueve el ratón.
    delay: Duration,
}

impl State {
    fn new() -> Self {
        let (config, message) = match Config::load(Path::new(CONFIG_PATH)) {
            Ok(config) if Path::new(CONFIG_PATH).exists() => (config, String::new()),
            Ok(config) => (config, "Sin calibrar: usa valores orientativos.".into()),
            Err(error) => (Config::default(), error),
        };
        Self {
            latest: None,
            error: None,
            config,
            calibration: None,
            message,
            control: false,
            detect_eyes: false,
            cursor: (0.5, 0.5),
            screen: hand_mouse::screen_size(),
            clicks: 0,
            started: Instant::now(),
            quit: false,
            history: VecDeque::new(),
        }
    }

    /// Reloj de la calibración y del gesto, en segundos.
    pub fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    pub fn save_config(&mut self) {
        if let Err(error) = self.config.save(Path::new(CONFIG_PATH)) {
            self.message = error;
        }
    }

    /// Avanza la calibración, si hay una en marcha, o el gesto.
    fn step(
        &mut self,
        pinches: &[Option<Pinch>],
        image_aspect: f32,
        engine: &mut Engine,
        mouse: &Mouse,
    ) -> Update {
        let now = self.now();
        let Some(calibration) = &mut self.calibration else {
            let geometry = Geometry {
                image_aspect,
                screen_aspect: self.screen.0 / self.screen.1,
            };
            if self.control {
                self.cursor = mouse.current();
            }
            let cursor = Point::new(self.cursor.0, self.cursor.1);
            return engine.update(pinches, geometry, cursor, &self.config, now);
        };
        let pinch = pinches.iter().flatten().next();
        if let Some(result) = calibration.update(pinch, now) {
            self.calibration = None;
            match result {
                Ok(thresholds) => {
                    self.config.thresholds = thresholds;
                    self.message = "Calibración guardada.".into();
                    self.save_config();
                }
                Err(error) => self.message = error,
            }
        }
        Update {
            actions: engine.stop(),
            ..Update::default()
        }
    }

    fn apply(&mut self, action: Action, mouse: &mut Mouse) {
        match action {
            Action::MoveTo(p) => {
                self.cursor = (p.x, p.y);
                if self.control {
                    mouse.move_to(p.x, p.y);
                }
            }
            Action::Press => {
                self.clicks += 1;
                if self.control {
                    mouse.press();
                }
            }
            Action::Release => mouse.release(),
        }
    }

    pub fn fps(&self) -> f32 {
        match (self.history.front(), self.history.back()) {
            (Some(first), Some(last)) if last.at > first.at => {
                (self.history.len() - 1) as f32 / (last.at - first.at).as_secs_f32()
            }
            _ => 0.0,
        }
    }

    /// Porcentaje de imágenes recientes con alguna mano.
    pub fn hands_rate(&self) -> f32 {
        self.rate(|s| s.hands)
    }

    /// Porcentaje de imágenes recientes con ojos.
    pub fn eyes_rate(&self) -> f32 {
        self.rate(|s| s.eyes)
    }

    /// El peor retraso reciente entre recibir la imagen y mover el ratón.
    pub fn worst_delay(&self) -> Duration {
        self.history
            .iter()
            .map(|s| s.delay)
            .max()
            .unwrap_or_default()
    }

    fn rate(&self, f: impl Fn(&Sample) -> bool) -> f32 {
        let hits = self.history.iter().filter(|s| f(s)).count();
        100.0 * hits as f32 / self.history.len().max(1) as f32
    }

    fn push(&mut self, latest: Latest) {
        if self.history.len() == WINDOW {
            self.history.pop_front();
        }
        self.history.push_back(Sample {
            at: Instant::now(),
            hands: !latest.hands.is_empty(),
            eyes: !latest.eyes.is_empty(),
            delay: latest.delay,
        });
        self.latest = Some(latest);
        self.error = None;
    }
}

#[derive(Clone)]
pub struct Shared(Arc<Mutex<State>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub struct Worker {
    pub shared: Shared,
    thread: JoinHandle<()>,
}

impl Worker {
    pub fn spawn(ctx: egui::Context) -> Self {
        let shared = Shared(Arc::new(Mutex::new(State::new())));
        let state = shared.clone();
        let thread = std::thread::spawn(move || {
            if let Err(error) = run(&state, &ctx) {
                eprintln!("{error}");
                state.lock().error = Some(error);
                ctx.request_repaint();
            }
        });
        Self { shared, thread }
    }

    /// Deja que el hilo suelte el botón del ratón antes de cerrar.
    pub fn stop(&self) {
        self.shared.lock().quit = true;
        let start = Instant::now();
        while !self.thread.is_finished() && start.elapsed() < Duration::from_millis(500) {
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn run(shared: &Shared, ctx: &egui::Context) -> Result<(), String> {
    let mut camera = Camera::open().map_err(|e| e.to_string())?;
    let mut hand_detector = HandDetector::new(2);
    let mut eye_detector = EyeDetector::new();
    let mut engine = Engine::default();
    let mut mouse = Mouse::default();
    let mut last_log = Instant::now();
    loop {
        // Más corto que lo que espera `stop`, y que lo que tarda en notarse un
        // botón que se queda pulsado.
        let Some(frame) = camera.next_frame(Duration::from_millis(400)) else {
            mouse.release();
            engine.stop();
            let mut state = shared.lock();
            if state.quit {
                return Ok(());
            }
            state.error = Some("La cámara no envía imágenes.".into());
            ctx.request_repaint();
            continue;
        };
        let received = Instant::now();
        let hands = hand_detector.detect(&frame)?;
        let hands_time = received.elapsed();
        let pinches: Vec<_> = hands
            .iter()
            .map(|hand| Pinch::measure(hand, frame.aspect()))
            .collect();

        // El ratón va antes que los ojos y el dibujo, para no añadir retraso.
        let (gesture, detect_eyes) = {
            let mut state = shared.lock();
            if state.quit {
                return Ok(());
            }
            let gesture = state.step(&pinches, frame.aspect(), &mut engine, &mouse);
            for action in &gesture.actions {
                state.apply(*action, &mut mouse);
            }
            if !state.control {
                mouse.release();
            }
            (gesture, state.detect_eyes)
        };
        let delay = received.elapsed();

        let start = Instant::now();
        let eyes = if detect_eyes {
            eye_detector.detect(&frame)?
        } else {
            vec![]
        };
        let eyes_time = start.elapsed();
        let image =
            ColorImage::from_rgba_unmultiplied([frame.width(), frame.height()], &frame.to_rgba()?);

        let mut state = shared.lock();
        state.push(Latest {
            frame,
            image: Some(image),
            hands,
            pinches,
            gesture,
            eyes,
            hands_time,
            eyes_time,
            delay,
        });
        if last_log.elapsed() >= Duration::from_secs(1) {
            last_log = Instant::now();
            println!(
                "{:.0} fps | manos {:.0}% | retraso {} ms, máximo {} ms | clics {}",
                state.fps(),
                state.hands_rate(),
                delay.as_millis(),
                state.worst_delay().as_millis(),
                state.clicks,
            );
        }
        drop(state);
        ctx.request_repaint();
    }
}
