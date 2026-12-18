//! What happens to a finished capture: written to a file, or printed.

use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::{DateTime, FixedOffset};
use tiny_skia::Pixmap;

use crate::cli::Output;
use crate::config::{Config, Format};
use crate::{filename, image_io};

/// The format that a file name asks for; otherwise the one in the settings
pub fn format_of(path: &Path, default: Format) -> Format {
    match path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase).as_deref() {
        Some("jpg" | "jpeg") => Format::Jpg,
        Some("png") => Format::Png,
        _ => default,
    }
}

pub fn encode(pixmap: &Pixmap, format: Format, config: &Config) -> Result<Vec<u8>, String> {
    match format {
        Format::Png => image_io::encode_png(pixmap),
        Format::Jpg => image_io::encode_jpeg(pixmap, config.jpeg_quality),
    }
}

/// Writes the capture to a file in `target` (a folder or a new file), and says where
pub fn save(pixmap: &Pixmap, target: &Path, config: &Config, now: &DateTime<FixedOffset>) -> Result<PathBuf, String> {
    let ext = match format_of(target, config.format) {
        Format::Png => "png",
        Format::Jpg => "jpg",
    };
    let path = filename::save_path(target, ext, &config.filename_pattern, now);
    let bytes = encode(pixmap, format_of(&path, config.format), config)?;
    std::fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

/// Puts the image on the clipboard. A copy of this program keeps it there, so that it stays
/// after this one exits, and ends when something else is copied.
pub fn copy(pixmap: &Pixmap) -> Result<(), String> {
    let bytes = image_io::encode_png(pixmap)?;
    let mut child = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("hold-clipboard")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot start the clipboard: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("Cannot start the clipboard")?;
    stdin.write_all(&bytes).map_err(|e| format!("Cannot copy: {e}"))?;
    // closing the pipe tells the other end that the image is complete
    drop(stdin);
    Ok(())
}

/// Raises a notification that a click on copies the picture, or a button on opens in the editor.
/// It is answered by a copy of this program, so that this one can finish at once.
pub fn notify(pixmap: &Pixmap, message: &str) -> Result<(), String> {
    let mut bytes = message.replace('\n', " ").into_bytes();
    bytes.push(b'\n');
    bytes.extend(image_io::encode_png(pixmap)?);
    let mut child = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .arg("notify-wait")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("Cannot notify: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("Cannot notify")?;
    stdin.write_all(&bytes).map_err(|e| format!("Cannot notify: {e}"))?;
    Ok(())
}

/// Shows the image in a window of its own, which is a copy of this program
pub fn pin(pixmap: &Pixmap) -> Result<(), String> {
    let bytes = image_io::encode_png(pixmap)?;
    let mut child = std::process::Command::new(std::env::current_exe().map_err(|e| e.to_string())?)
        .args(["pin", "-"])
        .stdin(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| format!("Cannot pin: {e}"))?;
    let mut stdin = child.stdin.take().ok_or("Cannot pin")?;
    stdin.write_all(&bytes).map_err(|e| format!("Cannot pin: {e}"))
}

/// The other end of [`copy`]: serves the PNG read from the standard input until it is replaced
pub fn hold_clipboard() -> Result<(), String> {
    use std::io::Read;
    use wl_clipboard_rs::copy::{MimeType, Options, Source};
    let mut bytes = Vec::new();
    std::io::stdin().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
    let mut options = Options::new();
    options.foreground(true);
    options
        .copy(Source::Bytes(bytes.into_boxed_slice()), MimeType::Specific("image/png".into()))
        .map_err(|e| format!("Cannot copy: {e}"))
}

/// The folder for a screenshot that was saved without saying where
pub fn default_folder(config: &Config) -> PathBuf {
    config.save_path.clone().or_else(|| {
        let home = PathBuf::from(std::env::var_os("HOME")?);
        let pictures = home.join("Pictures");
        Some(if pictures.is_dir() { pictures } else { home })
    })
    .unwrap_or_else(|| PathBuf::from("."))
}

/// Does what was asked. The image goes to a file when a path is given, or when nothing else
/// was asked for and the settings say where. A path is printed once the file is written,
/// unless the image itself is going to the standard output.
pub fn run(pixmap: &Pixmap, output: &Output, config: &Config, now: &DateTime<FixedOffset>) -> Result<String, String> {
    let elsewhere = output.clipboard || output.raw || output.pin;
    let file = output.path.clone().or_else(|| (!elsewhere).then(|| config.save_path.clone()).flatten());
    if file.is_none() && !elsewhere {
        return Err("Nothing to do: give --path, --clipboard or --raw, or set save_path in the settings".into());
    }
    let mut done = Vec::new();
    if output.raw {
        let bytes = image_io::encode_png(pixmap)?;
        let mut stdout = std::io::stdout().lock();
        stdout.write_all(&bytes).and_then(|()| stdout.flush()).map_err(|e| e.to_string())?;
    }
    if output.clipboard {
        copy(pixmap)?;
        done.push("Copied to the clipboard".to_string());
    }
    if output.pin {
        pin(pixmap)?;
        done.push("Pinned to the screen".to_string());
    }
    // copying can also keep a file, when the settings say so
    let file = file.or_else(|| (output.clipboard && config.save_after_copy).then(|| config.save_path.clone()).flatten());
    if let Some(target) = file {
        let path = save(pixmap, &target, config, now)?;
        if !output.raw {
            println!("{}", path.display());
        }
        done.push(format!("Saved to {}", path.display()));
    }
    Ok(done.join(". "))
}

/// The part of the image inside `area`
pub fn crop(pixmap: &Pixmap, area: &crate::region::Rect) -> Option<Pixmap> {
    let rect = tiny_skia::IntRect::from_xywh(area.x, area.y, area.w, area.h)?;
    pixmap.clone_rect(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn now() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 1, 2, 3, 4, 5).unwrap()
    }

    #[test]
    fn follows_the_extension() {
        assert_eq!(format_of(Path::new("a.JPG"), Format::Png), Format::Jpg);
        assert_eq!(format_of(Path::new("a.png"), Format::Jpg), Format::Png);
        assert_eq!(format_of(Path::new("a"), Format::Jpg), Format::Jpg);
    }

    #[test]
    fn saves_a_file_that_reads_back() {
        let dir = std::env::temp_dir().join(format!("aethershot-export-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut image = Pixmap::new(4, 4).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(9, 8, 7, 255));
        let path = save(&image, &dir, &Config::default(), &now()).unwrap();
        assert_eq!(path, dir.join("2026-01-02_03-04.png"));
        let back = image_io::decode_png(&std::fs::read(&path).unwrap()).unwrap();
        assert_eq!(back.data(), image.data());
        let jpeg = save(&image, &dir.join("x.jpeg"), &Config::default(), &now()).unwrap();
        assert_eq!(&std::fs::read(jpeg).unwrap()[..2], [0xFF, 0xD8]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn asks_for_somewhere_to_put_it() {
        let image = Pixmap::new(1, 1).unwrap();
        assert!(run(&image, &Output::default(), &Config::default(), &now()).unwrap_err().contains("Nothing to do"));
    }

    #[test]
    fn crops_to_an_area() {
        let mut image = Pixmap::new(10, 10).unwrap();
        image.fill(tiny_skia::Color::from_rgba8(1, 2, 3, 255));
        let part = crop(&image, &crate::region::Rect { x: 2, y: 3, w: 4, h: 5 }).unwrap();
        assert_eq!((part.width(), part.height()), (4, 5));
        assert!(crop(&image, &crate::region::Rect { x: 20, y: 0, w: 4, h: 5 }).is_none(), "outside the image");
    }
}
