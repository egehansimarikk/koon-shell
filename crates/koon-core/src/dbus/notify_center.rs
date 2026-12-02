//! Client side of the `koon-notify` notification centre.
//!
//! `koon-notify` owns `org.freedesktop.Notifications` on the session bus and,
//! next to the standard interface, serves [`CENTER_INTERFACE`] at the same
//! object path. The panel uses it for the bell icon (count, Do Not Disturb)
//! and to open the history drawer. If another daemon (mako, dunst…) owns the
//! name, [`state`] returns `None` and the panel hides the bell.

use super::{proxy, session_bus, static_path};

/// Well-known bus name of the freedesktop notification service.
pub const BUS_NAME: &str = "org.freedesktop.Notifications";
/// Object path of both the standard and the Kōon interface.
pub const OBJECT_PATH: &str = "/org/freedesktop/Notifications";
/// Kōon-specific control interface served by `koon-notify`.
pub const CENTER_INTERFACE: &str = "org.koon.NotificationCenter";

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CenterState {
    /// Do Not Disturb: new notifications go to history without a popup.
    pub dnd: bool,
    /// Notifications in the history drawer.
    pub count: u32,
}

async fn center() -> zbus::Result<zbus::Proxy<'static>> {
    let conn = session_bus().await?;
    proxy(conn, BUS_NAME, static_path(OBJECT_PATH), CENTER_INTERFACE).await
}

/// `None` when `koon-notify` is not the running notification daemon.
pub async fn state() -> Option<CenterState> {
    let p = center().await.ok()?;
    let dnd: bool = p.get_property("DoNotDisturb").await.ok()?;
    let count: u32 = p.get_property("Count").await.unwrap_or(0);
    Some(CenterState { dnd, count })
}

/// Turn Do Not Disturb on or off.
pub async fn set_dnd(enabled: bool) -> Result<(), String> {
    call("SetDoNotDisturb", enabled).await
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
