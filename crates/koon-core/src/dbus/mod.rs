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
//!
//! zbus reads replies and signals of a connection in one task, which waits
//! while the queue of any [`MessageStream`] is full. A stream that isn't
//! polled while its consumer waits for a reply therefore hangs every call of
//! the process: wrap it in [`drain`] (or use [`follow`]).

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

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{FutureExt, SinkExt, Stream, StreamExt};
use tokio::sync::{Notify, OnceCell};
use tokio::task::JoinSet;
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
static PATIENT: OnceCell<zbus::Connection> = OnceCell::const_new();

/// A service that takes longer to answer is treated as failed. Long enough
/// for one that D-Bus has to start first.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(10);
/// The same for calls that wait for the user (polkit) or for a device.
const PATIENT_TIMEOUT: Duration = Duration::from_secs(300);

/// Shared system-bus connection.
pub async fn system_bus() -> zbus::Result<&'static zbus::Connection> {
    SYSTEM
        .get_or_try_init(async || {
            with_timeout(zbus::connection::Builder::system()?, ANSWER_TIMEOUT).await
        })
        .await
}

/// System-bus connection for calls that may ask the user for a password or
/// wait for a device. zbus knows only one timeout per connection.
pub(crate) async fn patient_system_bus() -> zbus::Result<&'static zbus::Connection> {
    PATIENT
        .get_or_try_init(async || {
            with_timeout(zbus::connection::Builder::system()?, PATIENT_TIMEOUT).await
        })
        .await
}

/// Shared session-bus connection.
pub async fn session_bus() -> zbus::Result<&'static zbus::Connection> {
    SESSION
        .get_or_try_init(async || {
            with_timeout(zbus::connection::Builder::session()?, ANSWER_TIMEOUT).await
        })
        .await
}

async fn with_timeout(
    builder: zbus::connection::Builder<'_>,
    limit: Duration,
) -> zbus::Result<zbus::Connection> {
    builder.method_timeout(limit).build().await
}

/// Items of a [`drain`]ed stream that nobody has looked at yet.
struct Pending<T> {
    /// The items, and whether the source has ended.
    items: Mutex<(VecDeque<T>, bool)>,
    changed: Notify,
}

impl<T> Pending<T> {
    fn update(&self, f: impl FnOnce(&mut (VecDeque<T>, bool))) {
        f(&mut self.items.lock().unwrap_or_else(PoisonError::into_inner));
        self.changed.notify_one();
    }

    async fn next(&self) -> Option<T> {
        loop {
            {
                let mut items = self.items.lock().unwrap_or_else(PoisonError::into_inner);
                if let Some(item) = items.0.pop_front() {
                    return Some(item);
                }
                if items.1 {
                    return None;
                }
            }
            self.changed.notified().await;
        }
    }
}

/// `source`, read by a task of its own so that it never waits for the
/// consumer. An item equal to one that is still pending is dropped: whoever
/// handles that one reads the state after both.
pub(crate) fn drain<T: PartialEq + Send + 'static>(
    mut source: BoxStream<'static, T>,
) -> BoxStream<'static, T> {
    let pending = Arc::new(Pending {
        items: Mutex::new((VecDeque::new(), false)),
        changed: Notify::new(),
    });
    // Ends with the returned stream.
    let mut task = JoinSet::new();
    let sink = pending.clone();
    task.spawn(async move {
        while let Some(item) = source.next().await {
            sink.update(|(items, _)| {
                if !items.contains(&item) {
                    items.push_back(item);
                }
            });
        }
        sink.update(|(_, ended)| *ended = true);
    });
    stream::unfold((pending, task), async |(pending, task)| {
        let item = pending.next().await?;
        Some((item, (pending, task)))
    })
    .boxed()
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
            Ok(changes) => drain(changes),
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

/// Write one property of an object on the system bus. polkit may ask the
/// user first.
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
    let conn = patient_system_bus().await.map_err(|e| e.to_string())?;
    proxy(conn, destination, path, interface)
        .await
        .map_err(|e| e.to_string())?
        .set_property(name, value)
        .await
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::OnceLock;

    use super::*;
    use zbus::object_server::SignalEmitter;

    const PATH: &str = "/org/koon/Test";
    const TEST: &str = "org.koon.Test";

    /// A service that emits many changes before it answers.
    struct Busy;

    #[zbus::interface(name = "org.koon.Test")]
    impl Busy {
        async fn state(&self, #[zbus(signal_emitter)] emitter: SignalEmitter<'_>) -> u32 {
            for _ in 0..500 {
                let _ = Self::changed(&emitter).await;
            }
            7
        }

        async fn hang(&self) {
            std::future::pending::<()>().await;
        }

        #[zbus(signal)]
        async fn changed(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
    }

    async fn connect(limit: Duration) -> (zbus::Connection, zbus::Connection) {
        let (ours, theirs) = tokio::net::UnixStream::pair().unwrap();
        let service = zbus::connection::Builder::unix_stream(theirs)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(PATH, Busy)
            .unwrap();
        let client = zbus::connection::Builder::unix_stream(ours).p2p();
        tokio::try_join!(service.build(), with_timeout(client, limit)).unwrap()
    }

    #[tokio::test]
    async fn a_burst_of_changes_does_not_block_the_query_after_it() {
        static CLIENT: OnceLock<zbus::Connection> = OnceLock::new();
        async fn query() -> Option<u32> {
            let conn = CLIENT.get()?;
            let reply = conn.call_method(None::<&str>, PATH, Some(TEST), "State", &());
            reply.await.ok()?.body().deserialize().ok()
        }
        let (_service, client) = connect(Duration::from_secs(5)).await;
        let changes = {
            let client = client.clone();
            async move {
                let rule = MatchRule::builder()
                    .interface(TEST)?
                    .member("Changed")?
                    .build();
                let signals = MessageStream::for_match_rule(rule, &client, Some(4)).await?;
                Ok(signals.map(|_| ()).boxed())
            }
        };
        CLIENT.set(client).unwrap();
        let states = follow("test", changes, Duration::ZERO, query, |a, b| a == b);
        let mut states = std::pin::pin!(states);
        let first = tokio::time::timeout(Duration::from_secs(10), states.next()).await;
        assert_eq!(first, Ok(Some(Some(7))));
    }

    #[tokio::test]
    async fn a_service_that_never_answers_is_an_error() {
        let (_service, client) = connect(Duration::from_millis(50)).await;
        let reply = client.call_method(None::<&str>, PATH, Some(TEST), "Hang", &());
        let reply = tokio::time::timeout(Duration::from_secs(5), reply).await;
        assert!(reply.expect("still waiting").is_err());
    }

    #[tokio::test]
    async fn repeated_changes_are_kept_once_and_in_order() {
        let mut changes = drain(stream::iter([1, 2, 1, 1, 3, 2]).boxed());
        // Let everything arrive before looking.
        tokio::time::sleep(Duration::from_millis(20)).await;
        let mut seen = Vec::new();
        while let Some(change) = changes.next().await {
            seen.push(change);
        }
        assert_eq!(seen, [1, 2, 3]);
    }

    #[tokio::test]
    async fn dropping_the_consumer_ends_the_source() {
        let source = std::sync::Arc::new(());
        let held = source.clone();
        let changes = drain(
            stream::pending::<()>()
                .map(move |()| drop(held.clone()))
                .boxed(),
        );
        tokio::task::yield_now().await;
        drop(changes);
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert_eq!(std::sync::Arc::strong_count(&source), 1);
    }
}
