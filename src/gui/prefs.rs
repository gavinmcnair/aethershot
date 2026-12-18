//! The settings window: the same settings as the file, in a form. OK writes them; nothing is
//! kept until then.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Key, Modifiers};

use super::editor::Tool;
use super::style::{self, palette};
use crate::config::{Action, Config, Format};
use crate::filename;
use crate::model::parse_color;

struct Prefs {
    config: Config,
    folder: String,
    colors: Vec<[u8; 3]>,
    keys: Vec<(Tool, String)>,
    outcome: Arc<Mutex<Option<Config>>>,
}

/// Shows the settings for editing. `None` if the user cancelled.
pub fn run(config: Config) -> Result<Option<Config>, String> {
    let outcome: Arc<Mutex<Option<Config>>> = Arc::default();
    let shared = outcome.clone();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([640.0, 720.0])
            .with_min_inner_size([520.0, 400.0])
            .with_title("Aethershot settings")
            .with_app_id("aethershot")
            .with_icon(Arc::new(style::window_icon())),
        ..Default::default()
    };
    eframe::run_native(
        "Aethershot settings",
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_fonts(style::fonts());
            style::apply(&cc.egui_ctx);
            cc.egui_ctx.set_theme(match style::theme() {
                Some(true) => egui::ThemePreference::Dark,
                Some(false) => egui::ThemePreference::Light,
                None => egui::ThemePreference::System,
            });
            Ok(Box::new(Prefs::new(config, shared)))
        }),
    )
    .map_err(|e| e.to_string())?;
    let result = outcome.lock().map_err(|e| e.to_string())?.take();
    Ok(result)
}

impl Prefs {
    fn new(config: Config, outcome: Arc<Mutex<Option<Config>>>) -> Self {
        let keys = Tool::ALL.into_iter().map(|t| (t, crate::keys::key_for(&config.shortcuts, t.id(), t.key()).to_string())).collect();
        Prefs {
            folder: config.save_path.as_ref().map(|p| p.display().to_string()).unwrap_or_default(),
            colors: config.colors.iter().filter_map(|c| parse_color(c)).collect(),
            keys,
            config,
            outcome,
        }
    }

    /// The settings as the form now has them
    fn result(&self) -> Config {
        let mut config = self.config.clone();
        config.save_path = (!self.folder.trim().is_empty()).then(|| PathBuf::from(self.folder.trim()));
        config.colors = self.colors.iter().map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")).collect();
        // only what differs from the defaults is written
        config.shortcuts = self
            .keys
            .iter()
            .filter(|(tool, key)| !key.eq_ignore_ascii_case(&tool.key().to_string()))
            .map(|(tool, key)| (tool.id().to_string(), key.clone()))
            .collect();
        config
    }

    fn ui(&mut self, ctx: &egui::Context) {
        let p = palette(ctx.style().visuals.dark_mode);
        let result = self.result();
        let problems = result.problems();
        let leave = ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape));
        if leave {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        egui::TopBottomPanel::bottom("buttons").frame(egui::Frame::new().fill(p.surface).inner_margin(egui::Margin::symmetric(14, 10)).stroke(egui::Stroke::new(1.0, p.line))).show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    for problem in &problems {
                        ui.label(egui::RichText::new(format!("\u{26a0} {problem}")).color(p.warn).small());
                    }
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = ui.add_enabled(problems.is_empty(), style::primary(ui, "OK"));
                    if ok.clicked() {
                        if let Ok(mut outcome) = self.outcome.lock() {
                            *outcome = Some(result.clone());
                        }
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    if ui.button("Cancel").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });
            });
        });

        egui::CentralPanel::default().frame(egui::Frame::new().fill(p.base).inner_margin(egui::Margin::same(14))).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                ui.heading("Settings");
                ui.label(egui::RichText::new("Saved when you press OK").color(p.muted));
                self.saving(ui, &p);
                self.drawing(ui, &p);
                self.keys(ui);
            });
        });
    }

    fn saving(&mut self, ui: &mut egui::Ui, p: &style::Palette) {
        style::section(ui, "Saving");
        form(ui, "saving", |ui| {
            ui.label("Folder for saved screenshots");
            ui.add(egui::TextEdit::singleline(&mut self.folder).hint_text("Your Pictures folder").desired_width(f32::INFINITY));
            ui.end_row();

            ui.label("File name");
            ui.vertical(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.config.filename_pattern).desired_width(f32::INFINITY));
                let now = chrono::Local::now().fixed_offset();
                if filename::pattern_is_valid(&self.config.filename_pattern) {
                    let name = format!("{}.{}", filename::expand(&self.config.filename_pattern, &now), self.config.format.extension());
                    ui.label(egui::RichText::new(name).small().monospace().color(p.muted));
                }
            });
            ui.end_row();

            ui.label("Format");
            egui::ComboBox::from_id_salt("format")
                .selected_text(match self.config.format {
                    Format::Png => "PNG",
                    Format::Jpg => "JPEG",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.config.format, Format::Png, "PNG");
                    ui.selectable_value(&mut self.config.format, Format::Jpg, "JPEG");
                });
            ui.end_row();

            if self.config.format == Format::Jpg {
                ui.label("JPEG quality");
                ui.add(egui::Slider::new(&mut self.config.jpeg_quality, 1..=100));
                ui.end_row();
            }

            ui.label("Enter does");
            egui::ComboBox::from_id_salt("primary")
                .selected_text(match self.config.primary_action {
                    Action::Copy => "Copy to the clipboard",
                    Action::Save => "Save to a file",
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.config.primary_action, Action::Copy, "Copy to the clipboard");
                    ui.selectable_value(&mut self.config.primary_action, Action::Save, "Save to a file");
                });
            ui.end_row();

            ui.label("Also save a file when copying");
            ui.checkbox(&mut self.config.save_after_copy, "");
            ui.end_row();

            ui.label("Tell me when a capture is done");
            ui.checkbox(&mut self.config.notifications, "");
            ui.end_row();
        });
    }

    fn drawing(&mut self, ui: &mut egui::Ui, p: &style::Palette) {
        style::section(ui, "Drawing");
        form(ui, "drawing", |ui| {
            ui.label("Colours");
            ui.horizontal_wrapped(|ui| {
                let mut remove = None;
                for (i, color) in self.colors.iter_mut().enumerate() {
                    let response = egui::color_picker::color_edit_button_srgb(ui, color);
                    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::ColorButton, true, format!("Colour {}", i + 1)));
                    response.context_menu(|ui| {
                        if ui.button("Remove").clicked() {
                            remove = Some(i);
                            ui.close();
                        }
                    });
                }
                if let Some(i) = remove {
                    self.colors.remove(i);
                }
                if ui.button("Add").clicked() {
                    self.colors.push([217, 70, 239]);
                }
            });
            ui.end_row();

            ui.label("Darkness outside the selection");
            ui.add(egui::Slider::new(&mut self.config.dim, 0..=255));
            ui.end_row();

            ui.label("Pixelate hides what is under it");
            ui.vertical(|ui| {
                ui.checkbox(&mut self.config.secure_pixelate, "");
                ui.label(egui::RichText::new("Colours come from around the area only, so the content cannot be worked back").small().color(p.muted));
            });
            ui.end_row();
        });
    }

    fn keys(&mut self, ui: &mut egui::Ui) {
        style::section(ui, "Keys for the tools");
        form(ui, "keys", |ui| {
            for (tool, key) in &mut self.keys {
                ui.label(tool.name());
                ui.add(egui::TextEdit::singleline(key).char_limit(1).desired_width(28.0));
                ui.end_row();
            }
        });
    }
}

