//! D-Bus integrations via `zbus`.
//!
//! System bus: NetworkManager (status, Wi-Fi), UPower (battery), logind
//! (power actions, brightness), BlueZ (Bluetooth), power-profiles-daemon.
//! Session bus: MPRIS2 media players, the `koon-notify` notification
//! centre, the StatusNotifierItem system tray (watcher + host) and the
//! koon-apps services ([`apps`]).
//!
//! All calls are async and must run on the tokio runtime iced provides
//! (`iced` is built with the `tokio` feature). One connection per bus is
//! opened lazily and shared by every caller in the process; proxies are
//! created without property caching so a one-shot query doesn't install
//! signal match rules.

pub mod apps;
pub mod battery;
pub mod bluetooth;
pub mod mpris;
pub mod network;
pub mod notify_center;
pub mod power_profiles;
pub mod session;
pub mod shell;
pub mod tray;

use tokio::sync::OnceCell;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};

/// An object path from a compile-time constant.
pub(crate) fn static_path(path: &'static str) -> ObjectPath<'static> {
    ObjectPath::from_static_str_unchecked(path)
}

static SYSTEM: OnceCell<zbus::Connection> = OnceCell::const_new();
static SESSION: OnceCell<zbus::Connection> = OnceCell::const_new();

/// Shared system-bus connection.
pub async fn system_bus() -> zbus::Result<&'static zbus::Connection> {
    SYSTEM.get_or_try_init(zbus::Connection::system).await
}

/// Shared session-bus connection.
pub async fn session_bus() -> zbus::Result<&'static zbus::Connection> {
    SESSION.get_or_try_init(zbus::Connection::session).await
}

/// A proxy that never caches properties (cheap for one-shot calls).
pub(crate) async fn proxy<'a>(
    conn: &zbus::Connection,
    destination: &'a str,
    path: ObjectPath<'a>,
    interface: &'a str,
) -> zbus::Result<zbus::Proxy<'a>> {
    zbus::proxy::Builder::<zbus::Proxy<'a>>::new(conn)
        .destination(destination)?
        .path(path)?
        .interface(interface)?
        .cache_properties(CacheProperties::No)
        .build()
        .await
}

/// Read one property of an object on the system bus.
pub(crate) async fn property<T>(
    destination: &str,
    path: ObjectPath<'_>,
    interface: &str,
    name: &str,
) -> zbus::Result<T>
where
    T: TryFrom<OwnedValue>,
    T::Error: Into<zbus::Error>,
{
    let conn = system_bus().await?;
    proxy(conn, destination, path, interface)
        .await?
        .get_property(name)
        .await
}

/// Write one property of an object on the system bus.
pub(crate) async fn set_property<'v, V>(
    destination: &str,
    path: ObjectPath<'_>,
    interface: &str,
    name: &str,
    value: V,
) -> Result<(), String>
where
    V: Into<Value<'v>> + serde::Serialize + zbus::zvariant::DynamicType + 'v,
{
    let conn = system_bus().await.map_err(|e| e.to_string())?;
    proxy(conn, destination, path, interface)
        .await
        .map_err(|e| e.to_string())?
        .set_property(name, value)
        .await
        .map_err(|e| e.to_string())
}
