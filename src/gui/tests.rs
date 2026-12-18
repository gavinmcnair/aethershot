//! The window, driven with simulated input.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use tiny_skia::Pixmap;

use super::editor::{Sel, Tool};
use super::{App, Done, Outcome};
use crate::config::{Config, State};
use crate::model::Annotation;

type Result = Arc<Mutex<Option<Outcome>>>;

/// A 400 by 300 screenshot shown in an 800 by 600 window, so that a point of the window is
/// half a pixel of the screenshot
fn window(start: Option<Sel>, accept_on_select: bool) -> (Harness<'static, Option<App>>, Result) {
    let mut shot = Pixmap::new(400, 300).unwrap();
    shot.fill(tiny_skia::Color::from_rgba8(30, 90, 150, 255));
    let result: Result = Arc::default();
    let mut harness = Harness::builder()
        .with_size(Vec2::new(800.0, 600.0))
        .build_state(|ctx, app: &mut Option<App>| {
            if let Some(app) = app {
                app.ui(ctx);
            }
        }, None);
    let app = App::build(&harness.ctx, shot, Config::default(), &State::default(), start, accept_on_select, result.clone());
    *harness.state_mut() = Some(app);
    harness.run();
    (harness, result)
}

fn app<'a>(h: &'a mut Harness<'static, Option<App>>) -> &'a mut App {
    h.state_mut().as_mut().unwrap()
}

fn drag(h: &mut Harness<'static, Option<App>>, from: (f32, f32), to: (f32, f32)) {
    let (from, to) = (Pos2::new(from.0, from.1), Pos2::new(to.0, to.1));
    let button = |pos, pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.input_mut().events.push(Event::PointerMoved(from));
    h.step();
    h.input_mut().events.push(button(from, true));
    h.step();
    h.input_mut().events.push(Event::PointerMoved(Pos2::new((from.x + to.x) / 2.0, (from.y + to.y) / 2.0)));
    h.step();
    h.input_mut().events.push(Event::PointerMoved(to));
    h.step();
    h.input_mut().events.push(button(to, false));
    h.run();
}

fn key(h: &mut Harness<'static, Option<App>>, key: Key, modifiers: Modifiers) {
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers });
    h.input_mut().events.push(Event::Key { key, physical_key: None, pressed: false, repeat: false, modifiers });
    h.run();
}

#[test]
fn dragging_chooses_an_area() {
    let (mut h, _) = window(None, false);
    assert_eq!(app(&mut h).editor.selection, None);
    drag(&mut h, (100.0, 100.0), (300.0, 250.0));
    let s = app(&mut h).editor.selection.expect("an area was chosen");
    assert_eq!((s.x0, s.y0, s.x1, s.y1), (50.0, 50.0, 150.0, 125.0));
}

#[test]
fn a_tool_draws_inside_the_area() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    h.get_by_label("Rectangle").click();
    h.run();
    assert_eq!(app(&mut h).editor.tool, Tool::Rectangle, "the toolbar button was found by its label and works");
    drag(&mut h, (100.0, 100.0), (300.0, 250.0));
    match app(&mut h).editor.doc.annotations() {
        [Annotation::Rectangle { from, to, .. }] => {
            assert_eq!((from.x, from.y, to.x, to.y), (50.0, 50.0, 150.0, 125.0));
        }
        other => panic!("one rectangle expected, got {other:?}"),
    }
}

#[test]
fn undo_with_the_keyboard() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    h.get_by_label("Line").click();
    h.run();
    drag(&mut h, (100.0, 100.0), (300.0, 250.0));
    assert_eq!(app(&mut h).editor.doc.annotations().len(), 1);
    key(&mut h, Key::Z, Modifiers::CTRL);
    assert!(app(&mut h).editor.doc.annotations().is_empty());
}

#[test]
fn tool_keys_pick_tools() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    key(&mut h, Key::A, Modifiers::NONE);
    assert_eq!(app(&mut h).editor.tool, Tool::Arrow);
    key(&mut h, Key::T, Modifiers::NONE);
    assert_eq!(app(&mut h).editor.tool, Tool::Text);
}

#[test]
fn enter_hands_over_the_chosen_area() {
    let (mut h, result) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 120.0, y1: 80.0 }), false);
    h.get_by_label("Invert").click();
    h.run();
    drag(&mut h, (60.0, 60.0), (120.0, 120.0));
    key(&mut h, Key::Enter, Modifiers::NONE);
    let outcome = result.lock().unwrap().take().expect("a result");
    assert_eq!(outcome.done, Done::Accept);
    assert_eq!((outcome.pixmap.width(), outcome.pixmap.height()), (100, 60));
    // the inverted square is inside the area, and the rest is as it was
    let pixel = |x: u32, y: u32| outcome.pixmap.pixels()[(y * 100 + x) as usize];
    assert_eq!((pixel(20, 20).red(), pixel(20, 20).blue()), (225, 105), "inverted");
    assert_eq!((pixel(90, 50).red(), pixel(90, 50).blue()), (30, 150), "untouched");
}

