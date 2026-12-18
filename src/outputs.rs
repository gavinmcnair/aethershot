//! The screens, and where each one is, asked of the compositor.

use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_output, wl_registry};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle};
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_manager_v1::ZxdgOutputManagerV1;
use wayland_protocols::xdg::xdg_output::zv1::client::zxdg_output_v1::{self, ZxdgOutputV1};

use crate::region::Rect;
use crate::screencopy::Capture;

/// One screen, in the logical coordinates that the compositor lays the screens out in
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Output {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub name: Option<String>,
}

/// Where each screen is on a screenshot that covers all of them, in pixels of the screenshot.
/// The screenshot is taken to start at the top left of the screens' joint area.
pub fn rects_on_image(outputs: &[Output], image: (u32, u32)) -> Vec<Rect> {
    let (Some(left), Some(top)) = (outputs.iter().map(|o| o.x).min(), outputs.iter().map(|o| o.y).min()) else { return Vec::new() };
    let right = outputs.iter().map(|o| o.x + o.w).max().unwrap_or(0);
    let bottom = outputs.iter().map(|o| o.y + o.h).max().unwrap_or(0);
    let (scale_x, scale_y) = (image.0 as f32 / (right - left).max(1) as f32, image.1 as f32 / (bottom - top).max(1) as f32);
    outputs
        .iter()
        .map(|o| Rect {
            x: ((o.x - left) as f32 * scale_x).round() as i32,
            y: ((o.y - top) as f32 * scale_y).round() as i32,
            w: (o.w as f32 * scale_x).round().max(1.0) as u32,
            h: (o.h as f32 * scale_y).round().max(1.0) as u32,
        })
        .collect()
}

#[derive(Default)]
pub(crate) struct Info {
    logical: Option<Output>,
    /// From the output itself, for a compositor that has no logical sizes
    position: (i32, i32),
    mode: (i32, i32),
    scale: i32,
    name: Option<String>,
}

pub(crate) struct State {
    outputs: Vec<Info>,
    pub(crate) capture: Capture,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(_: &mut Self, _: &wl_registry::WlRegistry, _: wl_registry::Event, _: &GlobalListContents, _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZxdgOutputManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZxdgOutputManagerV1, _: <ZxdgOutputManagerV1 as wayland_client::Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<wl_output::WlOutput, usize> for State {
    fn event(state: &mut Self, _: &wl_output::WlOutput, event: wl_output::Event, index: &usize, _: &Connection, _: &QueueHandle<Self>) {
        let info = &mut state.outputs[*index];
        match event {
            wl_output::Event::Geometry { x, y, .. } => info.position = (x, y),
            wl_output::Event::Mode { flags, width, height, .. } => {
                if matches!(flags, wayland_client::WEnum::Value(f) if f.contains(wl_output::Mode::Current)) {
                    info.mode = (width, height);
                }
            }
            wl_output::Event::Scale { factor } => info.scale = factor,
            wl_output::Event::Name { name } => info.name = Some(name),
            _ => {}
        }
    }
}

impl Dispatch<ZxdgOutputV1, usize> for State {
    fn event(state: &mut Self, _: &ZxdgOutputV1, event: zxdg_output_v1::Event, index: &usize, _: &Connection, _: &QueueHandle<Self>) {
        let logical = state.outputs[*index].logical.get_or_insert_with(Output::default);
        match event {
            zxdg_output_v1::Event::LogicalPosition { x, y } => (logical.x, logical.y) = (x, y),
            zxdg_output_v1::Event::LogicalSize { width, height } => (logical.w, logical.h) = (width, height),
            zxdg_output_v1::Event::Name { name } => logical.name = Some(name),
            _ => {}
        }
    }
}

/// A connection to the compositor, with its screens known
pub(crate) struct Connected {
    pub queue: EventQueue<State>,
    pub state: State,
    pub globals: GlobalList,
    pub proxies: Vec<wl_output::WlOutput>,
}

impl Connected {
    /// Where each screen is, in the order of `proxies`. `None` for one whose size is not known.
    pub fn geometry(&self) -> Vec<Option<Output>> {
        self.state
            .outputs
            .iter()
            .map(|info| {
                let logical = info.logical.clone().filter(|o| o.w > 0 && o.h > 0).map(|o| Output { name: o.name.or(info.name.clone()), ..o });
                logical.or_else(|| {
                    let scale = info.scale.max(1);
                    (info.mode.0 > 0).then(|| Output {
                        x: info.position.0,
                        y: info.position.1,
                        w: info.mode.0 / scale,
                        h: info.mode.1 / scale,
                        name: info.name.clone(),
                    })
                })
            })
            .collect()
    }
}

pub(crate) fn connect() -> Result<Connected, String> {
    let connection = Connection::connect_to_env().map_err(|e| format!("Cannot reach the Wayland compositor: {e}"))?;
    let (globals, mut queue) = registry_queue_init::<State>(&connection).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let mut state = State { outputs: Vec::new(), capture: Capture::default() };
    let announced: Vec<(u32, u32)> =
        globals.contents().with_list(|list| list.iter().filter(|g| g.interface == "wl_output").map(|g| (g.name, g.version)).collect());
    let manager = globals.bind::<ZxdgOutputManagerV1, _, _>(&qh, 1..=3, ()).ok();
    let mut proxies = Vec::new();
    for (name, version) in announced {
        let index = state.outputs.len();
        state.outputs.push(Info { scale: 1, ..Info::default() });
        let output: wl_output::WlOutput = globals.registry().bind(name, version.min(4), &qh, index);
        if let Some(manager) = &manager {
            manager.get_xdg_output(&output, &qh, index);
        }
        proxies.push(output);
    }
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    queue.roundtrip(&mut state).map_err(|e| e.to_string())?;
    Ok(Connected { queue, state, globals, proxies })
}

/// The screens, in the order that the compositor announces them
pub fn list() -> Result<Vec<Output>, String> {
    Ok(connect()?.geometry().into_iter().flatten().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: i32, y: i32, w: i32, h: i32) -> Output {
        Output { x, y, w, h, name: None }
    }

    #[test]
    fn one_screen_is_the_whole_image() {
        assert_eq!(rects_on_image(&[screen(0, 0, 1440, 900)], (2880, 1800)), vec![Rect { x: 0, y: 0, w: 2880, h: 1800 }]);
    }

    #[test]
    fn side_by_side_screens_share_the_image() {
        let screens = [screen(0, 0, 1920, 1080), screen(1920, 0, 1280, 1024)];
        let rects = rects_on_image(&screens, (3200, 1080));
        assert_eq!(rects[0], Rect { x: 0, y: 0, w: 1920, h: 1080 });
        assert_eq!(rects[1], Rect { x: 1920, y: 0, w: 1280, h: 1024 });
    }

    #[test]
    fn scales_and_offsets_follow_the_joint_area() {
        // a screen to the left of the origin, and a screenshot twice the logical size
        let screens = [screen(-1000, 100, 1000, 500), screen(0, 0, 1000, 600)];
        let rects = rects_on_image(&screens, (4000, 1200));
        assert_eq!(rects[0], Rect { x: 0, y: 200, w: 2000, h: 1000 });
        assert_eq!(rects[1], Rect { x: 2000, y: 0, w: 2000, h: 1200 });
    }

    #[test]
    fn no_screens_no_rects() {
        assert!(rects_on_image(&[], (10, 10)).is_empty());
    }
}