/// A grid of labels and fields, so that the fields of every section line up
fn form(ui: &mut egui::Ui, id: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Grid::new(id).num_columns(2).min_col_width(230.0).spacing([12.0, 8.0]).show(ui, add);
}

impl eframe::App for Prefs {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui_kittest::Harness;
    use egui_kittest::kittest::{NodeT, Queryable};

    fn window(config: Config) -> (Harness<'static, Option<Prefs>>, Arc<Mutex<Option<Config>>>) {
        let outcome: Arc<Mutex<Option<Config>>> = Arc::default();
        let mut harness = Harness::builder().with_size(egui::vec2(700.0, 900.0)).build_state(
            |ctx, p: &mut Option<Prefs>| {
                if let Some(p) = p {
                    p.ui(ctx);
                }
            },
            None,
        );
        *harness.state_mut() = Some(Prefs::new(config, outcome.clone()));
        harness.run();
        (harness, outcome)
    }

    #[test]
    fn ok_keeps_the_settings_unchanged_if_nothing_was_touched() {
        let (mut h, outcome) = window(Config::default());
        h.get_by_label("OK").click();
        h.run();
        assert_eq!(outcome.lock().unwrap().take(), Some(Config::default()));
    }

    #[test]
    fn cancel_keeps_nothing() {
        let (mut h, outcome) = window(Config::default());
        h.get_by_label("Cancel").click();
        h.run();
        assert!(outcome.lock().unwrap().is_none());
    }

    #[test]
    fn a_changed_key_is_written_and_the_default_is_not() {
        let (mut h, _) = window(Config::default());
        let prefs = h.state_mut().as_mut().unwrap();
        prefs.keys.iter_mut().find(|(t, _)| *t == Tool::Arrow).unwrap().1 = "w".into();
        let config = prefs.result();
        assert_eq!(config.shortcuts.len(), 1);
        assert_eq!(config.shortcuts.get("arrow").map(String::as_str), Some("w"));
        assert!(config.problems().is_empty());
    }

    #[test]
    fn mistakes_stop_ok() {
        let (mut h, outcome) = window(Config::default());
        let prefs = h.state_mut().as_mut().unwrap();
        prefs.config.filename_pattern = "%Q".into();
        h.run();
        assert!(h.get_by_label("OK").accesskit_node().is_disabled());
        h.get_by_label("OK").click();
        h.run();
        assert!(outcome.lock().unwrap().is_none());
    }

    #[test]
    fn the_folder_and_colours_are_read_back() {
        let config = Config { save_path: Some("/tmp/shots".into()), colors: vec!["#112233".into()], ..Config::default() };
        let (mut h, _) = window(config.clone());
        let prefs = h.state_mut().as_mut().unwrap();
        assert_eq!(prefs.result(), config);
        prefs.folder = "  ".into();
        prefs.colors.push([255, 0, 0]);
        let changed = prefs.result();
        assert_eq!(changed.save_path, None);
        assert_eq!(changed.colors, vec!["#112233", "#FF0000"]);
    }

    #[test]
    fn tool_ids_match_the_settings_names() {
        for tool in Tool::ALL {
            let expected = if tool == Tool::Ellipse { "circle".to_string() } else { tool.name().to_lowercase() };
            assert_eq!(tool.id(), expected);
        }
    }
}
