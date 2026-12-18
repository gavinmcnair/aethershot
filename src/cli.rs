//! The command line.

use std::collections::BTreeMap;
use std::path::PathBuf;

use crate::region::Region;

pub const HELP: &str = "\
Aethershot: capture the screen, mark it up, copy, save or pin it.

Usage: aethershot <command> [options]

Commands:
  gui       Select an area of the screen and mark it up
  screen    Capture one screen
  full      Capture all screens at once
  config    Open the settings (or check them, or say where they are)
  pin FILE  Keep a picture in a window of its own (FILE, or the standard input)

Options for gui, screen and full:
  -p, --path PATH       Save to this folder, or to this new file
  -c, --clipboard       Copy to the clipboard
  -r, --raw             Print the PNG on the standard output
      --pin             Pin the capture to the screen
  -d, --delay MS        Wait this many milliseconds first

Options for gui:
      --region REGION   Start with this area: WxH+X+Y, all, or screen0/screen1/...
      --last-region     Start with the area of the last capture
  -g, --print-geometry  Print the area as WxH+X+Y
  -s, --accept-on-select  Finish as soon as an area is selected

Options for screen:
  -n, --number N        The screen to capture, from 0 (default: ask, if there are several)
  -e, --edit            Select an area and mark it up
      --region REGION   The part of the screen to keep: WxH+X+Y

Options for config:
      --check           Look for mistakes in the settings file
      --print-path      Print where the settings file is

  -h, --help            Show this text
  -v, --version         Show the version
";

pub fn version() -> String {
    format!("aethershot {}", env!("CARGO_PKG_VERSION"))
}

