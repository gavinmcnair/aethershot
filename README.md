# Aethershot

A fast screenshot tool with a native Wayland interface.

Aethershot takes a picture of your screen, lets you choose an area and mark it up, and then
copies it, saves it or pins it to the screen. It is one small program with no background
process: bind `aethershot gui` to a key and it is there when you press it.

- **Direct capture**: the picture comes straight from the compositor, each screen at its own
  resolution, in under a tenth of a second. No dialog, no temporary file.
- **Mark up**: pencil, line, arrow (straight or curved), rectangle, circle, marker, pixelate,
  invert, numbered counters and text, with undo and redo.
- **Pixelate that hides**: the blocks take their colours from around the area, never from
  inside it, so what was under them cannot be worked back.
- **Precise**: a magnifier for placing the edges to the pixel, and an eyedropper that takes a
  colour from the screenshot.
- **Copy, save or pin**: the clipboard, a file (PNG or JPEG), standard output, or a window of
  its own that stays on the screen.
- **Notifications you can answer**: click one to copy the picture, or use its buttons to save it
  or open it in the editor.
- **Scriptable**: every step can be done from the command line, with no window.

Made for aetherwm, and it runs on any wlroots compositor.
It is Wayland only, by design.

## Use

```
aethershot gui                       choose an area of the screen and mark it up
aethershot gui -c                    ... and copy it when Enter is pressed
aethershot gui --region 800x600+0+0 -s -p ~/shots     keep that area at once
aethershot screen -n 1 -p ~/shots    one whole screen, saved in a folder
aethershot screen -e                 pick a screen, then an area of it
aethershot full -r > all.png         every screen in one picture, on standard output
aethershot pin picture.png           keep a picture in a window of its own
aethershot config                    the settings
```

With several screens, `gui` and `screen` ask which one, as Flameshot does. `full` joins them
into one picture, placed as they are on the desktop.

| Option | |
|---|---|
| `-p`, `--path PATH` | save to this folder, or to this new file |
| `-c`, `--clipboard` | copy to the clipboard |
| `-r`, `--raw` | print the PNG on the standard output |
| `--pin` | pin the capture to the screen |
| `-d`, `--delay MS` | wait before capturing |
| `--region REGION` | `gui`, `screen`: start with, or keep, this area: `WxH+X+Y`, `all`, `screen0`... |
| `--last-region` | `gui`: start with the area of the last capture |
| `-g`, `--print-geometry` | `gui`: print the area as `WxH+X+Y` |
| `-s`, `--accept-on-select` | `gui`: finish as soon as an area is chosen |
| `-n`, `--number N` | `screen`: the screen to capture, from 0 |
| `-e`, `--edit` | `screen`: choose an area and mark it up |

`aethershot --help` has the same list.

## In the editor

Drag to choose an area. Drag inside it to move it, or on a handle to resize it. Pick a tool
from the bar beside the area, or by key:

| Key | Tool | Key | Tool |
|---|---|---|---|
| S | Select | M | Marker |
| P | Pencil | B | Pixelate |
| D | Line | I | Invert |
| A | Arrow | N | Counter |
| R | Rectangle | T | Text (Ctrl+Enter to finish) |
| C | Circle | | |

| Key | |
|---|---|
| Enter | the main action: copy, or save if the settings say so |
| Ctrl+C, Ctrl+S | copy, save |
| Esc | leave without doing anything |
| Ctrl+Z, Ctrl+Shift+Z | undo, redo |
| Ctrl+A | select everything |
| arrows, Shift+arrows | move the area, resize it |
| digits, mouse wheel | thickness (and text size) |
| hold Ctrl | keep lines at 45 degrees and boxes square |
| Z | keep the magnifier on (it shows while you place an edge) |
| G | take the colour of the next pixel you click, from the screenshot |

## Settings

`aethershot config` opens them. They are kept in `~/.config/aethershot/config.toml`, and
`aethershot config --check` looks for mistakes in the file. What was used last (colour,
thickness, the last area) is kept apart in `~/.local/state/aethershot/state.toml`.

```toml
save_path = "/home/me/Pictures/Screenshots"   # where files go (a full path); the Pictures folder if not set
filename_pattern = "%F_%H-%M"          # strftime codes
format = "png"                         # or "jpg"
jpeg_quality = 85
primary_action = "copy"                # what Enter does: "copy" or "save"
save_after_copy = false                # also keep a file when copying
notifications = false                  # tell me when a capture is done
colors = ["#EF4444", "#F97316", "#FACC15", "#22C55E", "#06B6D4", "#3B82F6", "#D946EF", "#FFFFFF", "#000000"]
dim = 190                              # how dark it is outside the area, 0 to 255
secure_pixelate = true

[shortcuts]
arrow = "W"                            # a tool, and its one-letter key
```

### Notifications

Off by default. When they are on, a notification says what was done. Clicking it, or its
Copy button, copies the picture. Save saves it, and Edit opens the whole picture in the
editor. These are the standard notification actions, which the notification server sends back
to Aethershot, so any server that shows actions will do.

## Setting up the compositor

The screenshot comes straight from the compositor through `ext-image-copy-capture`, or
`wlr-screencopy` where that is what it has. The clipboard uses the data-control protocol
(`ext-data-control` or `wlr-data-control`). If a compositor has no screencopy, the desktop's
screenshot portal is tried as a last resort.

A program on Wayland cannot keep its window on top by itself. Pins have the app id
`aethershot` and the title `aethershot-pin`, so ask the compositor to float them. For example:

```
# Hyprland
windowrulev2 = float, class:^(aethershot)$
windowrulev2 = pin, class:^(aethershot)$, title:^(aethershot-pin)$
# Sway
for_window [app_id="aethershot" title="aethershot-pin"] floating enable, sticky enable
```

Bind `aethershot gui` to a key, for example Print.

## Building

Aethershot needs Rust 1.85 or newer. Nothing else is needed to build it.

```sh
cargo build --release          # target/release/aethershot
cargo build --profile dist     # smaller, but slow to build
cargo test                     # the logic, and the windows driven with simulated input
```

Copy `target/release/aethershot` to a folder in your path, and `assets/aethershot.desktop` to
`~/.local/share/applications/` to have it in the launcher.

`AETHERSHOT_IMAGE=file.png` uses a picture instead of the screen, which is also a way to mark
up an image that already exists. `AETHERSHOT_THEME=light|dark` overrides the desktop's theme.

## How it works

- One short-lived process for each run. Copying hands the picture to a small helper (a copy of
  the same program), which stays only while the clipboard still holds it. Pins and
  notifications are helpers in the same way.
- The annotations are plain data, drawn by one software renderer (`tiny-skia`) that produces
  both what you see and what is saved, so the two cannot differ.
- The window is drawn with [egui](https://github.com/emilk/egui), in the look of the rest of
  the suite.

## License

GPL-2.0-only. See [LICENSE.md](LICENSE.md). Aethershot is inspired by
[Flameshot](https://flameshot.org), and shares none of its code.
