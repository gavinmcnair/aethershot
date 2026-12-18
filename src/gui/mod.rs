//! The window: the screenshot fills the screen, the area to keep is chosen on it, and the
//! tools float beside the area. What happens to a click is decided by `editor`; this file
//! only shows it and passes input on.

pub mod editor;
pub mod picker;
pub mod loupe;
pub mod pin;
pub mod prefs;
pub mod style;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Align2, Color32, CornerRadius, Key, Modifiers, Pos2, Sense, Shape, Stroke, StrokeKind, Vec2, vec2};
use tiny_skia::Pixmap;

use crate::cli;
use crate::config::{Action, Config, State};
use crate::model::{Align, Annotation, Color, Point, parse_color};
use crate::region::{Rect as PxRect, Region};
use crate::{export, render};
use editor::{Editor, Event, Handle, Sel, Tool};
use style::{Palette, palette};

/// How the session ended
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Done {
    /// Enter: do what the command line asked, or else what the settings prefer
    Accept,
    Copy,
    Save,
    Pin,
}

pub struct Outcome {
    /// The chosen area, with the annotations on it
    pub pixmap: Pixmap,
    /// Where the area was on the screenshot
    pub area: PxRect,
    pub done: Done,
    /// Remembered for next time
    pub color: Color,
    pub thickness: u32,
    pub curved_arrows: bool,
}

/// Shows the screenshot for editing. `None` when the user gave up.
pub fn run(shot: Pixmap, config: Config, state: &State, gui: &cli::Gui) -> Result<Option<Outcome>, String> {
    let result = Arc::new(Mutex::new(None));
    let shared = result.clone();
    let (state, accept_on_select) = (state.clone(), gui.accept_on_select);
    let start = start_area(gui, &state, &shot);
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_fullscreen(true)
            .with_decorations(false)
            .with_title("Aethershot")
            .with_app_id("aethershot")
            .with_icon(Arc::new(style::window_icon())),
        ..Default::default()
    };
    eframe::run_native("Aethershot", options, Box::new(move |cc| Ok(Box::new(App::build(&cc.egui_ctx, shot, config, &state, start, accept_on_select, shared)))))
        .map_err(|e| e.to_string())?;
    let outcome = result.lock().map_err(|e| e.to_string())?.take();
    Ok(outcome)
}

/// The area to start with, from `--region` or `--last-region`
fn start_area(gui: &cli::Gui, state: &State, shot: &Pixmap) -> Option<Sel> {
    let full = Sel { x0: 0.0, y0: 0.0, x1: shot.width() as f32, y1: shot.height() as f32 };
    let region = match (&gui.region, gui.last_region) {
        (Some(region), _) => region.clone(),
        (None, true) => state.last_region.as_deref()?.parse().ok()?,
        (None, false) => return None,
    };
    match region {
        // one screen is all that is shown for now
        Region::All | Region::Screens(_) => Some(full),
        Region::Rect(r) => Some(Sel { x0: r.x as f32, y0: r.y as f32, x1: r.x as f32 + r.w as f32, y1: r.y as f32 + r.h as f32 }),
    }
}

struct View {
    canvas: egui::Rect,
    scale: f32,
}

impl View {
    fn to_screen(&self, p: Point) -> Pos2 {
        self.canvas.min + vec2(p.x, p.y) * self.scale
    }

    fn to_image(&self, pos: Pos2) -> Point {
        Point::new((pos.x - self.canvas.min.x) / self.scale, (pos.y - self.canvas.min.y) / self.scale)
    }

    fn rect_of(&self, s: Sel) -> egui::Rect {
        egui::Rect::from_min_max(self.to_screen(Point::new(s.x0, s.y0)), self.to_screen(Point::new(s.x1, s.y1)))
    }
}

struct App {
    base: Pixmap,
    /// The screenshot with the annotations drawn on
    composed: Pixmap,
    texture: egui::TextureHandle,
    shown: u64,
    editor: Editor,
    config: Config,
    colors: Vec<Color>,
    accept_on_select: bool,
    options: render::Options,
    result: Arc<Mutex<Option<Outcome>>>,
    view: Option<View>,
    toolbar_width: f32,
    /// Digits typed in a row, which together make the size
    typed: u32,
    last_wheel: Instant,
    /// The next click takes a colour from the screenshot
    picking: bool,
    /// The magnifier stays on, even when an area has been chosen
    magnify: bool,
}

