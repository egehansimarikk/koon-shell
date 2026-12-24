//! Light mode: fewer and cheaper effects when the machine can't afford them.
//!
//! Light mode is on while the session renders in software (llvmpipe /
//! softpipe, `LIBGL_ALWAYS_SOFTWARE`, no GPU render node, or iced's
//! tiny-skia backend), the power-saver profile is active, or the user turned
//! the performance mode on (`[appearance].performance_mode`, for old
//! hardware). Then:
//!
//! * every component calls [`crate::anim::set_light`]: animations run on the
//!   fast "reduced motion" clock (closing animations still end through
//!   frames) and decorative motion (the dock's magnification wave and
//!   launch bounce) is skipped;
//! * `koon-panel` switches the compositor's blur and window animations off
//!   ([`sync_compositor`]) and back on afterwards. `[appearance].blur` turns
//!   only the blur off.
//!
//! Follow it with `Subscription::run(perf::stream)`: the first item is the
//! current state, then one per change of the power profile or the config.

use futures::stream::BoxStream;
use futures::{Stream, StreamExt};
use zbus::{MatchRule, MessageStream};

use crate::config::Config;
use crate::dbus::power_profiles::{self, PowerProfile};
use crate::wayfire::Effects;

/// Give large buffers (decoded full-size images) back to the system as soon
/// as they are freed. By default glibc raises its `mmap` threshold after the
/// first one and then keeps tens of megabytes per thread. Call it first thing
/// in `main`.
pub fn release_big_buffers() {
    #[cfg(target_env = "gnu")]
    // SAFETY: plain integers; only tunes the allocator.
    unsafe {
        libc::mallopt(libc::M_MMAP_THRESHOLD, 1024 * 1024);
    }
}

/// Signals of a profile change: path, interface and member. The power
/// profiles service (new and old bus names) publishes a property; TuneD sends
/// its own signal.
const PROFILE_SIGNALS: [(&str, &str, &str); 3] = [
    (
        "/org/freedesktop/UPower/PowerProfiles",
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
    ),
    (
        "/net/hadess/PowerProfiles",
        "org.freedesktop.DBus.Properties",
        "PropertiesChanged",
    ),
    ("/Tuned", "com.redhat.tuned.control", "profile_changed"),
];

/// Whether the session renders without a GPU. Cheap (environment and one
/// directory listing), so it is re-checked with every [`stream`] item.
pub fn software_rendering() -> bool {
    let env = |k: &str| std::env::var(k).unwrap_or_default().to_ascii_lowercase();
    let truthy = |v: String| matches!(v.as_str(), "1" | "true" | "yes");
    truthy(env("LIBGL_ALWAYS_SOFTWARE"))
        || matches!(env("GALLIUM_DRIVER").as_str(), "llvmpipe" | "softpipe")
        || env("WGPU_ADAPTER_NAME").contains("llvmpipe")
        || env("ICED_BACKEND").contains("tiny-skia")
        || env("WLR_RENDERER") == "pixman"
        || !has_render_node()
}

/// A DRM render node (`/dev/dri/renderD*`) exists.
fn has_render_node() -> bool {
    std::fs::read_dir("/dev/dri").is_ok_and(|dir| {
        dir.flatten()
            .any(|e| e.file_name().to_string_lossy().starts_with("renderD"))
    })
}

/// Whether the active power profile is the power saver (false without a
/// profile service).
pub async fn power_saver() -> bool {
    power_profiles::state()
        .await
        .is_some_and(|s| s.active == PowerProfile::PowerSaver)
}

/// Light mode right now.
pub async fn light() -> bool {
    Config::load().appearance.performance_mode || software_rendering() || power_saver().await
}

/// Bring the compositor's effects in line with [`light`] and
/// `[appearance].blur`. Writes `wayfire.ini` only if something changes.
pub async fn sync_compositor() -> Result<(), String> {
    let light = light().await;
    let effects = Effects {
        blur: !light && Config::load().appearance.blur,
        animations: !light,
    };
    tokio::task::spawn_blocking(move || crate::wayfire::set_effects(effects))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

async fn profile_changes() -> zbus::Result<BoxStream<'static, ()>> {
    let conn = crate::dbus::system_bus().await?;
    let mut streams = Vec::new();
    for (path, interface, member) in PROFILE_SIGNALS {
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .path(path)?
            .interface(interface)?
            .member(member)?
            .build();
        streams.push(MessageStream::for_match_rule(rule, conn, Some(4)).await?);
    }
    Ok(futures::stream::select_all(streams).map(|_| ()).boxed())
}

/// The light-mode state now and after every change of the power profile or
/// of `shell.toml` (only changes are sent).
pub fn stream() -> impl Stream<Item = bool> {
    iced::stream::channel(4, async |mut output| {
        use futures::SinkExt;

        let mut last = light().await;
        if output.send(last).await.is_err() {
            return;
        }
        let profiles = profile_changes().await.unwrap_or_else(|err| {
            log::warn!("power profile changes unavailable: {err}");
            futures::stream::empty().boxed()
        });
        let config = crate::dbus::shell::reload_stream();
        let mut signals = std::pin::pin!(futures::stream::select(profiles, config));
        while signals.next().await.is_some() {
            let now = light().await;
            if now != last {
                last = now;
                if output.send(now).await.is_err() {
                    return;
                }
            }
        }
    })
}
