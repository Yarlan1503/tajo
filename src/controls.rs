use eframe::egui::{self, Align2, Color32, FontId, Pos2, RichText, Shape, Stroke, vec2};
use std::time::Duration;

use crate::{
    theme::{ACCENT, BG, MUTED, SURFACE},
    timecode,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Speed {
    Half,
    ThreeQuarters,
    #[default]
    Normal,
    FiveQuarters,
    OneAndHalf,
    Double,
}

impl Speed {
    const ALL: [Self; 6] = [
        Self::Half,
        Self::ThreeQuarters,
        Self::Normal,
        Self::FiveQuarters,
        Self::OneAndHalf,
        Self::Double,
    ];

    pub fn rate(self) -> f64 {
        match self {
            Self::Half => 0.5,
            Self::ThreeQuarters => 0.75,
            Self::Normal => 1.0,
            Self::FiveQuarters => 1.25,
            Self::OneAndHalf => 1.5,
            Self::Double => 2.0,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Half => "0,5×",
            Self::ThreeQuarters => "0,75×",
            Self::Normal => "1×",
            Self::FiveQuarters => "1,25×",
            Self::OneAndHalf => "1,5×",
            Self::Double => "2×",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Toggle,
    Restart,
    Back,
    Forward,
    Speed(Speed),
}

pub fn jump(position: u64, forward: bool, duration: u64) -> u64 {
    seek_delta(position, if forward { 5_000 } else { -5_000 }, duration)
}

fn seek_delta(position: u64, amount: i64, duration: u64) -> u64 {
    position.saturating_add_signed(amount).min(duration)
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Pause,
    Restart,
    Skip { forward: bool },
    Speed,
}

fn icon(painter: &egui::Painter, center: Pos2, color: Color32, kind: Icon) {
    let p = |x, y| center + vec2(x, y);
    let stroke = Stroke::new(1.6_f32, color);
    let arc = |radius: f32, start: f32, end: f32, mirror: f32| {
        let points = (0..=24)
            .map(|i| {
                let a = egui::lerp(start..=end, i as f32 / 24.0).to_radians();
                p(mirror * radius * a.cos(), radius * a.sin())
            })
            .collect();
        painter.add(Shape::line(points, stroke));
    };
    let triangle = |points| painter.add(Shape::convex_polygon(points, color, Stroke::NONE));
    match kind {
        Icon::Play => {
            triangle(vec![p(-4.5, -6.5), p(6.5, 0.0), p(-4.5, 6.5)]);
        }
        Icon::Pause => {
            for x in [-2.8, 2.8] {
                painter.rect_filled(
                    egui::Rect::from_center_size(p(x, 0.0), vec2(3.4, 13.0)),
                    1.0,
                    color,
                );
            }
        }
        Icon::Restart => {
            painter.line_segment([p(-6.5, -6.0), p(-6.5, 6.0)], Stroke::new(2.1_f32, color));
            triangle(vec![p(-3.5, 0.0), p(6.0, -6.5), p(6.0, 6.5)]);
        }
        Icon::Skip { forward } => {
            // Mirrored circular arrows; the number remains upright in both.
            let m = if forward { 1.0 } else { -1.0 };
            arc(8.0, -56.0, 236.0, m);
            triangle(vec![
                p(m * -0.5, -6.7),
                p(m * -6.2, -2.9),
                p(m * -6.2, -10.3),
            ]);
            painter.text(
                p(0.0, 0.8),
                Align2::CENTER_CENTER,
                "5",
                FontId::proportional(9.0),
                color,
            );
        }
        Icon::Speed => {
            arc(7.0, 150.0, 390.0, 1.0);
            painter.line_segment([p(0.0, 0.0), p(3.6, -3.9)], stroke);
            painter.circle_filled(p(0.0, 0.0), 1.3, color);
        }
    }
}

fn transport_button(
    ui: &mut egui::Ui,
    kind: Icon,
    label: &str,
    enabled: bool,
    primary: bool,
) -> egui::Response {
    let width = if primary { 44.0 } else { 36.0 };
    let (rect, response) = ui
        .add_enabled_ui(enabled, |ui| {
            ui.allocate_exact_size(vec2(width, 34.0), egui::Sense::click())
        })
        .inner;
    if ui.is_rect_visible(rect) {
        let visuals = ui.style().interact(&response);
        let (fill, border) = (visuals.weak_bg_fill, visuals.bg_stroke);
        let color = if primary && response.enabled() {
            ACCENT
        } else if !response.enabled() {
            MUTED
        } else {
            visuals.fg_stroke.color
        };
        ui.painter()
            .rect(rect, 8.0, fill, border, egui::StrokeKind::Inside);
        icon(ui.painter(), rect.center(), color, kind);
    }
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::WidgetType::Button, response.enabled(), label)
    });
    response
}

