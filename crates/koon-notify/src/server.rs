//! The D-Bus side: `org.freedesktop.Notifications` (Desktop Notifications
//! Specification 1.2) plus the Kōon control interface `org.koon.Notify`
//! used by the panel and `koon-settings`.
//!
//! `org.koon.Notify` is always owned (a second koon-notify exits). The
//! standard name is requested with replacement and otherwise queued, so
//! koon-notify keeps running (Do Not Disturb, drawer) next to another
//! daemon and takes over notifications as soon as that daemon leaves.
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
use koon_core::dbus::notify_center::{BUS_NAME, INTERFACE, OBJECT_PATH};
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::object_server::SignalEmitter;
use zbus::zvariant::OwnedValue;

use crate::notification::{Notification, RawNotification};

/// The freedesktop notification service name and object.
const FDO_NAME: &str = "org.freedesktop.Notifications";
const FDO_PATH: &str = "/org/freedesktop/Notifications";

static NEXT_ID: AtomicU32 = AtomicU32::new(1);
/// Mirrors of UI state, read by the control interfaces. Do Not Disturb is
/// also written by them, so `GetDoNotDisturb` right after a set or toggle
/// already answers with the new value.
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
    /// `org.koon.Notify` is ours; keep the connection to emit signals. The
    /// flag says whether we also own `org.freedesktop.Notifications` (else
    /// we are queued behind another daemon).
    Ready(zbus::Connection, bool),
    /// Queued until now: `org.freedesktop.Notifications` became ours.
    AcquiredStandardName,
    /// Could not connect, or another koon-notify already runs.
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

/// Legacy control interface at the freedesktop object path (kept for
/// scripts written against koon-shell ≤ 0.1.3); [`Koon`] is the real one.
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
        set_dnd(&self.tx, enabled);
    }

    fn toggle_drawer(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ToggleDrawer);
    }

    fn clear_all(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ClearAll);
    }
}

fn set_dnd(tx: &UnboundedSender<ServerEvent>, enabled: bool) {
    DND.store(enabled, Ordering::Relaxed);
    let _ = tx.unbounded_send(ServerEvent::SetDnd(enabled));
}

/// `org.koon.Notify` at `/org/koon/Notify`, on the always-owned name
/// `org.koon.Notify`.
struct Koon {
    tx: UnboundedSender<ServerEvent>,
}

#[zbus::interface(name = "org.koon.Notify")]
impl Koon {
    fn get_do_not_disturb(&self) -> bool {
        DND.load(Ordering::Relaxed)
    }

    fn set_do_not_disturb(&self, enabled: bool) {
        set_dnd(&self.tx, enabled);
    }

    /// Flip Do Not Disturb and return the new value.
    fn toggle_do_not_disturb(&self) -> bool {
        let enabled = !DND.load(Ordering::Relaxed);
        set_dnd(&self.tx, enabled);
        enabled
    }

    fn toggle_drawer(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ToggleDrawer);
    }

    fn clear_all(&self) {
        let _ = self.tx.unbounded_send(ServerEvent::ClearAll);
    }

    #[zbus(property)]
    fn do_not_disturb(&self) -> bool {
        DND.load(Ordering::Relaxed)
    }

    /// Notifications in the history drawer.
    #[zbus(property)]
    fn count(&self) -> u32 {
        COUNT.load(Ordering::Relaxed)
    }

    #[zbus(signal, name = "DoNotDisturbChanged")]
    async fn dnd_changed(emitter: &SignalEmitter<'_>, enabled: bool) -> zbus::Result<()>;
}

type Acquired = zbus::fdo::NameAcquiredStream;

