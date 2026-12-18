//! The magnifier: the pixels around the pointer, enlarged, with the colour of the one in the
//! middle. It helps to place the edge of an area exactly, and it is how a colour is picked from
//! the screenshot.

use eframe::egui::{self, Color32, CornerRadius, Pos2, Stroke, StrokeKind, Vec2, vec2};
use tiny_skia::Pixmap;

use super::style::Palette;
use crate::model::Color;

/// How many pixels the magnifier shows across (odd, so that one is in the middle)
pub const SPAN: i32 = 11;
/// How large each of them is drawn
const CELL: f32 = 12.0;
/// The gap between the pointer and the magnifier
const GAP: f32 = 22.0;

/// The colour of a pixel of the screenshot; `None` outside it
pub fn pixel(image: &Pixmap, x: i32, y: i32) -> Option<Color> {
    if x < 0 || y < 0 || x >= image.width() as i32 || y >= image.height() as i32 {
        return None;
    }
    let p = image.pixels()[y as usize * image.width() as usize + x as usize];
    // the screenshot is opaque, so there is nothing to undo
    Some([p.red(), p.green(), p.blue()])
}

pub fn hex(color: Color) -> String {
    format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2])
}

/// Where the magnifier goes: beside the pointer, on the side that has room, and always inside
/// `bounds`
pub fn place(pointer: Pos2, size: Vec2, bounds: egui::Rect) -> egui::Rect {
    let mut min = pointer + vec2(GAP, GAP);
    if min.x + size.x > bounds.max.x {
        min.x = pointer.x - GAP - size.x;
    }
    if min.y + size.y > bounds.max.y {
        min.y = pointer.y - GAP - size.y;
    }
    min.x = min.x.clamp(bounds.min.x, (bounds.max.x - size.x).max(bounds.min.x));
    min.y = min.y.clamp(bounds.min.y, (bounds.max.y - size.y).max(bounds.min.y));
    egui::Rect::from_min_size(min, size)
}

/// Draws the magnifier for the pixel (`x`, `y`)
pub fn paint(painter: &egui::Painter, pointer: Pos2, bounds: egui::Rect, image: &Pixmap, (x, y): (i32, i32), picking: bool, p: &Palette) {
    let side = SPAN as f32 * CELL;
    let label = match pixel(image, x, y) {
        Some(color) => format!("{}  {x},{y}", hex(color)),
        None => format!("{x},{y}"),
    };
    let text = painter.layout_no_wrap(label, egui::FontId::monospace(12.0), p.text);
    let hint = picking.then(|| painter.layout_no_wrap("Click to use this colour".into(), egui::FontId::proportional(11.5), p.muted));
    let below = text.size().y + hint.as_ref().map_or(0.0, |h| h.size().y + 2.0) + 8.0;
    let size = vec2(side.max(text.size().x + 12.0), side + below);
    let frame = place(pointer, size, bounds);

    painter.rect_filled(frame, CornerRadius::same(8), p.surface);
    painter.rect_stroke(frame, CornerRadius::same(8), Stroke::new(1.0, p.line), StrokeKind::Inside);
    let grid = egui::Rect::from_min_size(frame.min + vec2((size.x - side) / 2.0, 0.0), Vec2::splat(side));
    let clip = painter.with_clip_rect(grid);
    for row in 0..SPAN {
        for column in 0..SPAN {
            let color = pixel(image, x + column - SPAN / 2, y + row - SPAN / 2).map_or(p.base, |[r, g, b]| Color32::from_rgb(r, g, b));
            let cell = egui::Rect::from_min_size(grid.min + vec2(column as f32, row as f32) * CELL, Vec2::splat(CELL));
            clip.rect_filled(cell, CornerRadius::ZERO, color);
        }
    }
    // the pixel in the middle, outlined twice so that it shows on any colour
    let middle = egui::Rect::from_min_size(grid.min + Vec2::splat((SPAN / 2) as f32 * CELL), Vec2::splat(CELL));
    clip.rect_stroke(middle.expand(1.0), CornerRadius::ZERO, Stroke::new(2.0, Color32::BLACK), StrokeKind::Middle);
    clip.rect_stroke(middle, CornerRadius::ZERO, Stroke::new(1.0, Color32::WHITE), StrokeKind::Middle);

    let mut at = Pos2::new(frame.min.x + (size.x - text.size().x) / 2.0, grid.max.y + 4.0);
    // a swatch of the colour, beside its name
    if let Some([r, g, b]) = pixel(image, x, y) {
        let swatch = egui::Rect::from_min_size(Pos2::new(at.x - 18.0, at.y + 1.0), Vec2::splat(text.size().y - 2.0));
        painter.rect_filled(swatch, CornerRadius::same(3), Color32::from_rgb(r, g, b));
        painter.rect_stroke(swatch, CornerRadius::same(3), Stroke::new(1.0, p.line), StrokeKind::Inside);
        at.x += 6.0;
    }
    let height = text.size().y;
    painter.galley(at, text, p.text);
    if let Some(hint) = hint {
        painter.galley(Pos2::new(frame.min.x + (size.x - hint.size().x) / 2.0, at.y + height + 2.0), hint, p.muted);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bounds() -> egui::Rect {
        egui::Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 800.0))
    }

    #[test]
    fn reads_pixels_and_refuses_outside() {
        let mut image = Pixmap::new(4, 3).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(10, 20, 30, 255));
        assert_eq!(pixel(&image, 3, 2), Some([10, 20, 30]));
        assert_eq!(pixel(&image, 4, 0), None);
        assert_eq!(pixel(&image, 0, 3), None);
        assert_eq!(pixel(&image, -1, 0), None);
    }

    #[test]
    fn colours_are_written_as_in_the_settings() {
        assert_eq!(hex([232, 121, 249]), "#E879F9");
        assert_eq!(crate::model::parse_color(&hex([1, 2, 3])), Some([1, 2, 3]));
    }

    #[test]
    fn sits_below_and_right_of_the_pointer_when_there_is_room() {
        let r = place(Pos2::new(100.0, 100.0), vec2(150.0, 170.0), bounds());
        assert_eq!(r.min, Pos2::new(100.0 + GAP, 100.0 + GAP));
    }

    #[test]
    fn moves_to_the_other_side_at_the_edges_and_stays_inside() {
        let size = vec2(150.0, 170.0);
        let corner = place(Pos2::new(990.0, 790.0), size, bounds());
        assert!(corner.max.x < 990.0 && corner.max.y < 790.0, "left of and above the pointer: {corner:?}");
        for pointer in [Pos2::new(0.0, 0.0), Pos2::new(1000.0, 0.0), Pos2::new(0.0, 800.0), Pos2::new(500.0, 790.0)] {
            let r = place(pointer, size, bounds());
            assert!(bounds().contains_rect(r), "{pointer:?} gave {r:?}");
        }
    }
}