pub fn transport(
    ui: &mut egui::Ui,
    playing: bool,
    speed: Speed,
    position: u64,
    duration: u64,
    restart_start: Option<u64>,
) -> Option<Action> {
    let mut next = None;
    ui.horizontal(|ui| {
        let (symbol, label) = if playing {
            (Icon::Pause, "Pausar")
        } else {
            (Icon::Play, "Reproducir")
        };
        if transport_button(ui, symbol, label, true, true)
            .on_hover_text(label)
            .clicked()
        {
            next = Some(Action::Toggle);
        }
        let restart = transport_button(
            ui,
            Icon::Restart,
            "Reproducir el corte",
            restart_start.is_some(),
            false,
        );
        let restart = if restart_start.is_some() {
            restart.on_hover_text("Reproducir el corte")
        } else {
            restart
                .on_disabled_hover_text("Reproducir el corte\nDefine un Inicio y un Final válidos")
        };
        if restart.clicked() {
            next = Some(Action::Restart);
        }
        if transport_button(
            ui,
            Icon::Skip { forward: false },
            "Retroceder 5 segundos",
            position > 0,
            false,
        )
        .on_hover_text("Retroceder 5 segundos")
        .clicked()
        {
            next = Some(Action::Back);
        }
        if transport_button(
            ui,
            Icon::Skip { forward: true },
            "Avanzar 5 segundos",
            position < duration,
            false,
        )
        .on_hover_text("Avanzar 5 segundos")
        .clicked()
        {
            next = Some(Action::Forward);
        }
        ui.add_space(4.0);
        let (gauge, tip) = ui.allocate_exact_size(vec2(16.0, 20.0), egui::Sense::hover());
        icon(ui.painter(), gauge.center(), MUTED, Icon::Speed);
        tip.on_hover_text("Velocidad de reproducción");
        egui::ComboBox::from_id_salt("velocidad de reproducción")
            .width(64.0)
            .selected_text(speed.label())
            .show_ui(ui, |ui| {
                for rate in Speed::ALL {
                    if ui.selectable_label(rate == speed, rate.label()).clicked() && rate != speed {
                        next = Some(Action::Speed(rate));
                    }
                }
            })
            .response
            .on_hover_text("Velocidad de reproducción");
    });
    next
}

/// Draw the export button; the caller owns validation and starts the export.
pub fn save_fragment_button(ui: &mut egui::Ui, enabled: bool) -> bool {
    let enabled = enabled && ui.is_enabled();
    let text = RichText::new("Guardar fragmento")
        .strong()
        .color(if enabled { BG } else { MUTED });
    let button = egui::Button::new(text).fill(if enabled { ACCENT } else { SURFACE });
    ui.add_enabled(enabled, button)
        .on_hover_text("El fragmento se guarda como un archivo nuevo.")
        .clicked()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SavedFragmentAction {
    ViewVideo,
    OpenFolder,
}

/// Show the saved file and return the action to perform; never opens files itself.
pub fn saved_fragment(
    ui: &mut egui::Ui,
    path: &std::path::Path,
    brand: &crate::brand::Brand,
) -> Option<SavedFragmentAction> {
    let mut action = None;
    let name = path
        .file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy();
    let full_path = path.to_string_lossy();
    ui.horizontal(|ui| {
        brand.saved_petal(ui);
        ui.add(egui::Label::new(name.as_ref()).truncate())
            .on_hover_text(full_path.as_ref());
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .button("Ver video")
            .on_hover_text(full_path.as_ref())
            .clicked()
        {
            action = Some(SavedFragmentAction::ViewVideo);
        }
        if ui
            .button("Abrir carpeta")
            .on_hover_text(full_path.as_ref())
            .clicked()
        {
            action = Some(SavedFragmentAction::OpenFolder);
        }
    });
    action
}

fn step(modifiers: egui::Modifiers) -> i64 {
    if modifiers.shift {
        1_000
    } else if modifiers.ctrl {
        1
    } else {
        100
    }
}

fn arrow_delta(input: &mut egui::InputState, up: egui::Key, down: egui::Key) -> i64 {
    let modifiers = input.modifiers;
    let up = input.count_and_consume_key(modifiers, up) as i64;
    let down = input.count_and_consume_key(modifiers, down) as i64;
    (up - down) * step(modifiers)
}

pub fn keyboard_seek(ctx: &egui::Context, cursor: u64, duration: u64) -> Option<u64> {
    let delta = ctx.input_mut(|i| arrow_delta(i, egui::Key::ArrowRight, egui::Key::ArrowLeft));
    (delta != 0).then(|| seek_delta(cursor, delta, duration))
}

fn field_step(text: &str, fallback: u64, amount: i64, duration: u64) -> String {
    let previous = timecode::parse(text).unwrap_or(fallback).min(duration);
    timecode::format(seek_delta(previous, amount, duration))
}

fn arrow_button(ui: &mut egui::Ui, up: bool) -> egui::Response {
    let response = ui.add_sized([24.0, 16.0], egui::Button::new(""));
    let center = response.rect.center();
    let tip = if up { -2.0 } else { 2.0 };
    let color = ui.style().interact(&response).fg_stroke.color;
    // Draw the arrow itself: not all bundled fonts include the triangle glyphs.
    ui.painter().add(egui::Shape::line(
        vec![
            center + egui::vec2(-3.4, -tip),
            center + egui::vec2(0.0, tip),
            center + egui::vec2(3.4, -tip),
        ],
        egui::Stroke::new(1.3_f32, color),
    ));
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::WidgetType::Button,
            response.enabled(),
            if up {
                "Aumentar tiempo"
            } else {
                "Disminuir tiempo"
            },
        )
    });
    response
}

