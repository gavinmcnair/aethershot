//! What the user has drawn on a screenshot: plain data, kept apart from how it is shown.

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Point { x, y }
    }
}

pub type Color = [u8; 3];

/// `#RGB` or `#RRGGBB`
pub fn parse_color(text: &str) -> Option<Color> {
    let hex = text.trim().strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    let digit = |s: &str| u8::from_str_radix(s, 16).ok();
    match hex.len() {
        3 => {
            let each = |i: usize| digit(&hex[i..=i]).map(|d| d * 17);
            Some([each(0)?, each(1)?, each(2)?])
        }
        6 => Some([digit(&hex[0..2])?, digit(&hex[2..4])?, digit(&hex[4..6])?]),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TextStyle {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub align: Align,
}

/// One thing drawn on the screenshot. `size` is the thickness of the stroke, or for the others
/// the step on a scale that each tool turns into pixels.
#[derive(Clone, Debug, PartialEq)]
pub enum Annotation {
    Pencil { points: Vec<Point>, color: Color, size: u32 },
    Line { from: Point, to: Point, color: Color, size: u32 },
    Arrow { from: Point, to: Point, color: Color, size: u32, curved: bool },
    Rectangle { from: Point, to: Point, color: Color, size: u32, radius: u32 },
    Ellipse { from: Point, to: Point, color: Color, size: u32 },
    /// A highlighter stroke
    Marker { points: Vec<Point>, color: Color, size: u32 },
    Pixelate { from: Point, to: Point, size: u32 },
    Invert { from: Point, to: Point },
    Counter { at: Point, number: u32, color: Color, size: u32 },
    Text { at: Point, text: String, color: Color, size: u32, style: TextStyle },
}

impl Annotation {
    /// Whether there is anything to draw. Clicks that did not become a shape are not kept.
    pub fn is_valid(&self) -> bool {
        match self {
            Annotation::Pencil { points, .. } | Annotation::Marker { points, .. } => points.len() >= 2,
            Annotation::Line { from, to, .. }
            | Annotation::Arrow { from, to, .. }
            | Annotation::Rectangle { from, to, .. }
            | Annotation::Ellipse { from, to, .. }
            | Annotation::Pixelate { from, to, .. }
            | Annotation::Invert { from, to } => from != to,
            Annotation::Counter { .. } => true,
            Annotation::Text { text, .. } => !text.trim().is_empty(),
        }
    }
}

/// The annotations of one screenshot, with what can be undone and redone
#[derive(Clone, Debug, Default)]
pub struct Document {
    done: Vec<Annotation>,
    undone: Vec<Annotation>,
}

impl Document {
    /// Adds an annotation, and forgets what could have been redone. Returns whether it was kept.
    pub fn push(&mut self, annotation: Annotation) -> bool {
        if !annotation.is_valid() {
            return false;
        }
        self.undone.clear();
        self.done.push(annotation);
        true
    }

    pub fn undo(&mut self) -> bool {
        match self.done.pop() {
            Some(annotation) => {
                self.undone.push(annotation);
                true
            }
            None => false,
        }
    }

    pub fn redo(&mut self) -> bool {
        match self.undone.pop() {
            Some(annotation) => {
                self.done.push(annotation);
                true
            }
            None => false,
        }
    }

    /// Takes out the annotation at `index`. This cannot be undone.
    pub fn remove(&mut self, index: usize) -> Option<Annotation> {
        (index < self.done.len()).then(|| self.done.remove(index))
    }

    pub fn annotations(&self) -> &[Annotation] {
        &self.done
    }

    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }

    /// The number for the next counter: one more than the counters now on the screenshot, so
    /// that undoing one gives its number back
    pub fn next_counter(&self) -> u32 {
        self.done.iter().filter(|a| matches!(a, Annotation::Counter { .. })).count() as u32 + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(x: f32) -> Annotation {
        Annotation::Line { from: Point::new(0.0, 0.0), to: Point::new(x, 5.0), color: [1, 2, 3], size: 3 }
    }

    fn counter(document: &Document) -> Annotation {
        Annotation::Counter { at: Point::new(1.0, 1.0), number: document.next_counter(), color: [0; 3], size: 1 }
    }

    #[test]
    fn reads_colours() {
        assert_eq!(parse_color("#E879F9"), Some([0xE8, 0x79, 0xF9]));
        assert_eq!(parse_color("#fa0"), Some([0xFF, 0xAA, 0x00]));
        for bad in ["E879F9", "#12", "#GGGGGG", "#12345678", "", "#é1"] {
            assert_eq!(parse_color(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn undoes_and_redoes() {
        let mut document = Document::default();
        assert!(!document.undo() && !document.redo());
        document.push(line(1.0));
        document.push(line(2.0));
        assert!(document.undo());
        assert_eq!(document.annotations(), [line(1.0)]);
        assert!(document.can_redo());
        assert!(document.redo());
        assert_eq!(document.annotations().len(), 2);
    }

    #[test]
    fn a_new_annotation_ends_redo() {
        let mut document = Document::default();
        document.push(line(1.0));
        document.undo();
        document.push(line(2.0));
        assert!(!document.can_redo());
    }

    #[test]
    fn drops_empty_annotations() {
        let mut document = Document::default();
        let point = Point::new(3.0, 3.0);
        assert!(!document.push(Annotation::Line { from: point, to: point, color: [0; 3], size: 1 }));
        assert!(!document.push(Annotation::Pencil { points: vec![point], color: [0; 3], size: 1 }));
        assert!(!document.push(Annotation::Text {
            at: point,
            text: "  ".into(),
            color: [0; 3],
            size: 1,
            style: TextStyle::default()
        }));
        assert!(document.annotations().is_empty());
    }

    #[test]
    fn counters_follow_undo() {
        let mut document = Document::default();
        assert_eq!(document.next_counter(), 1);
        let first = counter(&document);
        document.push(first);
        let second = counter(&document);
        document.push(second);
        assert_eq!(document.next_counter(), 3);
        document.undo();
        assert_eq!(document.next_counter(), 2);
    }

    #[test]
    fn removes_by_position() {
        let mut document = Document::default();
        document.push(line(1.0));
        document.push(line(2.0));
        assert_eq!(document.remove(0), Some(line(1.0)));
        assert_eq!(document.remove(5), None);
        assert_eq!(document.annotations(), [line(2.0)]);
    }
}
