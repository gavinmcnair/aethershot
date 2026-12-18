//! Choosing one of several screens: a picture of each, to click or pick by number.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, CornerRadius, Key, Modifiers, Pos2, Sense, Stroke, StrokeKind, vec2};
use tiny_skia::Pixmap;

use super::style::{self, Palette, palette};

/// What came of the choosing
type Chosen = Arc<Mutex<Option<usize>>>;

struct Picker {
    textures: Vec<(egui::TextureHandle, [u32; 2])>,
    selected: usize,
    chosen: Chosen,
}

/// The number of the screen the user picked, from 0. `None` if they gave up.
pub fn choose(screens: &[Pixmap]) -> Result<Option<usize>, String> {
    let chosen: Chosen = Arc::default();
    let result = chosen.clone();
    // small pictures are enough, and quicker to send to the screen
    let thumbnails: Vec<(Vec<u8>, [usize; 2], [u32; 2])> = screens.iter().map(thumbnail).collect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_fullscreen(true)
            .with_decorations(false)
            .with_title("Aethershot")
            .with_app_id("aethershot")
            .with_icon(Arc::new(style::window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "Aethershot",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(style::fonts());
            style::apply(&cc.egui_ctx);
            let textures = thumbnails
                .into_iter()
                .enumerate()
                .map(|(i, (rgba, size, full))| {
                    let image = egui::ColorImage::from_rgba_premultiplied(size, &rgba);
                    (cc.egui_ctx.load_texture(format!("screen{i}"), image, egui::TextureOptions::LINEAR), full)
                })
                .collect();
            Ok(Box::new(Picker { textures, selected: 0, chosen }))
        }),
    )
    .map_err(|e| e.to_string())?;
    let chosen = *result.lock().map_err(|e| e.to_string())?;
    Ok(chosen)
}

/// The picture shrunk to fit in 480 by 300 by taking every n-th pixel, with its full size
fn thumbnail(screen: &Pixmap) -> (Vec<u8>, [usize; 2], [u32; 2]) {
    let step = (screen.width() as usize / 480).max(screen.height() as usize / 300).max(1);
    let (w, h) = (screen.width() as usize / step, screen.height() as usize / step);
    let mut rgba = Vec::with_capacity(w * h * 4);
    for y in 0..h {
        for x in 0..w {
            let p = screen.pixels()[y * step * screen.width() as usize + x * step];
            rgba.extend_from_slice(&[p.red(), p.green(), p.blue(), 255]);
        }
    }
    (rgba, [w, h], [screen.width(), screen.height()])
}

impl Picker {
    fn pick(&mut self, ctx: &egui::Context, index: usize) {
        if let Ok(mut chosen) = self.chosen.lock() {
            *chosen = Some(index);
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn ui(&mut self, ctx: &egui::Context) {
        let p = palette(ctx.style().visuals.dark_mode);
        let count = self.textures.len();
        let mut picked = None;
        let mut leave = false;
        ctx.input_mut(|i| {
            leave = i.consume_key(Modifiers::NONE, Key::Escape);
            if i.consume_key(Modifiers::NONE, Key::ArrowRight) {
                self.selected = (self.selected + 1) % count;
            }
            if i.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                self.selected = (self.selected + count - 1) % count;
            }
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                picked = Some(self.selected);
            }
            for (n, key) in [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6, Key::Num7, Key::Num8, Key::Num9].into_iter().enumerate() {
                if n < count && i.consume_key(Modifiers::NONE, key) {
                    picked = Some(n);
                }
            }
        });
        if leave {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((ui.available_height() / 2.0 - 190.0).max(20.0));
                ui.heading("Which screen?");
                ui.label(egui::RichText::new("Click one, or press its number").color(p.muted));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    let width: f32 = self.textures.iter().map(|(t, _)| t.size_vec2().x + 28.0).sum();
                    ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
                    for (i, (texture, full)) in self.textures.iter().enumerate() {
                        let current = self.selected == i;
                        if card(ui, i, texture, *full, current, &p).clicked() {
                            picked = Some(i);
                        }
                    }
                });
            });
        });
        if let Some(index) = picked {
            self.pick(ctx, index);
        }
    }
}

fn card(ui: &mut egui::Ui, index: usize, texture: &egui::TextureHandle, full: [u32; 2], current: bool, p: &Palette) -> egui::Response {
    let image = texture.size_vec2();
    let (rect, response) = ui.allocate_exact_size(image + vec2(28.0, 64.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, format!("Screen {}", index + 1)));
    let lit = current || response.hovered();
    ui.painter().rect_filled(rect, CornerRadius::same(12), if lit { p.surface } else { Color32::TRANSPARENT });
    if lit {
        ui.painter().rect_stroke(rect, CornerRadius::same(12), Stroke::new(2.0, p.accent), StrokeKind::Inside);
    }
    let picture = egui::Rect::from_min_size(rect.min + vec2(14.0, 14.0), image);
    ui.painter().image(texture.id(), picture, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
    ui.painter().text(
        Pos2::new(rect.center().x, picture.max.y + 20.0),
        egui::Align2::CENTER_CENTER,
        format!("{}  \u{b7}  {} \u{d7} {}", index + 1, full[0], full[1]),
        egui::FontId::proportional(14.0),
        if lit { p.text } else { p.muted },
    );
    response
}

impl eframe::App for Picker {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::Queryable;

    fn picker(harness: &Harness<'static, Option<Picker>>, sizes: &[(u32, u32)]) -> Picker {
        let textures = sizes
            .iter()
            .map(|&(w, h)| {
                let image = egui::ColorImage::from_rgba_premultiplied([w as usize / 8, h as usize / 8], &vec![200; (w / 8 * h / 8 * 4) as usize]);
                (harness.ctx.load_texture("t", image, egui::TextureOptions::LINEAR), [w, h])
            })
            .collect();
        Picker { textures, selected: 0, chosen: Arc::default() }
    }

    fn harness() -> Harness<'static, Option<Picker>> {
        Harness::builder().with_size(egui::vec2(1200.0, 700.0)).build_state(
            |ctx, p: &mut Option<Picker>| {
                if let Some(p) = p {
                    p.ui(ctx);
                }
            },
            None,
        )
    }

    #[test]
    fn a_click_picks_a_screen() {
        let mut h = harness();
        let p = picker(&h, &[(1920, 1080), (1280, 1024)]);
        let chosen = p.chosen.clone();
        *h.state_mut() = Some(p);
        h.run();
        h.get_by_label("Screen 2").click();
        h.run();
        assert_eq!(*chosen.lock().unwrap(), Some(1));
    }

    #[test]
    fn keys_pick_too() {
        let mut h = harness();
        let p = picker(&h, &[(1920, 1080), (1280, 1024), (800, 600)]);
        let chosen = p.chosen.clone();
        *h.state_mut() = Some(p);
        h.run();
        for key in [Key::ArrowRight, Key::ArrowRight, Key::Enter] {
            h.input_mut().events.push(egui::Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
            h.run();
        }
        assert_eq!(*chosen.lock().unwrap(), Some(2));
    }

    #[test]
    fn thumbnails_keep_the_proportions() {
        let mut big = Pixmap::new(2880, 1800).unwrap();
        big.fill(tiny_skia::Color::WHITE);
        let (rgba, [w, h], full) = thumbnail(&big);
        assert_eq!(full, [2880, 1800]);
        assert_eq!(rgba.len(), w * h * 4);
        assert!(w <= 480 && h <= 300 && (w as f32 / h as f32 - 1.6).abs() < 0.05);
    }
}