const HANDLE: f32 = 9.0;

impl App {
    fn build(
        ctx: &egui::Context,
        base: Pixmap,
        config: Config,
        state: &State,
        start: Option<Sel>,
        accept_on_select: bool,
        result: Arc<Mutex<Option<Outcome>>>,
    ) -> Self {
        ctx.set_fonts(style::fonts());
        style::apply(ctx);
        ctx.set_theme(match style::theme() {
            Some(true) => egui::ThemePreference::Dark,
            Some(false) => egui::ThemePreference::Light,
            None => egui::ThemePreference::System,
        });
        let mut colors: Vec<Color> = config.colors.iter().filter_map(|c| parse_color(c)).collect();
        let color = parse_color(&state.color).unwrap_or([239, 68, 68]);
        if !colors.contains(&color) {
            colors.insert(0, color);
        }
        let mut editor = Editor::new(base.width(), base.height(), color, state.thickness);
        editor.curved_arrows = state.arrow_curved;
        if let Some(area) = start {
            editor.select(area);
        }
        let image = egui::ColorImage::from_rgba_premultiplied([base.width() as usize, base.height() as usize], base.data());
        let texture = ctx.load_texture("shot", image, egui::TextureOptions::LINEAR);
        let options = render::Options { secure_pixelate: config.secure_pixelate, fonts: Arc::new(crate::text::Fonts::system()) };
        App {
            composed: base.clone(),
            base,
            texture,
            shown: 0,
            editor,
            config,
            colors,
            accept_on_select,
            options,
            result,
            view: None,
            toolbar_width: 600.0,
            typed: 0,
            last_wheel: Instant::now(),
            picking: false,
            magnify: false,
        }
    }

    /// Draws the annotations on a fresh copy of the screenshot, and shows that
    fn recompose(&mut self) {
        self.composed = self.base.clone();
        render::draw_all(&mut self.composed, self.editor.doc.annotations(), &self.options);
        let size = [self.composed.width() as usize, self.composed.height() as usize];
        self.texture.set(egui::ColorImage::from_rgba_premultiplied(size, self.composed.data()), egui::TextureOptions::LINEAR);
        self.shown = self.editor.rev;
    }

