use eframe::egui::{self, Align2, FontId, Rect, RichText, Sense, Stroke, pos2, vec2};

use crate::{
    theme::{ACCENT, BG, BORDER, HEAD, MUTED, SURFACE},
    timecode,
};

const MAX_LEVEL: u8 = 20;
const MIN_NEXT_ZOOM_MS: u64 = 120;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Endpoint {
    Start,
    End,
}

#[derive(Default)]
pub struct Input {
    pub held: bool,
    pub seek: Option<u64>,
    pub trim: Option<(Endpoint, u64)>,
}

#[derive(Clone, Copy)]
struct TrimGesture {
    endpoint: Endpoint,
    pointer_x: f32,
    original: u64,
}

impl TrimGesture {
    fn value(
        self,
        pointer_x: f32,
        width: f32,
        span: u64,
        limits: (u64, u64),
        duration: u64,
    ) -> u64 {
        let delta = f64::from(pointer_x - self.pointer_x) * span as f64 / f64::from(width);
        let value = (self.original as f64 + delta.round()).clamp(0.0, duration as f64) as u64;
        match self.endpoint {
            Endpoint::Start => value.min(limits.1.saturating_sub(1).min(duration)),
            Endpoint::End => value.max(limits.0.saturating_add(1)).min(duration),
        }
    }
}

fn hit_endpoint(
    pointer: egui::Pos2,
    left: f32,
    width: f32,
    y: f32,
    visible: (u64, u64),
    limits: Option<(u64, u64)>,
) -> Option<Endpoint> {
    if !(y - 5.0..=y + 9.0).contains(&pointer.y) {
        return None;
    }
    let (a, b) = limits?;
    let span = visible.1.saturating_sub(visible.0).max(1);
    [(Endpoint::Start, a), (Endpoint::End, b)]
        .into_iter()
        .filter(|(_, ms)| (visible.0..=visible.1).contains(ms))
        .map(|(endpoint, ms)| {
            (
                endpoint,
                (pointer.x - (left + ((ms - visible.0) as f64 / span as f64) as f32 * width)).abs(),
            )
        })
        .filter(|(_, distance)| *distance <= 8.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(endpoint, _)| endpoint)
}

