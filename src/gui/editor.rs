//! The state of an editing session: the selected area, the tool, and what is being drawn.
//! Nothing here knows about windows, so all of it is tested without one. Positions are in
//! pixels of the screenshot.

use crate::model::{Annotation, Color, Document, Point, TextStyle};
use crate::region::Rect;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    /// Choose, move and resize the area
    Select,
    Pencil,
    Line,
    Arrow,
    Rectangle,
    Ellipse,
    Marker,
    Pixelate,
    Invert,
    Counter,
    Text,
}

impl Tool {
    pub const ALL: [Tool; 11] = [
        Tool::Select,
        Tool::Pencil,
        Tool::Line,
        Tool::Arrow,
        Tool::Rectangle,
        Tool::Ellipse,
        Tool::Marker,
        Tool::Pixelate,
        Tool::Invert,
        Tool::Counter,
        Tool::Text,
    ];

    /// The name in the settings
    pub fn id(self) -> &'static str {
        crate::keys::TOOLS[self as usize]
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Select",
            Tool::Pencil => "Pencil",
            Tool::Line => "Line",
            Tool::Arrow => "Arrow",
            Tool::Rectangle => "Rectangle",
            Tool::Ellipse => "Circle",
            Tool::Marker => "Marker",
            Tool::Pixelate => "Pixelate",
            Tool::Invert => "Invert",
            Tool::Counter => "Counter",
            Tool::Text => "Text",
        }
    }

    /// The key that picks the tool
    pub fn key(self) -> char {
        match self {
            Tool::Select => 'S',
            Tool::Pencil => 'P',
            Tool::Line => 'D',
            Tool::Arrow => 'A',
            Tool::Rectangle => 'R',
            Tool::Ellipse => 'C',
            Tool::Marker => 'M',
            Tool::Pixelate => 'B',
            Tool::Invert => 'I',
            Tool::Counter => 'N',
            Tool::Text => 'T',
        }
    }
}

/// The selected area, with `x0 <= x1` and `y0 <= y1`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sel {
    pub x0: f32,
    pub y0: f32,
    pub x1: f32,
    pub y1: f32,
}

impl Sel {
    pub fn between(a: Point, b: Point) -> Sel {
        Sel { x0: a.x.min(b.x), y0: a.y.min(b.y), x1: a.x.max(b.x), y1: a.y.max(b.y) }
    }

    pub fn width(&self) -> f32 {
        self.x1 - self.x0
    }