    fn finish(&mut self, ctx: &egui::Context, done: Done) {
        let Some(selection) = self.editor.selection else { return };
        if self.shown != self.editor.rev {
            self.recompose();
        }
        let area = selection.rect();
        if let Some(pixmap) = export::crop(&self.composed, &area) {
            let outcome = Outcome {
                pixmap,
                area,
                done,
                color: self.editor.color,
                thickness: self.editor.thickness,
                curved_arrows: self.editor.curved_arrows,
            };
            if let Ok(mut result) = self.result.lock() {
                *result = Some(outcome);
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn keys(&mut self, ctx: &egui::Context, finish: &mut Option<Done>) {
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::Text(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        let numbers_allowed = self.editor.typing.is_none();
        for digit in typed.chars().filter_map(|c| c.to_digit(10)).filter(|_| numbers_allowed) {
            self.typed = if self.typed * 10 + digit > editor::MAX_THICKNESS { digit } else { self.typed * 10 + digit };
            self.editor.set_thickness(self.typed.max(1));
        }
        if self.editor.typing.is_some() {
            // while typing, keys are letters: only these two mean something else
            ctx.input_mut(|i| {
                if i.consume_key(Modifiers::CTRL, Key::Enter) {
                    self.editor.commit_text();
                } else if i.consume_key(Modifiers::NONE, Key::Escape) {
                    self.editor.cancel_text();
                }
            });
            return;
        }
        let mut other_key = false;
        let mut leave = false;
        ctx.input_mut(|i| {
            leave = i.consume_key(Modifiers::NONE, Key::Escape);
            if i.consume_key(Modifiers::NONE, Key::Enter) {
                *finish = Some(Done::Accept);
            }
            // egui reports Ctrl+C as a copy request, not as the key
            if i.events.iter().any(|e| matches!(e, egui::Event::Copy)) || i.consume_key(Modifiers::CTRL, Key::C) {
                *finish = Some(Done::Copy);
            }
            if i.consume_key(Modifiers::CTRL, Key::S) {
                *finish = Some(Done::Save);
            }
            if i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Z) || i.consume_key(Modifiers::CTRL, Key::Y) {
                self.editor.redo();
            } else if i.consume_key(Modifiers::CTRL, Key::Z) {
                self.editor.undo();
            }
            if i.consume_key(Modifiers::CTRL, Key::A) {
                self.editor.select_all();
            }
            for (key, dx, dy) in [(Key::ArrowLeft, -1.0, 0.0), (Key::ArrowRight, 1.0, 0.0), (Key::ArrowUp, 0.0, -1.0), (Key::ArrowDown, 0.0, 1.0)] {
                if i.consume_key(Modifiers::NONE, key) {
                    self.editor.nudge(dx, dy);
                }
                if i.consume_key(Modifiers::SHIFT, key) {
                    self.editor.resize_by(dx, dy);
                }
            }
            if i.modifiers.is_none() {
                if i.key_pressed(Key::G) {
                    self.picking = !self.picking;
                    other_key = true;
                }
                if i.key_pressed(Key::Z) {
                    self.magnify = !self.magnify;
                    other_key = true;
                }
                for tool in Tool::ALL {
                    let letter = crate::keys::key_for(&self.config.shortcuts, tool.id(), tool.key());
                    if Key::from_name(&letter.to_string()).is_some_and(|key| i.key_pressed(key)) {
                        self.editor.tool = tool;
                        other_key = true;
                    }
                }
            }
            // the wheel changes the size, but not faster than it can be followed
            if i.raw_scroll_delta.y != 0.0 && self.last_wheel.elapsed() > Duration::from_millis(120) {
                let step = if i.raw_scroll_delta.y > 0.0 { 1 } else { -1 };
                self.editor.set_thickness(self.editor.thickness.saturating_add_signed(step));
                self.last_wheel = Instant::now();
            }
        });
        if leave && self.picking {
            // Esc first gives up the colour that was about to be picked
            self.picking = false;
        } else if leave {
            // without a result
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        if typed.is_empty() && (other_key || ctx.input(|i| i.pointer.any_pressed())) {
            self.typed = 0;
        }
    }

    fn canvas(&mut self, ui: &mut egui::Ui, p: &Palette, finish: &mut Option<Done>) {
        let avail = ui.max_rect();
        let (iw, ih) = (self.base.width() as f32, self.base.height() as f32);
        let scale = (avail.width() / iw).min(avail.height() / ih);
        let canvas = egui::Rect::from_center_size(avail.center(), vec2(iw * scale, ih * scale));
        let view = View { canvas, scale };
        let painter = ui.painter();
        painter.image(self.texture.id(), canvas, egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);

        // pointer: the toolbar floats above the canvas, and keeps what is on it
        let (pos, pressed, down, released, snap) =
            ui.input(|i| (i.pointer.latest_pos(), i.pointer.primary_pressed(), i.pointer.primary_down(), i.pointer.primary_released(), i.modifiers.ctrl));
        let over_toolbar = pos.is_some_and(|pos| ui.ctx().layer_id_at(pos).is_some_and(|layer| layer.order != egui::Order::Background));
        if let Some(pos) = pos {
            if self.picking {
                if pressed && !over_toolbar && canvas.contains(pos) {
                    let at = view.to_image(pos);
                    if let Some(color) = loupe::pixel(&self.base, at.x.floor() as i32, at.y.floor() as i32) {
                        self.editor.color = color;
                    }
                    self.picking = false;
                }
            } else if pressed && !over_toolbar && canvas.contains(pos) {
                self.editor.pointer_pressed(view.to_image(pos), (HANDLE - 1.0) / scale);
            } else if self.editor.is_dragging() {
                if down {
                    self.editor.pointer_moved(view.to_image(pos), snap);
                }
                if released && self.editor.pointer_released() == Event::Selected && self.accept_on_select {
                    *finish = Some(Done::Accept);
                }
            }
            let icon = if self.picking && !over_toolbar { egui::CursorIcon::Crosshair } else { self.cursor(view.to_image(pos), scale, over_toolbar) };
            ui.ctx().set_cursor_icon(icon);
        }

        // dim what is outside the area, and outline what is inside
        let painter = ui.painter();
        let dim = Color32::from_black_alpha(self.config.dim);
        match self.editor.selection {
            None => {
                painter.rect_filled(canvas, CornerRadius::ZERO, dim);
            }
            Some(sel) => {
                let r = view.rect_of(sel);
                for side in [
                    egui::Rect::from_min_max(canvas.min, Pos2::new(canvas.max.x, r.min.y)),
                    egui::Rect::from_min_max(Pos2::new(canvas.min.x, r.max.y), canvas.max),
                    egui::Rect::from_min_max(Pos2::new(canvas.min.x, r.min.y), Pos2::new(r.min.x, r.max.y)),
                    egui::Rect::from_min_max(Pos2::new(r.max.x, r.min.y), Pos2::new(canvas.max.x, r.max.y)),
                ] {
                    painter.rect_filled(side, CornerRadius::ZERO, dim);
                }
                if let Some(preview) = self.editor.preview() {
                    paint_preview(&painter.with_clip_rect(r), &view, &preview, p);
                }
                painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.5, p.accent), StrokeKind::Outside);
                for handle in Handle::ALL {
                    let at = view.to_screen(handle.at(sel));
                    painter.rect_filled(egui::Rect::from_center_size(at, Vec2::splat(HANDLE)), CornerRadius::same(2), p.accent);
                }
                // the size of the area, as the command line writes it
                let label = painter.layout_no_wrap(sel.rect().to_string(), egui::FontId::monospace(12.0), p.text);
                let at = Pos2::new(r.min.x, (r.min.y - label.size().y - 10.0).max(canvas.min.y + 2.0));
                painter.rect_filled(egui::Rect::from_min_size(at, label.size()).expand2(vec2(6.0, 2.0)), CornerRadius::same(6), p.surface);
                painter.galley(at, label, p.text);
            }
        }
        self.text_box(ui.ctx(), &view, p);
        let painter = ui.painter();
        if self.editor.selection.is_none() && !self.editor.is_dragging() {
            let text = painter.layout_no_wrap("Drag to choose an area".into(), egui::FontId::proportional(16.0), p.text);
            let hint = painter.layout_no_wrap("Esc to cancel".into(), egui::FontId::proportional(12.5), p.muted);
            let size = vec2(text.size().x.max(hint.size().x), text.size().y + hint.size().y + 4.0);
            let at = canvas.center() - size / 2.0;
            painter.rect_filled(egui::Rect::from_min_size(at, size).expand2(vec2(18.0, 12.0)), CornerRadius::same(12), p.surface);
            let hint_at = at + vec2((size.x - hint.size().x) / 2.0, text.size().y + 4.0);
            painter.galley(at + vec2((size.x - text.size().x) / 2.0, 0.0), text, p.text);
            painter.galley(hint_at, hint, p.muted);
        }
        // the magnifier: while choosing the first area, when asked for, and when picking a colour
        if let Some(pos) = pos.filter(|pos| canvas.contains(*pos) && !over_toolbar) {
            if self.picking || self.magnify || ((self.editor.selection.is_none() || self.editor.is_placing_edge()) && self.editor.typing.is_none()) {
                let at = view.to_image(pos);
                loupe::paint(ui.painter(), pos, ui.max_rect(), &self.base, (at.x.floor() as i32, at.y.floor() as i32), self.picking, p);
            }
        }
        self.view = Some(view);
    }

    /// The box in which text is typed, where the click was
    fn text_box(&mut self, ctx: &egui::Context, view: &View, p: &Palette) {
        let color = self.editor.color;
        let px = crate::text::pixels(self.editor.thickness) * view.scale;
        let Some(typing) = self.editor.typing.as_mut() else { return };
        let ink = Color32::from_rgb(color[0], color[1], color[2]);
        let first = !ctx.memory(|m| m.has_focus(egui::Id::new("typing")));
        egui::Area::new(egui::Id::new("typing-area")).fixed_pos(view.to_screen(typing.at)).show(ctx, |ui| {
            egui::Frame::new().stroke(Stroke::new(1.0, p.accent)).show(ui, |ui| {
                let edit = egui::TextEdit::multiline(&mut typing.text)
                    .id(egui::Id::new("typing"))
                    .font(egui::FontId::proportional(px))
                    .text_color(ink)
                    .frame(false)
                    .margin(egui::Margin::ZERO)
                    .desired_width(40.0 * view.scale.max(1.0))
                    .desired_rows(1);
                let response = ui.add(edit);
                response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::TextEdit, true, "Text"));
                if first {
                    response.request_focus();
                }
            });
        });
    }

