//! Camino de cempasúchil. The preview texture itself must remain untinted.
use eframe::egui::{Color32, Stroke, Visuals};

pub(crate) const BG: Color32 = Color32::from_rgb(0x25, 0x1E, 0x20);
pub(crate) const SURFACE: Color32 = Color32::from_rgb(0x38, 0x2C, 0x2E);
pub(crate) const TEXT: Color32 = Color32::from_rgb(0xFF, 0xF0, 0xDA);
pub(crate) const ACCENT: Color32 = Color32::from_rgb(0xF4, 0xA4, 0x3A);
pub(crate) const HEAD: Color32 = Color32::from_rgb(0xDD, 0xB9, 0xE9);

pub(crate) const MATTE: Color32 = Color32::from_gray(0x10);
pub(crate) const WELCOME_BG: Color32 = Color32::from_rgb(0x21, 0x1A, 0x1C);
pub(crate) const BORDER: Color32 = Color32::from_rgb(0x93, 0x7B, 0x7B);
pub(crate) const MUTED: Color32 = Color32::from_rgb(0xD0, 0xB9, 0xAA);
pub(crate) const WARNING: Color32 = Color32::from_rgb(0xFF, 0xAD, 0xA1);
const HOVER: Color32 = Color32::from_rgb(0x4C, 0x39, 0x3A);
const PRESSED: Color32 = Color32::from_rgb(0x60, 0x46, 0x41);
const FIELD: Color32 = Color32::from_rgb(0x21, 0x1A, 0x1C);
const TEXT_SELECTION: Color32 = Color32::from_rgb(0x71, 0x48, 0x29);

pub(crate) fn visuals() -> Visuals {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = SURFACE;
    v.window_stroke.color = BORDER;
    v.override_text_color = Some(TEXT);
    v.weak_text_color = Some(MUTED);
    v.faint_bg_color = SURFACE;
    v.extreme_bg_color = FIELD;
    v.code_bg_color = FIELD;
    v.hyperlink_color = ACCENT;
    v.warn_fg_color = WARNING;
    v.error_fg_color = WARNING;
    v.selection.bg_fill = TEXT_SELECTION;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.text_cursor.stroke.color = TEXT;
    for (state, fill, border) in [
        (&mut v.widgets.noninteractive, SURFACE, BORDER),
        (&mut v.widgets.inactive, SURFACE, BORDER),
        (&mut v.widgets.hovered, HOVER, MUTED),
        (&mut v.widgets.active, PRESSED, ACCENT),
        (&mut v.widgets.open, HOVER, ACCENT),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.bg_stroke = Stroke::new(1.0_f32, border);
        state.fg_stroke.color = TEXT;
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f64 {
        let linear = |v: u8| {
            let n = f64::from(v) / 255.0;
            if n <= 0.04045 {
                n / 12.92
            } else {
                ((n + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(c.r()) + 0.7152 * linear(c.g()) + 0.0722 * linear(c.b())
    }

    #[test]
    fn text_and_timeline_marks_contrast_with_their_backdrops() {
        let v = visuals();
        for (a, b, min) in [
            (TEXT, BG, 4.5),
            (MUTED, SURFACE, 4.5),
            (BG, ACCENT, 4.5),
            (TEXT, v.selection.bg_fill, 4.5),
            (TEXT, PRESSED, 4.5),
            (WARNING, BG, 4.5),
            (HEAD, BG, 4.5),
            (ACCENT, BG, 3.0),
            (BORDER, SURFACE, 3.0),
        ] {
            let (x, y) = (luminance(a), luminance(b));
            assert!(
                (x.max(y) + 0.05) / (x.min(y) + 0.05) >= min,
                "{a:?} / {b:?}"
            );
        }
    }
}
