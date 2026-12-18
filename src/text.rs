//! Drawing text onto the pixels of a screenshot.
//!
//! The fonts are the desktop's own, found with fontconfig, so that text looks like the rest
//! of the system. If fontconfig has nothing, the font that comes with egui is used.

use std::process::Command;
use std::sync::Arc;

use ab_glyph::{Font, FontVec, PxScale, ScaleFont, point};
use tiny_skia::{Pixmap, PremultipliedColorU8};

use crate::model::{Align, Color, Point, TextStyle};

/// The font file and the number of the face in it that fontconfig picks for `pattern`
pub fn system_font_file(pattern: &str) -> Option<(Vec<u8>, u32)> {
    let output = Command::new("fc-match").args(["-f", "%{file}\n%{index}", pattern]).output().ok()?;
    let output = String::from_utf8(output.stdout).ok()?;
    let mut lines = output.lines();
    let file = lines.next()?;
    // bitmap and Type 1 fonts cannot be used
    if ![".ttf", ".otf", ".ttc", ".otc"].iter().any(|e| file.to_lowercase().ends_with(e)) {
        return None;
    }
    let index = lines.next().and_then(|i| i.parse().ok()).unwrap_or(0);
    Some((std::fs::read(file).ok()?, index))
}

/// The four faces of the one family that text can be drawn in
#[derive(Default)]
pub struct Fonts {
    regular: Option<Arc<FontVec>>,
    bold: Option<Arc<FontVec>>,
    italic: Option<Arc<FontVec>>,
    bold_italic: Option<Arc<FontVec>>,
}

impl Fonts {
    /// Only the font that comes with the program
    pub fn bundled() -> Fonts {
        Fonts { regular: FontVec::try_from_vec(epaint_default_fonts::UBUNTU_LIGHT.to_vec()).ok().map(Arc::new), ..Fonts::default() }
    }

    /// The desktop's sans-serif font in its four forms. Forms that it does not have are drawn
    /// in the nearest one.
    pub fn system() -> Fonts {
        let load = |pattern: &str| {
            let (bytes, index) = system_font_file(pattern)?;
            FontVec::try_from_vec_and_index(bytes, index).ok().map(Arc::new)
        };
        let fonts = Fonts {
            regular: load("sans-serif"),
            bold: load("sans-serif:weight=bold"),
            italic: load("sans-serif:slant=italic"),
            bold_italic: load("sans-serif:weight=bold:slant=italic"),
        };
        if fonts.regular.is_some() { fonts } else { Fonts::bundled() }
    }

    fn face(&self, bold: bool, italic: bool) -> Option<&FontVec> {
        let wanted = match (bold, italic) {
            (true, true) => &self.bold_italic,
            (true, false) => &self.bold,
            (false, true) => &self.italic,
            (false, false) => &self.regular,
        };
        wanted.as_deref().or(self.regular.as_deref())
    }
}

/// The height in pixels of text at a tool size
pub fn pixels(size: u32) -> f32 {
    8.0 + 4.0 * size as f32
}

struct Line<'a> {
    text: &'a str,
    width: f32,
}

fn width_of<F: Font, S: ScaleFont<F>>(font: &S, text: &str) -> f32 {
    let mut width = 0.0;
    let mut previous = None;
    for c in text.chars() {
        let id = font.glyph_id(c);
        if let Some(p) = previous {
            width += font.kern(p, id);
        }
        width += font.h_advance(id);
        previous = Some(id);
    }
    width
}

/// How much room `text` takes at `px` pixels high, as width and height
pub fn measure(fonts: &Fonts, text: &str, px: f32, bold: bool, italic: bool) -> (f32, f32) {
    let Some(face) = fonts.face(bold, italic) else { return (0.0, 0.0) };
    let scaled = face.as_scaled(PxScale::from(px));
    let lines = text.lines().count().max(1) as f32;
    let width = text.lines().map(|l| width_of(&scaled, l)).fold(0.0, f32::max);
    (width, lines * (scaled.height() + scaled.line_gap()))
}