    fn cursor(&self, at: Point, scale: f32, over_toolbar: bool) -> egui::CursorIcon {
        use egui::CursorIcon as C;
        if over_toolbar {
            return C::Default;
        }
        if self.editor.tool != Tool::Select {
            return C::Crosshair;
        }
        match self.editor.handle_at(at, (HANDLE - 1.0) / scale) {
            Some(Handle::TopLeft | Handle::BottomRight) => C::ResizeNwSe,
            Some(Handle::TopRight | Handle::BottomLeft) => C::ResizeNeSw,
            Some(Handle::Top | Handle::Bottom) => C::ResizeVertical,
            Some(Handle::Left | Handle::Right) => C::ResizeHorizontal,
            None if self.editor.selection.is_some_and(|s| s.contains(at)) => C::Move,
            None => C::Crosshair,
        }
    }

    fn toolbar(&mut self, ctx: &egui::Context, p: &Palette, finish: &mut Option<Done>) {
        let (Some(view), Some(sel)) = (self.view.as_ref(), self.editor.selection) else { return };
        if self.editor.is_dragging() {
            return;
        }
        let (r, canvas) = (view.rect_of(sel), view.canvas);
        // below the area if there is room, above it if not, and inside it as a last resort
        let height = 78.0;
        let y = if r.max.y + 8.0 + height <= canvas.max.y {
            r.max.y + 8.0
        } else if r.min.y - 8.0 - height >= canvas.min.y {
            r.min.y - 8.0 - height
        } else {
            (r.max.y - height - 8.0).max(canvas.min.y)
        };
        let x = (r.max.x - self.toolbar_width).clamp(canvas.min.x, (canvas.max.x - self.toolbar_width).max(canvas.min.x));
        let frame = egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.line))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(egui::Margin::symmetric(8, 6))
            .shadow(ctx.style().visuals.popup_shadow);
        let primary_is_save = self.config.primary_action == Action::Save;
        let response = egui::Area::new(egui::Id::new("toolbar")).fixed_pos(Pos2::new(x, y)).show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.horizontal(|ui| {
                    for tool in Tool::ALL {
                        let letter = crate::keys::key_for(&self.config.shortcuts, tool.id(), tool.key());
                        if tool_button(ui, tool, letter, self.editor.tool == tool, p).clicked() {
                            self.editor.tool = tool;
                        }
                    }
                    ui.separator();
                    if arrow_button(ui, "Undo", "Ctrl+Z", false, !self.editor.doc.annotations().is_empty(), p).clicked() {
                        self.editor.undo();
                    }
                    if arrow_button(ui, "Redo", "Ctrl+Shift+Z", true, self.editor.doc.can_redo(), p).clicked() {
                        self.editor.redo();
                    }
                });
                ui.horizontal(|ui| {
                    for color in self.colors.clone() {
                        if swatch(ui, color, self.editor.color == color, p).clicked() {
                            self.editor.color = color;
                        }
                    }
                    if picker_button(ui, self.picking, p).clicked() {
                        self.picking = !self.picking;
                    }
                    ui.separator();
                    if ui.small_button("-").on_hover_text("Thinner (mouse wheel)").clicked() {
                        self.editor.set_thickness(self.editor.thickness.saturating_sub(1));
                    }
                    ui.label(egui::RichText::new(self.editor.thickness.to_string()).monospace());
                    if ui.small_button("+").on_hover_text("Thicker (mouse wheel)").clicked() {
                        self.editor.set_thickness(self.editor.thickness + 1);
                    }
                    if self.editor.tool == Tool::Text {
                        let style = &mut self.editor.text_style;
                        for (label, flag, hint) in [("B", &mut style.bold, "Bold"), ("I", &mut style.italic, "Italic"), ("U", &mut style.underline, "Underline"), ("S", &mut style.strike, "Strikethrough")] {
                            let mut text = egui::RichText::new(label).monospace();
                            text = match label {
                                "B" => text.strong(),
                                "I" => text.italics(),
                                "U" => text.underline(),
                                _ => text.strikethrough(),
                            };
                            if ui.selectable_label(*flag, text).on_hover_text(hint).clicked() {
                                *flag = !*flag;
                            }
                        }
                        for (align, hint) in [(Align::Left, "Align left"), (Align::Center, "Align centre"), (Align::Right, "Align right")] {
                            if align_button(ui, align, style.align == align, hint, p).clicked() {
                                style.align = align;
                            }
                        }
                    }
                    if self.editor.tool == Tool::Arrow {
                        if ui.selectable_label(self.editor.curved_arrows, "Curved").clicked() {
                            self.editor.curved_arrows = !self.editor.curved_arrows;
                        }
                    }
                    ui.separator();
                    if ui.button("Cancel").on_hover_text("Esc").clicked() {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    let save = |ui: &mut egui::Ui| {
                        let button = if primary_is_save { style::primary(ui, "Save") } else { egui::Button::new("Save") };
                        ui.add(button).on_hover_text("Ctrl+S").clicked()
                    };
                    let copy = |ui: &mut egui::Ui| {
                        let button = if primary_is_save { egui::Button::new("Copy") } else { style::primary(ui, "Copy") };
                        ui.add(button).on_hover_text("Ctrl+C").clicked()
                    };
                    // the main action is the one that Enter does, and sits last
                    let (first, second) = if primary_is_save { (copy(ui).then_some(Done::Copy), save(ui).then_some(Done::Save)) } else { (save(ui).then_some(Done::Save), copy(ui).then_some(Done::Copy)) };
                    if ui.button("Pin").on_hover_text("Keep this on the screen").clicked() {
                        *finish = Some(Done::Pin);
                    }
                    if let Some(done) = first.or(second) {
                        *finish = Some(done);
                    }
                });
            });
        });
        self.toolbar_width = response.response.rect.width();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.ui(ctx);
    }
}

