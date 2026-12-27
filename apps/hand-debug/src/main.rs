//! Ventana para ver en vivo la detección, calibrar la pinza y probar el ratón.

mod worker;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    TextureHandle, TextureOptions, pos2, vec2,
};
use hand_gesture::{Calibration, Config, Phase, Pinch, Step, Thresholds};
use hand_vision::{BONES, Eye, Eyes, Frame, Hand, Joint, Point, Side};
use worker::{State, Worker};

const LEFT: Color32 = Color32::from_rgb(90, 200, 255);
const RIGHT: Color32 = Color32::from_rgb(255, 170, 70);
const EYE: Color32 = Color32::from_rgb(120, 255, 140);
const PUPIL: Color32 = Color32::from_rgb(255, 80, 120);
const NEAR: Color32 = Color32::from_rgb(255, 215, 70);
const TOUCH: Color32 = Color32::from_rgb(70, 230, 110);
const IDLE: Color32 = Color32::from_gray(120);

struct DebugApp {
    worker: Worker,
    texture: Option<TextureHandle>,
    show_overlay: bool,
    message: String,
}

/// Zona de la imagen que se dibuja en `rect`, en espejo.
struct View {
    rect: Rect,
    /// En coordenadas normalizadas de la imagen.
    region: Rect,
}

impl View {
    fn at(&self, p: Point) -> Pos2 {
        let u = (p.x - self.region.left()) / self.region.width();
        let v = (p.y - self.region.top()) / self.region.height();
        self.rect.min + vec2(1.0 - u, v) * self.rect.size()
    }

    fn image(&self, painter: &Painter, texture: &TextureHandle) {
        let uv = Rect::from_min_max(
            pos2(self.region.right(), self.region.top()),
            pos2(self.region.left(), self.region.bottom()),
        );
        painter.image(texture.id(), self.rect, uv, Color32::WHITE);
    }
}

impl DebugApp {
    fn camera_view(&self, ui: &mut egui::Ui, state: &State) {
        let aspect = state
            .latest
            .as_ref()
            .map_or(16.0 / 9.0, |latest| latest.frame.aspect());
        let free = ui.available_size();
        let width = free.x.min(free.y * aspect).max(1.0);
        let (response, painter) = ui.allocate_painter(vec2(width, width / aspect), Sense::hover());
        let view = View {
            rect: response.rect,
            region: Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
        };
        painter.rect_filled(view.rect, 6.0, Color32::from_gray(25));
        if let (Some(latest), Some(texture)) = (&state.latest, &self.texture) {
            view.image(&painter, texture);
            if self.show_overlay {
                if let Some(area) = latest.gesture.area {
                    draw_active_area(&painter, view.rect, area);
                }
                for (i, hand) in latest.hands.iter().enumerate() {
                    draw_hand(&painter, &view, hand);
                    let phase = match latest.gesture.hand {
                        Some(active) if active == i => latest.gesture.phase,
                        _ => Phase::Open,
                    };
                    draw_pinch(&painter, &view, hand, phase);
                }
                for eyes in &latest.eyes {
                    draw_eye(&painter, &view, &eyes.left, 2.0);
                    draw_eye(&painter, &view, &eyes.right, 2.0);
                }
            }
        }
        if let (Some(calibration), Some(latest)) = (&state.calibration, &state.latest) {
            let visible = latest.pinches.iter().any(Option::is_some);
            draw_calibration(&painter, view.rect, calibration, state.now(), visible);
        }
        let notice = match (&state.error, &state.latest) {
            (Some(error), _) => error,
            (None, None) => "Abriendo la cámara…",
            _ => return,
        };
        let text = painter.layout(
            notice.to_owned(),
            FontId::proportional(18.0),
            Color32::WHITE,
            view.rect.width() * 0.8,
        );
        let area = Align2::CENTER_CENTER.anchor_size(view.rect.center(), text.size());
        painter.rect_filled(area.expand(12.0), 6.0, Color32::from_black_alpha(200));
        painter.galley(area.min, text, Color32::WHITE);
    }

