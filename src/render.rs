//! Draws annotations onto the pixels of a screenshot. The screen and the saved file both come
//! from here, so that they are the same.
//!

use std::sync::Arc;

use tiny_skia::{BlendMode, FillRule, LineCap, LineJoin, Paint, Path, PathBuilder, Pixmap, PremultipliedColorU8, Stroke, Transform};

use crate::model::{Annotation, Color, Point};
use crate::text::{self, Fonts};

#[derive(Clone)]
pub struct Options {
    /// Pixelate from the edges of the area only (see `Config::secure_pixelate`)
    pub secure_pixelate: bool,
    pub fonts: Arc<Fonts>,
}

impl Default for Options {
    fn default() -> Self {
        Options { secure_pixelate: true, fonts: Arc::new(Fonts::bundled()) }
    }
}

/// Draws the annotations in order. Each sees what the ones before it drew, so that pixelating
/// over an earlier arrow hides the arrow too.
pub fn draw_all(target: &mut Pixmap, annotations: &[Annotation], options: &Options) {
    for annotation in annotations {
        draw(target, annotation, options);
    }
}

pub fn draw(target: &mut Pixmap, annotation: &Annotation, options: &Options) {
    match annotation {
        Annotation::Pencil { points, color, size } => stroke_polyline(target, points, *color, 255, *size as f32, BlendMode::SourceOver),
        Annotation::Marker { points, color, size } => {
            // multiplied, so that the text under the highlight stays dark
            stroke_polyline(target, points, *color, 89, (*size * 3) as f32, BlendMode::Multiply)
        }
        Annotation::Line { from, to, color, size } => stroke_polyline(target, &[*from, *to], *color, 255, *size as f32, BlendMode::SourceOver),
        Annotation::Arrow { from, to, color, size, curved } => arrow(target, *from, *to, *color, *size, *curved),
        Annotation::Rectangle { from, to, color, size, radius } => {
            let (l, t, r, b) = bounds(*from, *to);
            if let Some(path) = rounded_rect(l, t, r, b, *radius as f32) {
                stroke_path(target, &path, *color, *size as f32);
            }
        }
        Annotation::Ellipse { from, to, color, size } => {
            let (l, t, r, b) = bounds(*from, *to);
            if let Some(path) = tiny_skia::Rect::from_ltrb(l, t, r, b).and_then(PathBuilder::from_oval) {
                stroke_path(target, &path, *color, *size as f32);
            }
        }
        Annotation::Pixelate { from, to, size } => {
            if let Some(area) = Area::of(target, *from, *to) {
                pixelate(target, area, *size, options.secure_pixelate);
            }
        }
        Annotation::Invert { from, to } => {
            if let Some(area) = Area::of(target, *from, *to) {
                invert(target, area);
            }
        }
        Annotation::Counter { at, number, color, size } => {
            let radius = counter_radius(*size);
            if let Some(path) = tiny_skia::Rect::from_ltrb(at.x - radius, at.y - radius, at.x + radius, at.y + radius).and_then(PathBuilder::from_oval) {
                target.fill_path(&path, &paint(*color, 255, BlendMode::SourceOver), FillRule::Winding, Transform::identity(), None);
            }
            let label = number.to_string();
            let mut px = radius * 1.15;
            // a long number is made smaller to stay inside the circle
            while px > 6.0 && text::measure(&options.fonts, &label, px, true, false).0 > radius * 1.6 {
                px -= 1.0;
            }
            text::draw_centred(target, &options.fonts, *at, &label, px, readable_on(*color));
        }
        Annotation::Text { at, text, color, size, style } => text::draw(target, &options.fonts, *at, text, *color, *size, style),
    }
}

/// The radius of a counter's circle, in pixels
pub fn counter_radius(size: u32) -> f32 {
    10.0 + 2.0 * size as f32
}

/// White or black, whichever shows better on `color`
fn readable_on(color: Color) -> Color {
    let luminance = 0.299 * f32::from(color[0]) + 0.587 * f32::from(color[1]) + 0.114 * f32::from(color[2]);
    if luminance > 150.0 { [0, 0, 0] } else { [255, 255, 255] }
}

fn paint(color: Color, alpha: u8, blend_mode: BlendMode) -> Paint<'static> {
    let mut paint = Paint::default();
    paint.set_color_rgba8(color[0], color[1], color[2], alpha);
    paint.anti_alias = true;
    paint.blend_mode = blend_mode;
    paint
}