impl App {
    fn ui(&mut self, ctx: &egui::Context) {
        if self.shown != self.editor.rev {
            self.recompose();
        }
        let p = palette(ctx.style().visuals.dark_mode);
        let mut finish = None;
        self.keys(ctx, &mut finish);
        egui::CentralPanel::default().frame(egui::Frame::new().fill(Color32::BLACK)).show(ctx, |ui| self.canvas(ui, &p, &mut finish));
        self.toolbar(ctx, &p, &mut finish);
        if let Some(done) = finish {
            self.finish(ctx, done);
        }
        if self.shown != self.editor.rev {
            ctx.request_repaint();
        }
    }
}

/// A rough picture of what the drag in progress will draw; the real drawing is made once it ends
fn paint_preview(painter: &egui::Painter, view: &View, annotation: &Annotation, p: &Palette) {
    let at = |point: &Point| view.to_screen(*point);
    let ink = |color: &Color, alpha: u8| Color32::from_rgba_unmultiplied(color[0], color[1], color[2], alpha);
    let width = |size: &u32| (*size as f32 * view.scale).max(1.0);
    match annotation {
        Annotation::Pencil { points, color, size } => {
            painter.add(Shape::line(points.iter().map(at).collect(), Stroke::new(width(size), ink(color, 255))));
        }
        Annotation::Marker { points, color, size } => {
            painter.add(Shape::line(points.iter().map(at).collect(), Stroke::new(width(&(size * 3)), ink(color, 110))));
        }
        Annotation::Line { from, to, color, size } => {
            painter.line_segment([at(from), at(to)], Stroke::new(width(size), ink(color, 255)));
        }
        Annotation::Arrow { from, to, color, size, curved } => {
            if let Some((shaft_end, [tip, left, right], _)) = render::arrow_parts(*from, *to, *size, *curved) {
                painter.line_segment([at(from), at(&shaft_end)], Stroke::new(width(size), ink(color, 255)));
                painter.add(Shape::convex_polygon(vec![at(&tip), at(&left), at(&right)], ink(color, 255), Stroke::NONE));
            }
        }
        Annotation::Rectangle { from, to, color, size, .. } => {
            painter.rect_stroke(egui::Rect::from_two_pos(at(from), at(to)), CornerRadius::ZERO, Stroke::new(width(size), ink(color, 255)), StrokeKind::Middle);
        }
        Annotation::Ellipse { from, to, color, size } => {
            let r = egui::Rect::from_two_pos(at(from), at(to));
            painter.add(Shape::ellipse_stroke(r.center(), r.size() / 2.0, Stroke::new(width(size), ink(color, 255))));
        }
        Annotation::Pixelate { from, to, .. } | Annotation::Invert { from, to } => {
            let r = egui::Rect::from_two_pos(at(from), at(to));
            painter.rect_filled(r, CornerRadius::ZERO, p.accent.gamma_multiply(0.25));
            painter.rect_stroke(r, CornerRadius::ZERO, Stroke::new(1.0, p.accent), StrokeKind::Inside);
        }
        Annotation::Counter { .. } | Annotation::Text { .. } => {}
    }
}