    pub fn height(&self) -> f32 {
        self.y1 - self.y0
    }

    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x0 && p.x <= self.x1 && p.y >= self.y0 && p.y <= self.y1
    }

    /// In whole pixels, at least 1 by 1
    pub fn rect(&self) -> Rect {
        let (x, y) = (self.x0.round(), self.y0.round());
        Rect { x: x as i32, y: y as i32, w: ((self.x1.round() - x).max(1.0)) as u32, h: ((self.y1.round() - y).max(1.0)) as u32 }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Handle {
    TopLeft,
    Top,
    TopRight,
    Left,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Handle {
    pub const ALL: [Handle; 8] =
        [Handle::TopLeft, Handle::Top, Handle::TopRight, Handle::Left, Handle::Right, Handle::BottomLeft, Handle::Bottom, Handle::BottomRight];

    /// Where the handle sits on the area
    pub fn at(self, s: Sel) -> Point {
        let (cx, cy) = ((s.x0 + s.x1) / 2.0, (s.y0 + s.y1) / 2.0);
        match self {
            Handle::TopLeft => Point::new(s.x0, s.y0),
            Handle::Top => Point::new(cx, s.y0),
            Handle::TopRight => Point::new(s.x1, s.y0),
            Handle::Left => Point::new(s.x0, cy),
            Handle::Right => Point::new(s.x1, cy),
            Handle::BottomLeft => Point::new(s.x0, s.y1),
            Handle::Bottom => Point::new(cx, s.y1),
            Handle::BottomRight => Point::new(s.x1, s.y1),
        }
    }

    /// Moves the edges that this handle holds to `p`. The result can be inside out: the caller
    /// keeps it so that dragging past the other side works, and normalises what it shows.
    fn drag(self, mut s: Sel, p: Point) -> Sel {
        match self {
            Handle::TopLeft => (s.x0, s.y0) = (p.x, p.y),
            Handle::Top => s.y0 = p.y,
            Handle::TopRight => (s.x1, s.y0) = (p.x, p.y),
            Handle::Left => s.x0 = p.x,
            Handle::Right => s.x1 = p.x,
            Handle::BottomLeft => (s.x0, s.y1) = (p.x, p.y),
            Handle::Bottom => s.y1 = p.y,
            Handle::BottomRight => (s.x1, s.y1) = (p.x, p.y),
        }
        s
    }
}

#[derive(Clone, Debug)]
enum Drag {
    Selecting { anchor: Point },
    Moving { grab: Point },
    /// `raw` may be inside out while the handle is dragged past the other side
    Resizing { handle: Handle, raw: Sel },
    Drawing { points: Vec<Point>, snap: bool },
}

/// What a click or drag finished
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    Nothing,
    /// An area was chosen by dragging
    Selected,
}

/// Text that is being typed, and has not yet been put on the screenshot
#[derive(Clone, Debug, PartialEq)]
pub struct Typing {
    pub at: Point,
    pub text: String,
}

pub struct Editor {
    size: (f32, f32),
    pub selection: Option<Sel>,
    pub tool: Tool,
    pub color: Color,
    pub thickness: u32,
    pub curved_arrows: bool,
    pub text_style: TextStyle,
    pub typing: Option<Typing>,
    pub doc: Document,
    /// Changes whenever what is drawn does
    pub rev: u64,
    drag: Option<Drag>,
}

pub const MAX_THICKNESS: u32 = 60;

impl Editor {
    pub fn new(width: u32, height: u32, color: Color, thickness: u32) -> Self {
        Editor {
            size: (width as f32, height as f32),
            selection: None,
            tool: Tool::Select,
            color,
            thickness: thickness.clamp(1, MAX_THICKNESS),
            curved_arrows: false,
            text_style: TextStyle::default(),
            typing: None,
            doc: Document::default(),
            rev: 0,
            drag: None,
        }
    }

    fn clamp(&self, p: Point) -> Point {
        Point::new(p.x.clamp(0.0, self.size.0), p.y.clamp(0.0, self.size.1))
    }

    pub fn set_thickness(&mut self, thickness: u32) {
        self.thickness = thickness.clamp(1, MAX_THICKNESS);
    }

    pub fn select_all(&mut self) {
        self.selection = Some(Sel { x0: 0.0, y0: 0.0, x1: self.size.0, y1: self.size.1 });
    }

    pub fn select(&mut self, area: Sel) {
        self.selection = Some(Sel::between(self.clamp(Point::new(area.x0, area.y0)), self.clamp(Point::new(area.x1, area.y1))));
    }

    /// The handle of the area at `p`, if `p` is within `tolerance` of one
    pub fn handle_at(&self, p: Point, tolerance: f32) -> Option<Handle> {
        let s = self.selection?;
        Handle::ALL.into_iter().find(|h| {
            let at = h.at(s);
            (at.x - p.x).abs() <= tolerance && (at.y - p.y).abs() <= tolerance
        })
    }

    /// An edge of the area is being placed, by choosing the area or by resizing it
    pub fn is_placing_edge(&self) -> bool {
        matches!(self.drag, Some(Drag::Selecting { .. } | Drag::Resizing { .. }))
    }

    pub fn is_dragging(&self) -> bool {
        self.drag.is_some()
    }

    pub fn pointer_pressed(&mut self, p: Point, handle_tolerance: f32) {
        let p = self.clamp(p);
        self.drag = None;
        // a click anywhere else ends the text that was being typed
        self.commit_text();
        match (self.tool, self.selection) {
            (Tool::Select, Some(sel)) => {
                self.drag = Some(if let Some(handle) = self.handle_at(p, handle_tolerance) {
                    Drag::Resizing { handle, raw: sel }
                } else if sel.contains(p) {
                    Drag::Moving { grab: Point::new(p.x - sel.x0, p.y - sel.y0) }
                } else {
                    Drag::Selecting { anchor: p }
                });
            }
            // nothing to draw on yet: a drag chooses the area first
            (_, None) => self.drag = Some(Drag::Selecting { anchor: p }),
            (Tool::Text, Some(_)) => self.typing = Some(Typing { at: p, text: String::new() }),
            (Tool::Counter, Some(_)) => {
                if let Some(counter) = self.build(&[p], false) {
                    self.add(counter);
                }
            }
            (_, Some(_)) => self.drag = Some(Drag::Drawing { points: vec![p], snap: false }),
        }
    }

    pub fn pointer_moved(&mut self, p: Point, snap: bool) {
        let p = self.clamp(p);
        let size = self.size;
        let selection = self.selection;
        let mut chosen = None;
        match self.drag.as_mut() {
            Some(Drag::Selecting { anchor }) => chosen = Some(Sel::between(*anchor, p)),
            Some(Drag::Moving { grab }) => {
                if let Some(s) = selection {
                    let (w, h) = (s.width(), s.height());
                    let x0 = (p.x - grab.x).clamp(0.0, size.0 - w);
                    let y0 = (p.y - grab.y).clamp(0.0, size.1 - h);
                    chosen = Some(Sel { x0, y0, x1: x0 + w, y1: y0 + h });
                }
            }
            Some(Drag::Resizing { handle, raw }) => {
                *raw = handle.drag(*raw, p);
                chosen = Some(Sel::between(Point::new(raw.x0, raw.y0), Point::new(raw.x1, raw.y1)));
            }
            Some(Drag::Drawing { points, snap: s }) => {
                *s = snap;
                let far_enough = points.last().is_none_or(|last| (last.x - p.x).hypot(last.y - p.y) >= 1.0);
                if far_enough {
                    points.push(p);
                } else if let Some(last) = points.last_mut() {
                    *last = p;
                }
            }
            None => {}
        }
        if chosen.is_some() {
            self.selection = chosen;
        }
    }

    pub fn pointer_released(&mut self) -> Event {
        let Some(drag) = self.drag.take() else { return Event::Nothing };
        match drag {
            Drag::Selecting { .. } => {
                if self.selection.is_some_and(|s| s.width() < 3.0 || s.height() < 3.0) {
                    self.selection = None;
                    return Event::Nothing;
                }
                Event::Selected
            }
            Drag::Drawing { points, snap } => {
                if let Some(annotation) = self.build(&points, snap) {
                    self.add(annotation);
                }
                Event::Nothing
            }
            Drag::Moving { .. } | Drag::Resizing { .. } => Event::Nothing,
        }
    }

    /// What the drag in progress would draw
    pub fn preview(&self) -> Option<Annotation> {
        match self.drag.as_ref()? {
            Drag::Drawing { points, snap } => self.build(points, *snap),
            _ => None,
        }
    }

    /// Puts the typed text on the screenshot
    pub fn commit_text(&mut self) {
        if let Some(Typing { at, text }) = self.typing.take() {
            let (color, size, style) = (self.color, self.thickness, self.text_style);
            self.add(Annotation::Text { at, text, color, size, style });
        }
    }

    /// Throws the typed text away
    pub fn cancel_text(&mut self) {
        self.typing = None;
    }

    fn add(&mut self, annotation: Annotation) {
        if self.doc.push(annotation) {
            self.rev += 1;
        }
    }

    fn build(&self, points: &[Point], snap: bool) -> Option<Annotation> {
        let (&from, &last) = (points.first()?, points.last()?);
        let (color, size) = (self.color, self.thickness);
        let to = match (snap, self.tool) {
            (true, Tool::Line | Tool::Arrow) => snap_angle(from, last),
            (true, Tool::Rectangle | Tool::Ellipse | Tool::Pixelate | Tool::Invert) => square(from, last),
            _ => last,
        };
        Some(match self.tool {
            Tool::Select | Tool::Text => return None,
            Tool::Pencil => Annotation::Pencil { points: points.to_vec(), color, size },
            Tool::Marker => Annotation::Marker { points: points.to_vec(), color, size },
            Tool::Line => Annotation::Line { from, to, color, size },
            Tool::Arrow => Annotation::Arrow { from, to, color, size, curved: self.curved_arrows },
            Tool::Rectangle => Annotation::Rectangle { from, to, color, size, radius: 0 },
            Tool::Ellipse => Annotation::Ellipse { from, to, color, size },
            Tool::Pixelate => Annotation::Pixelate { from, to, size },
            Tool::Invert => Annotation::Invert { from, to },
            Tool::Counter => Annotation::Counter { at: from, number: self.doc.next_counter(), color, size },
        })
    }

    pub fn undo(&mut self) {
        if self.doc.undo() {
            self.rev += 1;
        }
    }

    pub fn redo(&mut self) {
        if self.doc.redo() {
            self.rev += 1;
        }
    }

    /// Moves the area, keeping it inside the screenshot
    pub fn nudge(&mut self, dx: f32, dy: f32) {
        if let Some(s) = self.selection {
            let x0 = (s.x0 + dx).clamp(0.0, self.size.0 - s.width());
            let y0 = (s.y0 + dy).clamp(0.0, self.size.1 - s.height());
            self.selection = Some(Sel { x0, y0, x1: x0 + s.width(), y1: y0 + s.height() });
        }
    }

    /// Moves the far edges of the area, so that it grows or shrinks
    pub fn resize_by(&mut self, dx: f32, dy: f32) {
        if let Some(s) = self.selection {
            let x1 = (s.x1 + dx).clamp(s.x0 + 1.0, self.size.0);
            let y1 = (s.y1 + dy).clamp(s.y0 + 1.0, self.size.1);
            self.selection = Some(Sel { x1, y1, ..s });
        }
    }
}

/// `to`, turned about `from` to the nearest multiple of 45 degrees
fn snap_angle(from: Point, to: Point) -> Point {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let step = std::f32::consts::FRAC_PI_4;
    let angle = (dy.atan2(dx) / step).round() * step;
    let length = dx.hypot(dy);
    Point::new(from.x + length * angle.cos(), from.y + length * angle.sin())
}

/// `to`, moved so that the box from `from` is a square
fn square(from: Point, to: Point) -> Point {
    let side = (to.x - from.x).abs().max((to.y - from.y).abs());
    Point::new(from.x + side.copysign(to.x - from.x), from.y + side.copysign(to.y - from.y))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn editor() -> Editor {
        Editor::new(200, 100, [255, 0, 0], 3)
    }

    fn drag(e: &mut Editor, from: (f32, f32), to: (f32, f32)) -> Event {
        e.pointer_pressed(Point::new(from.0, from.1), 6.0);
        e.pointer_moved(Point::new(to.0, to.1), false);
        e.pointer_released()
    }

    fn selected() -> Editor {
        let mut e = editor();
        assert_eq!(drag(&mut e, (20.0, 20.0), (120.0, 70.0)), Event::Selected);
        e
    }

    #[test]
    fn placing_an_edge_is_known_while_choosing_and_resizing_only() {
        let mut e = Editor::new(200, 100, [255, 0, 0], 3);
        assert!(!e.is_placing_edge());
        e.pointer_pressed(Point::new(10.0, 10.0), 4.0);
        e.pointer_moved(Point::new(100.0, 80.0), false);
        assert!(e.is_placing_edge(), "choosing the area");
        e.pointer_released();
        assert!(!e.is_placing_edge());
        e.tool = Tool::Pencil;
        e.pointer_pressed(Point::new(40.0, 40.0), 4.0);
        e.pointer_moved(Point::new(50.0, 50.0), false);
        assert!(!e.is_placing_edge(), "drawing is not placing an edge");
    }

    #[test]
    fn dragging_chooses_an_area() {
        let e = selected();
        assert_eq!(e.selection, Some(Sel { x0: 20.0, y0: 20.0, x1: 120.0, y1: 70.0 }));
        assert_eq!(e.selection.unwrap().rect(), Rect { x: 20, y: 20, w: 100, h: 50 });
    }

    #[test]
    fn dragging_backwards_and_off_the_screen_still_works() {
        let mut e = editor();
        drag(&mut e, (150.0, 80.0), (-50.0, 500.0));
        assert_eq!(e.selection, Some(Sel { x0: 0.0, y0: 80.0, x1: 150.0, y1: 100.0 }));
    }

    #[test]
    fn a_click_chooses_nothing() {
        let mut e = editor();
        assert_eq!(drag(&mut e, (10.0, 10.0), (11.0, 11.0)), Event::Nothing);
        assert_eq!(e.selection, None);
    }

    #[test]
    fn the_area_moves_and_stays_inside() {
        let mut e = selected();
        drag(&mut e, (50.0, 40.0), (60.0, 45.0));
        assert_eq!(e.selection.unwrap().x0, 30.0);
        drag(&mut e, (60.0, 45.0), (900.0, 900.0));
        let s = e.selection.unwrap();
        assert_eq!((s.x1, s.y1), (200.0, 100.0), "stopped at the edge");
        assert_eq!((s.width(), s.height()), (100.0, 50.0), "and kept its size");
    }

    #[test]
    fn handles_resize_and_flip() {
        let mut e = selected();
        assert_eq!(e.handle_at(Point::new(121.0, 71.0), 4.0), Some(Handle::BottomRight));
        assert_eq!(e.handle_at(Point::new(70.0, 20.0), 4.0), Some(Handle::Top));
        drag(&mut e, (120.0, 70.0), (150.0, 90.0));
        assert_eq!(e.selection, Some(Sel { x0: 20.0, y0: 20.0, x1: 150.0, y1: 90.0 }));
        // dragged past the opposite side
        e.pointer_pressed(Point::new(150.0, 90.0), 6.0);
        e.pointer_moved(Point::new(5.0, 10.0), false);
        assert_eq!(e.selection, Some(Sel { x0: 5.0, y0: 10.0, x1: 20.0, y1: 20.0 }));
        e.pointer_moved(Point::new(60.0, 60.0), false);
        assert_eq!(e.selection, Some(Sel { x0: 20.0, y0: 20.0, x1: 60.0, y1: 60.0 }), "it flips back");
    }

    #[test]
    fn draws_with_a_tool() {
        let mut e = selected();
        e.tool = Tool::Arrow;
        drag(&mut e, (30.0, 30.0), (90.0, 60.0));
        assert!(matches!(e.doc.annotations(), [Annotation::Arrow { .. }]));
        assert_eq!(e.rev, 1);
        e.undo();
        assert!(e.doc.annotations().is_empty());
        assert_eq!(e.rev, 2);
        e.redo();
        assert_eq!(e.doc.annotations().len(), 1);
    }

    #[test]
    fn a_tool_without_an_area_chooses_one_first() {
        let mut e = editor();
        e.tool = Tool::Pencil;
        assert_eq!(drag(&mut e, (10.0, 10.0), (80.0, 60.0)), Event::Selected);
        assert!(e.doc.annotations().is_empty());
    }

    #[test]
    fn counters_number_themselves() {
        let mut e = selected();
        e.tool = Tool::Counter;
        e.pointer_pressed(Point::new(40.0, 40.0), 6.0);
        e.pointer_pressed(Point::new(60.0, 40.0), 6.0);
        assert!(matches!(e.doc.annotations(), [Annotation::Counter { number: 1, .. }, Annotation::Counter { number: 2, .. }]));
        e.undo();
        e.pointer_pressed(Point::new(80.0, 40.0), 6.0);
        assert!(matches!(e.doc.annotations().last(), Some(Annotation::Counter { number: 2, .. })));
    }

    #[test]
    fn a_stroke_without_length_is_dropped() {
        let mut e = selected();
        e.tool = Tool::Line;
        drag(&mut e, (40.0, 40.0), (40.0, 40.0));
        assert!(e.doc.annotations().is_empty());
        assert_eq!(e.rev, 0);
    }

    #[test]
    fn previews_what_is_being_drawn() {
        let mut e = selected();
        e.tool = Tool::Rectangle;
        assert!(e.preview().is_none());
        e.pointer_pressed(Point::new(30.0, 30.0), 6.0);
        e.pointer_moved(Point::new(50.0, 45.0), false);
        assert!(matches!(e.preview(), Some(Annotation::Rectangle { .. })));
        e.pointer_released();
        assert!(e.preview().is_none());
    }

    #[test]
    fn snapping_straightens_lines_and_squares_boxes() {
        let to = snap_angle(Point::new(0.0, 0.0), Point::new(100.0, 10.0));
        assert!(to.y.abs() < 1e-3 && (to.x - 100.499).abs() < 0.01, "{to:?}");
        let diagonal = snap_angle(Point::new(0.0, 0.0), Point::new(50.0, 60.0));
        assert!((diagonal.x - diagonal.y).abs() < 1e-3);
        assert_eq!(square(Point::new(10.0, 10.0), Point::new(40.0, 25.0)), Point::new(40.0, 40.0));
        assert_eq!(square(Point::new(10.0, 10.0), Point::new(0.0, 25.0)), Point::new(-5.0, 25.0));
    }

    #[test]
    fn keys_move_and_resize_the_area() {
        let mut e = selected();
        e.nudge(-1000.0, 0.0);
        assert_eq!(e.selection.unwrap().x0, 0.0);
        e.resize_by(10.0, -1000.0);
        let s = e.selection.unwrap();
        assert_eq!((s.x1, s.y1), (110.0, s.y0 + 1.0), "never smaller than a pixel");
        e.select_all();
        assert_eq!(e.selection.unwrap().rect(), Rect { x: 0, y: 0, w: 200, h: 100 });
    }

    #[test]
    fn typed_text_is_kept_when_the_user_clicks_away() {
        let mut e = selected();
        e.tool = Tool::Text;
        e.pointer_pressed(Point::new(40.0, 40.0), 6.0);
        assert!(e.typing.is_some());
        e.typing.as_mut().unwrap().text = "hello".into();
        e.pointer_pressed(Point::new(90.0, 60.0), 6.0);
        assert!(matches!(e.doc.annotations(), [Annotation::Text { text, .. }] if text == "hello"));
        assert_eq!(e.typing.as_ref().map(|t| t.at), Some(Point::new(90.0, 60.0)), "a new box opens where the click was");
        // nothing typed in it, so nothing is kept
        e.commit_text();
        assert_eq!(e.doc.annotations().len(), 1);
    }

    #[test]
    fn typed_text_can_be_thrown_away() {
        let mut e = selected();
        e.tool = Tool::Text;
        e.pointer_pressed(Point::new(40.0, 40.0), 6.0);
        e.typing.as_mut().unwrap().text = "oops".into();
        e.cancel_text();
        e.commit_text();
        assert!(e.doc.annotations().is_empty());
    }

    #[test]
    fn thickness_stays_in_range() {
        let mut e = editor();
        e.set_thickness(0);
        assert_eq!(e.thickness, 1);
        e.set_thickness(1000);
        assert_eq!(e.thickness, MAX_THICKNESS);
    }
}
