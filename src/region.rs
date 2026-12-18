//! Which part of the screen to capture, as given on the command line.

use std::fmt;
use std::str::FromStr;

/// A rectangle in screen pixels
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: u32,
    pub h: u32,
}

impl fmt::Display for Rect {
    /// `WxH+X+Y`, the form that `--print-geometry` prints and `--region` reads
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}x{}{:+}{:+}", self.w, self.h, self.x, self.y)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Region {
    /// Every screen
    All,
    /// These screens, counting from 0
    Screens(Vec<usize>),
    Rect(Rect),
}

pub const FORMS: &str = "WxH+X+Y, all, or screen0/screen1/...";

impl FromStr for Region {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        let bad = || format!("Region \"{text}\" is not of the form {FORMS}");
        let text = text.trim();
        if text == "all" {
            return Ok(Region::All);
        }
        if text.starts_with("screen") {
            let screens: Option<Vec<usize>> = text
                .split('/')
                .map(|part| part.strip_prefix("screen")?.parse().ok())
                .collect();
            return screens.map(Region::Screens).ok_or_else(bad);
        }
        parse_rect(text).map(Region::Rect).ok_or_else(bad)
    }
}

fn parse_rect(text: &str) -> Option<Rect> {
    let (w, rest) = text.split_once('x')?;
    let digits = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let (h, rest) = rest.split_at(digits);
    let (x, rest) = signed(rest)?;
    let (y, rest) = signed(rest)?;
    if !rest.is_empty() {
        return None;
    }
    let (w, h): (u32, u32) = (w.parse().ok()?, h.parse().ok()?);
    (w > 0 && h > 0).then_some(Rect { x, y, w, h })
}

/// A number with its sign, and what follows it
fn signed(text: &str) -> Option<(i32, &str)> {
    let sign = match text.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let text = &text[1..];
    let digits = text.find(|c: char| !c.is_ascii_digit()).unwrap_or(text.len());
    if digits == 0 {
        return None;
    }
    let value: i32 = text[..digits].parse().ok()?;
    Some((sign * value, &text[digits..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rectangles() {
        assert_eq!("800x600+10+20".parse(), Ok(Region::Rect(Rect { x: 10, y: 20, w: 800, h: 600 })));
        assert_eq!("10x10-5+0".parse(), Ok(Region::Rect(Rect { x: -5, y: 0, w: 10, h: 10 })));
    }

    #[test]
    fn reads_words() {
        assert_eq!("all".parse(), Ok(Region::All));
        assert_eq!("screen0/screen2".parse(), Ok(Region::Screens(vec![0, 2])));
    }

    #[test]
    fn refuses_nonsense() {
        for text in ["", "800x600", "800x600+1", "0x5+0+0", "5x5+0+0+0", "screen", "screenx", "wide"] {
            assert!(text.parse::<Region>().is_err(), "{text:?} should not parse");
        }
    }

    #[test]
    fn prints_what_it_reads() {
        let rect = Rect { x: -3, y: 40, w: 20, h: 10 };
        assert_eq!(rect.to_string(), "20x10-3+40");
        assert_eq!(rect.to_string().parse(), Ok(Region::Rect(rect)));
    }
}
