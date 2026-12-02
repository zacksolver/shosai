//! Files dropped onto the window under Wayland. winit 0.30 only delivers file drops on X11, so
//! this listens on the window's own Wayland connection (a private event queue on its own thread)
//! with a `wl_data_device`, takes `text/uri-list` drops and sends the paths to the app.

use std::collections::HashMap;
use std::io::Read;
use std::os::fd::{AsFd, AsRawFd};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::Sender;
use std::thread::JoinHandle;

use wayland_client::backend::{Backend, ObjectId, WaylandError};
use wayland_client::protocol::wl_data_device::{self, WlDataDevice};
use wayland_client::protocol::wl_data_device_manager::{self, DndAction, WlDataDeviceManager};
use wayland_client::protocol::wl_data_offer::{self, WlDataOffer};
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::WlSeat;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};

const URI_LIST: &str = "text/uri-list";

struct State {
    seat: Option<WlSeat>,
    manager: Option<WlDataDeviceManager>,
    mimes: HashMap<ObjectId, Vec<String>>,
    current: Option<WlDataOffer>,
    conn: Connection,
    tx: Sender<Vec<PathBuf>>,
    wake: Box<dyn Fn() + Send>,
}

/// The listener thread. [`Listener::stop`] must run while winit's `wl_display` is still alive
/// (from `App::on_exit`): winit frees the display when the window closes, and a thread still
/// reading from it, or destroying its objects on it, then crashes the process on exit.
pub struct Listener {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Listener {
    /// Asks the thread to finish and waits for it (it wakes at least every `POLL_MS`).
    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.stop();
    }
}

const POLL_MS: i32 = 100;

/// Starts listening. `display` is the `wl_display*` the window lives on.
///
/// # Safety
/// `display` must be a live `wl_display`, and the returned [`Listener`] must be stopped before
/// winit disconnects it (i.e. before the window is destroyed).
pub unsafe fn start(display: *mut std::ffi::c_void, tx: Sender<Vec<PathBuf>>, wake: impl Fn() + Send + 'static) -> Option<Listener> {
    let backend = unsafe { Backend::from_foreign_display(display.cast()) };
    let conn = Connection::from_backend(backend);
    let stop = Arc::new(AtomicBool::new(false));
    let flag = stop.clone();
    let thread = std::thread::Builder::new()
        .name("wayland-dnd".into())
        .spawn(move || {
            // Belt and braces: never let this connection's state be torn down (that destroys
            // its proxies on the shared display). The process is exiting when this matters.
            std::mem::forget(conn.clone());
            let mut queue = conn.new_event_queue::<State>();
            let qh = queue.handle();
            let _registry = conn.display().get_registry(&qh, ());
            let mut state = State { seat: None, manager: None, mimes: HashMap::new(), current: None, conn: conn.clone(), tx, wake: Box::new(wake) };
            if queue.roundtrip(&mut state).is_err() {
                return;
            }
            let (Some(seat), Some(manager)) = (state.seat.clone(), state.manager.clone()) else {
                eprintln!("Shosai: no wl_data_device_manager, so dropping files on the window is off.");
                return;
            };
            let _device = manager.get_data_device(&seat, &qh, ());
            while !flag.load(Ordering::Relaxed) {
                if queue.dispatch_pending(&mut state).is_err() {
                    break;
                }
                let _ = conn.flush();
                // Dropping the guard without reading cancels the read; that is how a timeout ends.
                let Some(guard) = queue.prepare_read() else { continue };
                let mut fd = libc::pollfd { fd: guard.connection_fd().as_raw_fd(), events: libc::POLLIN, revents: 0 };
                // SAFETY: one valid pollfd, owned by this frame.
                let ready = unsafe { libc::poll(&mut fd, 1, POLL_MS) };
                if ready > 0 {
                    match guard.read() {
                        Ok(_) => {}
                        Err(WaylandError::Io(e)) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                        Err(_) => break,
                    }
                }
            }
        })
        .ok()?;
    Some(Listener { stop, thread: Some(thread) })
}

