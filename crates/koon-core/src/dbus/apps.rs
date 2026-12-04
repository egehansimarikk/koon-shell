//! Client side of the koon-apps services shown in the panel:
//! `org.koon.Perf`, `org.koon.Hub`, `org.koon.Audio` and `org.koon.Capture`.
//!
//! Each service is on the session bus only while its app (or the replay
//! daemon) runs. The streams here yield `None` while it is away and fresh
//! state when it appears or signals a change; a missing service is normal and
//! is not logged. A name is only queried while it has an owner, so nothing is
//! ever D-Bus activated. (`org.koon.Wall` is handled by [`crate::accent`].)

use futures::{Stream, StreamExt, future, stream};
use zbus::fdo::DBusProxy;
use zbus::names::BusName;
use zbus::{MatchRule, MessageStream};

use super::power_profiles::PowerProfile;
use super::{proxy, session_bus, static_path};

/// A koon-apps service: its bus name (also the interface) and object path.
#[derive(Debug, Clone, Copy)]
struct Service {
    name: &'static str,
    path: &'static str,
}

const PERF: Service = Service {
    name: "org.koon.Perf",
    path: "/org/koon/Perf",
};
const HUB: Service = Service {
    name: "org.koon.Hub",
    path: "/org/koon/Hub",
};
const AUDIO: Service = Service {
    name: "org.koon.Audio",
    path: "/org/koon/Audio",
};
const CAPTURE: Service = Service {
    name: "org.koon.Capture",
    path: "/org/koon/Capture",
};

/// What `koon-perf` publishes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Perf {
    pub profile: Option<PowerProfile>,
    /// `None` while the GPU mode is unknown.
    pub gpu: Option<String>,
    /// A GPU mode switch waits for a logout or reboot.
    pub action_required: bool,
}

/// What `koon-audio` publishes about the default output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Audio {
    /// Percent; may exceed 100.
    pub volume: u32,
    pub muted: bool,
    pub eq_enabled: bool,
}

/// Short label for a `supergfxctl` mode name.
pub fn gpu_label(mode: &str) -> Option<String> {
    let label = match mode {
        "" | "Unknown" => return None,
        "AsusMuxDgpu" => "Dedicated",
        "Vfio" => "VFIO",
        "AsusEgpu" => "eGPU",
        "NvidiaNoModeset" => "NVIDIA",
        other => other,
    };
    Some(label.to_owned())
}

/// A proxy for `service`, only if somebody owns its name.
async fn running(service: Service) -> Option<zbus::Proxy<'static>> {
    let conn = session_bus().await.ok()?;
    let bus = DBusProxy::new(conn).await.ok()?;
    let name = BusName::try_from(service.name).ok()?;
    if !bus.name_has_owner(name).await.ok()? {
        return None;
    }
    proxy(conn, service.name, static_path(service.path), service.name)
        .await
        .ok()
}

async fn perf() -> Option<Perf> {
    let p = running(PERF).await?;
    let profile: String = p.get_property("ActiveProfile").await.ok()?;
    let gpu: String = p.get_property("GpuMode").await.ok()?;
    Some(Perf {
        profile: PowerProfile::from_id(&profile),
        gpu: gpu_label(&gpu),
        action_required: p.get_property("ActionRequired").await.unwrap_or(false),
    })
}

async fn updates() -> Option<u32> {
    running(HUB)
        .await?
        .get_property("PendingUpdates")
        .await
        .ok()
}

async fn audio() -> Option<Audio> {
    let p = running(AUDIO).await?;
    // koon-audio publishes an all-zero placeholder until its first query of
    // the sound server; it has no sink name.
    let sink: String = p.get_property("SinkName").await.ok()?;
    if sink.is_empty() {
        return None;
    }
    Some(Audio {
        volume: p.get_property("Volume").await.ok()?,
        muted: p.get_property("Muted").await.ok()?,
        eq_enabled: p.get_property("EqEnabled").await.ok()?,
    })
}

async fn replay_active() -> Option<bool> {
    running(CAPTURE)
        .await?
        .get_property("ReplayActive")
        .await
        .ok()
}

/// Every event that may change a service's state: its name changing owner and
/// any signal from its object (its own signals and `PropertiesChanged`).
/// Bursts are collapsed into one item.
async fn triggers(service: Service) -> zbus::Result<stream::BoxStream<'static, ()>> {
    let conn = session_bus().await?;
    let owner = DBusProxy::new(conn)
        .await?
        .receive_name_owner_changed_with_args(&[(0, service.name)])
        .await?
        .map(|_| ())
        .boxed();
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(service.path)?
        .build();
    let signals = MessageStream::for_match_rule(rule, conn, Some(64))
        .await?
        .map(|_| ())
        .boxed();
    Ok(stream::select(owner, signals)
        .ready_chunks(64)
        .map(|_| ())
        .boxed())
}

/// The current state of `service`, then every change (duplicates skipped).
fn follow<T, F>(service: Service, fetch: fn() -> F) -> impl Stream<Item = Option<T>> + Send
where
    T: Clone + PartialEq + Send + 'static,
    F: Future<Output = Option<T>> + Send + 'static,
{
    stream::once(triggers(service))
        .flat_map(move |result| {
            let changes = result.unwrap_or_else(|err| {
                log::warn!("{}: cannot watch the session bus: {err}", service.name);
                stream::empty().boxed()
            });
            stream::once(future::ready(()))
                .chain(changes)
                .then(move |()| fetch())
        })
        .scan(None, |last: &mut Option<Option<T>>, now| {
            let changed = last.as_ref() != Some(&now);
            *last = Some(now.clone());
            future::ready(Some(changed.then_some(now)))
        })
        .filter_map(future::ready)
}

/// Follow `org.koon.Perf` (use with `Subscription::run`).
pub fn perf_stream() -> impl Stream<Item = Option<Perf>> + Send {
    follow(PERF, perf)
}

/// Follow the pending update count of `org.koon.Hub`.
pub fn updates_stream() -> impl Stream<Item = Option<u32>> + Send {
    follow(HUB, updates)
}

/// Follow `org.koon.Audio`.
pub fn audio_stream() -> impl Stream<Item = Option<Audio>> + Send {
    follow(AUDIO, audio)
}

/// Follow `ReplayActive` of `org.koon.Capture`.
pub fn replay_stream() -> impl Stream<Item = Option<bool>> + Send {
    follow(CAPTURE, replay_active)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_gpu_modes() {
        assert_eq!(gpu_label("Hybrid").as_deref(), Some("Hybrid"));
        assert_eq!(gpu_label("AsusMuxDgpu").as_deref(), Some("Dedicated"));
        assert_eq!(gpu_label("Unknown"), None);
    }
}