fn round_stroke(width: f32) -> Stroke {
    Stroke { width: width.max(1.0), line_cap: LineCap::Round, line_join: LineJoin::Round, ..Stroke::default() }
}

fn stroke_path(target: &mut Pixmap, path: &Path, color: Color, width: f32) {
    target.stroke_path(path, &paint(color, 255, BlendMode::SourceOver), &round_stroke(width), Transform::identity(), None);
}

fn stroke_polyline(target: &mut Pixmap, points: &[Point], color: Color, alpha: u8, width: f32, blend_mode: BlendMode) {
    let Some((first, rest)) = points.split_first() else { return };
    let mut builder = PathBuilder::new();
    builder.move_to(first.x, first.y);
    for point in rest {
        builder.line_to(point.x, point.y);
    }
    if let Some(path) = builder.finish() {
        target.stroke_path(&path, &paint(color, alpha, blend_mode), &round_stroke(width), Transform::identity(), None);
    }
}

fn bounds(a: Point, b: Point) -> (f32, f32, f32, f32) {
    (a.x.min(b.x), a.y.min(b.y), a.x.max(b.x), a.y.max(b.y))
}

fn rounded_rect(l: f32, t: f32, r: f32, b: f32, radius: f32) -> Option<Path> {
    let radius = radius.min((r - l) / 2.0).min((b - t) / 2.0).max(0.0);
    if radius < 0.5 {
        return PathBuilder::from_rect(tiny_skia::Rect::from_ltrb(l, t, r, b)?).into();
    }
    let mut p = PathBuilder::new();
    p.move_to(l + radius, t);
    p.line_to(r - radius, t);
    p.quad_to(r, t, r, t + radius);
    p.line_to(r, b - radius);
    p.quad_to(r, b, r - radius, b);
    p.line_to(l + radius, b);
    p.quad_to(l, b, l, b - radius);
    p.line_to(l, t + radius);
    p.quad_to(l, t, l + radius, t);
    p.close();
    p.finish()
}

/// The parts of an arrow: where the shaft ends, and the corners of the head, tip first
pub fn arrow_parts(from: Point, to: Point, size: u32, curved: bool) -> Option<(Point, [Point; 3], Point)> {
    let (dx, dy) = (to.x - from.x, to.y - from.y);
    let length = dx.hypot(dy);
    if length < 1.0 {
        return None;
    }
    let (ux, uy) = (dx / length, dy / length);
    let size = size as f32;
    let head_length = (14.0 + 3.0 * size).min(length);
    let half_width = 5.0 + 1.5 * size;
    let base = Point::new(to.x - ux * head_length, to.y - uy * head_length);
    let left = Point::new(base.x - uy * half_width, base.y + ux * half_width);
    let right = Point::new(base.x + uy * half_width, base.y - ux * half_width);
    // a curved head has a hollow back, so the shaft reaches into it
    let notch_depth = if curved { (head_length * 0.35).min(half_width) } else { 0.0 };
    let notch = Point::new(base.x + ux * notch_depth, base.y + uy * notch_depth);
    Some((notch, [to, left, right], base))
}

fn arrow(target: &mut Pixmap, from: Point, to: Point, color: Color, size: u32, curved: bool) {
    let Some((shaft_end, [tip, left, right], base)) = arrow_parts(from, to, size, curved) else { return };
    stroke_polyline(target, &[from, shaft_end], color, 255, size as f32, BlendMode::SourceOver);
    let mut head = PathBuilder::new();
    head.move_to(tip.x, tip.y);
    head.line_to(left.x, left.y);
    if curved {
        head.quad_to(base.x + (left.x - base.x) * 0.25, base.y + (left.y - base.y) * 0.25, shaft_end.x, shaft_end.y);
        head.quad_to(base.x + (right.x - base.x) * 0.25, base.y + (right.y - base.y) * 0.25, right.x, right.y);
    } else {
        head.line_to(right.x, right.y);
    }
    head.close();
    if let Some(path) = head.finish() {
        target.fill_path(&path, &paint(color, 255, BlendMode::SourceOver), FillRule::Winding, Transform::identity(), None);
    }
}

/// A rectangle of whole pixels inside the image
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Area {
    x0: usize,
    y0: usize,
    x1: usize,
    y1: usize,
}

impl Area {
    fn of(image: &Pixmap, from: Point, to: Point) -> Option<Area> {
        let (l, t, r, b) = bounds(from, to);
        let clamp = |v: f32, max: u32| v.round().clamp(0.0, max as f32) as usize;
        let area = Area { x0: clamp(l, image.width()), y0: clamp(t, image.height()), x1: clamp(r, image.width()), y1: clamp(b, image.height()) };
        (area.x1 > area.x0 && area.y1 > area.y0).then_some(area)
    }
}

