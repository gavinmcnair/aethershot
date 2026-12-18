//! A picture kept on screen: a small borderless window of its own. Drag it to move it, scroll
//! to zoom, scroll with Ctrl to fade it, and press Esc or double-click to put it away.
//!
//! Wayland does not let a program keep its window on top. Ask the compositor to, by a rule for
//! windows titled `aethershot-pin` (see the README).

use eframe::egui::{self, Color32, Key, Pos2, Sense, Vec2};
use tiny_skia::Pixmap;

use crate::config::Config;
use crate::export;

struct Pin {
    image: Pixmap,
    texture: egui::TextureHandle,
    config: Config,
    zoom: f32,
    opacity: f32,
    /// Whether the window has been given its size yet
    sized: bool,
}

const ZOOM_STEP: f32 = 1.1;

pub fn run(image: Pixmap, config: Config) -> Result<(), String> {
    let (w, h) = (image.width() as f32, image.height() as f32);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_decorations(false)
            .with_transparent(true)
            .with_title("aethershot-pin")
            .with_app_id("aethershot")
            .with_inner_size([w.min(1600.0), h.min(1200.0)])
            .with_icon(std::sync::Arc::new(super::style::window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "aethershot-pin",
        options,
        Box::new(move |cc| {
            super::style::apply(&cc.egui_ctx);
            let texture = cc.egui_ctx.load_texture(
                "pin",
                egui::ColorImage::from_rgba_premultiplied([image.width() as usize, image.height() as usize], image.data()),
                egui::TextureOptions::LINEAR,
            );
            Ok(Box::new(Pin { image, texture, config, zoom: 1.0, opacity: 1.0, sized: false }))
        }),
    )
    .map_err(|e| e.to_string())
}

impl Pin {
    /// The window size for the current zoom, in points: one pixel of the picture is one pixel
    /// of the screen, whatever the scale of the screen
    fn size(&self, ctx: &egui::Context) -> Vec2 {
        Vec2::new(self.image.width() as f32, self.image.height() as f32) * self.zoom / ctx.pixels_per_point()
    }
}

impl eframe::App for Pin {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        [0.0; 4]
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.sized {
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.size(ctx)));
            self.sized = true;
        }
        let (scroll, ctrl, escape) = ctx.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl, i.key_pressed(Key::Escape)));
        if scroll != 0.0 {
            if ctrl {
                self.opacity = (self.opacity + scroll.signum() * 0.1).clamp(0.1, 1.0);
            } else {
                self.zoom = (self.zoom * ZOOM_STEP.powf(scroll.signum())).clamp(0.1, 8.0);
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(self.size(ctx)));
            }
        }
        if escape {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let mut close = false;
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ctx, |ui| {
            let rect = ui.max_rect();
            let response = ui.allocate_rect(rect, Sense::click_and_drag());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, "Pinned picture"));
            ui.painter().image(
                self.texture.id(),
                rect,
                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(self.opacity),
            );
            if response.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if response.double_clicked() {
                close = true;
            }
            response.context_menu(|ui| {
                if ui.button("Copy").clicked() {
                    if let Err(message) = export::copy(&self.image) {
                        eprintln!("aethershot: {message}");
                    }
                    ui.close();
                }
                if ui.button("Save").clicked() {
                    let now = chrono::Local::now().fixed_offset();
                    match export::save(&self.image, &export::default_folder(&self.config), &self.config, &now) {
                        Ok(path) => println!("{}", path.display()),
                        Err(message) => eprintln!("aethershot: {message}"),
                    }
                    ui.close();
                }
                if ui.button("Close").clicked() {
                    close = true;
                    ui.close();
                }
            });
        });
        if close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
