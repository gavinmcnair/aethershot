//! Taking the screenshot.
//!
//! The compositor is asked for each screen directly (`screencopy`): fast, at each screen's own
//! resolution, and with nothing shown to the user. Where it cannot do that, the desktop's
//! screenshot portal is used, which works on every desktop that has one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use tiny_skia::{Pixmap, PixmapPaint, Transform};
use zbus::blocking::{Connection, MessageIterator};
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::screencopy::Captured;
use crate::{image_io, outputs, screencopy};

const PORTAL: &str = "org.freedesktop.portal.Desktop";
const PORTAL_PATH: &str = "/org/freedesktop/portal/desktop";
/// How long the desktop has to answer
const WAIT: Duration = Duration::from_secs(15);

/// What was on screen
pub struct Shot {
    /// One picture per screen
    pub screens: Vec<Pixmap>,
    /// All of them in one picture
    pub whole: Pixmap,
}

/// Takes the screenshot. `AETHERSHOT_IMAGE=file.png` names a picture to use instead, for tests
/// and for marking up an image that already exists.
pub fn grab() -> Result<Shot, String> {
    if let Some(path) = std::env::var_os("AETHERSHOT_IMAGE") {
        let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", PathBuf::from(&path).display()))?;
        let whole = image_io::decode_png(&bytes)?;
        return Ok(Shot { screens: vec![whole.clone()], whole });
    }
    match screencopy::capture() {
        Ok(parts) => {
            let whole = stitch(&parts).ok_or("The screens have no size")?;
            Ok(Shot { screens: parts.into_iter().map(|c| c.image).collect(), whole })
        }
        Err(direct) => {
            // the portal gives one picture of everything, which is cut up by where the screens are
            let whole = portal().map_err(|portal| format!("{direct}; and through the portal: {portal}"))?;
            Ok(Shot { screens: split(&whole), whole })
        }
    }
}

/// Every screen in one picture, placed as they are on the desktop. The picture has the sharpest
/// screen's resolution, and the others keep their own pixels.
fn stitch(parts: &[Captured]) -> Option<Pixmap> {
    if let [only] = parts {
        return Some(only.image.clone());
    }
    let scale = |c: &Captured| c.output.as_ref().filter(|o| o.w > 0).map_or(1.0, |o| c.image.width() as f32 / o.w as f32);
    let best = parts.iter().map(scale).fold(1.0, f32::max);
    let place = |c: &Captured| c.output.as_ref().map_or((0, 0), |o| ((o.x as f32 * best) as i32, (o.y as f32 * best) as i32));
    let left = parts.iter().map(|c| place(c).0).min()?;
    let top = parts.iter().map(|c| place(c).1).min()?;
    let right = parts.iter().map(|c| place(c).0 + c.image.width() as i32).max()?;
    let bottom = parts.iter().map(|c| place(c).1 + c.image.height() as i32).max()?;
    let mut all = Pixmap::new((right - left) as u32, (bottom - top) as u32)?;
    for part in parts {
        let (x, y) = place(part);
        all.draw_pixmap(x - left, y - top, part.image.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    }
    Some(all)
}

/// A screenshot of everything, cut into one picture per screen. If the screens cannot be told
/// apart, the whole screenshot counts as one.
fn split(shot: &Pixmap) -> Vec<Pixmap> {
    let rects = outputs::list().map(|o| outputs::rects_on_image(&o, (shot.width(), shot.height()))).unwrap_or_default();
    if rects.len() < 2 {
        return vec![shot.clone()];
    }
    let parts: Vec<Pixmap> =
        rects.iter().filter_map(|r| tiny_skia::IntRect::from_xywh(r.x, r.y, r.w, r.h).and_then(|rect| shot.clone_rect(rect))).collect();
    if parts.len() == rects.len() { parts } else { vec![shot.clone()] }
}

fn portal() -> Result<Pixmap, String> {
    let connection = Connection::session().map_err(|e| format!("Cannot reach the desktop's message bus: {e}"))?;

    // listen before asking, so that the answer cannot be missed
    let rule = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.portal.Request")
        .and_then(|b| b.member("Response"))
        .map_err(|e| e.to_string())?
        .build();
    let signals = MessageIterator::for_match_rule(rule, &connection, Some(16)).map_err(|e| e.to_string())?;

    let options: HashMap<&str, Value> = HashMap::from([("handle_token", Value::from("aethershot")), ("interactive", Value::from(false))]);
    let reply = connection
        .call_method(Some(PORTAL), PORTAL_PATH, Some("org.freedesktop.portal.Screenshot"), "Screenshot", &("", options))
        .map_err(|e| format!("The desktop cannot take screenshots (is a screenshot portal installed?): {e}"))?;
    let request: OwnedObjectPath = reply.body().deserialize().map_err(|e| e.to_string())?;

    // the wait happens on another thread, so that it can give up
    let (send, receive) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for signal in signals.flatten() {
            if signal.header().path().map(|p| p.as_str()) == Some(request.as_str()) {
                let _ = send.send(signal);
                return;
            }
        }
    });
    let signal = receive.recv_timeout(WAIT).map_err(|_| "The desktop did not answer. Is the screenshot portal for your desktop running?".to_string())?;

    let (status, mut results): (u32, HashMap<String, OwnedValue>) = signal.body().deserialize().map_err(|e| e.to_string())?;
    match status {
        0 => {}
        1 => return Err("The screenshot was refused".into()),
        _ => return Err("The desktop could not take the screenshot".into()),
    }
    let uri = results.remove("uri").and_then(|v| String::try_from(v).ok()).ok_or("The desktop did not say where the screenshot is")?;
    let path = file_of_uri(&uri).ok_or_else(|| format!("The desktop gave an address that is not a file: {uri}"))?;
    let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    // the file belongs to the portal's temporary folder and is only wanted once
    let _ = std::fs::remove_file(&path);
    image_io::decode_png(&bytes)
}

/// The file that a `file://` address names
fn file_of_uri(uri: &str) -> Option<PathBuf> {
    let encoded = uri.strip_prefix("file://")?;
    let mut bytes = Vec::with_capacity(encoded.len());
    let mut input = encoded.bytes();
    while let Some(byte) = input.next() {
        if byte == b'%' {
            let high = input.next()?;
            let low = input.next()?;
            let hex = [high, low];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&hex).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    let path = PathBuf::from(String::from_utf8(bytes).ok()?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_file_addresses() {
        assert_eq!(file_of_uri("file:///tmp/a.png"), Some(PathBuf::from("/tmp/a.png")));
        assert_eq!(file_of_uri("file:///tmp/a%20b%C3%A9.png"), Some(PathBuf::from("/tmp/a bé.png")));
    }

    #[test]
    fn refuses_other_addresses() {
        for uri in ["https://example.org/a.png", "file://relative", "file:///tmp/%zz", "file:///tmp/%2", ""] {
            assert_eq!(file_of_uri(uri), None, "{uri:?}");
        }
    }
}
