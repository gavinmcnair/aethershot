//! Fonts, colours and icons, matched to the desktop where possible. The look is that of the
//! suite (see GUI.md); the neutrals lean a little towards fuchsia, the accent of this app.

use std::sync::Arc;

use eframe::egui::{self, ColorImage, FontData, FontDefinitions, FontFamily, TextureHandle, TextureOptions};

/// The desktop's font for this fontconfig pattern, if egui can use it
fn system_font(pattern: &str) -> Option<FontData> {
    let (bytes, index) = crate::text::system_font_file(pattern)?;
    let mut font = FontData::from_owned(bytes);
    font.index = index;
    Some(font)
}

/// Puts the desktop fonts first, keeping egui's own ones as fallbacks for symbols
pub fn fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::default();
    for (name, pattern, family) in [("system-sans", "sans-serif", FontFamily::Proportional), ("system-mono", "monospace", FontFamily::Monospace)] {
        if let Some(font) = system_font(pattern) {
            fonts.font_data.insert(name.into(), Arc::new(font));
            fonts.families.entry(family).or_default().insert(0, name.into());
        }
    }
    fonts
}

/// The light/dark preference of the desktop, from the XDG settings portal
pub fn prefers_dark() -> Option<bool> {
    let connection = zbus::blocking::Connection::session().ok()?;
    let reply = connection
        .call_method(
            Some("org.freedesktop.portal.Desktop"),
            "/org/freedesktop/portal/desktop",
            Some("org.freedesktop.portal.Settings"),
            "ReadOne",
            &("org.freedesktop.appearance", "color-scheme"),
        )
        .ok()?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize().ok()?;
    // 0: no preference, 1: dark, 2: light
    match u32::try_from(value).ok()? {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}

/// `AETHERSHOT_THEME=light|dark` wins over the desktop
pub fn theme() -> Option<bool> {
    match std::env::var("AETHERSHOT_THEME").ok().as_deref() {
        Some("dark") => Some(true),
        Some("light") => Some(false),
        _ => prefers_dark(),
    }
}

/// Simple shapes, in pixel coordinates
#[derive(Clone, Copy)]
enum Shape {
    Circle([f32; 2], f32, [u8; 4]),
    Line([f32; 2], [f32; 2], f32, [u8; 4]),
    /// Corners and the radius of the rounding
    Rect([f32; 2], [f32; 2], f32, [u8; 4]),
}

impl Shape {
    fn contains(&self, [x, y]: [f32; 2]) -> bool {
        let distance = |[ax, ay]: [f32; 2]| ((x - ax).powi(2) + (y - ay).powi(2)).sqrt();
        match *self {
            Shape::Circle(center, radius, _) => distance(center) <= radius,
            Shape::Line([ax, ay], [bx, by], width, _) => {
                let (dx, dy) = (bx - ax, by - ay);
                let t = (((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy)).clamp(0.0, 1.0);
                distance([ax + t * dx, ay + t * dy]) <= width / 2.0
            }
            Shape::Rect([x0, y0], [x1, y1], radius, _) => {
                let cx = x.clamp(x0 + radius, x1 - radius);
                let cy = y.clamp(y0 + radius, y1 - radius);
                x >= x0 && x <= x1 && y >= y0 && y <= y1 && distance([cx, cy]) <= radius
            }
        }
    }

    fn color(&self) -> [u8; 4] {
        match *self {
            Shape::Circle(.., c) | Shape::Line(.., c) | Shape::Rect(.., c) => c,
        }
    }
}

/// Paints the shapes over each other, with 4x4 supersampling for smooth edges
fn draw(size: usize, shapes: &[Shape]) -> Vec<u8> {
    const SAMPLES: usize = 4;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for py in 0..size {
        for px in 0..size {
            let mut sum = [0.0f32; 4];
            for sy in 0..SAMPLES {
                for sx in 0..SAMPLES {
                    let point = [px as f32 + (sx as f32 + 0.5) / SAMPLES as f32, py as f32 + (sy as f32 + 0.5) / SAMPLES as f32];
                    // premultiplied "over" compositing of the shapes containing this sample
                    let mut color = [0.0f32; 4];
                    for shape in shapes.iter().filter(|s| s.contains(point)) {
                        let c = shape.color();
                        let alpha = f32::from(c[3]) / 255.0;
                        for i in 0..3 {
                            color[i] = f32::from(c[i]) / 255.0 * alpha + color[i] * (1.0 - alpha);
                        }
                        color[3] = alpha + color[3] * (1.0 - alpha);
                    }
                    for i in 0..4 {
                        sum[i] += color[i];
                    }
                }
            }
            let n = (SAMPLES * SAMPLES) as f32;
            let alpha = sum[3] / n;
            for i in 0..3 {
                let value = if alpha > 0.0 { sum[i] / n / alpha } else { 0.0 };
                rgba.push((value * 255.0).round() as u8);
            }
            rgba.push((alpha * 255.0).round() as u8);
        }
    }
    rgba
}

/// Crop marks around a point, on a rounded square, for a 128 pixel icon
fn app_icon() -> Vec<Shape> {
    let fuchsia = [232, 121, 249, 255];
    let mut shapes = vec![Shape::Rect([8.0, 8.0], [120.0, 120.0], 26.0, [26, 18, 32, 255])];
    // the four corners of a selection: (corner, direction along x, direction along y)
    for (cx, cy, sx, sy) in [(34.0, 34.0, 1.0, 1.0), (94.0, 34.0, -1.0, 1.0), (34.0, 94.0, 1.0, -1.0), (94.0, 94.0, -1.0, -1.0)] {
        shapes.push(Shape::Line([cx, cy], [cx + 20.0 * sx, cy], 8.0, fuchsia));
        shapes.push(Shape::Line([cx, cy], [cx, cy + 20.0 * sy], 8.0, fuchsia));
    }
    shapes.push(Shape::Circle([64.0, 64.0], 9.0, [250, 232, 255, 255]));
    shapes
}

pub fn window_icon() -> egui::IconData {
    egui::IconData { rgba: draw(128, &app_icon()), width: 128, height: 128 }
}

pub fn app_texture(ctx: &egui::Context) -> TextureHandle {
    let image = ColorImage::from_rgba_unmultiplied([128, 128], &draw(128, &app_icon()));
    ctx.load_texture("app", image, TextureOptions::LINEAR)
}

/// The colours of one theme
#[derive(Clone, Copy, Debug)]
pub struct Palette {
    /// Behind everything
    pub base: egui::Color32,
    /// Bars and windows
    pub surface: egui::Color32,
    /// Text fields
    pub field: egui::Color32,
    pub stripe: egui::Color32,
    pub line: egui::Color32,
    pub text: egui::Color32,
    pub muted: egui::Color32,
    /// Fuchsia
    pub accent: egui::Color32,
    /// Text on the accent
    pub on_accent: egui::Color32,
    pub good: egui::Color32,
    pub warn: egui::Color32,
    pub bad: egui::Color32,
}

pub const DARK: Palette = Palette {
    base: egui::Color32::from_rgb(18, 15, 23),
    surface: egui::Color32::from_rgb(25, 20, 31),
    field: egui::Color32::from_rgb(13, 10, 18),
    stripe: egui::Color32::from_rgb(21, 17, 26),
    line: egui::Color32::from_rgb(46, 38, 56),
    text: egui::Color32::from_rgb(232, 226, 238),
    muted: egui::Color32::from_rgb(148, 136, 163),
    accent: egui::Color32::from_rgb(232, 121, 249),
    on_accent: egui::Color32::from_rgb(42, 8, 48),
    good: egui::Color32::from_rgb(74, 222, 128),
    warn: egui::Color32::from_rgb(251, 191, 36),
    bad: egui::Color32::from_rgb(248, 113, 113),
};

pub const LIGHT: Palette = Palette {
    base: egui::Color32::from_rgb(250, 247, 252),
    surface: egui::Color32::from_rgb(255, 255, 255),
    field: egui::Color32::from_rgb(243, 238, 247),
    stripe: egui::Color32::from_rgb(248, 244, 250),
    line: egui::Color32::from_rgb(228, 220, 234),
    text: egui::Color32::from_rgb(26, 20, 31),
    muted: egui::Color32::from_rgb(107, 95, 120),
    accent: egui::Color32::from_rgb(192, 38, 211),
    on_accent: egui::Color32::WHITE,
    good: egui::Color32::from_rgb(22, 163, 74),
    warn: egui::Color32::from_rgb(202, 138, 4),
    bad: egui::Color32::from_rgb(220, 38, 38),
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// Gives both themes their look
pub fn apply(ctx: &egui::Context) {
    for (theme, palette) in [(egui::Theme::Dark, DARK), (egui::Theme::Light, LIGHT)] {
        ctx.style_mut_of(theme, |style| look(style, &palette, theme == egui::Theme::Dark));
    }
}

fn look(style: &mut egui::Style, p: &Palette, dark: bool) {
    use egui::{Color32, CornerRadius, FontFamily, FontId, Stroke, TextStyle};
    style.text_styles = [
        (TextStyle::Small, FontId::new(11.5, FontFamily::Proportional)),
        (TextStyle::Body, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Button, FontId::new(14.0, FontFamily::Proportional)),
        (TextStyle::Heading, FontId::new(19.0, FontFamily::Proportional)),
        (TextStyle::Monospace, FontId::new(13.5, FontFamily::Monospace)),
    ]
    .into();
    let spacing = &mut style.spacing;
    spacing.item_spacing = egui::vec2(8.0, 6.0);
    spacing.button_padding = egui::vec2(10.0, 4.0);
    spacing.interact_size.y = 26.0;
    spacing.menu_margin = egui::Margin::same(8);
    spacing.window_margin = egui::Margin::same(14);

    let v = &mut style.visuals;
    *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = p.base;
    v.window_fill = p.surface;
    v.extreme_bg_color = p.field;
    v.faint_bg_color = p.stripe;
    v.code_bg_color = p.stripe;
    v.hyperlink_color = p.accent;
    v.override_text_color = None;
    v.window_stroke = Stroke::new(1.0, p.line);
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(8);
    v.window_shadow = egui::Shadow { offset: [0, 8], blur: 28, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 40 }) };
    v.popup_shadow = egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(if dark { 100 } else { 30 }) };
    v.selection.bg_fill = p.accent.gamma_multiply(if dark { 0.28 } else { 0.22 });
    v.selection.stroke = Stroke::new(1.0, p.accent);
    v.warn_fg_color = p.warn;
    v.error_fg_color = p.bad;
    v.striped = false;
    let radius = CornerRadius::same(6);
    let widgets = &mut v.widgets;
    widgets.noninteractive.bg_fill = p.surface;
    widgets.noninteractive.weak_bg_fill = p.surface;
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.line);
    widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
    widgets.noninteractive.corner_radius = radius;
    let raised = if dark { Color32::from_rgb(38, 31, 47) } else { Color32::from_rgb(243, 238, 247) };
    let hovered = if dark { Color32::from_rgb(50, 42, 60) } else { Color32::from_rgb(233, 224, 240) };
    for (state, fill) in [
        (&mut widgets.inactive, raised),
        (&mut widgets.hovered, hovered),
        (&mut widgets.active, p.accent.gamma_multiply(0.35)),
        (&mut widgets.open, hovered),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = radius;
        state.bg_stroke = Stroke::NONE;
        state.fg_stroke = Stroke::new(1.0, p.text);
        state.expansion = 0.0;
    }
    // a faint edge, so that checkboxes and fields stand out on panels
    widgets.inactive.bg_stroke = Stroke::new(1.0, p.line.gamma_multiply(0.7));
    widgets.hovered.bg_stroke = Stroke::new(1.0, p.line);
    widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
    widgets.open.bg_stroke = Stroke::new(1.0, p.line);
}

