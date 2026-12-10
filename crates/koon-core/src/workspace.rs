//! Workspace tracking via `ext-workspace-v1` (sway's and niri's newer
//! releases). Wayfire 0.11 does not offer it yet: the stream then reports
//! no workspaces and the indicators stay hidden.
//!
//! Works like [`crate::toplevel`]: [`stream`] runs a dedicated Wayland
//! connection on a background thread. The first event is
//! [`WorkspaceEvent::Ready`] with a cloneable [`WorkspaceControl`]; every
//! change yields the full, ordered list of workspaces.
//!
//! ```ignore
//! iced::Subscription::run(koon_core::workspace::stream).map(Message::Workspaces)
//! ```

use std::sync::{Arc, Mutex};

use futures::Stream;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use wayland_client::globals::{GlobalListContents, registry_queue_init};
use wayland_client::protocol::wl_registry;
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum, event_created_child};
use wayland_protocols::ext::workspace::v1::client::{
    ext_workspace_group_handle_v1::{self, ExtWorkspaceGroupHandleV1},
    ext_workspace_handle_v1::{self, ExtWorkspaceHandleV1},
    ext_workspace_manager_v1::{self, ExtWorkspaceManagerV1},
};

/// One workspace as reported by the compositor.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Workspace {
    /// Protocol object id; stable while the workspace exists.
    pub id: u32,
    pub name: String,
    pub active: bool,
    pub urgent: bool,
    pub hidden: bool,
    /// Position in the compositor's grid, when it reports one.
    pub coordinates: Vec<u32>,
}

#[derive(Debug, Clone)]
pub enum WorkspaceEvent {
    Ready(WorkspaceControl),
    /// Every visible workspace, in display order, after any change.
    Changed(Arc<Vec<Workspace>>),
    /// The compositor lacks the protocol or the connection failed.
    Unavailable(String),
}

/// Thread-safe handle to switch workspaces.
#[derive(Clone)]
pub struct WorkspaceControl {
    shared: Arc<Shared>,
}

impl std::fmt::Debug for WorkspaceControl {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("WorkspaceControl")
    }
}

struct Shared {
    conn: Connection,
    manager: ExtWorkspaceManagerV1,
    handles: Mutex<Vec<(u32, ExtWorkspaceHandleV1)>>,
}

impl WorkspaceControl {
    /// Switch to workspace `id`.
    pub fn activate(&self, id: u32) {
        if let Ok(handles) = self.shared.handles.lock()
            && let Some((_, h)) = handles.iter().find(|(i, _)| *i == id)
        {
            h.activate();
            self.shared.manager.commit();
        }
        let _ = self.shared.conn.flush();
    }
}

/// Start tracking. Safe to call from `iced::Subscription::run`.
pub fn stream() -> impl Stream<Item = WorkspaceEvent> {
    let (tx, rx) = unbounded();
    let spawn = std::thread::Builder::new()
        .name("koon-workspace".into())
        .spawn({
            let tx = tx.clone();
            move || {
                if let Err(err) = run(tx.clone()) {
                    log::info!("workspace indicator unavailable: {err}");
                    let _ = tx.unbounded_send(WorkspaceEvent::Unavailable(err));
                }
            }
        });
    if let Err(err) = spawn {
        let _ = tx.unbounded_send(WorkspaceEvent::Unavailable(err.to_string()));
    }
    rx
}

struct Entry {
    handle: ExtWorkspaceHandleV1,
    /// Creation order, the fallback sort key.
    serial: usize,
    current: Workspace,
    next: Workspace,
}

struct State {
    entries: Vec<Entry>,
    created: usize,
    dirty: bool,
    finished: bool,
}

impl State {
    fn snapshot(&self) -> Arc<Vec<Workspace>> {
        let mut list: Vec<(&Vec<u32>, usize, Workspace)> = self
            .entries
            .iter()
            .filter(|e| !e.current.hidden)
            .map(|e| (&e.current.coordinates, e.serial, e.current.clone()))
            .collect();
        list.sort_by(|a, b| a.0.cmp(b.0).then(a.1.cmp(&b.1)));
        Arc::new(list.into_iter().map(|(_, _, w)| w).collect())
    }
}

