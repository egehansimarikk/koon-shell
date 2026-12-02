//! System-bus integrations (NetworkManager, UPower, logind) via `zbus`.
//!
//! All calls are async and must run on the tokio runtime iced provides
//! (`iced` is built with the `tokio` feature). A single system-bus
//! connection is opened lazily and shared by every caller in the process.

pub mod battery;
pub mod network;
pub mod session;

use tokio::sync::OnceCell;
use zbus::zvariant::ObjectPath;

/// An object path from a compile-time constant.
pub(crate) fn static_path(path: &'static str) -> ObjectPath<'static> {
    ObjectPath::from_static_str_unchecked(path)
}

static SYSTEM: OnceCell<zbus::Connection> = OnceCell::const_new();

/// Shared system-bus connection.
pub async fn system_bus() -> zbus::Result<&'static zbus::Connection> {
    SYSTEM.get_or_try_init(zbus::Connection::system).await
}

/// Read one property of a D-Bus object.
pub(crate) async fn property<T>(
    destination: &'static str,
    path: ObjectPath<'static>,
    interface: &'static str,
    name: &str,
) -> zbus::Result<T>
where
    T: TryFrom<zbus::zvariant::OwnedValue>,
    T::Error: Into<zbus::Error>,
{
    let conn = system_bus().await?;
    let proxy = zbus::Proxy::new(conn, destination, path, interface).await?;
    proxy.get_property(name).await
}
