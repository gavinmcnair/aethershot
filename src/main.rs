use std::process::ExitCode;

use aethershot::cli::{self, Command, Output};
use aethershot::config::{Action, Config, State};
use aethershot::gui::{self, Done};
use aethershot::region::Region;
use aethershot::{capture, export, filename};
use tiny_skia::Pixmap;

fn main() -> ExitCode {
    let command = match cli::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(message) => {
            eprintln!("aethershot: {message}");
            return ExitCode::from(2);
        }
    };
    match command {
        Command::Help => {
            print!("{}", cli::HELP);
            ExitCode::SUCCESS
        }
        Command::Version => {
            println!("{}", cli::version());
            ExitCode::SUCCESS
        }
        Command::Config(options) => config(&options),
        Command::Full(output) => finish(full(&output)),
        Command::Gui(options) => finish(edit_screen(&options)),
        Command::Screen(options) => finish(screen(&options)),
        Command::Pin(file) => finish(pin(file)),
        Command::HoldClipboard => finish(export::hold_clipboard()),
        Command::NotifyWait => finish(notified()),
    }
}

fn finish(result: Result<(), String>) -> ExitCode {
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("aethershot: {message}");
            ExitCode::from(1)
        }
    }
}

fn config(options: &cli::ConfigCommand) -> ExitCode {
    if options.print_path {
        println!("{}", Config::path().display());
    }
    if !options.check {
        // with nothing else asked for, the settings open in a window
        if !options.print_path {
            return finish(settings());
        }
        return ExitCode::SUCCESS;
    }
    match Config::load() {
        Err(message) => {
            eprintln!("aethershot: {message}");
            ExitCode::from(1)
        }
        Ok(config) => {
            let problems = config.problems();
            for problem in &problems {
                eprintln!("aethershot: {problem}");
            }
            if problems.is_empty() {
                println!("The settings are fine");
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            }
        }
    }
}

/// The settings window; OK writes the file
fn settings() -> Result<(), String> {
    let config = Config::load()?;
    match gui::prefs::run(config)? {
        Some(changed) => changed.save(),
        None => Ok(()),
    }
}

/// Says what was done, if the settings ask for it
fn report(config: &Config, pixmap: &Pixmap, outcome: Result<String, String>) -> Result<(), String> {
    let message = outcome?;
    if config.notifications && !message.is_empty() {
        let _ = export::notify(pixmap, &message);
    }
    Ok(())
}

/// The notification's own process: a click copies the picture, the Edit button opens it in the
/// editor. The first line of the input is the message, the rest is the picture.
fn notified() -> Result<(), String> {
    use aethershot::notify::{self, Answer};
    use std::io::Read;
    let mut input = Vec::new();
    std::io::stdin().read_to_end(&mut input).map_err(|e| e.to_string())?;
    let split = input.iter().position(|&b| b == b'\n').ok_or("Nothing to show")?;
    let message = String::from_utf8_lossy(&input[..split]).into_owned();
    let pixmap = aethershot::image_io::decode_png(&input[split + 1..])?;

    let answer = notify::ask("Screenshot", &message, &[("default", "Copy"), ("copy", "Copy"), ("save", "Save"), ("edit", "Edit")], std::time::Duration::from_secs(30))?;
    match answer {
        // a click on the notification itself, or its Copy button
        Answer::Action(key) if key == "default" || key == "copy" => export::copy(&pixmap),
        Answer::Action(key) if key == "save" => {
            let config = Config::load()?;
            let output = Output { path: Some(export::default_folder(&config)), ..Output::default() };
            report(&config, &pixmap, export::run(&pixmap, &output, &config, &now()))
        }
        Answer::Action(key) if key == "edit" => {
            let area = aethershot::region::Rect { x: 0, y: 0, w: pixmap.width(), h: pixmap.height() };
            let options = cli::Gui { region: Some(Region::Rect(area)), ..cli::Gui::default() };
            edit(pixmap, &options, &Config::load()?)
        }
        _ => Ok(()),
    }
}

fn now() -> chrono::DateTime<chrono::FixedOffset> {
    chrono::Local::now().fixed_offset()
}

/// Waits, then takes the screenshot
fn grab(delay_ms: u64) -> Result<capture::Shot, String> {
    std::thread::sleep(std::time::Duration::from_millis(delay_ms));
    capture::grab()
}