async fn start(
    tx: UnboundedSender<ServerEvent>,
) -> zbus::Result<(zbus::Connection, bool, Acquired)> {
    debug_assert_eq!(INTERFACE, "org.koon.Notify");
    let conn = zbus::connection::Builder::session()?
        .serve_at(FDO_PATH, Notifications { tx: tx.clone() })?
        .serve_at(FDO_PATH, Center { tx: tx.clone() })?
        .serve_at(OBJECT_PATH, Koon { tx })?
        .build()
        .await?;

    // Our own name first: it says "a koon-notify runs" and must be unique.
    match conn
        .request_name_with_flags(BUS_NAME, RequestNameFlags::DoNotQueue.into())
        .await?
    {
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner => {}
        _ => return Err(zbus::Error::NameTaken),
    }

    // The standard name may be held by another daemon (plasmashell, mako…):
    // try to replace it, else wait in the queue and take over when it goes.
    let acquired = DBusProxy::new(&conn)
        .await?
        .receive_name_acquired_with_args(&[(0, FDO_NAME)])
        .await?;
    let reply = conn
        .request_name_with_flags(FDO_NAME, RequestNameFlags::ReplaceExisting.into())
        .await?;
    let primary = matches!(
        reply,
        RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner
    );
    Ok((conn, primary, acquired))
}

/// Own the bus names and yield server events (use with `Subscription::run`).
pub fn stream() -> impl Stream<Item = ServerEvent> {
    iced::stream::channel(64, async |mut output| {
        let (tx, rx) = unbounded();
        let (conn, primary, acquired) = match start(tx).await {
            Ok(started) => started,
            Err(err) => {
                let _ = output.send(ServerEvent::Failed(err.to_string())).await;
                return;
            }
        };
        let _ = output.send(ServerEvent::Ready(conn.clone(), primary)).await;
        let acquired = acquired.map(|_| ServerEvent::AcquiredStandardName);
        let mut events = futures::stream::select(rx, acquired);
        while let Some(event) = events.next().await {
            if output.send(event).await.is_err() {
                break;
            }
        }
        drop(conn);
    })
}

/// Tell clients that Do Not Disturb changed: `DoNotDisturbChanged` plus
/// `PropertiesChanged` on both control interfaces.
pub async fn emit_dnd(conn: zbus::Connection, enabled: bool) -> Result<(), String> {
    let server = conn.object_server();
    let koon = server
        .interface::<_, Koon>(OBJECT_PATH)
        .await
        .map_err(|e| e.to_string())?;
    Koon::dnd_changed(koon.signal_emitter(), enabled)
        .await
        .map_err(|e| e.to_string())?;
    koon.get()
        .await
        .do_not_disturb_changed(koon.signal_emitter())
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(center) = server.interface::<_, Center>(FDO_PATH).await {
        let _ = center
            .get()
            .await
            .do_not_disturb_changed(center.signal_emitter())
            .await;
    }
    Ok(())
}

/// Tell clients that the history count changed (`PropertiesChanged`).
pub async fn emit_count(conn: zbus::Connection) -> Result<(), String> {
    let server = conn.object_server();
    let koon = server
        .interface::<_, Koon>(OBJECT_PATH)
        .await
        .map_err(|e| e.to_string())?;
    koon.get()
        .await
        .count_changed(koon.signal_emitter())
        .await
        .map_err(|e| e.to_string())?;
    if let Ok(center) = server.interface::<_, Center>(FDO_PATH).await {
        let _ = center
            .get()
            .await
            .count_changed(center.signal_emitter())
            .await;
    }
    Ok(())
}

/// Emit `NotificationClosed(id, reason)`.
pub async fn emit_closed(
    conn: zbus::Connection,
    id: u32,
    reason: CloseReason,
) -> Result<(), String> {
    let emitter = SignalEmitter::new(&conn, FDO_PATH).map_err(|e| e.to_string())?;
    Notifications::notification_closed(&emitter, id, reason as u32)
        .await
        .map_err(|e| e.to_string())
}

/// Emit `ActionInvoked(id, key)`.
pub async fn emit_action(conn: zbus::Connection, id: u32, key: String) -> Result<(), String> {
    let emitter = SignalEmitter::new(&conn, FDO_PATH).map_err(|e| e.to_string())?;
    Notifications::action_invoked(&emitter, id, &key)
        .await
        .map_err(|e| e.to_string())
}
