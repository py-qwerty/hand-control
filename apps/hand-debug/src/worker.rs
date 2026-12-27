//! Hilo que captura y detecta, para no frenar la ventana.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use eframe::egui::{self, ColorImage};
use hand_vision::{Camera, EyeDetector, Eyes, Frame, Hand, HandDetector};

/// Imágenes que se usan para calcular los porcentajes y los FPS.
const WINDOW: usize = 60;

pub struct Latest {
    pub frame: Frame,
    /// Se la queda la ventana al dibujarla.
    pub image: Option<ColorImage>,
    pub hands: Vec<Hand>,
    pub eyes: Vec<Eyes>,
    pub hands_time: Duration,
    pub eyes_time: Duration,
}

#[derive(Default)]
pub struct State {
    pub latest: Option<Latest>,
    pub error: Option<String>,
    history: VecDeque<Sample>,
}

struct Sample {
    at: Instant,
    hands: bool,
    eyes: bool,
}

impl State {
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
        });
        self.latest = Some(latest);
        self.error = None;
    }
}

#[derive(Clone, Default)]
pub struct Shared(Arc<Mutex<State>>);

impl Shared {
    pub fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn spawn(ctx: egui::Context) -> Shared {
    let shared = Shared::default();
    let state = shared.clone();
    std::thread::spawn(move || {
        if let Err(error) = run(&state, &ctx) {
            eprintln!("{error}");
            state.lock().error = Some(error);
            ctx.request_repaint();
        }
    });
    shared
}

fn run(state: &Shared, ctx: &egui::Context) -> Result<(), String> {
    let mut camera = Camera::open().map_err(|e| e.to_string())?;
    let mut hands = HandDetector::new(2);
    let mut eyes = EyeDetector::new();
    let mut last_log = Instant::now();
    loop {
        let Some(frame) = camera.next_frame(Duration::from_secs(2)) else {
            state.lock().error = Some("La cámara no envía imágenes.".into());
            ctx.request_repaint();
            continue;
        };
        let start = Instant::now();
        let found_hands = hands.detect(&frame)?;
        let hands_time = start.elapsed();
        let start = Instant::now();
        let found_eyes = eyes.detect(&frame)?;
        let eyes_time = start.elapsed();
        let image =
            ColorImage::from_rgba_unmultiplied([frame.width(), frame.height()], &frame.to_rgba()?);

        let mut state = state.lock();
        state.push(Latest {
            frame,
            image: Some(image),
            hands: found_hands,
            eyes: found_eyes,
            hands_time,
            eyes_time,
        });
        if last_log.elapsed() >= Duration::from_secs(1) {
            last_log = Instant::now();
            println!(
                "{:.0} fps | manos {:.0}% ({} ms) | ojos {:.0}% ({} ms)",
                state.fps(),
                state.hands_rate(),
                hands_time.as_millis(),
                state.eyes_rate(),
                eyes_time.as_millis(),
            );
        }
        drop(state);
        ctx.request_repaint();
    }
}