fn run(tx: UnboundedSender<WorkspaceEvent>) -> Result<(), String> {
    let conn = Connection::connect_to_env().map_err(|e| e.to_string())?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(|e| e.to_string())?;
    let qh = queue.handle();
    let manager: ExtWorkspaceManagerV1 = globals
        .bind(&qh, 1..=1, ())
        .map_err(|_| "compositor does not support ext-workspace-v1".to_string())?;

    let shared = Arc::new(Shared {
        conn: conn.clone(),
        manager,
        handles: Mutex::new(Vec::new()),
    });
    let mut state = State {
        entries: Vec::new(),
        created: 0,
        dirty: false,
        finished: false,
    };
    tx.unbounded_send(WorkspaceEvent::Ready(WorkspaceControl {
        shared: shared.clone(),
    }))
    .map_err(|_| "receiver dropped".to_string())?;

    while !state.finished {
        queue
            .blocking_dispatch(&mut state)
            .map_err(|e| e.to_string())?;
        if state.dirty {
            state.dirty = false;
            if let Ok(mut handles) = shared.handles.lock() {
                *handles = state
                    .entries
                    .iter()
                    .map(|e| (e.current.id, e.handle.clone()))
                    .collect();
            }
            let snapshot = state.snapshot();
            log::debug!(
                "workspaces: {:?}",
                snapshot
                    .iter()
                    .map(|w| (w.name.as_str(), w.active))
                    .collect::<Vec<_>>()
            );
            if tx
                .unbounded_send(WorkspaceEvent::Changed(snapshot))
                .is_err()
            {
                break;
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

impl Dispatch<ExtWorkspaceManagerV1, ()> for State {
    fn event(
        state: &mut Self,
        _: &ExtWorkspaceManagerV1,
        event: ext_workspace_manager_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_manager_v1::Event;
        match event {
            Event::Workspace { workspace } => {
                let blank = Workspace {
                    id: workspace.id().protocol_id(),
                    ..Workspace::default()
                };
                state.entries.push(Entry {
                    handle: workspace,
                    serial: state.created,
                    current: blank.clone(),
                    next: blank,
                });
                state.created += 1;
            }
            // All pending workspace state is applied atomically on `done`.
            Event::Done => {
                for entry in &mut state.entries {
                    if entry.current != entry.next {
                        entry.current = entry.next.clone();
                        state.dirty = true;
                    }
                }
            }
            Event::Finished => state.finished = true,
            _ => {}
        }
    }

    event_created_child!(State, ExtWorkspaceManagerV1, [
        ext_workspace_manager_v1::EVT_WORKSPACE_GROUP_OPCODE => (ExtWorkspaceGroupHandleV1, ()),
        ext_workspace_manager_v1::EVT_WORKSPACE_OPCODE => (ExtWorkspaceHandleV1, ()),
    ]);
}

impl Dispatch<ExtWorkspaceGroupHandleV1, ()> for State {
    fn event(
        _: &mut Self,
        _: &ExtWorkspaceGroupHandleV1,
        _: ext_workspace_group_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ExtWorkspaceHandleV1, ()> for State {
    fn event(
        state: &mut Self,
        handle: &ExtWorkspaceHandleV1,
        event: ext_workspace_handle_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        use ext_workspace_handle_v1::Event;
        let Some(idx) = state.entries.iter().position(|e| &e.handle == handle) else {
            return;
        };
        let entry = &mut state.entries[idx];
        match event {
            Event::Name { name } => entry.next.name = name,
            Event::Coordinates { coordinates } => {
                entry.next.coordinates = coordinates
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|c| u32::from_ne_bytes(*c))
                    .collect();
            }
            Event::State { state: raw } => {
                let bits = match raw {
                    WEnum::Value(s) => s.bits(),
                    WEnum::Unknown(u) => u,
                };
                entry.next.active = bits & 1 != 0;
                entry.next.urgent = bits & 2 != 0;
                entry.next.hidden = bits & 4 != 0;
            }
            Event::Removed => {
                let gone = state.entries.remove(idx);
                gone.handle.destroy();
                state.dirty = true;
            }
            _ => {}
        }
    }
}
