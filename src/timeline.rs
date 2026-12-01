use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};

use crate::{ACCENT, BORDER, MUTED, SURFACE, timecode};

const MAX_LEVEL: u8 = 20;
const MIN_NEXT_ZOOM_MS: u64 = 120;

#[derive(Default)]
pub struct Input {
    pub held: bool,
    pub seek: Option<u64>,
}

#[derive(Default)]
pub struct Timeline {
    level: u8,
    offset: u64,
    grip: Option<f32>,
    browsing: bool,
}

impl Timeline {
    fn scale(&self) -> u64 {
        1u64 << self.level
    }

    fn span(&self, duration: u64) -> u64 {
        duration.max(1).div_ceil(self.scale())
    }

    fn visible(&self, duration: u64) -> (u64, u64) {
        let end = self
            .offset
            .saturating_add(self.span(duration))
            .min(duration);
        let start = self.offset.min(end);
        (start, end)
    }

    fn can_zoom_in(&self, duration: u64) -> bool {
        self.level < MAX_LEVEL && self.span(duration) > MIN_NEXT_ZOOM_MS
    }

    fn change_zoom(&mut self, zoom_in: bool, cursor: u64, duration: u64) {
        let (left, right) = self.visible(duration);
        let anchor = if (left..=right).contains(&cursor) {
            cursor
        } else {
            left + (right - left) / 2
        };
        self.level = if zoom_in && self.can_zoom_in(duration) {
            self.level + 1
        } else if !zoom_in {
            self.level.saturating_sub(1)
        } else {
            return;
        };
        self.center_on(anchor, duration);
        self.grip = None;
    }

    fn center_on(&mut self, anchor: u64, duration: u64) {
        let span = self.span(duration);
        self.offset = anchor
            .saturating_sub(span / 2)
            .min(duration.saturating_sub(span));
    }

    pub fn reveal(&mut self, cursor: u64, duration: u64) {
        self.browsing = false;
        let (left, right) = self.visible(duration);
        if !(left..=right).contains(&cursor) {
            self.center_on(cursor, duration);
        }
    }

    pub fn follow_playback(&mut self, cursor: u64, duration: u64) {
        if !self.browsing {
            self.reveal(cursor, duration);
        }
    }

