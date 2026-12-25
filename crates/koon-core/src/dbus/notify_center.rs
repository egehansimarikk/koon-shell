//! Client side of the `koon-notify` notification centre.
//!
//! `koon-notify` always owns [`BUS_NAME`] (`org.koon.Notify`) on the session
//! bus and serves [`INTERFACE`] at [`OBJECT_PATH`], whether or not it also
//! won `org.freedesktop.Notifications` (another daemon, e.g. plasmashell in a
//! nested session, may hold that one; koon-notify then queues for it). The
//! panel uses this interface for the bell icon (count, Do Not Disturb), the
//! Quick Settings tile and to open the history drawer; `koon-settings` uses
//! it for its Do Not Disturb switch.
//!
//! The name has no D-Bus `.service` file, so querying it never autostarts
//! anything. [`stream`] follows the daemon live: it yields `None` while no
//! koon-notify runs and fresh state whenever it appears, Do Not Disturb
//! changes (`DoNotDisturbChanged`) or the history count changes.

use std::collections::HashMap;
use std::time::Duration;

use futures::{Stream, StreamExt, stream};
use zbus::fdo::DBusProxy;
use zbus::zvariant::Value;
use zbus::{MatchRule, MessageStream};

use super::{follow, proxy, session_bus, static_path};

/// Well-known bus name owned by `koon-notify`.
pub const BUS_NAME: &str = "org.koon.Notify";
/// Object path of the Kōon interface.
pub const OBJECT_PATH: &str = "/org/koon/Notify";
/// Kōon control interface served by `koon-notify`.
pub const INTERFACE: &str = "org.koon.Notify";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CenterState {
    /// Do Not Disturb: new notifications go to history without a popup.
    pub dnd: bool,
    /// Notifications in the history drawer.
    pub count: u32,
}

async fn center() -> zbus::Result<zbus::Proxy<'static>> {
    let conn = session_bus().await?;
    proxy(conn, BUS_NAME, static_path(OBJECT_PATH), INTERFACE).await
}

/// `None` when `koon-notify` is not running.
pub async fn state() -> Option<CenterState> {
    let p = center().await.ok()?;
    let dnd: bool = p.call("GetDoNotDisturb", &()).await.ok()?;
    let count: u32 = p.get_property("Count").await.unwrap_or(0);
    Some(CenterState { dnd, count })
}

/// Show a critical notification through whichever daemon owns
/// `org.freedesktop.Notifications` (koon-notify). A failure is only logged.
pub async fn alert(icon: &str, summary: &str, body: &str) {
    const NAME: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";
    let hints: HashMap<&str, Value<'_>> = HashMap::from([("urgency", Value::U8(2))]);
    let actions = Vec::<&str>::new();
    let notification = (
        "Kōon Shell",
        0u32,
        icon,
        summary,
        body,
        actions,
        hints,
        -1i32,
    );
    let reply = async {
        proxy(session_bus().await?, NAME, static_path(PATH), NAME)
            .await?
            .call_method("Notify", &notification)
            .await
    };
    if let Err(err) = reply.await {
        log::warn!("cannot show the notification \"{summary}\": {err}");
    }
}

/// Turn Do Not Disturb on or off.
pub async fn set_dnd(enabled: bool) -> Result<(), String> {
    call("SetDoNotDisturb", enabled).await
}

/// Flip Do Not Disturb; returns the new value.
pub async fn toggle_dnd() -> Result<bool, String> {
    let p = center().await.map_err(|e| e.to_string())?;
    p.call("ToggleDoNotDisturb", &())
        .await
        .map_err(|e| e.to_string())
}

/// Open or close the history drawer.
pub async fn toggle_drawer() -> Result<(), String> {
    call("ToggleDrawer", ()).await
}

/// Remove every notification from history.
pub async fn clear_all() -> Result<(), String> {
    call("ClearAll", ()).await
}

async fn call<B>(method: &str, body: B) -> Result<(), String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let p = center().await.map_err(|e| e.to_string())?;
    p.call_method(method, &body)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Follow the notification centre (use with `Subscription::run`).
///
/// Yields the current state first, then again whenever `koon-notify`
/// appears or leaves the bus or emits a change; consecutive duplicates are
/// skipped.
pub fn stream() -> impl Stream<Item = Option<CenterState>> {
    follow(
        "the notification centre",
        triggers(),
        Duration::ZERO,
        state,
        |a, b| a == b,
    )
}

/// Every event that may change [`state`]: our name changing owner and any
/// signal sent from the Kōon object (`DoNotDisturbChanged`,
/// `PropertiesChanged` for `Count`).
async fn triggers() -> zbus::Result<stream::BoxStream<'static, ()>> {
    let conn = session_bus().await?;
    let owner = DBusProxy::new(conn)
        .await?
        .receive_name_owner_changed_with_args(&[(0, BUS_NAME)])
        .await?
        .map(|_| ())
        .boxed();
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(OBJECT_PATH)?
        .build();
    let signals = MessageStream::for_match_rule(rule, conn, Some(16))
        .await?
        .map(|_| ())
        .boxed();
    Ok(stream::select(owner, signals).boxed())
}