fn repeat(ui: &egui::Ui, response: &egui::Response) -> (i64, bool) {
    let id = response.id.with("tajo hold clock");
    let previous = ui.data(|data| data.get_temp::<f64>(id));
    let held = response.enabled()
        && response.is_pointer_button_down_on()
        && ui.input(|i| i.pointer.primary_down());
    if !held {
        ui.data_mut(|data| data.remove::<f64>(id));
        // Act once on tap (including keyboard activation), not again on release after a hold.
        return (i64::from(previous.is_none() && response.clicked()), false);
    }
    let now = ui.input(|i| i.time);
    let (steps, next) = match previous {
        None => (1, now + 0.32),
        Some(next) if now >= next => (1, now + 0.07),
        Some(next) => (0, next),
    };
    ui.data_mut(|data| data.insert_temp(id, next));
    ui.ctx()
        .request_repaint_after(Duration::from_secs_f64((next - now).max(0.005)));
    (steps, true)
}

#[derive(Default)]
pub struct TimeEdit {
    pub position: Option<u64>,
    pub focused: bool,
    pub held: bool,
}

pub fn time_field(
    ui: &mut egui::Ui,
    label: &str,
    text: &mut String,
    cursor: u64,
    duration: u64,
) -> TimeEdit {
    ui.label(RichText::new(label).size(13.0).strong());
    ui.horizontal(|ui| {
        let field = egui::TextEdit::singleline(text)
            .id_salt(label)
            .font(egui::TextStyle::Monospace)
            .vertical_align(egui::Align::Center)
            .hint_text("00:00:00.000")
            .char_limit(24);
        let field = ui.add_sized([149.0, 34.0], field).on_hover_text(
            "Ejemplos: 72.500, 01:12.500 o 00:01:12.500\nFlechas arriba/abajo: 100 ms · Mayús: 1 s · Ctrl: 1 ms",
        );
        let mut delta = if field.has_focus() {
            ui.input_mut(|i| arrow_delta(i, egui::Key::ArrowUp, egui::Key::ArrowDown))
        } else {
            0
        };
        let mut held = false;
        let buttons = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.spacing_mut().button_padding = egui::vec2(2.0, 0.0);
                let up = arrow_button(ui, true)
                    .on_hover_text("Aumentar tiempo: 100 ms · Mayús: 1 s · Ctrl: 1 ms");
                let down = arrow_button(ui, false)
                    .on_hover_text("Disminuir tiempo: 100 ms · Mayús: 1 s · Ctrl: 1 ms");
                let (inc, up) = repeat(ui, &up);
                let (dec, down) = repeat(ui, &down);
                held = up || down;
                inc - dec
            })
            .inner;
        if buttons != 0 {
            field.request_focus();
            delta += buttons * ui.input(|i| step(i.modifiers));
        }
        if delta != 0 {
            *text = field_step(text, cursor, delta, duration);
        }
        let mark_label = if label == "Inicio" {
            "Marcar inicio"
        } else {
            "Marcar final"
        };
        if ui.button(mark_label).clicked() {
            *text = timecode::format(cursor);
        }
        TimeEdit {
            position: (ui.is_enabled() && (field.changed() || delta != 0))
                .then(|| timecode::parse(text).ok().filter(|ms| *ms <= duration))
                .flatten(),
            focused: field.has_focus(),
            held,
        }
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_labels_fit_the_minimum_window() {
        let ctx = egui::Context::default();
        ctx.style_mut(|style| {
            style.spacing.item_spacing = egui::vec2(10.0, 8.0);
            style.spacing.button_padding = egui::vec2(12.0, 6.0);
        });
        let mut widths = Vec::new();
        let mut start = String::new();
        let mut end = String::new();
        let output = ctx.run(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(680.0, 590.0),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default()
                    .frame(egui::Frame::new().inner_margin(26))
                    .show(ctx, |ui| {
                        ui.columns(2, |columns| {
                            for (column, label, text) in
                                [(0, "Inicio", &mut start), (1, "Final", &mut end)]
                            {
                                let ui = &mut columns[column];
                                let right = ui.max_rect().right();
                                time_field(ui, label, text, 1200, 5000);
                                widths.push((ui.min_rect().right(), right));
                            }
                        });
                    });
            },
        );
        let texts: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| {
                if let egui::Shape::Text(text) = &shape.shape {
                    Some(text.galley.job.text.as_str())
                } else {
                    None
                }
            })
            .collect();
        assert!(texts.contains(&"Marcar inicio"), "{texts:?}");
        assert!(texts.contains(&"Marcar final"), "{texts:?}");
        for (used, available) in widths {
            assert!(used <= available + 0.1, "{used} > {available}");
        }
    }

    #[test]
    fn five_second_jumps_stay_within_the_video() {
        assert_eq!(jump(2_000, false, 12_000), 0);
        assert_eq!(jump(1_000, true, 4_000), 4_000);
        assert_eq!(jump(6_200, false, 12_000), 1_200);
        assert_eq!(jump(6_200, true, 12_000), 11_200);
    }

    #[test]
    fn steps_preserve_millisecond_precision_and_bounds() {
        assert_eq!(field_step("1.234", 0, 100, 10_000), "00:00:01.334");
        assert_eq!(field_step("1,234", 0, -1, 10_000), "00:00:01.233");
        assert_eq!(field_step("0.040", 0, -100, 10_000), "00:00:00.000");
        assert_eq!(field_step("9.900", 0, 1_000, 10_000), "00:00:10.000");
        assert_eq!(field_step("?", 4_200, 100, 10_000), "00:00:04.300");
    }

    #[test]
    fn holding_a_mouse_arrow_repeats_and_returns_a_preview_position() {
        use egui::{Event, Modifiers, PointerButton, RawInput, pos2};

        let ctx = egui::Context::default();
        let mut value = "2.800".to_owned();
        let mut frame = |time, events, modifiers| {
            let mut edit = TimeEdit::default();
            let _ = ctx.run(
                RawInput {
                    time: Some(time),
                    events,
                    modifiers,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        edit = time_field(ui, "Inicio", &mut value, 0, 12_000);
                    });
                },
            );
            edit
        };
        let pos = pos2(172.0, 36.0);
        let button = |pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let none = Modifiers::NONE;
        frame(0.0, vec![], none);
        let down = frame(0.1, vec![Event::PointerMoved(pos), button(true)], none);
        assert!(down.held);
        assert_eq!(down.position, Some(2_900));
        assert_eq!(frame(0.3, vec![], none).position, None);
        assert_eq!(frame(0.43, vec![], none).position, Some(3_000));
        assert_eq!(frame(0.51, vec![], Modifiers::CTRL).position, Some(3_001));
        let up = frame(0.55, vec![button(false)], none);
        assert!(!up.held);
        assert_eq!(up.position, None);
        assert_eq!(value, "00:00:03.001");
    }

    #[test]
    fn field_responds_to_arrow_keys_and_buttons() {
        use egui::{Event, Key, Modifiers, PointerButton, RawInput, pos2};

        let ctx = egui::Context::default();
        let mut value = "2.350".to_owned();
        let mut frame = |events, modifiers| {
            let _ = ctx.run(
                RawInput {
                    events,
                    modifiers,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        time_field(ui, "Inicio", &mut value, 0, 12_000);
                    });
                },
            );
            value.clone()
        };
        let button = |x, y, pressed| Event::PointerButton {
            pos: pos2(x, y),
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let key = |key, modifiers| Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        };

        frame(vec![], Modifiers::NONE);
        frame(
            vec![
                Event::PointerMoved(pos2(80.0, 42.0)),
                button(80.0, 42.0, true),
            ],
            Modifiers::NONE,
        );
        frame(vec![button(80.0, 42.0, false)], Modifiers::NONE);
        assert_eq!(
            frame(vec![key(Key::ArrowUp, Modifiers::NONE)], Modifiers::NONE),
            "00:00:02.450"
        );
        assert_eq!(
            frame(
                vec![key(Key::ArrowDown, Modifiers::SHIFT)],
                Modifiers::SHIFT
            ),
            "00:00:01.450"
        );
        frame(
            vec![
                Event::PointerMoved(pos2(172.0, 36.0)),
                button(172.0, 36.0, true),
            ],
            Modifiers::NONE,
        );
        assert_eq!(
            frame(vec![button(172.0, 36.0, false)], Modifiers::NONE),
            "00:00:01.550"
        );
    }
}