    pub fn zoom_controls(&mut self, ui: &mut egui::Ui, cursor: u64, duration: u64) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 5.0;
            // The header places this group from the right edge inward.
            let plus = ui
                .add_enabled(self.can_zoom_in(duration), egui::Button::new("+"))
                .on_hover_text("Acercar la línea de tiempo");
            if plus.clicked() {
                self.change_zoom(true, cursor, duration);
            }
            ui.label(RichText::new(format!("{}×", self.scale())).monospace())
                .on_hover_text(format!(
                    "Intervalo visible: {}",
                    timecode::format(self.span(duration))
                ));
            let minus = ui
                .add_enabled(self.level > 0, egui::Button::new("−"))
                .on_hover_text("Alejar la línea de tiempo");
            if minus.clicked() {
                self.change_zoom(false, cursor, duration);
            }
            ui.label(RichText::new("Zoom").size(12.0).color(MUTED));
        });
    }

    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        cursor: u64,
        duration: u64,
        limits: Option<(u64, u64)>,
        enabled: bool,
    ) -> Input {
        let (start, end) = self.visible(duration);
        let span = end.saturating_sub(start).max(1);
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 47.0), sense);
        let response = response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text("Arrastra el cabezal o usa las flechas izquierda y derecha");
        let left = rect.left() + 9.0;
        let right = rect.right() - 9.0;
        let width = (right - left).max(1.0);
        let held = enabled
            && (response.dragged_by(egui::PointerButton::Primary)
                || (response.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_down())));
        let seek = if enabled
            && (held
                || response.clicked()
                || response.drag_stopped_by(egui::PointerButton::Primary))
        {
            response.interact_pointer_pos().map(|p| {
                let ratio = f64::from(((p.x - left) / width).clamp(0.0, 1.0));
                start
                    .saturating_add((ratio * span as f64).round() as u64)
                    .min(end)
            })
        } else {
            None
        };
        let x = |ms: u64| left + (ms.saturating_sub(start) as f64 / span as f64) as f32 * width;
        let y = rect.top() + 13.0;
        let painter = ui.painter_at(rect);
        let rail = Rect::from_min_max(pos2(left, y - 5.0), pos2(right, y + 5.0));
        painter.rect_filled(rail, 3.0, BORDER);
        if let Some((a, b)) = limits
            && a <= end
            && b >= start
        {
            let a_visible = a.max(start);
            let b_visible = b.min(end);
            painter.rect_filled(
                Rect::from_min_max(pos2(x(a_visible), y - 5.0), pos2(x(b_visible), y + 5.0)),
                2.0,
                Color32::from_rgb(63, 132, 104),
            );
            for ms in [a, b].into_iter().filter(|ms| (start..=end).contains(ms)) {
                painter.line_segment(
                    [pos2(x(ms), y - 9.0), pos2(x(ms), y + 8.0)],
                    Stroke::new(1.3_f32, ACCENT),
                );
            }
        }
        for tick in 0..=16 {
            let at = egui::lerp(left..=right, tick as f32 / 16.0);
            painter.line_segment(
                [
                    pos2(at, y + 11.0),
                    pos2(at, y + if tick % 4 == 0 { 16.0 } else { 14.0 }),
                ],
                Stroke::new(1.0_f32, BORDER),
            );
        }
        for (x, align, time) in [
            (left, Align2::LEFT_TOP, start),
            (right, Align2::RIGHT_TOP, end),
        ] {
            painter.text(
                pos2(x, y + 19.0),
                align,
                timecode::format(time),
                FontId::monospace(11.0),
                MUTED,
            );
        }
        let cursor = seek.unwrap_or(cursor);
        if (start..=end).contains(&cursor) {
            let at = x(cursor);
            painter.line_segment(
                [pos2(at, y - 10.0), pos2(at, y + 10.0)],
                Stroke::new(2.0_f32, ACCENT),
            );
            painter.circle_filled(pos2(at, y - 9.0), 3.5, ACCENT);
        }
        if span < duration {
            self.scrollbar(ui, duration, span, enabled);
        }
        Input { held, seek }
    }

    fn scrollbar(&mut self, ui: &mut egui::Ui, duration: u64, span: u64, enabled: bool) {
        let sense = if enabled {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        };
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 15.0), sense);
        let response = response
            .on_hover_cursor(egui::CursorIcon::Grab)
            .on_hover_text("Desplazar la vista sin mover el cabezal ni el corte");
        let rail = rect.shrink2(vec2(9.0, 3.0));
        let range = duration - span;
        let thumb_width = (rail.width() * (span as f64 / duration as f64) as f32)
            .max(30.0)
            .min(rail.width());
        let travel = (rail.width() - thumb_width).max(1.0);
        let scroll_x = |offset: u64| rail.left() + (offset as f64 / range as f64) as f32 * travel;
        let down = response.is_pointer_button_down_on() && ui.input(|i| i.pointer.primary_down());
        let was_held = self.grip.is_some();
        if enabled
            && (down
                || response.dragged_by(egui::PointerButton::Primary)
                || response.clicked()
                || (was_held && response.drag_stopped_by(egui::PointerButton::Primary)))
            && let Some(pointer) = response.interact_pointer_pos()
        {
            let grip = *self.grip.get_or_insert_with(|| {
                let relative = pointer.x - scroll_x(self.offset);
                if (0.0..=thumb_width).contains(&relative) {
                    relative
                } else {
                    thumb_width / 2.0
                }
            });
            let ratio = f64::from(((pointer.x - grip - rail.left()) / travel).clamp(0.0, 1.0));
            self.offset = ((ratio * range as f64).round() as u64).min(range);
            self.browsing = true;
            ui.ctx().request_repaint();
        }
        if !down {
            self.grip = None;
        }
        let thumb = Rect::from_min_size(
            pos2(scroll_x(self.offset), rail.top()),
            vec2(thumb_width, rail.height()),
        );
        ui.painter().rect_filled(rail, 4.0, SURFACE);
        ui.painter().rect_filled(
            thumb,
            4.0,
            if down || response.hovered() {
                MUTED
            } else {
                Color32::from_rgb(91, 114, 120)
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_stays_around_the_head_and_returns_to_full_view() {
        let mut view = Timeline::default();
        assert_eq!(view.visible(12_000), (0, 12_000));
        view.change_zoom(true, 8_000, 12_000);
        assert_eq!(view.visible(12_000), (5_000, 11_000));
        view.change_zoom(true, 8_000, 12_000);
        assert_eq!(view.visible(12_000), (6_500, 9_500));
        view.reveal(11_999, 12_000);
        assert_eq!(view.visible(12_000), (9_000, 12_000));
        view.change_zoom(false, 11_999, 12_000);
        view.change_zoom(false, 11_999, 12_000);
        assert_eq!(view.visible(12_000), (0, 12_000));
    }

    #[test]
    fn scrolling_does_not_move_the_head_or_get_reset_by_playback() {
        let mut view = Timeline::default();
        let duration = 12_000;
        view.change_zoom(true, 500, duration);
        view.offset = 6_000;
        view.browsing = true;
        view.follow_playback(500, duration);
        assert_eq!(view.visible(duration), (6_000, 12_000));
        view.change_zoom(true, 500, duration);
        assert_eq!(view.visible(duration), (7_500, 10_500));
        view.reveal(500, duration);
        assert_eq!(view.visible(duration), (0, 3_000));
    }

    #[test]
    fn zoom_has_limits_for_short_and_long_videos() {
        let mut view = Timeline::default();
        view.change_zoom(true, 10, 75);
        assert_eq!(view.visible(75), (0, 75));
        let hour = 3_600_000;
        for _ in 0..32 {
            view.change_zoom(true, hour - 1, hour);
        }
        let (left, right) = view.visible(hour);
        assert_eq!(right, hour);
        assert!((60..=120).contains(&(right - left)));
    }
}
