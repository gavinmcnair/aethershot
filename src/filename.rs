//! Names for the files that screenshots are saved to.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use chrono::format::{Item, StrftimeItems};
use chrono::{DateTime, FixedOffset};

pub const DEFAULT_PATTERN: &str = "%F_%H-%M";

/// Whether `pattern` is a valid strftime pattern
pub fn pattern_is_valid(pattern: &str) -> bool {
    !pattern.is_empty() && !StrftimeItems::new(pattern).any(|item| matches!(item, Item::Error))
}

/// The name for a screenshot taken at `now`. A pattern that does not parse falls back to the
/// default one, and characters that do not belong in a file name are replaced.
pub fn expand(pattern: &str, now: &DateTime<FixedOffset>) -> String {
    let pattern = pattern.trim_end_matches('%');
    let pattern = if pattern_is_valid(pattern) { pattern } else { DEFAULT_PATTERN };
    let mut name = String::new();
    if write!(name, "{}", now.format_with_items(StrftimeItems::new(pattern))).is_err() {
        name.clear();
        let _ = write!(name, "{}", now.format_with_items(StrftimeItems::new(DEFAULT_PATTERN)));
    }
    // a slash would make a folder, and a colon is refused by some file systems
    name.replace('/', "\u{2044}").replace(':', "-")
}

/// Whether `path` is somewhere a screenshot can be saved: a folder, or a new file in one
pub fn check_save_path(path: &Path) -> Result<(), String> {
    let parent = match path.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    if path.is_dir() || parent.is_dir() {
        Ok(())
    } else {
        Err("The path must be an existing folder, or a new file in one".into())
    }
}

/// The image formats that a path can name
fn known_extension(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("png"),
        "jpg" | "jpeg" => Some("jpg"),
        _ => None,
    }
}

/// Where to save a screenshot, given what the user asked for.
///
/// - A folder gets a file named from the pattern.
/// - A file name that already ends in `png` or `jpg` is kept as it is; anything else gets `ext`
///   added.
/// - A name that is taken gets `_1`, `_2`... added before the extension.
pub fn save_path(target: &Path, ext: &str, pattern: &str, now: &DateTime<FixedOffset>) -> PathBuf {
    let path = if target.is_dir() {
        target.join(format!("{}.{ext}", expand(pattern, now)))
    } else if known_extension(target).is_some() {
        target.to_path_buf()
    } else {
        let mut name = target.as_os_str().to_owned();
        name.push(format!(".{ext}"));
        PathBuf::from(name)
    };
    unused(path)
}

/// `path`, or the first of `name_1.ext`, `name_2.ext`... that does not exist yet
pub fn unused(path: PathBuf) -> PathBuf {
    if !path.exists() {
        return path;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
    let ext = path.extension().map(|e| format!(".{}", e.to_string_lossy())).unwrap_or_default();
    (1..)
        .map(|n| path.with_file_name(format!("{stem}_{n}{ext}")))
        .find(|candidate| !candidate.exists())
        .expect("an unused name exists")
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn when() -> DateTime<FixedOffset> {
        FixedOffset::east_opt(0).unwrap().with_ymd_and_hms(2026, 12, 18, 14, 5, 9).unwrap()
    }

    /// A new, empty folder that is removed again when dropped
    struct Scratch(PathBuf);

    impl Scratch {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!("aethershot-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Scratch(dir)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn expands_patterns() {
        assert_eq!(expand("%F_%H-%M", &when()), "2026-12-18_14-05");
        assert_eq!(expand("shot-%H:%M:%S", &when()), "shot-14-05-09");
        assert_eq!(expand("%Y/%m", &when()), "2026\u{2044}12");
        assert_eq!(expand("%F%", &when()), "2026-12-18", "a trailing % is dropped");
    }

    #[test]
    fn falls_back_on_a_bad_pattern() {
        assert_eq!(expand("%Q", &when()), "2026-12-18_14-05");
        assert_eq!(expand("", &when()), "2026-12-18_14-05");
        assert!(!pattern_is_valid("%Q"));
        assert!(pattern_is_valid("%F"));
    }

    #[test]
    fn names_files_in_a_folder() {
        let dir = Scratch::new("folder");
        let first = save_path(&dir.0, "png", "%F", &when());
        assert_eq!(first, dir.0.join("2026-12-18.png"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(save_path(&dir.0, "png", "%F", &when()), dir.0.join("2026-12-18_1.png"));
        std::fs::write(dir.0.join("2026-12-18_1.png"), b"x").unwrap();
        assert_eq!(save_path(&dir.0, "png", "%F", &when()), dir.0.join("2026-12-18_2.png"));
    }

    #[test]
    fn keeps_or_adds_extensions() {
        let dir = Scratch::new("ext");
        assert_eq!(save_path(&dir.0.join("a.jpg"), "png", "%F", &when()), dir.0.join("a.jpg"));
        assert_eq!(save_path(&dir.0.join("a.JPEG"), "png", "%F", &when()), dir.0.join("a.JPEG"));
        assert_eq!(save_path(&dir.0.join("a.v2"), "png", "%F", &when()), dir.0.join("a.v2.png"));
        assert_eq!(save_path(&dir.0.join("a"), "jpg", "%F", &when()), dir.0.join("a.jpg"));
    }

    #[test]
    fn checks_paths() {
        let dir = Scratch::new("check");
        assert!(check_save_path(&dir.0).is_ok());
        assert!(check_save_path(&dir.0.join("new.png")).is_ok());
        assert!(check_save_path(&dir.0.join("missing").join("new.png")).is_err());
        assert!(check_save_path(Path::new("new.png")).is_ok());
    }
}
