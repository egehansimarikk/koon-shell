//! Open-window tracking via `zwlr_foreign_toplevel_manager_v1` (supported by
//! Wayfire's `foreign-toplevel` plugin, sway, Hyprland…).
//!
//! [`stream`] opens a dedicated Wayland connection on a background thread and
//! yields [`ToplevelEvent`]s. Use it directly as an iced subscription:
//!
//! ```ignore
//! iced::Subscription::run(koon_core::toplevel::stream).map(Message::Toplevel)
//! ```
//!
//! The first event is [`ToplevelEvent::Ready`] carrying a cloneable
//! [`ToplevelControl`] that can activate or close windows.

use std::sync::{Arc, Mutex};

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::{Stream, StreamExt};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_registry, wl_seat::WlSeat};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, event_created_child};
use wayland_protocols_wlr::foreign_toplevel::v1::client::{
    zwlr_foreign_toplevel_handle_v1::{self, ZwlrForeignToplevelHandleV1},
    zwlr_foreign_toplevel_manager_v1::{self, ZwlrForeignToplevelManagerV1},
};

/// A mapped window as reported by the compositor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Toplevel {
    /// Stable for the lifetime of the window.
    pub id: u32,
    pub title: String,
    pub app_id: String,
    pub activated: bool,
    pub maximized: bool,
    pub minimized: bool,
    pub fullscreen: bool,
}

#[derive(Debug, Clone)]
pub enum ToplevelEvent {
    /// Tracking started; keep the control to act on windows.
    Ready(ToplevelControl),
    /// Full list of windows after any change.
    Changed(Arc<Vec<Toplevel>>),
    /// The compositor lacks the protocol or the connection failed.
    Unavailable(String),
}

/// Thread-safe handle for requests on tracked windows.
#[derive(Clone)]
pub struct ToplevelControl {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for ToplevelControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("ToplevelControl")
    }
}

struct Shared {
    conn: Connection,
    seat: Mutex<Option<WlSeat>>,
    handles: Mutex<Vec<(u32, ZwlrForeignToplevelHandleV1)>>,
}

impl ToplevelControl {
    fn with_handle(&self, id: u32, f: impl FnOnce(&ZwlrForeignToplevelHandleV1)) {
        if let Ok(handles) = self.shared.handles.lock()
            && let Some((_, h)) = handles.iter().find(|(i, _)| *i == id)
        {
            f(h);
        }
        let _ = self.shared.conn.flush();
    }

    /// Focus (and un-minimise) a window.
    pub fn activate(&self, id: u32) {
        let seat = self.shared.seat.lock().ok().and_then(|s| s.clone());
        if let Some(seat) = seat {
            self.with_handle(id, |h| {
                h.unset_minimized();
                h.activate(&seat);
            });
        }
    }

    pub fn minimize(&self, id: u32) {
        self.with_handle(id, |h| h.set_minimized());
    }

    pub fn close(&self, id: u32) {
        self.with_handle(id, |h| h.close());
    }
}

/// Start tracking. Safe to call from `iced::Subscription::run`.
pub fn stream() -> impl Stream<Item = ToplevelEvent> {
    let (tx, rx) = unbounded();
    let spawn = std::thread::Builder::new()
        .name("koon-toplevel".into())
        .spawn({
            let tx = tx.clone();
            move || {
                if let Err(err) = run(tx.clone()) {
                    log::warn!("window tracking unavailable: {err}");
                    let _ = tx.unbounded_send(ToplevelEvent::Unavailable(err));
                }
            }
        });
    if let Err(err) = spawn {
        let _ = tx.unbounded_send(ToplevelEvent::Unavailable(err.to_string()));
    }
    rx
}

/// [`stream`] without the updates that change nothing but `key`'s input:
/// terminals, browsers and media players rename their windows many times a
/// second, and each item costs its consumer a redraw.
fn stream_by<K: PartialEq + Send + 'static>(
    key: fn(&[Toplevel]) -> K,
) -> impl Stream<Item = ToplevelEvent> {
    let mut last = None;
    stream().filter(move |event| {
        std::future::ready(match event {
            ToplevelEvent::Changed(windows) => {
                let now = Some(key(windows));
                let changed = now != last;
                last = now;
                changed
            }
            _ => true,
        })
    })
}

/// What a window list without titles shows of each window.
fn states(windows: &[Toplevel]) -> Vec<Toplevel> {
    windows
        .iter()
        .map(|w| Toplevel {
            title: String::new(),
            ..w.clone()
        })
        .collect()
}

/// [`stream`] for consumers that don't show titles (the dock): title
/// changes are not reported, so titles in the list may be out of date.
pub fn states_stream() -> impl Stream<Item = ToplevelEvent> {
    stream_by(states)
}