fn check_path(output: &Output) -> Result<(), String> {
    output.path.as_deref().map_or(Ok(()), filename::check_save_path)
}

/// One screen of the screenshot: the numbered one, the only one, or the one that the user picks.
/// `None` if the user gave up.
fn one_screen(mut screens: Vec<Pixmap>, number: Option<usize>) -> Result<Option<Pixmap>, String> {
    let index = match number {
        Some(n) if n >= screens.len() => return Err("Requested screen exceeds screen count".into()),
        Some(n) => n,
        None if screens.len() == 1 => 0,
        None => match gui::picker::choose(&screens)? {
            Some(index) => index,
            None => return Ok(None),
        },
    };
    Ok(Some(screens.swap_remove(index)))
}

/// Captures everything on screen and does what was asked with it
fn full(output: &Output) -> Result<(), String> {
    check_path(output)?;
    let config = Config::load()?;
    let shot = grab(output.delay_ms)?.whole;
    report(&config, &shot, export::run(&shot, output, &config, &now()))
}

/// `gui`: choose a screen if there are several, then an area on it
fn edit_screen(options: &cli::Gui) -> Result<(), String> {
    check_path(&options.output)?;
    let config = Config::load()?;
    let shot = grab(options.output.delay_ms)?;
    let Some(shot) = one_screen(shot.screens, None)? else { return Ok(()) };
    edit(shot, options, &config)
}

/// `screen`: one whole screen, or with `--edit` an area of it
fn screen(options: &cli::Screen) -> Result<(), String> {
    check_path(&options.output)?;
    let config = Config::load()?;
    let shot = grab(options.output.delay_ms)?;
    let Some(shot) = one_screen(shot.screens, options.number)? else { return Ok(()) };
    if options.edit {
        let gui = cli::Gui { output: options.output.clone(), region: options.region.clone(), ..cli::Gui::default() };
        return edit(shot, &gui, &config);
    }
    let shot = match &options.region {
        Some(Region::Rect(area)) => export::crop(&shot, area).ok_or("The region is outside the screen")?,
        _ => shot,
    };
    report(&config, &shot, export::run(&shot, &options.output, &config, &now()))
}

/// Lets the user choose and mark up an area of `shot`, and does what was asked with it
fn edit(shot: Pixmap, options: &cli::Gui, config: &Config) -> Result<(), String> {
    let mut state = State::load();
    let Some(outcome) = gui::run(shot, config.clone(), &state, options)? else { return Ok(()) };

    // what was last used is the start next time
    let [r, g, b] = outcome.color;
    state.color = format!("#{r:02X}{g:02X}{b:02X}");
    state.thickness = outcome.thickness;
    state.arrow_curved = outcome.curved_arrows;
    state.last_region = Some(outcome.area.to_string());
    let _ = state.save();

    let asked = &options.output;
    let output = match outcome.done {
        Done::Copy => Output { clipboard: true, ..Output::default() },
        Done::Pin => Output { pin: true, ..Output::default() },
        Done::Save => Output { path: Some(asked.path.clone().unwrap_or_else(|| export::default_folder(config))), ..Output::default() },
        Done::Accept if asked.path.is_some() || asked.clipboard || asked.raw || asked.pin => asked.clone(),
        Done::Accept => match config.primary_action {
            Action::Copy => Output { clipboard: true, ..Output::default() },
            Action::Save => Output { path: Some(export::default_folder(config)), ..Output::default() },
        },
    };
    if options.print_geometry && !output.raw {
        println!("{}", outcome.area);
    }
    report(config, &outcome.pixmap, export::run(&outcome.pixmap, &output, config, &now()))
}

/// Shows a picture in a window that stays: from a file, or from the standard input
fn pin(file: Option<std::path::PathBuf>) -> Result<(), String> {
    use std::io::Read;
    let bytes = match file {
        Some(path) => std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?,
        None => {
            let mut bytes = Vec::new();
            std::io::stdin().read_to_end(&mut bytes).map_err(|e| e.to_string())?;
            bytes
        }
    };
    let image = aethershot::image_io::decode_png(&bytes)?;
    gui::pin::run(image, Config::load().unwrap_or_default())
}
