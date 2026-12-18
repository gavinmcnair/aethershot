//! Taking the screenshot straight from the compositor, one picture per screen, each at the
//! screen's own resolution and without any dialog or file in between.
//!
//! Two protocols do this: `ext-image-copy-capture`, which is the standard one, and the older
//! `wlr-screencopy`, which many wlroots compositors still have. The standard one is used when
//! there is a choice.

use std::fs::File;
use std::os::fd::AsFd;
use std::os::unix::fs::{FileExt, OpenOptionsExt};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use tiny_skia::{Pixmap, PremultipliedColorU8};
use wayland_client::protocol::wl_buffer::{self, WlBuffer};
use wayland_client::protocol::wl_shm::{self, WlShm};
use wayland_client::protocol::wl_shm_pool::{self, WlShmPool};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::ext::image_capture_source::v1::client::ext_image_capture_source_v1::ExtImageCaptureSourceV1;
use wayland_protocols::ext::image_capture_source::v1::client::ext_output_image_capture_source_manager_v1::ExtOutputImageCaptureSourceManagerV1;
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_frame_v1::{self, ExtImageCopyCaptureFrameV1};
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_manager_v1::{self, ExtImageCopyCaptureManagerV1};
use wayland_protocols::ext::image_copy_capture::v1::client::ext_image_copy_capture_session_v1::{self, ExtImageCopyCaptureSessionV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1};
use wayland_protocols_wlr::screencopy::v1::client::zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1;

use crate::outputs::{self, Output, State};

/// How long the compositor has to deliver the pictures
const WAIT: Duration = Duration::from_secs(5);

/// The formats that can be read, best first
const READABLE: [wl_shm::Format; 8] = [
    wl_shm::Format::Xrgb8888,
    wl_shm::Format::Argb8888,
    wl_shm::Format::Xbgr8888,
    wl_shm::Format::Abgr8888,
    wl_shm::Format::Xrgb2101010,
    wl_shm::Format::Xbgr2101010,
    wl_shm::Format::Argb2101010,
    wl_shm::Format::Abgr2101010,
];

/// One screen, as it looks now
pub struct Captured {
    /// Where the screen is, if the compositor said
    pub output: Option<Output>,
    pub image: Pixmap,
}

#[derive(Default)]
struct Frame {
    /// The formats the compositor can write (the standard protocol lists several)
    formats: Vec<wl_shm::Format>,
    size: (u32, u32),
    /// Zero until known, which then means four bytes to the pixel
    stride: u32,
    format: Option<wl_shm::Format>,
    flipped: bool,
    constraints_known: bool,
    requested: bool,
    ready: bool,
    failed: bool,
    file: Option<File>,
    buffer: Option<WlBuffer>,
}

#[derive(Default)]
pub(crate) struct Capture {
    shm: Option<WlShm>,
    /// Version of the older protocol: before 3, the picture is asked for as soon as its size
    /// is known
    wlr_version: u32,
    frames: Vec<Frame>,
}

impl Capture {
    /// Makes the buffer that frame `i` will be written to
    fn buffer(&mut self, i: usize, qh: &QueueHandle<State>) -> Option<WlBuffer> {
        let shm = self.shm.as_ref()?;
        let frame = &mut self.frames[i];
        let format = READABLE.into_iter().find(|f| frame.formats.contains(f))?;
        let stride = if frame.stride > 0 { frame.stride } else { frame.size.0 * 4 };
        let size = u64::from(stride) * u64::from(frame.size.1);
        let file = anonymous_file(size).ok()?;
        let pool = shm.create_pool(file.as_fd(), i32::try_from(size).ok()?, qh, ());
        let buffer = pool.create_buffer(0, frame.size.0 as i32, frame.size.1 as i32, stride as i32, format, qh, ());
        pool.destroy();
        (frame.stride, frame.format, frame.file, frame.buffer) = (stride, Some(format), Some(file), Some(buffer.clone()));
        Some(buffer)
    }

    fn ask_wlr(&mut self, frame: &ZwlrScreencopyFrameV1, i: usize, qh: &QueueHandle<State>) {
        if std::mem::replace(&mut self.frames[i].requested, true) {
            return;
        }
        match self.buffer(i, qh) {
            Some(buffer) => frame.copy(&buffer),
            None => self.frames[i].failed = true,
        }
    }