fn rgb_at(image: &Pixmap, x: usize, y: usize) -> [u8; 3] {
    let pixel = image.pixels()[y * image.width() as usize + x];
    [pixel.red(), pixel.green(), pixel.blue()]
}

fn put(image: &mut Pixmap, x: usize, y: usize, [r, g, b]: [u8; 3]) {
    let width = image.width() as usize;
    image.pixels_mut()[y * width + x] = PremultipliedColorU8::from_rgba(r, g, b, 255).expect("opaque colours are valid");
}

fn invert(image: &mut Pixmap, area: Area) {
    let width = image.width() as usize;
    for y in area.y0..area.y1 {
        for x in area.x0..area.x1 {
            let pixel = image.pixels()[y * width + x];
            let a = pixel.alpha();
            // for premultiplied colour, the inverse of c is a - c
            image.pixels_mut()[y * width + x] =
                PremultipliedColorU8::from_rgba(a - pixel.red(), a - pixel.green(), a - pixel.blue(), a).expect("a - c <= a");
        }
    }
}

/// A number that varies with the position, and that is the same every time
fn scatter(x: usize, y: usize, salt: u32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA6B) ^ salt.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^ (h >> 12)
}

fn pixelate(image: &mut Pixmap, area: Area, size: u32, secure: bool) {
    let block = (4 + 3 * size.max(1)) as usize;
    let (width, height) = (image.width() as usize, image.height() as usize);
    let mut y = area.y0;
    while y < area.y1 {
        let y_end = (y + block).min(area.y1);
        let mut x = area.x0;
        while x < area.x1 {
            let x_end = (x + block).min(area.x1);
            let color = if secure {
                fringe_color(image, area, (x + x_end) / 2, (y + y_end) / 2, block, (width, height))
            } else {
                average(image, x, y, x_end, y_end)
            };
            for py in y..y_end {
                for px in x..x_end {
                    put(image, px, py, color);
                }
            }
            x = x_end;
        }
        y = y_end;
    }
}

fn average(image: &Pixmap, x0: usize, y0: usize, x1: usize, y1: usize) -> [u8; 3] {
    let mut sum = [0u32; 3];
    for y in y0..y1 {
        for x in x0..x1 {
            let c = rgb_at(image, x, y);
            for i in 0..3 {
                sum[i] += u32::from(c[i]);
            }
        }
    }
    let n = ((x1 - x0) * (y1 - y0)) as u32;
    [(sum[0] / n) as u8, (sum[1] / n) as u8, (sum[2] / n) as u8]
}

/// The colour of a block, made only from the pixels just outside the area. Pixelating the
/// inside would leave enough of it to be worked back; this leaves none of it.
fn fringe_color(image: &Pixmap, area: Area, cx: usize, cy: usize, block: usize, (width, height): (usize, usize)) -> [u8; 3] {
    // Where the nearest pixel outside is on each side, and how far the block is from it. The
    // spot moves along the edge a little, so that the blocks do not form stripes.
    let along = |centre: usize, side: u32| {
        let spread = 2 * block + 1;
        (centre + scatter(cx, cy, side) as usize % spread).saturating_sub(block)
    };
    let mut samples: Vec<([u8; 3], f32)> = Vec::with_capacity(4);
    if area.y0 > 0 {
        let x = along(cx, 0).min(width - 1);
        samples.push((rgb_at(image, x, area.y0 - 1), (cy - area.y0) as f32));
    }
    if area.y1 < height {
        let x = along(cx, 1).min(width - 1);
        samples.push((rgb_at(image, x, area.y1), (area.y1 - cy) as f32));
    }
    if area.x0 > 0 {
        let y = along(cy, 2).min(height - 1);
        samples.push((rgb_at(image, area.x0 - 1, y), (cx - area.x0) as f32));
    }
    if area.x1 < width {
        let y = along(cy, 3).min(height - 1);
        samples.push((rgb_at(image, area.x1, y), (area.x1 - cx) as f32));
    }
    if samples.is_empty() {
        // the area is the whole image: there is no outside to take colours from
        return [128, 128, 128];
    }
    let weights: Vec<f32> = samples.iter().map(|(_, distance)| 1.0 / (distance + block as f32)).collect();
    let total: f32 = weights.iter().sum();
    let noise = (scatter(cx, cy, 4) % 13) as f32 - 6.0;
    let mut color = [0u8; 3];
    for i in 0..3 {
        let mixed: f32 = samples.iter().zip(&weights).map(|((c, _), w)| f32::from(c[i]) * w).sum::<f32>() / total;
        color[i] = (mixed + noise).round().clamp(0.0, 255.0) as u8;
    }
    color
}