fn tool_button(ui: &mut egui::Ui, tool: Tool, letter: char, selected: bool, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, tool.name()));
    let fill = if selected {
        p.accent
    } else if response.hovered() {
        ui.visuals().widgets.hovered.bg_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), fill);
    let ink = if selected { p.on_accent } else { p.text };
    draw_tool_icon(ui.painter(), tool, rect.shrink2(vec2(7.0, 6.0)), ink);
    response.on_hover_text(format!("{} ({letter})", tool.name()))
}

/// Each tool's icon, drawn with lines
fn draw_tool_icon(painter: &egui::Painter, tool: Tool, r: egui::Rect, ink: Color32) {
    let at = |x: f32, y: f32| Pos2::new(r.min.x + x * r.width(), r.min.y + y * r.height());
    let stroke = Stroke::new(1.6, ink);
    match tool {
        Tool::Select => {
            for (cx, cy, sx, sy) in [(0.0, 0.0, 1.0, 1.0), (1.0, 0.0, -1.0, 1.0), (0.0, 1.0, 1.0, -1.0), (1.0, 1.0, -1.0, -1.0)] {
                painter.add(Shape::line(vec![at(cx + 0.35 * sx, cy), at(cx, cy), at(cx, cy + 0.35 * sy)], stroke));
            }
        }
        Tool::Pencil => {
            painter.add(Shape::line(vec![at(0.0, 1.0), at(0.3, 0.45), at(0.55, 0.75), at(1.0, 0.0)], stroke));
        }
        Tool::Line => {
            painter.line_segment([at(0.0, 1.0), at(1.0, 0.0)], stroke);
        }
        Tool::Arrow => {
            painter.line_segment([at(0.0, 1.0), at(0.9, 0.1)], stroke);
            painter.add(Shape::convex_polygon(vec![at(1.0, 0.0), at(0.45, 0.12), at(0.88, 0.55)], ink, Stroke::NONE));
        }
        Tool::Rectangle => {
            painter.rect_stroke(r.shrink(1.0), CornerRadius::same(1), stroke, StrokeKind::Middle);
        }
        Tool::Ellipse => {
            painter.circle_stroke(r.center(), r.height() / 2.0, stroke);
        }
        Tool::Marker => {
            painter.line_segment([at(0.0, 0.75), at(1.0, 0.25)], Stroke::new(6.0, ink.gamma_multiply(0.55)));
        }
        Tool::Pixelate => {
            let cell = r.size() / 3.0;
            for (i, (x, y)) in [(0, 0), (2, 0), (1, 1), (0, 2), (2, 2)].into_iter().enumerate() {
                let alpha = if i % 2 == 0 { 1.0 } else { 0.55 };
                painter.rect_filled(egui::Rect::from_min_size(r.min + vec2(x as f32 * cell.x, y as f32 * cell.y), cell), CornerRadius::ZERO, ink.gamma_multiply(alpha));
            }
        }
        Tool::Invert => {
            let radius = r.height() / 2.0;
            painter.circle_stroke(r.center(), radius, stroke);
            let half: Vec<Pos2> = (0..=12).map(|i| {
                let angle = std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 12.0;
                r.center() + vec2(angle.cos(), angle.sin()) * radius
            }).collect();
            painter.add(Shape::convex_polygon(half, ink, Stroke::NONE));
        }
        Tool::Text => {
            painter.line_segment([at(0.0, 0.0), at(1.0, 0.0)], stroke);
            painter.line_segment([at(0.5, 0.0), at(0.5, 1.0)], stroke);
            painter.line_segment([at(0.3, 1.0), at(0.7, 1.0)], stroke);
        }
        Tool::Counter => {
            painter.circle_stroke(r.center(), r.height() / 2.0, stroke);
            painter.text(r.center(), Align2::CENTER_CENTER, "1", egui::FontId::proportional(r.height() * 0.8), ink);
        }
    }
}

