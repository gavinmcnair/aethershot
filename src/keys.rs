//! Which key picks which tool, from the defaults and the settings.

use std::collections::BTreeMap;

/// The tools that have a key, by the name used in the settings
pub const TOOLS: [&str; 11] = ["select", "pencil", "line", "arrow", "rectangle", "circle", "marker", "pixelate", "invert", "counter", "text"];

/// The key of `tool`, as one upper-case letter: what the settings say, or else `default`
pub fn key_for(shortcuts: &BTreeMap<String, String>, tool: &str, default: char) -> char {
    shortcuts.get(tool).and_then(|key| key.chars().next()).filter(char::is_ascii_alphabetic).map_or(default, |c| c.to_ascii_uppercase())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_win_over_defaults() {
        let shortcuts = BTreeMap::from([("arrow".to_string(), "w".to_string()), ("line".to_string(), "?".to_string())]);
        assert_eq!(key_for(&shortcuts, "arrow", 'A'), 'W');
        assert_eq!(key_for(&shortcuts, "line", 'D'), 'D', "a key that is not a letter is ignored");
        assert_eq!(key_for(&shortcuts, "pencil", 'P'), 'P');
    }
}