#[cfg(test)]
mod tests {
    use super::*;

    fn filled(w: u32, h: u32, color: [u8; 3]) -> Pixmap {
        let mut pixmap = Pixmap::new(w, h).unwrap();
        for y in 0..h as usize {
            for x in 0..w as usize {
                put(&mut pixmap, x, y, color);
            }
        }
        pixmap
    }

    fn at(image: &Pixmap, x: usize, y: usize) -> [u8; 3] {
        rgb_at(image, x, y)
    }

    #[test]
    fn inverts_inside_only() {
        let mut image = filled(10, 10, [10, 20, 30]);
        draw(&mut image, &Annotation::Invert { from: Point::new(2.0, 2.0), to: Point::new(5.0, 5.0) }, &Options::default());
        assert_eq!(at(&image, 3, 3), [245, 235, 225]);
        assert_eq!(at(&image, 1, 1), [10, 20, 30]);
        assert_eq!(at(&image, 5, 5), [10, 20, 30], "the far edge is outside");
    }

    #[test]
    fn marker_keeps_dark_things_dark() {
        let mut white = filled(40, 20, [255, 255, 255]);
        let mut black = filled(40, 20, [0, 0, 0]);
        let stroke = Annotation::Marker { points: vec![Point::new(2.0, 10.0), Point::new(38.0, 10.0)], color: [255, 255, 0], size: 4 };
        draw(&mut white, &stroke, &Options::default());
        draw(&mut black, &stroke, &Options::default());
        let lit = at(&white, 20, 10);
        assert!(lit[2] < 255 && lit[0] > 200, "white turns yellowish: {lit:?}");
        assert_eq!(at(&black, 20, 10), [0, 0, 0], "multiplying keeps black");
        assert_eq!(at(&white, 20, 0), [255, 255, 255], "away from the stroke nothing changes");
    }

    #[test]
    fn a_line_is_drawn_in_its_colour() {
        let mut image = filled(30, 30, [0, 0, 0]);
        draw(&mut image, &Annotation::Line { from: Point::new(2.0, 15.0), to: Point::new(28.0, 15.0), color: [255, 0, 0], size: 4 }, &Options::default());
        assert_eq!(at(&image, 15, 15), [255, 0, 0]);
        assert_eq!(at(&image, 15, 25), [0, 0, 0]);
    }

    #[test]
    fn arrows_point_at_their_end() {
        let (shaft_end, [tip, left, right], base) = arrow_parts(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 3, false).unwrap();
        assert_eq!(tip, Point::new(100.0, 0.0));
        assert!((base.x - (100.0 - 23.0)).abs() < 1e-3, "the head is 14 + 3 * size long");
        assert_eq!(shaft_end, base, "a straight head has no notch");
        assert!((left.y + right.y).abs() < 1e-3, "the head is symmetric");
        let curved = arrow_parts(Point::new(0.0, 0.0), Point::new(100.0, 0.0), 3, true).unwrap().0;
        assert!(curved.x > base.x, "the shaft of a curved arrow reaches into the head");
        assert!(arrow_parts(Point::new(1.0, 1.0), Point::new(1.0, 1.0), 3, false).is_none());
        let short = arrow_parts(Point::new(0.0, 0.0), Point::new(5.0, 0.0), 3, false).unwrap();
        assert!(short.2.x >= 0.0, "a short arrow is all head");
    }

    #[test]
    fn rectangles_and_ellipses_draw() {
        let mut image = filled(60, 40, [0, 0, 0]);
        let (from, to) = (Point::new(10.0, 10.0), Point::new(50.0, 30.0));
        draw(&mut image, &Annotation::Rectangle { from, to, color: [0, 255, 0], size: 2, radius: 6 }, &Options::default());
        assert_eq!(at(&image, 30, 10), [0, 255, 0], "the top edge");
        assert_eq!(at(&image, 30, 20), [0, 0, 0], "not filled");
        let mut image = filled(60, 40, [0, 0, 0]);
        draw(&mut image, &Annotation::Ellipse { from, to, color: [0, 0, 255], size: 2 }, &Options::default());
        assert_eq!(at(&image, 30, 10), [0, 0, 255]);
        assert_eq!(at(&image, 11, 11), [0, 0, 0], "the corner of the box is outside the ellipse");
    }