/// Undo and redo: a bent arrow, pointing left or right
fn arrow_button(ui: &mut egui::Ui, name: &str, keys: &str, flip: bool, enabled: bool, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(30.0, 28.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, enabled, name));
    if enabled && response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), ui.visuals().widgets.hovered.bg_fill);
    }
    let ink = if enabled { p.text } else { p.muted.gamma_multiply(0.5) };
    let r = rect.shrink2(vec2(8.0, 7.0));
    let at = |x: f32, y: f32| Pos2::new(r.min.x + (if flip { 1.0 - x } else { x }) * r.width(), r.min.y + y * r.height());
    let stroke = Stroke::new(1.6, ink);
    ui.painter().add(Shape::line(vec![at(1.0, 1.0), at(1.0, 0.45), at(0.1, 0.45)], stroke));
    ui.painter().add(Shape::line(vec![at(0.35, 0.1), at(0.0, 0.45), at(0.35, 0.8)], stroke));
    response.on_hover_text(format!("{name} ({keys})"))
}

/// An eyedropper: takes a colour from the screenshot
fn picker_button(ui: &mut egui::Ui, active: bool, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, active, "Pick a colour"));
    if active {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.accent.gamma_multiply(0.3));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), ui.visuals().widgets.hovered.bg_fill);
    }
    let r = rect.shrink(5.0);
    let at = |x: f32, y: f32| Pos2::new(r.min.x + x * r.width(), r.min.y + y * r.height());
    let stroke = Stroke::new(1.6, p.text);
    // the pipette: a bulb at the top right, a long body, and a tip at the bottom left
    ui.painter().add(Shape::line(vec![at(0.0, 1.0), at(0.15, 0.7), at(0.65, 0.2)], stroke));
    ui.painter().line_segment([at(0.45, 0.0), at(1.0, 0.55)], Stroke::new(3.0, p.text));
    ui.painter().line_segment([at(0.6, 0.1), at(0.9, 0.4)], Stroke::new(1.0, p.text));
    response.on_hover_text("Pick a colour from the screenshot (G)")
}