/// The focused window.
fn active(windows: &[Toplevel]) -> Option<Toplevel> {
    windows.iter().find(|w| w.activated).cloned()
}

/// [`stream`] for consumers that only show the focused window (the panel):
/// changes of other windows are not reported.
pub fn active_stream() -> impl Stream<Item = ToplevelEvent> {
    stream_by(active)
}

struct Pending {
    handle: ZwlrForeignToplevelHandleV1,
    current: Toplevel,
    next: Toplevel,
}

struct State {
    tx: UnboundedSender<ToplevelEvent>,
    shared: Arc<Shared>,
    toplevels: Vec<Pending>,
    dirty: bool,
    finished: bool,
}

impl State {
    fn snapshot(&self) -> Arc<Vec<Toplevel>> {
        Arc::new(self.toplevels.iter().map(|t| t.current.clone()).collect())
    }

    fn sync_handles(&self) {
        if let Ok(mut handles) = self.shared.handles.lock() {
            *handles = self
                .toplevels
                .iter()
                .map(|t| (t.current.id, t.handle.clone()))
                .collect();
        }
    }
}

fn run(tx: UnboundedSender<ToplevelEvent>) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();

    let _manager: ZwlrForeignToplevelManagerV1 = globals
        .bind(&qh, 1..=3, ())
        .map_err(|_| "compositor does not support wlr-foreign-toplevel-management".to_string())?;
    let seat: Option<WlSeat> = globals.bind(&qh, 1..=1, ()).ok();

    let shared = Arc::new(Shared {
        conn: conn.clone(),
        seat: Mutex::new(seat),
        handles: Mutex::new(Vec::new()),
    });
    let mut state = State {
        tx: tx.clone(),
        shared: shared.clone(),
        toplevels: Vec::new(),
        dirty: true,
        finished: false,
    };
    tx.unbounded_send(ToplevelEvent::Ready(ToplevelControl { shared }))
        .map_err(|_| "receiver dropped".to_string())?;

    while !state.finished {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|e| e.to_string())?;
        if state.dirty {
            state.dirty = false;
            state.sync_handles();
            if state
                .tx
                .unbounded_send(ToplevelEvent::Changed(state.snapshot()))
                .is_err()
            {
                break; // subscription dropped
            }
        }
    }
    Ok(())
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSeat, ()> for State {
    fn event(
        _: &mut Self,
        _: &WlSeat,
        _: <WlSeat as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrForeignToplevelManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ZwlrForeignToplevelManagerV1,
        event: zwlr_foreign_toplevel_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_foreign_toplevel_manager_v1::Event::Toplevel { toplevel } => {
                let id = toplevel.id().protocol_id();
                let blank = Toplevel {
                    id,
                    ..Toplevel::default()
                };
                state.toplevels.push(Pending {
                    handle: toplevel,
                    current: blank.clone(),
                    next: blank,
                });
            }
            zwlr_foreign_toplevel_manager_v1::Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, ZwlrForeignToplevelManagerV1, [
        zwlr_foreign_toplevel_manager_v1::EVT_TOPLEVEL_OPCODE => (ZwlrForeignToplevelHandleV1, ()),
    ]);
}

impl Dispatch<ZwlrForeignToplevelHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ZwlrForeignToplevelHandleV1,
        event: zwlr_foreign_toplevel_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use zwlr_foreign_toplevel_handle_v1::Event;
        let Some(idx) = state.toplevels.iter().position(|t| &t.handle == handle) else {
            return;
        };
        let entry = &mut state.toplevels[idx];
        match event {
            Event::Title { title } => entry.next.title = title,
            Event::AppId { app_id } => entry.next.app_id = app_id,
            Event::State { state: raw } => {
                let flags: Vec<u32> = raw
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_ne_bytes(*c))
                    .collect();
                entry.next.maximized = flags.contains(&0);
                entry.next.minimized = flags.contains(&1);
                entry.next.activated = flags.contains(&2);
                entry.next.fullscreen = flags.contains(&3);
            }
            Event::Done => {
                if entry.current != entry.next {
                    entry.current = entry.next.clone();
                    state.dirty = true;
                }
            }
            Event::Closed => {
                let gone = state.toplevels.remove(idx);
                gone.handle.destroy();
                state.dirty = true;
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_background_windows_are_not_news() {
        let window = |id, title: &str, activated| Toplevel {
            id,
            title: title.into(),
            app_id: "app".into(),
            activated,
            ..Toplevel::default()
        };
        let before = [window(1, "a", true), window(2, "b", false)];
        let renamed = [window(1, "a", true), window(2, "b 1 %", false)];
        let switched = [window(1, "a", false), window(2, "b", true)];
        assert_eq!(states(&before), states(&renamed));
        assert_ne!(states(&before), states(&switched));
        assert_eq!(active(&before), active(&renamed));
        assert_ne!(active(&before), active(&switched));
    }
}