    fn noisy(seed: u32) -> Pixmap {
        let mut image = filled(60, 60, [0, 0, 0]);
        for y in 0..60 {
            for x in 0..60 {
                let v = scatter(x, y, seed);
                put(&mut image, x, y, [v as u8, (v >> 8) as u8, (v >> 16) as u8]);
            }
        }
        image
    }

    #[test]
    fn secure_pixelate_ignores_what_is_inside() {
        let area = Annotation::Pixelate { from: Point::new(20.0, 20.0), to: Point::new(40.0, 40.0), size: 2 };
        let (mut a, mut b) = (noisy(1), noisy(1));
        // the same outside, but something else inside
        for y in 20..40 {
            for x in 20..40 {
                put(&mut b, x, y, [255, 0, 255]);
            }
        }
        draw(&mut a, &area, &Options::default());
        draw(&mut b, &area, &Options::default());
        for y in 20..40 {
            for x in 20..40 {
                assert_eq!(at(&a, x, y), at(&b, x, y), "pixel {x},{y} depends on the inside");
            }
        }
        assert_eq!(at(&a, 19, 30), at(&noisy(1), 19, 30), "outside is untouched");
    }

    #[test]
    fn insecure_pixelate_averages_blocks() {
        let mut image = filled(30, 30, [0, 0, 0]);
        for x in 0..30 {
            for y in 0..30 {
                if x % 2 == 0 {
                    put(&mut image, x, y, [200, 200, 200]);
                }
            }
        }
        draw(&mut image, &Annotation::Pixelate { from: Point::new(0.0, 0.0), to: Point::new(10.0, 10.0), size: 1 }, &Options { secure_pixelate: false, ..Options::default() });
        assert_eq!(at(&image, 0, 0), at(&image, 1, 0), "a block is one colour");
        // a block at size 1 is 7 pixels wide, and 4 of its 7 columns (0, 2, 4, 6) are bright
        assert_eq!(at(&image, 0, 0), [114, 114, 114]);
        assert_eq!(at(&image, 8, 0), at(&image, 9, 0), "the next block is one colour too");
    }

    #[test]
    fn pixelating_the_whole_image_still_hides_it() {
        let mut image = noisy(3);
        draw(&mut image, &Annotation::Pixelate { from: Point::new(0.0, 0.0), to: Point::new(60.0, 60.0), size: 1 }, &Options::default());
        assert_eq!(at(&image, 10, 10), [128, 128, 128]);
    }

    #[test]
    fn counters_show_their_number() {
        let mut image = filled(60, 60, [255, 255, 255]);
        let counter = |number| Annotation::Counter { at: Point::new(30.0, 30.0), number, color: [0, 0, 0], size: 3 };
        draw(&mut image, &counter(7), &Options::default());
        let light = image.pixels().iter().filter(|p| p.red() > 128 && (p.red() as i32 - 255).abs() < 1).count();
        assert!(at(&image, 30, 8) == [0, 0, 0] || at(&image, 30, 14) == [0, 0, 0], "the circle is drawn");
        let inside = (24..37).flat_map(|y| (24..37).map(move |x| (x, y))).filter(|&(x, y)| at(&image, x, y) != [0, 0, 0]).count();
        assert!(inside > 5 && light > 0, "the number is drawn in the contrasting colour");
    }

    #[test]
    fn text_is_drawn() {
        let mut image = filled(120, 40, [0, 0, 0]);
        let text = Annotation::Text { at: Point::new(4.0, 4.0), text: "Hi".into(), color: [255, 255, 0], size: 3, style: crate::model::TextStyle::default() };
        draw(&mut image, &text, &Options::default());
        assert!(image.pixels().iter().any(|p| p.red() > 200 && p.green() > 200 && p.blue() < 60));
    }

    #[test]
    fn annotations_stay_inside_the_image() {
        let mut image = filled(10, 10, [5, 5, 5]);
        draw(&mut image, &Annotation::Invert { from: Point::new(-20.0, -20.0), to: Point::new(30.0, 30.0) }, &Options::default());
        assert_eq!(at(&image, 9, 9), [250, 250, 250]);
        draw(&mut image, &Annotation::Pixelate { from: Point::new(50.0, 50.0), to: Point::new(60.0, 60.0), size: 1 }, &Options::default());
    }
}