fn swatch(ui: &mut egui::Ui, color: Color, selected: bool, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])));
    ui.painter().circle_filled(rect.center(), 8.0, Color32::from_rgb(color[0], color[1], color[2]));
    ui.painter().circle_stroke(rect.center(), 8.0, Stroke::new(1.0, p.line));
    if selected {
        ui.painter().circle_stroke(rect.center(), 10.5, Stroke::new(2.0, p.accent));
    }
    response
}

/// Left, centre or right alignment, drawn as lines of different lengths
fn align_button(ui: &mut egui::Ui, align: Align, selected: bool, hint: &str, p: &Palette) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Button, true, selected, hint));
    if selected {
        ui.painter().rect_filled(rect, CornerRadius::same(6), p.accent.gamma_multiply(0.3));
    } else if response.hovered() {
        ui.painter().rect_filled(rect, CornerRadius::same(6), ui.visuals().widgets.hovered.bg_fill);
    }
    let r = rect.shrink2(vec2(6.0, 7.0));
    for (i, length) in [1.0, 0.6, 0.85].into_iter().enumerate() {
        let y = r.min.y + i as f32 * r.height() / 2.0;
        let width = r.width() * length;
        let x = match align {
            Align::Left => r.min.x,
            Align::Center => r.center().x - width / 2.0,
            Align::Right => r.max.x - width,
        };
        ui.painter().line_segment([Pos2::new(x, y), Pos2::new(x + width, y)], Stroke::new(1.5, p.text));
    }
    response.on_hover_text(hint)
}

#[cfg(test)]
mod tests;