    fn gesture_panel(&mut self, ui: &mut egui::Ui, state: &mut State) {
        ui.heading("Pinza");
        let latest = state.latest.as_ref();
        let phase = latest.map_or(Phase::Open, |l| l.gesture.phase);
        let (color, name) = match phase {
            Phase::Open => (IDLE, "suelta"),
            Phase::Near => (NEAR, "moviendo el cursor"),
            Phase::Touch => (TOUCH, "clic"),
        };
        ui.colored_label(color, name);
        let pinch = latest.and_then(|l| {
            let index = l.gesture.hand.unwrap_or(0);
            l.pinches.get(index).copied().flatten()
        });
        draw_gauge(ui, &state.config.thresholds, pinch);
        if pinch.is_some_and(|p| p.curled) {
            ui.small("Índice doblado: no coge el cursor.");
        }

        if state.calibration.is_some() {
            if ui.button("Cancelar calibración").clicked() {
                state.calibration = None;
            }
        } else if ui.button("Calibrar").clicked() {
            state.message.clear();
            state.calibration = Some(Calibration::new());
        }
        let config = &mut state.config;
        let reach = ui.add(egui::Slider::new(&mut config.reach, Config::REACH).text("recorrido"));
        ui.small("Menos recorrido: mueves menos la mano, con menos precisión.");
        let cutoff = ui.add(egui::Slider::new(&mut config.cutoff, 0.3..=5.0).text("respuesta"));
        ui.small("Menos respuesta quita temblor, pero añade retraso.");
        if [&reach, &cutoff]
            .iter()
            .any(|r| r.drag_stopped() || (r.changed() && !r.dragged()))
        {
            state.save_config();
        }

        let mut control = state.control;
        if ui
            .checkbox(&mut control, "Controlar el ratón de verdad")
            .changed()
        {
            state.control = control && allow_mouse(&mut state.message);
        }
        ui.label(&state.message);
        draw_screen(ui, state, phase);
        ui.monospace(format!("clics  {}", state.clicks));
    }

    fn panel(&mut self, ui: &mut egui::Ui, state: &mut State) {
        self.gesture_panel(ui, state);
        ui.checkbox(&mut state.detect_eyes, "Detectar también los ojos");
        let state = &*state;

        ui.separator();
        ui.heading("Detección");
        ui.monospace(format!("cámara  {:.0} fps", state.fps()));
        if let Some(latest) = &state.latest {
            ui.monospace(format!(
                "manos   {:>3.0} %  {:>3} ms",
                state.hands_rate(),
                latest.hands_time.as_millis()
            ));
            if state.detect_eyes {
                ui.monospace(format!(
                    "ojos    {:>3.0} %  {:>3} ms",
                    state.eyes_rate(),
                    latest.eyes_time.as_millis()
                ));
            }
            ui.monospace(format!(
                "retraso {:>3} ms, máximo {} ms",
                latest.delay.as_millis(),
                state.worst_delay().as_millis()
            ));
            ui.small("% y máximo de las últimas 60 imágenes");

            ui.separator();
            ui.heading("Manos");
            for hand in &latest.hands {
                let (color, name) = side(hand);
                ui.colored_label(
                    color,
                    format!("{name}: {}/21 puntos", hand.visible_joints()),
                );
            }
            if latest.hands.is_empty() {
                ui.label("ninguna");
            }

            ui.separator();
            if let Some(eyes) = latest.eyes.first() {
                self.eyes_panel(ui, eyes, latest.frame.aspect());
            }
        }

        ui.separator();
        ui.checkbox(&mut self.show_overlay, "Dibujar los puntos");
        let frame = state.latest.as_ref().map(|latest| &latest.frame);
        if ui
            .add_enabled(frame.is_some(), egui::Button::new("Guardar foto"))
            .clicked()
            && let Some(frame) = frame
        {
            self.message = save_photo(frame).unwrap_or_else(|error| error);
        }
        ui.label(&self.message);
    }

    /// Los dos ojos ampliados, colocados como en un espejo.
    fn eyes_panel(&self, ui: &mut egui::Ui, eyes: &Eyes, aspect: f32) {
        let Some(texture) = &self.texture else { return };
        for (name, eye) in [("izquierdo", &eyes.left), ("derecho", &eyes.right)] {
            ui.monospace(format!("{name}: apertura {:.2}", eye.openness));
            let (response, painter) = ui.allocate_painter(vec2(240.0, 120.0), Sense::hover());
            let xs = eye.contour.iter().map(|p| p.x);
            let (min, max) = xs.fold((f32::MAX, f32::MIN), |(lo, hi), x| (lo.min(x), hi.max(x)));
            let width = (max - min).max(0.005) * 1.8;
            let center = eye.center();
            let view = View {
                rect: response.rect,
                region: Rect::from_center_size(
                    pos2(center.x, center.y),
                    vec2(width, width * aspect / 2.0),
                ),
            };
            view.image(&painter, texture);
            if self.show_overlay {
                draw_eye(&painter, &view, eye, 3.0);
            }
        }
    }
}