#[test]
fn the_buttons_say_what_they_do() {
    let (mut h, result) = window(Some(Sel { x0: 0.0, y0: 0.0, x1: 50.0, y1: 50.0 }), false);
    h.get_by_label("Copy").click();
    h.run();
    assert_eq!(result.lock().unwrap().take().map(|o| o.done), Some(Done::Copy));
    let (mut h, result) = window(Some(Sel { x0: 0.0, y0: 0.0, x1: 50.0, y1: 50.0 }), false);
    h.get_by_label("Save").click();
    h.run();
    assert_eq!(result.lock().unwrap().take().map(|o| o.done), Some(Done::Save));
}

#[test]
fn accepting_on_select_needs_no_further_step() {
    let (mut h, result) = window(None, true);
    drag(&mut h, (100.0, 100.0), (300.0, 250.0));
    let outcome = result.lock().unwrap().take().expect("finished by selecting");
    assert_eq!(outcome.done, Done::Accept);
    assert_eq!((outcome.pixmap.width(), outcome.pixmap.height()), (100, 75));
}

fn click(h: &mut Harness<'static, Option<App>>, at: (f32, f32)) {
    let pos = Pos2::new(at.0, at.1);
    let button = |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
    h.input_mut().events.push(Event::PointerMoved(pos));
    h.step();
    h.input_mut().events.push(button(true));
    h.step();
    h.input_mut().events.push(button(false));
    h.run();
}

#[test]
fn a_colour_is_picked_from_the_screenshot_not_from_the_drawing() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    // something drawn in red over the middle must not be what is picked
    app(&mut h).editor.tool = Tool::Rectangle;
    drag(&mut h, (200.0, 150.0), (500.0, 400.0));
    key(&mut h, Key::G, Modifiers::NONE);
    assert!(app(&mut h).picking);
    let before = app(&mut h).editor.doc.annotations().len();
    click(&mut h, (400.0, 300.0));
    assert_eq!(app(&mut h).editor.color, [30, 90, 150]);
    assert!(!app(&mut h).picking, "one colour per use");
    assert_eq!(app(&mut h).editor.doc.annotations().len(), before, "the click picks, it does not draw");
}

#[test]
fn escape_gives_up_picking_before_it_leaves() {
    let (mut h, result) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    key(&mut h, Key::G, Modifiers::NONE);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(!app(&mut h).picking);
    assert!(result.lock().unwrap().is_none());
}

#[test]
fn the_eyedropper_button_starts_picking() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    h.get_by_label("Pick a colour").click();
    h.run();
    assert!(app(&mut h).picking);
}

#[test]
fn the_magnifier_follows_the_pointer_and_can_be_switched_on() {
    let (mut h, _) = window(None, false);
    // before an area exists it shows by itself, and drawing it must not fail
    h.input_mut().events.push(Event::PointerMoved(Pos2::new(790.0, 590.0)));
    h.run();
    key(&mut h, Key::Z, Modifiers::NONE);
    assert!(app(&mut h).magnify);
    h.input_mut().events.push(Event::PointerMoved(Pos2::new(1.0, 1.0)));
    h.run();
    key(&mut h, Key::Z, Modifiers::NONE);
    assert!(!app(&mut h).magnify);
}

#[test]
fn escape_leaves_without_a_result() {
    let (mut h, result) = window(Some(Sel { x0: 0.0, y0: 0.0, x1: 50.0, y1: 50.0 }), false);
    key(&mut h, Key::Escape, Modifiers::NONE);
    assert!(result.lock().unwrap().is_none());
}

#[test]
fn text_is_typed_where_it_was_clicked() {
    let (mut h, _) = window(Some(Sel { x0: 20.0, y0: 20.0, x1: 380.0, y1: 280.0 }), false);
    h.get_by_label("Text").click();
    h.run();
    drag(&mut h, (200.0, 200.0), (200.0, 200.0));
    assert!(app(&mut h).editor.typing.is_some(), "a box opened");
    h.run();
    // letters are letters here, not tool keys
    h.input_mut().events.push(Event::Text("pa".into()));
    h.run();
    assert_eq!(app(&mut h).editor.tool, Tool::Text);
    key(&mut h, Key::Enter, Modifiers::CTRL);
    match app(&mut h).editor.doc.annotations() {
        [Annotation::Text { text, at, .. }] => {
            assert_eq!(text, "pa");
            assert_eq!((at.x, at.y), (100.0, 100.0));
        }
        other => panic!("one text expected, got {other:?}"),
    }
}

#[test]
fn the_picture_shows_what_was_drawn() {
    let (mut h, _) = window(Some(Sel { x0: 0.0, y0: 0.0, x1: 400.0, y1: 300.0 }), false);
    h.get_by_label("Invert").click();
    h.run();
    let before = app(&mut h).shown;
    drag(&mut h, (100.0, 100.0), (300.0, 250.0));
    assert!(app(&mut h).shown > before, "the picture was redrawn");
    let _ = egui::Id::new("unused");
}