/// Paths from a `text/uri-list` body (`file://` URIs only, percent-decoded).
pub fn parse_uri_list(body: &str) -> Vec<PathBuf> {
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| {
            let rest = l.strip_prefix("file://")?;
            // file:///path or file://localhost/path
            let path = if rest.starts_with('/') { rest } else { &rest[rest.find('/')?..] };
            Some(PathBuf::from(percent_decode(path)))
        })
        .collect()
}

fn percent_decode(s: &str) -> std::ffi::OsString {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    std::os::unix::ffi::OsStringExt::from_vec(out)
}

impl Dispatch<WlRegistry, ()> for State {
    fn event(state: &mut Self, registry: &WlRegistry, event: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = event {
            match interface.as_str() {
                "wl_seat" if state.seat.is_none() => state.seat = Some(registry.bind(name, version.min(5), qh, ())),
                "wl_data_device_manager" => state.manager = Some(registry.bind(name, version.min(3), qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(_: &mut Self, _: &WlSeat, _: wayland_client::protocol::wl_seat::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataDeviceManager, ()> for State {
    fn event(_: &mut Self, _: &WlDataDeviceManager, _: wl_data_device_manager::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
}

impl Dispatch<WlDataOffer, ()> for State {
    fn event(state: &mut Self, offer: &WlDataOffer, event: wl_data_offer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_data_offer::Event::Offer { mime_type } = event {
            state.mimes.entry(offer.id()).or_default().push(mime_type);
        }
    }
}

impl Dispatch<WlDataDevice, ()> for State {
    fn event(state: &mut Self, _: &WlDataDevice, event: wl_data_device::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            wl_data_device::Event::Enter { serial, id: Some(offer), .. } => {
                let files = state.mimes.get(&offer.id()).is_some_and(|m| m.iter().any(|t| t == URI_LIST));
                offer.accept(serial, files.then(|| URI_LIST.to_string()));
                if offer.version() >= 3 {
                    let a = if files { DndAction::Copy } else { DndAction::None };
                    offer.set_actions(a, a);
                }
                state.current = Some(offer);
            }
            wl_data_device::Event::Leave => {
                if let Some(o) = state.current.take() {
                    state.mimes.remove(&o.id());
                    o.destroy();
                }
            }
            wl_data_device::Event::Drop => {
                let Some(offer) = state.current.take() else { return };
                let files = state.mimes.remove(&offer.id()).is_some_and(|m| m.iter().any(|t| t == URI_LIST));
                if !files {
                    offer.destroy();
                    return;
                }
                let Ok((reader, writer)) = std::io::pipe() else { return offer.destroy() };
                offer.receive(URI_LIST.into(), writer.as_fd());
                drop(writer);
                let _ = state.conn.flush();
                // The source is another program, so reading here (on this thread) cannot deadlock.
                let mut reader = reader;
                let mut body = String::new();
                let ok = reader.read_to_string(&mut body).is_ok();
                if offer.version() >= 3 {
                    offer.finish();
                }
                offer.destroy();
                let _ = state.conn.flush();
                if ok {
                    let paths = parse_uri_list(&body);
                    if !paths.is_empty() && state.tx.send(paths).is_ok() {
                        (state.wake)();
                    }
                }
            }
            wl_data_device::Event::Selection { id: Some(offer) } => {
                // Clipboard offers are not ours to use (egui has its own clipboard connection).
                if state.current.as_ref() != Some(&offer) {
                    state.mimes.remove(&offer.id());
                    offer.destroy();
                }
            }
            _ => {}
        }
    }

    event_created_child!(State, WlDataDevice, [
        wl_data_device::EVT_DATA_OFFER_OPCODE => (WlDataOffer, ()),
    ]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_list() {
        let body = "# comment\r\nfile:///home/a/My%20Notes.md\r\nfile://localhost/tmp/b.txt\r\nhttps://x.org/c\r\n\r\n";
        assert_eq!(parse_uri_list(body), vec![PathBuf::from("/home/a/My Notes.md"), PathBuf::from("/tmp/b.txt")]);
        assert_eq!(parse_uri_list("file:///t/%C3%A9t%C3%A9.txt"), vec![PathBuf::from("/t/été.txt")]);
        assert_eq!(parse_uri_list("file:///t/100%"), vec![PathBuf::from("/t/100%")]);
    }
}