fn side(hand: &Hand) -> (Color32, &'static str) {
    match hand.side {
        Some(Side::Left) => (LEFT, "izquierda"),
        Some(Side::Right) => (RIGHT, "derecha"),
        None => (Color32::GRAY, "sin identificar"),
    }
}

fn draw_hand(painter: &Painter, view: &View, hand: &Hand) {
    let (color, name) = side(hand);
    for (a, b) in BONES {
        if let (Some(a), Some(b)) = (hand.joint(a), hand.joint(b)) {
            painter.line_segment(
                [view.at(a.position), view.at(b.position)],
                Stroke::new(3.0, color),
            );
        }
    }
    for joint in Joint::ALL.into_iter().filter_map(|j| hand.joint(j)) {
        painter.circle_filled(view.at(joint.position), 4.0, Color32::WHITE);
    }
    if let Some(wrist) = hand.joint(Joint::Wrist) {
        painter.text(
            view.at(wrist.position) + vec2(0.0, 10.0),
            Align2::CENTER_TOP,
            name,
            FontId::proportional(16.0),
            color,
        );
    }
}

/// Une las dos puntas con el color de la fase.
fn draw_pinch(painter: &Painter, view: &View, hand: &Hand, phase: Phase) {
    if let (Some(a), Some(b)) = (hand.joint(Joint::ThumbTip), hand.joint(Joint::IndexTip)) {
        let color = phase_color(phase);
        let ends = [view.at(a.position), view.at(b.position)];
        painter.line_segment(ends, Stroke::new(4.0, color));
        for end in ends {
            painter.circle_filled(end, 8.0, color);
        }
    }
}

fn phase_color(phase: Phase) -> Color32 {
    match phase {
        Phase::Open => IDLE,
        Phase::Near => NEAR,
        Phase::Touch => TOUCH,
    }
}

/// Barra con la separación de los dedos y las zonas de cada fase.
fn draw_gauge(ui: &mut egui::Ui, t: &Thresholds, pinch: Option<Pinch>) {
    let (response, painter) = ui.allocate_painter(vec2(ui.available_width(), 34.0), Sense::hover());
    let rect = Rect::from_min_size(response.rect.min, vec2(response.rect.width(), 18.0));
    let max = t.drop * 1.5;
    let x = |gap: f32| rect.left() + (gap / max).min(1.0) * rect.width();
    let zones = [
        (0.0, t.press, phase_color(Phase::Touch), "clic"),
        (t.press, t.grab, phase_color(Phase::Near), "mover"),
        (t.grab, max, phase_color(Phase::Open), "suelta"),
    ];
    for (from, to, color, name) in zones {
        let zone = Rect::from_min_max(pos2(x(from), rect.top()), pos2(x(to), rect.bottom()));
        painter.rect_filled(zone, 0.0, color.gamma_multiply(0.45));
        painter.text(
            pos2(zone.center().x, rect.bottom() + 2.0),
            Align2::CENTER_TOP,
            name,
            FontId::proportional(11.0),
            Color32::from_gray(180),
        );
    }
    if let Some(pinch) = pinch {
        painter.vline(
            x(pinch.gap),
            rect.y_range(),
            Stroke::new(3.0, Color32::WHITE),
        );
    }
}

/// Recuadro alrededor de la mano que equivale a la pantalla.
fn draw_active_area(painter: &Painter, rect: Rect, (min, max): (Point, Point)) {
    let at = |p: Point| rect.min + vec2(p.x, p.y) * rect.size();
    painter.rect_stroke(
        Rect::from_min_max(at(min), at(max)),
        4.0,
        Stroke::new(2.0, Color32::WHITE),
        StrokeKind::Inside,
    );
}

/// Pantalla en miniatura con el cursor simulado.
fn draw_screen(ui: &mut egui::Ui, state: &State, phase: Phase) {
    let width = ui.available_width();
    let size = vec2(width, width * state.screen.1 / state.screen.0);
    let (response, painter) = ui.allocate_painter(size, Sense::hover());
    let rect = response.rect;
    painter.rect_filled(rect, 4.0, Color32::from_gray(45));
    let (x, y) = state.cursor;
    let at = rect.min + vec2(x, y) * rect.size();
    if phase == Phase::Touch {
        painter.circle_stroke(at, 10.0, Stroke::new(2.0, TOUCH));
    }
    painter.circle_filled(at, 4.0, phase_color(phase));
}