/// Draws `text` with its top left corner at `at`
pub fn draw(target: &mut Pixmap, fonts: &Fonts, at: Point, text: &str, color: Color, size: u32, style: &TextStyle) {
    let Some(face) = fonts.face(style.bold, style.italic) else { return };
    let px = pixels(size);
    let scaled = face.as_scaled(PxScale::from(px));
    let lines: Vec<Line> = text.lines().map(|text| Line { text, width: width_of(&scaled, text) }).collect();
    let widest = lines.iter().map(|l| l.width).fold(0.0, f32::max);
    let line_height = scaled.height() + scaled.line_gap();
    let rule = (px / 14.0).max(1.0);
    for (n, line) in lines.iter().enumerate() {
        let x = at.x
            + match style.align {
                Align::Left => 0.0,
                Align::Center => (widest - line.width) / 2.0,
                Align::Right => widest - line.width,
            };
        let baseline = at.y + n as f32 * line_height + scaled.ascent();
        draw_line(target, face, px, (x, baseline), line.text, color);
        if style.underline {
            fill_rect(target, x, baseline + scaled.descent().abs() * 0.35, line.width, rule, color);
        }
        if style.strike {
            fill_rect(target, x, baseline - scaled.ascent() * 0.32, line.width, rule, color);
        }
    }
}

/// Draws `text` so that it is centred on `centre`, in bold
pub fn draw_centred(target: &mut Pixmap, fonts: &Fonts, centre: Point, text: &str, px: f32, color: Color) {
    let Some(face) = fonts.face(true, false) else { return };
    let scaled = face.as_scaled(PxScale::from(px));
    let width = width_of(&scaled, text);
    // digits sit on the baseline and rise to about the height of a capital
    let cap = scaled.ascent() * 0.7;
    draw_line(target, face, px, (centre.x - width / 2.0, centre.y + cap / 2.0), text, color);
}

fn draw_line(target: &mut Pixmap, face: &FontVec, px: f32, (x, baseline): (f32, f32), text: &str, color: Color) {
    let scaled = face.as_scaled(PxScale::from(px));
    let (width, height) = (target.width() as i32, target.height() as i32);
    let mut pen = x;
    let mut previous = None;
    for c in text.chars() {
        let id = scaled.glyph_id(c);
        if let Some(p) = previous {
            pen += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(PxScale::from(px), point(pen, baseline));
        pen += scaled.h_advance(id);
        previous = Some(id);
        let Some(outline) = face.outline_glyph(glyph) else { continue };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, coverage| {
            let (px, py) = (bounds.min.x as i32 + gx as i32, bounds.min.y as i32 + gy as i32);
            if px >= 0 && py >= 0 && px < width && py < height {
                blend(target, px as usize, py as usize, color, coverage);
            }
        });
    }
}

/// Mixes `color` into a pixel, `amount` being how much of it
fn blend(target: &mut Pixmap, x: usize, y: usize, color: Color, amount: f32) {
    let width = target.width() as usize;
    let pixel = &mut target.pixels_mut()[y * width + x];
    let mix = |below: u8, above: u8| (f32::from(below) * (1.0 - amount) + f32::from(above) * amount).round() as u8;
    *pixel = PremultipliedColorU8::from_rgba(mix(pixel.red(), color[0]), mix(pixel.green(), color[1]), mix(pixel.blue(), color[2]), 255).expect("opaque");
}

