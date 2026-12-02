//! The D-Bus side: `org.freedesktop.Notifications` (Desktop Notifications
//! Specification 1.2) plus the Kōon control interface used by the panel.
//!
//! Method calls arrive on zbus' executor; they are turned into
//! [`ServerEvent`]s and forwarded to the iced app through [`stream`]. Notify
//! must answer with an id synchronously, so ids come from an atomic counter
//! here. Do Not Disturb and the history count are mirrored in atomics so the
//! control interface can report them without a round trip through the UI.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::{SinkExt, Stream, StreamExt};
use koon_core::dbus::notify_center::{BUS_NAME, CENTER_INTERFACE, OBJECT_PATH};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

use crate::notification::{Notification, RawNotification};

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// Mirrors of UI state, read by [`Center`] properties.
pub static DND: AtomicBool = AtomicBool::new(false);
pub static COUNT: AtomicU32 = AtomicU32::new(0);

/// Why a notification was closed (spec values).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloseReason {
    Expired = 1,
    Dismissed = 2,
    Requested = 3,
}

#[derive(Debug, Clone)]
pub enum ServerEvent {
    /// The bus name is ours; keep the connection to emit signals.
    Ready(zbus::Connection),
    /// Could not own `org.freedesktop.Notifications`.
    Failed(String),
    Notify(Box<Notification>),
    Close(u32),
    ToggleDrawer,
    ClearAll,
    SetDnd(bool),
}

struct Notifications {
    tx: UnboundedSender<ServerEvent>,
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Notifications {
    #[allow(clippy::too_many_arguments)]
    async fn notify(
        &self,
        app_name: String,
        replaces_id: u32,
        app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, OwnedValue>,
        expire_timeout: i32,
    ) -> u32 {
        let id = if replaces_id != 0 {
            replaces_id
        } else {
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        };
        let raw = RawNotification {
            id,
            app_name,
            app_icon,
            summary,
            body,
            actions,
            hints,
            expire_timeout,
        };
        let _ = self
            .tx
            .unbounded_send(ServerEvent::Notify(Box::new(Notification::from_raw(raw))));
        id
    }

    async fn close_notification(&self, id: u32) {
        let _ = self.tx.unbounded_send(ServerEvent::Close(id));
    }

    fn get_capabilities(&self) -> Vec<String> {
        [
            "actions",
            "body",
            "body-markup",
            "icon-static",
            "persistence",
        ]
        .into_iter()
        .map(String::from)
        .collect()
    }

    fn get_server_information(&self) -> (String, String, String, String) {
        (
            "koon-notify".into(),
            "Kōon".into(),
            env!("CARGO_PKG_VERSION").into(),
            "1.2".into(),
        )
    }

    #[zbus(signal)]
    async fn notification_closed(
        emitter: &SignalEmitter<'_>,
        id: u32,
        reason: u32,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn action_invoked(
        emitter: &SignalEmitter<'_>,
        id: u32,
        action_key: &str,
    ) -> zbus::Result<()>;
}

struct Center {
    tx: UnboundedSender<ServerEvent>,
}

#[zbus::interface(name = "org.koon.NotificationCenter")]
impl Center {
    #[zbus(property)]
    fn do_not_disturb(&self) -> bool {
        DND.load(Ordering::Relaxed)
    }

    #[zbus(property)]
    fn count(&self) -> u32 {
        COUNT.load(Ordering::Relaxed)
    }

    fn set_do_not_disturb(&self, enabled: bool) {
        let _ = self.tx.unbounded_send(ServerEvent::SetDnd(enabled));
    }

    fn toggle_drawer(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ToggleDrawer);
    }

    fn clear_all(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ClearAll);
    }
}

async fn start(tx: UnboundedSender<ServerEvent>) -> zbus::Result<zbus::Connection> {
    debug_assert_eq!(CENTER_INTERFACE, "org.koon.NotificationCenter");
    zbus::connection::Builder::session()?
        .serve_at(OBJECT_PATH, Notifications { tx: tx.clone() })?
        .serve_at(OBJECT_PATH, Center { tx })?
        .name(BUS_NAME)?
        .build()
        .await
}

/// Own the bus name and yield server events (use with `Subscription::run`).
pub fn stream() -> impl Stream<Item = ServerEvent> {
    iced::stream::channel(64, async |mut output| {
        let (tx, mut rx) = unbounded();
        let conn = match start(tx).await {
            Ok(conn) => conn,
            Err(err) => {
                let _ = output.send(ServerEvent::Failed(err.to_string())).await;
                return;
            }
        };
        let _ = output.send(ServerEvent::Ready(conn.clone())).await;
        while let Some(event) = rx.next().await {
            if output.send(event).await.is_err() {
                break;
            }
        }
        drop(conn);
    })
}

/// Emit `NotificationClosed(id, reason)`.
pub async fn emit_closed(
    conn: zbus::Connection,
    id: u32,
    reason: CloseReason,
) -> Result<(), String> {
    let emitter = SignalEmitter::new(&conn, OBJECT_PATH).map_err(|e| e.to_string())?;
    Notifications::notification_closed(&emitter, id, reason as u32)
        .await
        .map_err(|e| e.to_string())
}

/// Emit `ActionInvoked(id, key)`.
pub async fn emit_action(conn: zbus::Connection, id: u32, key: String) -> Result<(), String> {
    let emitter = SignalEmitter::new(&conn, OBJECT_PATH).map_err(|e| e.to_string())?;
    Notifications::action_invoked(&emitter, id, &key)
        .await
        .map_err(|e| e.to_string())
}