fn draw_calibration(
    painter: &Painter,
    rect: Rect,
    calibration: &Calibration,
    now: f64,
    hand_visible: bool,
) {
    let (title, detail) = match calibration.step() {
        Step::Open => (
            "1 de 3 · Separa bien el índice y el pulgar",
            "Con los dedos abiertos, como formando una L",
        ),
        Step::Near => (
            "2 de 3 · Acércalos un poco, sin que se toquen",
            "A la distancia a la que quieras coger el cursor",
        ),
        Step::Touch => (
            "3 de 3 · Junta las puntas",
            "Como si hicieras clic, y mantenlas así",
        ),
    };
    let area = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 70.0),
        vec2((rect.width() - 20.0).min(560.0), 116.0),
    );
    painter.rect_filled(area, 8.0, Color32::from_black_alpha(210));
    let line = |y: f32, text: String, size: f32, color| {
        painter.text(
            pos2(area.center().x, area.top() + y),
            Align2::CENTER_CENTER,
            text,
            FontId::proportional(size),
            color,
        );
    };
    line(24.0, title.into(), 22.0, Color32::WHITE);
    line(52.0, detail.into(), 15.0, Color32::from_gray(200));
    if !hand_visible {
        line(84.0, "No veo la mano".into(), 18.0, PUPIL);
    } else if let Some(left) = calibration.countdown(now) {
        line(84.0, format!("Empieza en {:.0}", left.ceil()), 18.0, NEAR);
    } else {
        line(78.0, "Midiendo, no te muevas".into(), 16.0, TOUCH);
        let bar = Rect::from_min_size(area.min + vec2(30.0, 94.0), vec2(area.width() - 60.0, 8.0));
        painter.rect_filled(bar, 4.0, Color32::from_gray(70));
        let done = vec2(bar.width() * calibration.progress(), bar.height());
        painter.rect_filled(Rect::from_min_size(bar.min, done), 4.0, TOUCH);
    }
}

/// Comprueba el permiso para mover el ratón y, si falta, lo pide.
fn allow_mouse(message: &mut String) -> bool {
    if hand_mouse::has_permission() || hand_mouse::request_permission() {
        message.clear();
        return true;
    }
    *message = "Falta el permiso: Ajustes del Sistema > Privacidad y seguridad > \
                Accesibilidad. Actívalo para la app desde la que ejecutas esto y \
                vuelve a marcar la casilla."
        .into();
    false
}

fn draw_eye(painter: &Painter, view: &View, eye: &Eye, pupil_radius: f32) {
    let contour = eye.contour.iter().map(|p| view.at(*p)).collect();
    painter.add(Shape::closed_line(contour, Stroke::new(1.5, EYE)));
    if let Some(pupil) = eye.pupil {
        painter.circle_filled(view.at(pupil), pupil_radius, PUPIL);
    }
}

/// Guarda la imagen sin dibujos, para analizarla después con `detect_photo`.
fn save_photo(frame: &Frame) -> Result<String, String> {
    let folder = Path::new("capturas");
    std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?;
    let path = folder.join(format!("{}.png", time.as_millis()));
    frame.save(&path)?;
    Ok(format!("Guardada en {}", path.display()))
}

impl eframe::App for DebugApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let shared = self.worker.shared.clone();
        let mut state = shared.lock();
        // Salida de emergencia con el teclado.
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.control = false;
            state.calibration = None;
        }
        if let Some(image) = state.latest.as_mut().and_then(|l| l.image.take()) {
            match &mut self.texture {
                Some(texture) => texture.set(image, TextureOptions::LINEAR),
                None => {
                    let texture = ui
                        .ctx()
                        .load_texture("cámara", image, TextureOptions::LINEAR);
                    self.texture = Some(texture);
                }
            }
        }
        egui::Panel::right("panel")
            .default_size(290.0)
            .show(ui, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| self.panel(ui, &mut state));
            });
        egui::CentralPanel::default().show(ui, |ui| self.camera_view(ui, &state));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.worker.stop();
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "hand-debug",
        options,
        Box::new(|cc| {
            Ok(Box::new(DebugApp {
                worker: Worker::spawn(cc.egui_ctx.clone()),
                texture: None,
                show_overlay: true,
                message: String::new(),
            }))
        }),
    )
}