fn fill_rect(target: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, color: Color) {
    let (width, height) = (target.width() as i32, target.height() as i32);
    for py in y.round() as i32..(y + h).round().max(y.round() + 1.0) as i32 {
        for px in x.round() as i32..(x + w).round() as i32 {
            if px >= 0 && py >= 0 && px < width && py < height {
                blend(target, px as usize, py as usize, color, 1.0);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn white(w: u32, h: u32) -> Pixmap {
        let mut p = Pixmap::new(w, h).unwrap();
        p.fill(tiny_skia::Color::WHITE);
        p
    }

    fn dark_pixels(p: &Pixmap) -> usize {
        p.pixels().iter().filter(|px| px.red() < 128).count()
    }

    #[test]
    fn writes_text() {
        let fonts = Fonts::bundled();
        let mut image = white(200, 60);
        draw(&mut image, &fonts, Point::new(5.0, 5.0), "Hello", [0, 0, 0], 3, &TextStyle::default());
        assert!(dark_pixels(&image) > 100, "ink was drawn");
        assert_eq!(image.pixels()[0].red(), 255, "the corner is untouched");
    }

    #[test]
    fn longer_text_is_wider_and_lines_are_taller() {
        let fonts = Fonts::bundled();
        let (short, _) = measure(&fonts, "ab", 20.0, false, false);
        let (long, _) = measure(&fonts, "abcdef", 20.0, false, false);
        assert!(long > short * 2.0);
        let (_, one) = measure(&fonts, "a", 20.0, false, false);
        let (_, two) = measure(&fonts, "a\nb", 20.0, false, false);
        assert!((two - 2.0 * one).abs() < 0.01);
    }

    #[test]
    fn alignment_moves_short_lines() {
        let fonts = Fonts::bundled();
        let leftmost = |align| {
            let mut image = white(300, 80);
            let style = TextStyle { align, ..TextStyle::default() };
            // the second line is short, so where it starts shows the alignment
            draw(&mut image, &fonts, Point::new(0.0, 0.0), "wwwwwwwwww\ni", [0, 0, 0], 3, &style);
            let (_, one) = measure(&fonts, "w", pixels(3), false, false);
            (0..300).find(|&x| (one as u32 + 2..one as u32 * 2).any(|y| image.pixels()[(y * 300 + x) as usize].red() < 128)).unwrap_or(0)
        };
        assert!(leftmost(Align::Left) < leftmost(Align::Center));
        assert!(leftmost(Align::Center) < leftmost(Align::Right));
    }

    #[test]
    fn underline_and_strike_add_ink() {
        let fonts = Fonts::bundled();
        let ink = |style: TextStyle| {
            let mut image = white(200, 60);
            draw(&mut image, &fonts, Point::new(5.0, 5.0), "Hello", [0, 0, 0], 3, &style);
            dark_pixels(&image)
        };
        let plain = ink(TextStyle::default());
        assert!(ink(TextStyle { underline: true, ..TextStyle::default() }) > plain);
        assert!(ink(TextStyle { strike: true, ..TextStyle::default() }) > plain);
    }

    #[test]
    fn text_off_the_image_is_safe() {
        let fonts = Fonts::bundled();
        let mut image = white(20, 20);
        draw(&mut image, &fonts, Point::new(-30.0, 15.0), "Hello", [0, 0, 0], 4, &TextStyle::default());
        draw(&mut image, &fonts, Point::new(500.0, 500.0), "Hello", [0, 0, 0], 4, &TextStyle::default());
    }

    #[test]
    fn centres_digits() {
        let fonts = Fonts::bundled();
        let mut image = white(60, 60);
        draw_centred(&mut image, &fonts, Point::new(30.0, 30.0), "8", 30.0, [0, 0, 0]);
        let xs: Vec<usize> = (0..3600).filter(|i| image.pixels()[*i].red() < 128).map(|i| i % 60).collect();
        let ys: Vec<usize> = (0..3600).filter(|i| image.pixels()[*i].red() < 128).map(|i| i / 60).collect();
        let middle = |v: &[usize]| (*v.iter().min().unwrap() + *v.iter().max().unwrap()) as f32 / 2.0;
        assert!((middle(&xs) - 30.0).abs() < 3.0, "x {}", middle(&xs));
        assert!((middle(&ys) - 30.0).abs() < 3.0, "y {}", middle(&ys));
    }
}