/// A small upper-case title over a group of things
pub fn section(ui: &mut egui::Ui, title: &str) {
    let p = palette(ui.visuals().dark_mode);
    ui.add_space(4.0);
    ui.label(egui::RichText::new(title.trim_end_matches(':').to_uppercase()).size(11.5).strong().color(p.muted));
    ui.add_space(2.0);
}

/// The button that does what the window is for
pub fn primary(ui: &egui::Ui, text: &str) -> egui::Button<'static> {
    let p = palette(ui.visuals().dark_mode);
    egui::Button::new(egui::RichText::new(text.to_string()).color(p.on_accent).strong()).fill(p.accent)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Contrast ratio of two colours, as the web content accessibility guidelines define it
    fn contrast(a: egui::Color32, b: egui::Color32) -> f32 {
        let luminance = |c: egui::Color32| {
            let f = |v: u8| {
                let v = f32::from(v) / 255.0;
                if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c.r()) + 0.7152 * f(c.g()) + 0.0722 * f(c.b())
        };
        let (la, lb) = (luminance(a), luminance(b));
        (la.max(lb) + 0.05) / (la.min(lb) + 0.05)
    }

    #[test]
    fn text_can_be_read_in_both_themes() {
        for p in [DARK, LIGHT] {
            assert!(contrast(p.text, p.base) >= 7.0, "text on base");
            assert!(contrast(p.muted, p.base) >= 4.5, "muted on base");
            assert!(contrast(p.muted, p.surface) >= 4.5, "muted on surface");
            assert!(contrast(p.on_accent, p.accent) >= 4.5, "text on the accent");
            assert!(contrast(p.accent, p.base) >= 3.0, "accent on base");
        }
    }

    #[test]
    fn draws_shapes() {
        let image = draw(4, &[Shape::Rect([0.0, 0.0], [2.0, 4.0], 0.0, [10, 20, 30, 255])]);
        assert_eq!(&image[0..4], [10, 20, 30, 255]);
        assert_eq!(image[3 * 4 + 3], 0, "outside the shape is transparent");
    }
}