/// What to do with a capture
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub path: Option<PathBuf>,
    pub clipboard: bool,
    pub raw: bool,
    pub pin: bool,
    pub delay_ms: u64,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gui {
    pub output: Output,
    pub region: Option<Region>,
    pub last_region: bool,
    pub print_geometry: bool,
    pub accept_on_select: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Screen {
    pub output: Output,
    pub number: Option<usize>,
    pub edit: bool,
    /// Inside the screen
    pub region: Option<Region>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConfigCommand {
    pub check: bool,
    pub print_path: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Gui(Gui),
    Screen(Screen),
    Full(Output),
    Config(ConfigCommand),
    /// Show an image: a file, or the standard input
    Pin(Option<PathBuf>),
    /// Not for people: keeps a PNG from the standard input on the clipboard until something
    /// else replaces it. Copying starts this, so that no daemon is needed.
    HoldClipboard,
    /// Hidden: shows a notification for the picture on the standard input, and does what a click on it asks
    NotifyWait,
    Help,
    Version,
}

/// The name an option is known by, and whether it takes a value
fn option(arg: &str) -> Option<(&'static str, bool)> {
    Some(match arg {
        "-p" | "--path" => ("path", true),
        "-c" | "--clipboard" => ("clipboard", false),
        "-d" | "--delay" => ("delay", true),
        "-r" | "--raw" => ("raw", false),
        "--pin" => ("pin", false),
        "--region" => ("region", true),
        "--last-region" => ("last-region", false),
        "-g" | "--print-geometry" => ("print-geometry", false),
        "-s" | "--accept-on-select" => ("accept-on-select", false),
        "-n" | "--number" => ("number", true),
        "-e" | "--edit" => ("edit", false),
        "--check" => ("check", false),
        "--print-path" => ("print-path", false),
        _ => return None,
    })
}

/// Reads the arguments that follow the program name
pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Result<Command, String> {
    let mut args = args.into_iter();
    let Some(name) = args.next() else { return Ok(Command::Help) };
    let allowed: &[&str] = match name.as_str() {
        "-h" | "--help" | "help" => return Ok(Command::Help),
        "-v" | "--version" => return Ok(Command::Version),
        "gui" => &["path", "clipboard", "delay", "raw", "pin", "region", "last-region", "print-geometry", "accept-on-select"],
        "screen" => &["path", "clipboard", "delay", "raw", "pin", "number", "edit", "region"],
        "full" => &["path", "clipboard", "delay", "raw"],
        "config" => &["check", "print-path"],
        "pin" | "hold-clipboard" | "notify-wait" => &[],
        _ => return Err(format!("Unknown command \"{name}\". See aethershot --help.")),
    };

    let mut given: BTreeMap<&'static str, Option<String>> = BTreeMap::new();
    let mut positional = Vec::new();
    while let Some(arg) = args.next() {
        if !arg.starts_with('-') || arg == "-" {
            positional.push(arg);
            continue;
        }
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) if arg.starts_with("--") => (flag, Some(value.to_string())),
            _ => (arg.as_str(), None),
        };
        let Some((key, takes_value)) = option(flag) else {
            return Err(format!("Unknown option \"{flag}\". See aethershot --help."));
        };
        if !allowed.contains(&key) {
            return Err(format!("{flag} does not apply to {name}"));
        }
        let value = match (takes_value, inline) {
            (true, Some(value)) => Some(value),
            (true, None) => Some(args.next().ok_or_else(|| format!("{flag} needs a value"))?),
            (false, None) => None,
            (false, Some(_)) => return Err(format!("{flag} does not take a value")),
        };
        given.insert(key, value);
    }

    if name == "hold-clipboard" {
        return Ok(Command::HoldClipboard);
    }
    if name == "notify-wait" {
        return Ok(Command::NotifyWait);
    }
    if name == "pin" {
        return match positional.len() {
            0 => Ok(Command::Pin(None)),
            1 if positional[0] == "-" => Ok(Command::Pin(None)),
            1 => Ok(Command::Pin(Some(PathBuf::from(&positional[0])))),
            _ => Err("pin takes one file".into()),
        };
    }
    if let Some(extra) = positional.first() {
        return Err(format!("Unexpected \"{extra}\". See aethershot --help."));
    }

    let flag = |key: &str| given.contains_key(key);
    let value = |key: &str| given.get(key).and_then(|v| v.as_deref());
    let output = || -> Result<Output, String> {
        let delay_ms = match value("delay") {
            None => 0,
            Some(text) => text.parse().map_err(|_| "The delay must be a number of milliseconds".to_string())?,
        };
        Ok(Output {
            path: value("path").map(PathBuf::from),
            clipboard: flag("clipboard"),
            raw: flag("raw"),
            pin: flag("pin"),
            delay_ms,
        })
    };

    Ok(match name.as_str() {
        "gui" => Command::Gui(Gui {
            output: output()?,
            region: value("region").map(str::parse).transpose()?,
            last_region: flag("last-region"),
            print_geometry: flag("print-geometry"),
            accept_on_select: flag("accept-on-select"),
        }),
        "screen" => Command::Screen(Screen {
            output: output()?,
            number: value("number")
                .map(|n| n.parse().map_err(|_| "The screen number must be 0 or more".to_string()))
                .transpose()?,
            edit: flag("edit"),
            region: value("region").map(str::parse).transpose()?,
        }),
        "full" => Command::Full(output()?),
        "config" => Command::Config(ConfigCommand { check: flag("check"), print_path: flag("print-path") }),
        _ => unreachable!("every command is handled above"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::region::Rect;

    fn run(line: &str) -> Result<Command, String> {
        parse(line.split_whitespace().map(String::from))
    }

    #[test]
    fn no_arguments_shows_help() {
        assert_eq!(run(""), Ok(Command::Help));
        assert_eq!(run("--help"), Ok(Command::Help));
        assert_eq!(run("-v"), Ok(Command::Version));
    }

    #[test]
    fn reads_gui_options() {
        let Ok(Command::Gui(gui)) = run("gui -c -d 500 --path /tmp --region 10x20+1+2 -g -s --pin") else {
            panic!("gui expected");
        };
        assert_eq!(gui.output.delay_ms, 500);
        assert!(gui.output.clipboard && gui.output.pin && gui.print_geometry && gui.accept_on_select);
        assert_eq!(gui.output.path, Some(PathBuf::from("/tmp")));
        assert_eq!(gui.region, Some(Region::Rect(Rect { x: 1, y: 2, w: 10, h: 20 })));
    }

    #[test]
    fn reads_values_after_equals() {
        let Ok(Command::Full(output)) = run("full --path=/tmp/x.png --delay=20") else { panic!("full expected") };
        assert_eq!(output.path, Some(PathBuf::from("/tmp/x.png")));
        assert_eq!(output.delay_ms, 20);
    }

    #[test]
    fn reads_screen_options() {
        let Ok(Command::Screen(screen)) = run("screen -n 1 --edit -r") else { panic!("screen expected") };
        assert_eq!(screen.number, Some(1));
        assert!(screen.edit && screen.output.raw);
    }

    #[test]
    fn reads_config_and_pin() {
        assert_eq!(run("config --check"), Ok(Command::Config(ConfigCommand { check: true, print_path: false })));
        assert_eq!(run("pin a.png"), Ok(Command::Pin(Some(PathBuf::from("a.png")))));
        assert_eq!(run("pin -"), Ok(Command::Pin(None)));
        assert_eq!(run("pin"), Ok(Command::Pin(None)));
    }

    #[test]
    fn explains_mistakes() {
        assert!(run("snap").unwrap_err().contains("Unknown command"));
        assert!(run("gui --wat").unwrap_err().contains("Unknown option"));
        assert!(run("full --edit").unwrap_err().contains("does not apply to full"));
        assert!(run("gui -d soon").unwrap_err().contains("milliseconds"));
        assert!(run("gui --delay").unwrap_err().contains("needs a value"));
        assert!(run("gui --region nope").unwrap_err().contains("Region"));
        assert!(run("gui -c=1").is_err());
        assert!(run("gui extra").unwrap_err().contains("Unexpected"));
        assert!(run("screen -n -1").is_err());
    }
}
