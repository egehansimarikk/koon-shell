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

use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{FutureExt, SinkExt, Stream, StreamExt};
use tokio::sync::OnceCell;
use zbus::fdo::DBusProxy;
use zbus::proxy::CacheProperties;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{MatchRule, MessageStream};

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

/// Property changes of system-bus objects at or below `path`, and `service`
/// starting or stopping.
async fn changes(
    service: &'static str,
    path: &'static str,
) -> zbus::Result<BoxStream<'static, ()>> {
    let conn = system_bus().await?;
    let owner = DBusProxy::new(conn)
        .await?
        .receive_name_owner_changed_with_args(&[(0, service)])
        .await?
        .map(|_| ());
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .path_namespace(path)?
        .build();
    let properties = MessageStream::for_match_rule(rule, conn, Some(32))
        .await?
        .map(|_| ());
    Ok(stream::select(owner, properties).boxed())
}

/// The state `query` returns, now and whenever a change of `service`'s
/// objects below `path` makes `same` say it is a different one. Changes come
/// in bursts: `settle` is how long one may last before the next query.
pub(crate) fn watch<T, F>(
    service: &'static str,
    path: &'static str,
    settle: Duration,
    query: fn() -> F,
    same: fn(&T, &T) -> bool,
) -> impl Stream<Item = T>
where
    T: Clone + Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    follow(service, changes(service, path), settle, query, same)
}

/// [`watch`] with the `changes` to query after given as a stream; `what`
/// names it in the log.
pub(crate) fn follow<T, F>(
    what: &'static str,
    changes: impl Future<Output = zbus::Result<BoxStream<'static, ()>>> + Send + 'static,
    settle: Duration,
    query: fn() -> F,
    same: fn(&T, &T) -> bool,
) -> impl Stream<Item = T>
where
    T: Clone + Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    iced::stream::channel(4, async move |mut output| {
        let mut changes = match changes.await {
            Ok(changes) => changes,
            Err(err) => {
                log::warn!("cannot follow {what}: {err}");
                stream::empty().boxed()
            }
        };
        let mut last: Option<T> = None;
        loop {
            let now = query().await;
            if last.as_ref().is_none_or(|last| !same(last, &now)) {
                last = Some(now.clone());
                if output.send(now).await.is_err() {
                    return;
                }
            }
            if changes.next().await.is_none() {
                return;
            }
            tokio::time::sleep(settle).await;
            while let Some(Some(())) = changes.next().now_or_never() {}
        }
    })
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