#[derive(Default)]
pub struct Timeline {
    level: u8,
    offset: u64,
    grip: Option<f32>,
    trim_gesture: Option<TrimGesture>,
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
        let left = rect.left() + 9.0;
        let right = rect.right() - 9.0;
        let width = (right - left).max(1.0);
        let y = rect.top() + 13.0;
        let valid_limits = limits.filter(|&(a, b)| a < b && b <= duration);
        let hovered_endpoint = response
            .hover_pos()
            .and_then(|p| hit_endpoint(p, left, width, y, (start, end), valid_limits));
        let response = if enabled && hovered_endpoint.is_some() {
            response
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text("Arrastra el extremo del corte")
        } else {
            response
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Pulsa o arrastra para explorar")
        };
        let mut held = enabled
            && (response.dragged_by(egui::PointerButton::Primary)
                || (response.is_pointer_button_down_on()
                    && ui.input(|i| i.pointer.primary_down())));
        if !enabled {
            self.trim_gesture = None;
        }
        let released = response.clicked_by(egui::PointerButton::Primary)
            || response.drag_stopped_by(egui::PointerButton::Primary);
        // The current pointer position can already be past the handle when a
        // press and movement arrive in one frame. Only use the down event to
        // choose the gesture; egui's response still establishes widget ownership.
        let press_pos = ui
            .input(|i| {
                i.events.iter().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            })
            .map(|pos| {
                ui.ctx()
                    .layer_transform_from_global(response.layer_id)
                    .map_or(pos, |transform| transform * pos)
            });
        // Egui does not report a drag when press and release share a frame.
        // Recover ownership from the previous pass's topmost interactive widget
        // at the down position, rather than claiming a press through another UI.
        let same_frame_release = ui.input(|i| {
            i.events.iter().any(|event| {
                matches!(
                    event,
                    egui::Event::PointerButton {
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        ..
                    }
                )
            })
        });
        let press_owner = if let Some(press) = press_pos.filter(|_| enabled) {
            let widgets = ui.ctx().viewport(|v| v.prev_pass.widgets.clone());
            let global_pos = ui
                .ctx()
                .layer_transform_to_global(response.layer_id)
                .map_or(press, |t| t * press);
            ui.ctx().layer_id_at(global_pos).and_then(|layer| {
                let local_pos = ui
                    .ctx()
                    .layer_transform_from_global(layer)
                    .map_or(global_pos, |t| t * global_pos);
                widgets
                    .get_layer(layer)
                    .filter(|widget| {
                        widget.enabled
                            && widget.interact_rect.contains(local_pos)
                            && (widget.sense.senses_click() || widget.sense.senses_drag())
                    })
                    .last()
                    .map(|widget| widget.id)
            }) == Some(response.id)
        } else {
            false
        };
        let coalesced_owner = press_owner && same_frame_release;
        if enabled
            && self.trim_gesture.is_none()
            && press_owner
            && let Some(p) = press_pos
            && let Some(endpoint) = hit_endpoint(p, left, width, y, (start, end), valid_limits)
            && let Some((a, b)) = valid_limits
        {
            self.trim_gesture = Some(TrimGesture {
                endpoint,
                pointer_x: p.x,
                original: if endpoint == Endpoint::Start { a } else { b },
            });
        }
        let captured = self.trim_gesture.is_some();
        held |= enabled && captured && ui.input(|i| i.pointer.primary_down());
        let captured_release = captured && same_frame_release;
        let active = held || released || coalesced_owner || captured_release;
        let pointer_pos = response.interact_pointer_pos().or_else(|| {
            (coalesced_owner || captured)
                .then(|| {
                    ui.input(|i| {
                        i.events
                            .iter()
                            .rev()
                            .find_map(|event| match event {
                                egui::Event::PointerButton {
                                    pos,
                                    button: egui::PointerButton::Primary,
                                    pressed: false,
                                    ..
                                } => Some(*pos),
                                _ => None,
                            })
                            .or_else(|| i.pointer.interact_pos())
                    })
                })
                .flatten()
                .map(|pos| {
                    ui.ctx()
                        .layer_transform_from_global(response.layer_id)
                        .map_or(pos, |t| t * pos)
                })
        });
        let trim = if enabled && active {
            self.trim_gesture
                .zip(valid_limits)
                .and_then(|(gesture, limits)| {
                    pointer_pos.map(|p| {
                        (
                            gesture.endpoint,
                            gesture.value(p.x, width, span, limits, duration),
                        )
                    })
                })
        } else {
            None
        };
        let seek = if enabled && active && self.trim_gesture.is_none() {
            pointer_pos.map(|p| {
                let ratio = f64::from(((p.x - left) / width).clamp(0.0, 1.0));
                start
                    .saturating_add((ratio * span as f64).round() as u64)
                    .min(end)
            })
        } else {
            None
        };
        if released || (!held && !ui.input(|i| i.pointer.primary_down())) {
            self.trim_gesture = None;
        }
        let x = |ms: u64| left + (ms.saturating_sub(start) as f64 / span as f64) as f32 * width;
        let painter = ui.painter_at(rect);
        let rail = Rect::from_min_max(pos2(left, y - 2.5), pos2(right, y + 2.5));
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
                ACCENT,
            );
            for (ms, dir) in [(a, 1.0), (b, -1.0)] {
                if (start..=end).contains(&ms) {
                    let at = x(ms);
                    // Inward-facing brackets stay recognizable under the playhead.
                    painter.add(egui::Shape::line(
                        vec![
                            pos2(at + dir * 5.0, y + 9.0),
                            pos2(at, y + 9.0),
                            pos2(at, y - 8.0),
                        ],
                        Stroke::new(2.5_f32, ACCENT),
                    ));
                }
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
            let stem = [pos2(at, y - 9.0), pos2(at, y + 10.0)];
            painter.line_segment(stem, Stroke::new(5.0_f32, BG));
            painter.line_segment(stem, Stroke::new(2.5_f32, HEAD));
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(at - 5.0, y - 12.0),
                    pos2(at + 5.0, y - 12.0),
                    pos2(at, y - 5.0),
                ],
                HEAD,
                Stroke::new(1.0_f32, BG),
            ));
        }
        if span < duration {
            self.scrollbar(ui, duration, span, enabled);
        }
        Input { held, seek, trim }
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
                BORDER
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoint_hit_testing_respects_visibility_and_head_area() {
        let limits = Some((200, 800));
        assert_eq!(
            hit_endpoint(pos2(21.0, 13.0), 0.0, 100.0, 13.0, (0, 1000), limits),
            Some(Endpoint::Start)
        );
        assert_eq!(
            hit_endpoint(pos2(79.0, 13.0), 0.0, 100.0, 13.0, (0, 1000), limits),
            Some(Endpoint::End)
        );
        assert_eq!(
            hit_endpoint(pos2(20.0, 3.0), 0.0, 100.0, 13.0, (0, 1000), limits),
            None
        );
        assert_eq!(
            hit_endpoint(pos2(0.0, 13.0), 0.0, 100.0, 13.0, (300, 700), limits),
            None
        );
        let close = Some((500, 510));
        assert_eq!(
            hit_endpoint(pos2(49.0, 13.0), 0.0, 100.0, 13.0, (0, 1000), close),
            Some(Endpoint::Start)
        );
        assert_eq!(
            hit_endpoint(pos2(52.0, 13.0), 0.0, 100.0, 13.0, (0, 1000), close),
            Some(Endpoint::End)
        );
    }

    #[test]
    fn trimming_preserves_grip_and_clamps_without_crossing() {
        let gesture = TrimGesture {
            endpoint: Endpoint::Start,
            pointer_x: 21.0,
            original: 200,
        };
        assert_eq!(gesture.value(21.0, 100.0, 1000, (200, 800), 1000), 200);
        assert_eq!(gesture.value(31.0, 100.0, 1000, (200, 800), 1000), 300);
        assert_eq!(gesture.value(200.0, 100.0, 1000, (200, 800), 1000), 799);
        let end = TrimGesture {
            endpoint: Endpoint::End,
            pointer_x: 80.0,
            original: 800,
        };
        assert_eq!(end.value(-100.0, 100.0, 1000, (200, 800), 1000), 201);
        assert_eq!(end.value(200.0, 100.0, 1000, (200, 800), 1000), 1000);
    }

    #[test]
    fn real_pointer_gestures_emit_trim_through_release_and_never_seek() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut timeline = Timeline::default();
        let mut frame = |events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                events,
                ..Default::default()
            };
            let mut output = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    output = Some(timeline.draw(ui, 200, 1000, Some((200, 800)), true));
                });
            });
            output.unwrap()
        };
        // CentralPanel margin 8, timeline left inset 9, width 366, rail y=21.
        let press = pos2(17.0 + 366.0 * 0.2 + 2.0, 21.0);
        let moved = press + vec2(36.6, 0.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        frame(vec![]);
        let down = frame(vec![Event::PointerMoved(press), button(press, true)]);
        assert_eq!(down.trim, Some((Endpoint::Start, 200)));
        assert_eq!(down.seek, None);
        let drag = frame(vec![Event::PointerMoved(moved)]);
        assert_eq!(drag.trim, Some((Endpoint::Start, 300)));
        assert_eq!(drag.seek, None);
        let release = frame(vec![button(moved, false)]);
        assert_eq!(release.trim, Some((Endpoint::Start, 300)));
        assert_eq!(release.seek, None);
        let head = pos2(17.0 + 366.0 * 0.2, 13.0);
        let explore = frame(vec![Event::PointerMoved(head), button(head, true)]);
        assert!(explore.seek.is_some());
        assert_eq!(explore.trim, None);
    }

    #[test]
    fn coalesced_pointer_down_uses_the_original_hit_position() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        for (start_on_handle, release_same_frame) in
            [(true, false), (true, true), (false, false), (false, true)]
        {
            let ctx = egui::Context::default();
            let mut timeline = Timeline::default();
            let mut frame = |events: Vec<Event>| {
                let raw = RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                    events,
                    ..Default::default()
                };
                let mut output = None;
                let _ = ctx.run(raw, |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        output = Some(timeline.draw(ui, 500, 1000, Some((200, 800)), true));
                    });
                });
                output.unwrap()
            };
            let handle = pos2(17.0 + 366.0 * 0.8 + 2.0, 21.0);
            let interior = handle - vec2(36.6, 0.0);
            let (origin, destination) = if start_on_handle {
                (handle, interior)
            } else {
                (interior, handle)
            };
            frame(vec![Event::PointerMoved(origin)]);
            let mut events = vec![button(origin, true), Event::PointerMoved(destination)];
            if release_same_frame {
                events.push(button(destination, false));
            }
            let result = frame(events);
            if start_on_handle {
                assert_eq!(
                    result.trim,
                    Some((Endpoint::End, 700)),
                    "release={release_same_frame}"
                );
                assert_eq!(result.seek, None);
            } else {
                assert_eq!(result.trim, None);
                assert!(result.seek.is_some(), "release={release_same_frame}");
            }
            if !release_same_frame {
                let moved = destination - vec2(36.6, 0.0);
                let drag = frame(vec![Event::PointerMoved(moved)]);
                if start_on_handle {
                    assert_eq!(drag.trim, Some((Endpoint::End, 600)));
                    assert_eq!(drag.seek, None);
                } else {
                    assert_eq!(drag.trim, None);
                    assert!(drag.seek.is_some());
                }
                let up = frame(vec![button(moved, false)]);
                if start_on_handle {
                    assert_eq!(up.trim, Some((Endpoint::End, 600)));
                    assert_eq!(up.seek, None);
                } else {
                    assert_eq!(up.trim, None);
                    assert!(up.seek.is_some());
                }
            }
        }
    }

    #[test]
    fn coalesced_down_owned_by_an_overlapping_widget_does_not_trim() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut timeline = Timeline::default();
        let handle = pos2(17.0 + 366.0 * 0.8 + 2.0, 21.0);
        let interior = handle - vec2(36.6, 0.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        let mut frame = |events| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                events,
                ..Default::default()
            };
            let mut output = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    output = Some(timeline.draw(ui, 500, 1000, Some((200, 800)), true));
                    ui.interact(
                        Rect::from_center_size(handle, vec2(16.0, 16.0)),
                        ui.id().with("overlay"),
                        Sense::click_and_drag(),
                    );
                });
            });
            output.unwrap()
        };
        frame(vec![Event::PointerMoved(handle)]);
        let result = frame(vec![
            button(handle, true),
            Event::PointerMoved(interior),
            button(interior, false),
        ]);
        assert_eq!(result.trim, None);
        assert_eq!(result.seek, None);
    }

    #[test]
    fn coalesced_drag_can_leave_widget_and_finish_outside() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut timeline = Timeline::default();
        let mut frame = |events| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                events,
                ..Default::default()
            };
            let mut output = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    output = Some(timeline.draw(ui, 500, 1000, Some((200, 800)), true));
                });
            });
            output.unwrap()
        };
        let handle = pos2(17.0 + 366.0 * 0.8, 21.0);
        let outside = pos2(5.0, 100.0);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::default(),
        };
        frame(vec![Event::PointerMoved(handle)]);
        let down = frame(vec![button(handle, true), Event::PointerMoved(outside)]);
        assert_eq!(down.trim, Some((Endpoint::End, 201)));
        assert_eq!(down.seek, None);
        let up = frame(vec![button(outside, false)]);
        assert_eq!(up.trim, Some((Endpoint::End, 201)));
        assert_eq!(up.seek, None);
    }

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
