use eframe::egui::{self, Color32, Painter, Rect, Sense, TextureHandle, pos2, vec2};

pub const ICON: &[u8] = include_bytes!("../assets/tajo.png");
const WELCOME: &[u8] = include_bytes!("../assets/fotograma-bordado.png");
const PETAL: &[u8] = include_bytes!("../assets/petalo.png");

pub struct Brand {
    icon: Option<TextureHandle>,
    illustration: Option<TextureHandle>,
    petal: Option<TextureHandle>,
    animated: bool,
    welcome_since: Option<f64>,
    saved_since: Option<f64>,
}

impl Brand {
    pub fn new(ctx: &egui::Context) -> Self {
        fn texture(ctx: &egui::Context, name: &str, png: &[u8]) -> Option<TextureHandle> {
            let decoded = eframe::icon_data::from_png_bytes(png).ok()?;
            let pixels = egui::ColorImage::from_rgba_unmultiplied(
                [decoded.width as usize, decoded.height as usize],
                &decoded.rgba,
            );
            Some(ctx.load_texture(name, pixels, egui::TextureOptions::LINEAR))
        }
        Self {
            icon: texture(ctx, "pétalo entre cortes", ICON),
            illustration: texture(ctx, "fotograma bordado", WELCOME),
            petal: texture(ctx, "pétalo", PETAL),
            animated: system_animations(),
            welcome_since: None,
            saved_since: None,
        }
    }

    pub fn header(&self, ui: &mut egui::Ui) {
        if let Some(icon) = &self.icon {
            ui.image((icon.id(), vec2(30.0, 30.0)));
        }
    }

    pub fn welcome(&mut self, ctx: &egui::Context, painter: &Painter, frame: Rect) -> f32 {
        let Some(texture) = &self.illustration else {
            return 0.0;
        };
        // The prompt stays still and readable; only the decorative image fades in.
        let start = *self
            .welcome_since
            .get_or_insert_with(|| ctx.input(|i| i.time));
        let opacity = fade(ctx, self.animated, Some(start), 0.30);
        let height = (frame.height() * 0.36).clamp(48.0, 144.0);
        let center = frame.center() - vec2(0.0, 31.0);
        let rect = Rect::from_center_size(center, vec2(height * (220.0 / 140.0), height));
        paint(painter, texture, rect, opacity);
        height * 0.5
    }

    pub fn exported(&mut self, ctx: &egui::Context) {
        self.saved_since = Some(ctx.input(|i| i.time));
    }

    pub fn saved_petal(&self, ui: &mut egui::Ui) {
        if let Some(petal) = &self.petal {
            let (rect, _) = ui.allocate_exact_size(vec2(13.0, 12.0), Sense::hover());
            let opacity = fade(ui.ctx(), self.animated, self.saved_since, 0.22);
            paint(ui.painter(), petal, rect, opacity);
        }
    }
}

fn paint(painter: &Painter, texture: &TextureHandle, rect: Rect, opacity: f32) {
    painter.image(
        texture.id(),
        rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE.gamma_multiply(opacity),
    );
}

fn fade(ctx: &egui::Context, enabled: bool, start: Option<f64>, duration: f64) -> f32 {
    let Some(start) = start.filter(|_| enabled) else {
        return 1.0;
    };
    let elapsed = ctx.input(|i| i.time) - start;
    if elapsed < duration {
        ctx.request_repaint();
    }
    opacity_at(elapsed, duration)
}

fn opacity_at(elapsed: f64, duration: f64) -> f32 {
    let t = (elapsed / duration).clamp(0.0, 1.0) as f32;
    t * (2.0 - t)
}

#[cfg(target_os = "linux")]
fn system_animations() -> bool {
    // Honor GNOME's preference when it is available, without adding a runtime dependency.
    !std::process::Command::new("gsettings")
        .args(["get", "org.gnome.desktop.interface", "enable-animations"])
        .output()
        .is_ok_and(|output| output.status.success() && output.stdout.trim_ascii() == b"false")
}

#[cfg(windows)]
fn system_animations() -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SystemParametersInfoW,
    };
    let mut enabled = 1_i32;
    // SPI_GETCLIENTAREAANIMATION writes a Win32 BOOL to pvParam.
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            (&mut enabled as *mut i32).cast(),
            0,
        )
    };
    read == 0 || enabled != 0
}

#[cfg(not(any(target_os = "linux", windows)))]
fn system_animations() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fade_lands_once_and_reduced_motion_is_static() {
        assert_eq!(opacity_at(-1.0, 0.30), 0.0);
        assert_eq!(opacity_at(0.0, 0.30), 0.0);
        assert_eq!(opacity_at(0.15, 0.30), 0.75);
        assert_eq!(opacity_at(0.30, 0.30), 1.0);
        assert_eq!(opacity_at(60.0, 0.30), 1.0);
        let ctx = egui::Context::default();
        assert_eq!(fade(&ctx, false, Some(0.0), 0.30), 1.0);
    }
}