    fn finished(&self) -> bool {
        self.frames.iter().all(|f| f.ready || f.failed)
    }
}

/// A file that only this process can reach, in memory, to share with the compositor
fn anonymous_file(size: u64) -> std::io::Result<File> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(std::env::temp_dir);
    let path = dir.join(format!("aethershot-shm-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let file = std::fs::OpenOptions::new().read(true).write(true).create_new(true).mode(0o600).open(&path)?;
    std::fs::remove_file(&path)?;
    file.set_len(size)?;
    Ok(file)
}

/// Every screen, by the standard protocol if the compositor has it, else by the older one
pub fn capture() -> Result<Vec<Captured>, String> {
    let mut c = outputs::connect()?;
    let qh = c.queue.handle();
    if c.proxies.is_empty() {
        return Err("The compositor has no screens".into());
    }
    let shm = c.globals.bind::<WlShm, _, _>(&qh, 1..=1, ()).map_err(|_| "The compositor has no shared memory".to_string())?;
    c.state.capture.shm = Some(shm);
    c.state.capture.frames = c.proxies.iter().map(|_| Frame::default()).collect();

    let standard = c.globals.bind::<ExtImageCopyCaptureManagerV1, _, _>(&qh, 1..=1, ());
    let sources = c.globals.bind::<ExtOutputImageCaptureSourceManagerV1, _, _>(&qh, 1..=1, ());
    if let (Ok(copy), Ok(sources)) = (standard, sources) {
        for (i, output) in c.proxies.iter().enumerate() {
            let source = sources.create_source(output, &qh, ());
            copy.create_session(&source, ext_image_copy_capture_manager_v1::Options::empty(), &qh, i);
        }
    } else if let Ok(manager) = c.globals.bind::<ZwlrScreencopyManagerV1, _, _>(&qh, 1..=3, ()) {
        c.state.capture.wlr_version = manager.version();
        for (i, output) in c.proxies.iter().enumerate() {
            manager.capture_output(0, output, &qh, i);
        }
    } else {
        return Err("The compositor cannot hand over the screen".into());
    }

    wait(&mut c)?;
    let geometry = c.geometry();
    let mut captured = Vec::new();
    for (frame, output) in c.state.capture.frames.iter().zip(geometry) {
        if frame.failed {
            return Err("The compositor could not capture a screen".into());
        }
        let (Some(file), Some(format)) = (&frame.file, frame.format) else { return Err("A screen was not captured".into()) };
        let mut bytes = vec![0; frame.stride as usize * frame.size.1 as usize];
        file.read_exact_at(&mut bytes, 0).map_err(|e| e.to_string())?;
        captured.push(Captured { output, image: decode(format, frame.size, frame.stride as usize, &bytes, frame.flipped)? });
    }
    Ok(captured)
}

/// Runs the connection until every picture is in, or time is up
fn wait(c: &mut outputs::Connected) -> Result<(), String> {
    let deadline = Instant::now() + WAIT;
    loop {
        c.queue.dispatch_pending(&mut c.state).map_err(|e| e.to_string())?;
        if c.state.capture.finished() {
            return Ok(());
        }
        c.queue.flush().map_err(|e| e.to_string())?;
        let Some(guard) = c.queue.prepare_read() else { continue };
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err("The compositor did not deliver the screenshot".into());
        }
        let fd = guard.connection_fd();
        let mut fds = [rustix::event::PollFd::new(&fd, rustix::event::PollFlags::IN)];
        let timeout = rustix::event::Timespec { tv_sec: left.as_secs() as _, tv_nsec: i64::from(left.subsec_nanos()) as _ };
        match rustix::event::poll(&mut fds, Some(&timeout)) {
            Ok(n) if n > 0 => {
                guard.read().map_err(|e| e.to_string())?;
            }
            // nothing came: the guard is dropped, and the loop checks the time
            _ => {}
        }
    }
}

