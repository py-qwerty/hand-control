//! Ventana para ver en vivo qué detecta `hand-vision`.

mod worker;

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{
    self, Align2, Color32, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke, TextureHandle,
    TextureOptions, pos2, vec2,
};
use hand_vision::{BONES, Eye, Eyes, Frame, Hand, Joint, Point, Side};
use worker::{Shared, State};

const LEFT: Color32 = Color32::from_rgb(90, 200, 255);
const RIGHT: Color32 = Color32::from_rgb(255, 170, 70);
const EYE: Color32 = Color32::from_rgb(120, 255, 140);
const PUPIL: Color32 = Color32::from_rgb(255, 80, 120);

struct DebugApp {
    shared: Shared,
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
                for hand in &latest.hands {
                    draw_hand(&painter, &view, hand);
                }
                for eyes in &latest.eyes {
                    draw_eye(&painter, &view, &eyes.left, 2.0);
                    draw_eye(&painter, &view, &eyes.right, 2.0);
                }
            }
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

    fn panel(&mut self, ui: &mut egui::Ui, state: &State) {
        ui.heading("Detección");
        ui.monospace(format!("cámara  {:.0} fps", state.fps()));
        if let Some(latest) = &state.latest {
            ui.monospace(format!(
                "manos   {:>3.0} %  {:>3} ms",
                state.hands_rate(),
                latest.hands_time.as_millis()
            ));
            ui.monospace(format!(
                "ojos    {:>3.0} %  {:>3} ms",
                state.eyes_rate(),
                latest.eyes_time.as_millis()
            ));
            ui.small("% de las últimas 60 imágenes en que se detectan");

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
            ui.heading("Ojos");
            match latest.eyes.first() {
                Some(eyes) => self.eyes_panel(ui, eyes, latest.frame.aspect()),
                None => {
                    ui.label("ninguno");
                }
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
        let shared = self.shared.clone();
        let mut state = shared.lock();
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
            .default_size(270.0)
            .show(ui, |ui| self.panel(ui, &state));
        egui::CentralPanel::default().show(ui, |ui| self.camera_view(ui, &state));
    }
}

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([1280.0, 640.0]),
        ..Default::default()
    };
    eframe::run_native(
        "hand-debug",
        options,
        Box::new(|cc| {
            Ok(Box::new(DebugApp {
                shared: worker::spawn(cc.egui_ctx.clone()),
                texture: None,
                show_overlay: true,
                message: String::new(),
            }))
        }),
    )
}
