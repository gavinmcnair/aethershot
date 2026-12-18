//! Settings, which the user edits, and state, which the program keeps (the last colour used...).

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::filename;
use crate::model::parse_color;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    #[default]
    Png,
    Jpg,
}

impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Format::Png => "png",
            Format::Jpg => "jpg",
        }
    }
}

/// What Enter does when the area is chosen
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Action {
    #[default]
    Copy,
    Save,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    /// Where screenshots are saved. When it is not set, the Pictures folder.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub save_path: Option<PathBuf>,
    /// strftime codes, such as `%F_%H-%M`
    pub filename_pattern: String,
    pub format: Format,
    /// 0 to 100
    pub jpeg_quality: u8,
    /// What Enter does
    pub primary_action: Action,
    /// Colours of the palette, as `#RRGGBB`
    pub colors: Vec<String>,
    /// How dark the screen is outside the selection, 0 to 255
    pub dim: u8,
    /// Pixelate from the edges of the area only, so that what is under it cannot be recovered
    pub secure_pixelate: bool,
    pub save_after_copy: bool,
    /// Desktop notifications when a capture is done
    pub notifications: bool,
    /// Keys that differ from the defaults, by tool name in lower case: `arrow = "W"`
    pub shortcuts: BTreeMap<String, String>,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            save_path: None,
            filename_pattern: filename::DEFAULT_PATTERN.into(),
            format: Format::Png,
            jpeg_quality: 85,
            primary_action: Action::Copy,
            colors: ["#EF4444", "#F97316", "#FACC15", "#22C55E", "#06B6D4", "#3B82F6", "#D946EF", "#FFFFFF", "#000000"]
                .map(String::from)
                .into(),
            dim: 190,
            secure_pixelate: true,
            save_after_copy: false,
            notifications: false,
            shortcuts: BTreeMap::new(),
        }
    }
}

impl Config {
    pub fn path() -> PathBuf {
        dir("XDG_CONFIG_HOME", ".config").join("config.toml")
    }

    /// Reads the settings file. Without one, the defaults are used.
    pub fn load() -> Result<Config, String> {
        let path = Config::path();
        match std::fs::read_to_string(&path) {
            Ok(text) => Config::parse(&text).map_err(|e| format!("{}: {e}", path.display())),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(format!("{}: {e}", path.display())),
        }
    }

    pub fn parse(text: &str) -> Result<Config, String> {
        toml::from_str(text).map_err(|e| e.message().to_string())
    }

    pub fn save(&self) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_file(&Config::path(), &text)
    }

    /// Everything wrong with the values, in plain words
    pub fn problems(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if !filename::pattern_is_valid(&self.filename_pattern) {
            problems.push(format!("filename_pattern \"{}\" is not a valid pattern", self.filename_pattern));
        }
        if self.jpeg_quality > 100 {
            problems.push("jpeg_quality must be between 0 and 100".into());
        }
        for color in &self.colors {
            if parse_color(color).is_none() {
                problems.push(format!("\"{color}\" is not a colour like #RRGGBB"));
            }
        }
        if self.colors.is_empty() {
            problems.push("colors needs at least one colour".into());
        }
        let mut used: Vec<(char, &str)> = Vec::new();
        for (tool, key) in &self.shortcuts {
            if !crate::keys::TOOLS.contains(&tool.as_str()) {
                problems.push(format!("shortcuts: \"{tool}\" is not a tool"));
            }
            let mut chars = key.chars();
            match (chars.next(), chars.next()) {
                (Some(c), None) if c.is_ascii_alphabetic() => {
                    let c = c.to_ascii_uppercase();
                    if let Some((_, other)) = used.iter().find(|(k, _)| *k == c) {
                        problems.push(format!("shortcuts: {tool} and {other} both use {c}"));
                    }
                    used.push((c, tool));
                }
                _ => problems.push(format!("shortcuts: the key for {tool} must be one letter")),
            }
        }
        problems
    }
}

/// What the program remembers between runs. Losing it costs nothing, so a bad file is ignored.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct State {
    pub color: String,
    pub thickness: u32,
    pub font_size: u32,
    pub counter_size: u32,
    pub pixelate_size: u32,
    pub marker_size: u32,
    pub arrow_curved: bool,
    /// `WxH+X+Y`
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_region: Option<String>,
}

impl Default for State {
    fn default() -> Self {
        State {
            color: "#EF4444".into(),
            thickness: 3,
            font_size: 14,
            counter_size: 1,
            pixelate_size: 2,
            marker_size: 5,
            arrow_curved: false,
            last_region: None,
        }
    }
}

impl State {
    fn path() -> PathBuf {
        dir("XDG_STATE_HOME", ".local/state").join("state.toml")
    }

    pub fn load() -> State {
        std::fs::read_to_string(State::path()).ok().and_then(|text| toml::from_str(&text).ok()).unwrap_or_default()
    }

    pub fn save(&self) -> Result<(), String> {
        let text = toml::to_string_pretty(self).map_err(|e| e.to_string())?;
        write_file(&State::path(), &text)
    }
}

/// `$VARIABLE/aethershot`, or `~/fallback/aethershot` when it is not set
fn dir(variable: &str, fallback: &str) -> PathBuf {
    let base = std::env::var_os(variable)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(fallback)))
        .unwrap_or_else(std::env::temp_dir);
    base.join("aethershot")
}

fn write_file(path: &std::path::Path, text: &str) -> Result<(), String> {
    let fail = |e: std::io::Error| format!("{}: {e}", path.display());
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(fail)?;
    }
    std::fs::write(path, text).map_err(fail)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_sound() {
        assert!(Config::default().problems().is_empty());
    }

    #[test]
    fn defaults_survive_a_round_trip() {
        let text = toml::to_string_pretty(&Config::default()).unwrap();
        assert_eq!(Config::parse(&text), Ok(Config::default()));
        let state = toml::to_string_pretty(&State::default()).unwrap();
        assert_eq!(toml::from_str(&state), Ok(State::default()));
    }

    #[test]
    fn a_partial_file_keeps_the_other_defaults() {
        let config = Config::parse("format = \"jpg\"\nnotifications = true\n").unwrap();
        assert_eq!(config.format, Format::Jpg);
        assert!(config.notifications);
        assert_eq!(config.jpeg_quality, Config::default().jpeg_quality);
    }

    #[test]
    fn unknown_keys_are_reported() {
        assert!(Config::parse("colours = []").is_err());
        assert!(Config::parse("format = \"gif\"").is_err());
    }

    #[test]
    fn finds_bad_values() {
        let config = Config {
            filename_pattern: "%Q".into(),
            jpeg_quality: 101,
            colors: vec!["red".into()],
            ..Config::default()
        };
        assert_eq!(config.problems().len(), 3);
        let keys = |pairs: &[(&str, &str)]| Config { shortcuts: pairs.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect(), ..Config::default() };
        assert!(keys(&[("arrow", "w")]).problems().is_empty());
        assert_eq!(keys(&[("arrow", "w"), ("line", "W")]).problems().len(), 1, "two tools on one key");
        assert_eq!(keys(&[("laser", "w")]).problems().len(), 1, "no such tool");
        assert_eq!(keys(&[("arrow", "ww")]).problems().len(), 1, "one letter only");
        assert_eq!(Config { colors: vec![], ..Config::default() }.problems().len(), 1);
    }
}