/// The pixels of a buffer, as an opaque picture
fn decode(format: wl_shm::Format, (width, height): (u32, u32), stride: usize, bytes: &[u8], flipped: bool) -> Result<Pixmap, String> {
    let mut image = Pixmap::new(width, height).ok_or("A screen has no size")?;
    if bytes.len() < stride * height as usize || stride < width as usize * 4 {
        return Err("The screenshot is smaller than it should be".into());
    }
    for y in 0..height as usize {
        let source_row = if flipped { height as usize - 1 - y } else { y };
        let row = &bytes[source_row * stride..][..width as usize * 4];
        for (x, p) in row.chunks_exact(4).enumerate() {
            let value = u32::from_le_bytes([p[0], p[1], p[2], p[3]]);
            let (r, g, b) = match format {
                wl_shm::Format::Argb8888 | wl_shm::Format::Xrgb8888 => (p[2], p[1], p[0]),
                wl_shm::Format::Abgr8888 | wl_shm::Format::Xbgr8888 => (p[0], p[1], p[2]),
                wl_shm::Format::Argb2101010 | wl_shm::Format::Xrgb2101010 => ((value >> 22) as u8, (value >> 12) as u8, (value >> 2) as u8),
                wl_shm::Format::Abgr2101010 | wl_shm::Format::Xbgr2101010 => ((value >> 2) as u8, (value >> 12) as u8, (value >> 22) as u8),
                other => return Err(format!("The screenshot is in a format that cannot be read ({other:?})")),
            };
            image.pixels_mut()[y * width as usize + x] = PremultipliedColorU8::from_rgba(r, g, b, 255).expect("opaque");
        }
    }
    Ok(image)
}

// What the compositor says, for the older protocol

impl Dispatch<ZwlrScreencopyManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ZwlrScreencopyManagerV1, _: <ZwlrScreencopyManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ZwlrScreencopyFrameV1, usize> for State {
    fn event(state: &mut Self, frame: &ZwlrScreencopyFrameV1, event: zwlr_screencopy_frame_v1::Event, index: &usize, _: &Connection, qh: &QueueHandle<Self>) {
        let capture = &mut state.capture;
        let i = *index;
        match event {
            zwlr_screencopy_frame_v1::Event::Buffer { format, width, height, stride } => {
                if let WEnum::Value(format) = format {
                    capture.frames[i].formats = vec![format];
                }
                capture.frames[i].size = (width, height);
                capture.frames[i].stride = stride;
                if capture.wlr_version < 3 {
                    capture.ask_wlr(frame, i, qh);
                }
            }
            zwlr_screencopy_frame_v1::Event::BufferDone => capture.ask_wlr(frame, i, qh),
            zwlr_screencopy_frame_v1::Event::Flags { flags } => {
                capture.frames[i].flipped = matches!(flags, WEnum::Value(f) if f.contains(zwlr_screencopy_frame_v1::Flags::YInvert));
            }
            zwlr_screencopy_frame_v1::Event::Ready { .. } => capture.frames[i].ready = true,
            zwlr_screencopy_frame_v1::Event::Failed => capture.frames[i].failed = true,
            _ => {}
        }
    }
}

// What the compositor says, for the standard protocol

impl Dispatch<ExtImageCopyCaptureManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ExtImageCopyCaptureManagerV1, _: <ExtImageCopyCaptureManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtOutputImageCaptureSourceManagerV1, ()> for State {
    fn event(_: &mut Self, _: &ExtOutputImageCaptureSourceManagerV1, _: <ExtOutputImageCaptureSourceManagerV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtImageCaptureSourceV1, ()> for State {
    fn event(_: &mut Self, _: &ExtImageCaptureSourceV1, _: <ExtImageCaptureSourceV1 as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<ExtImageCopyCaptureSessionV1, usize> for State {
    fn event(state: &mut Self, session: &ExtImageCopyCaptureSessionV1, event: ext_image_copy_capture_session_v1::Event, index: &usize, _: &Connection, qh: &QueueHandle<Self>) {
        let capture = &mut state.capture;
        let i = *index;
        match event {
            ext_image_copy_capture_session_v1::Event::BufferSize { width, height } => capture.frames[i].size = (width, height),
            ext_image_copy_capture_session_v1::Event::ShmFormat { format } => {
                if let WEnum::Value(format) = format {
                    capture.frames[i].formats.push(format);
                }
            }
            // everything the compositor needs to know is in: ask for the picture, once
            ext_image_copy_capture_session_v1::Event::Done => {
                if std::mem::replace(&mut capture.frames[i].constraints_known, true) {
                    return;
                }
                match capture.buffer(i, qh) {
                    Some(buffer) => {
                        let (w, h) = capture.frames[i].size;
                        let frame = session.create_frame(qh, i);
                        frame.attach_buffer(&buffer);
                        frame.damage_buffer(0, 0, w as i32, h as i32);
                        frame.capture();
                    }
                    None => capture.frames[i].failed = true,
                }
            }
            ext_image_copy_capture_session_v1::Event::Stopped => {
                if !capture.frames[i].ready {
                    capture.frames[i].failed = true;
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<ExtImageCopyCaptureFrameV1, usize> for State {
    fn event(state: &mut Self, _: &ExtImageCopyCaptureFrameV1, event: ext_image_copy_capture_frame_v1::Event, index: &usize, _: &Connection, _: &QueueHandle<Self>) {
        match event {
            ext_image_copy_capture_frame_v1::Event::Ready => state.capture.frames[*index].ready = true,
            ext_image_copy_capture_frame_v1::Event::Failed { .. } => state.capture.frames[*index].failed = true,
            _ => {}
        }
    }
}

// Shared memory

impl Dispatch<WlShm, ()> for State {
    fn event(_: &mut Self, _: &WlShm, _: wl_shm::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlShmPool, ()> for State {
    fn event(_: &mut Self, _: &WlShmPool, _: wl_shm_pool::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlBuffer, ()> for State {
    fn event(_: &mut Self, _: &WlBuffer, _: wl_buffer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rgb(image: &Pixmap, x: usize, y: usize) -> [u8; 3] {
        let p = image.pixels()[y * image.width() as usize + x];
        [p.red(), p.green(), p.blue()]
    }

    #[test]
    fn reads_the_usual_formats() {
        // one pixel: red 10, green 20, blue 30
        assert_eq!(rgb(&decode(wl_shm::Format::Xrgb8888, (1, 1), 4, &[30, 20, 10, 0], false).unwrap(), 0, 0), [10, 20, 30]);
        assert_eq!(rgb(&decode(wl_shm::Format::Argb8888, (1, 1), 4, &[30, 20, 10, 255], false).unwrap(), 0, 0), [10, 20, 30]);
        assert_eq!(rgb(&decode(wl_shm::Format::Xbgr8888, (1, 1), 4, &[10, 20, 30, 0], false).unwrap(), 0, 0), [10, 20, 30]);
    }

    #[test]
    fn reads_ten_bit_formats() {
        let value = (800u32 << 20) | (400 << 10) | 200;
        let bytes = value.to_le_bytes();
        assert_eq!(rgb(&decode(wl_shm::Format::Xrgb2101010, (1, 1), 4, &bytes, false).unwrap(), 0, 0), [200, 100, 50]);
        let bgr = ((200u32 << 20) | (400 << 10) | 800).to_le_bytes();
        assert_eq!(rgb(&decode(wl_shm::Format::Xbgr2101010, (1, 1), 4, &bgr, false).unwrap(), 0, 0), [200, 100, 50]);
    }

    #[test]
    fn rows_use_their_stride_and_can_be_flipped() {
        // two rows, one pixel each, with four bytes of padding after each row
        let bytes = [1, 1, 1, 0, 9, 9, 9, 9, 2, 2, 2, 0, 9, 9, 9, 9];
        let upright = decode(wl_shm::Format::Xrgb8888, (1, 2), 8, &bytes, false).unwrap();
        assert_eq!((rgb(&upright, 0, 0), rgb(&upright, 0, 1)), ([1, 1, 1], [2, 2, 2]));
        let flipped = decode(wl_shm::Format::Xrgb8888, (1, 2), 8, &bytes, true).unwrap();
        assert_eq!((rgb(&flipped, 0, 0), rgb(&flipped, 0, 1)), ([2, 2, 2], [1, 1, 1]));
    }

    #[test]
    fn refuses_what_it_cannot_read() {
        assert!(decode(wl_shm::Format::Rgb565, (1, 1), 4, &[0; 4], false).is_err());
        assert!(decode(wl_shm::Format::Xrgb8888, (4, 4), 16, &[0; 8], false).is_err(), "too few bytes");
    }

    #[test]
    fn the_buffer_file_has_the_size_asked() {
        let file = anonymous_file(4096).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 4096);
    }
}
