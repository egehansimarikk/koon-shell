//! Light mode: fewer and cheaper effects when the machine can't afford them.
//!
//! Light mode is on while the session renders in software (llvmpipe /
//! softpipe, `LIBGL_ALWAYS_SOFTWARE`, no GPU render node, or iced's
//! tiny-skia backend) or power-profiles-daemon runs the `power-saver`
//! profile. Then:
//!
//! * every component calls [`crate::anim::set_light`]: animations run on the
//!   fast "reduced motion" clock (closing animations still end through
//!   frames) and decorative motion (the dock's magnification wave and
//!   launch bounce) is skipped;
//! * `koon-panel` switches the compositor's blur and window animations off
//!   ([`crate::wayfire::set_light_effects`]) and back on afterwards.
//!
//! Follow it with `Subscription::run(perf::stream)`: the first item is the
//! current state, then one per change of the power profile.

use futures::{Stream, StreamExt};
use zbus::{MatchRule, MessageStream};

use crate::dbus::power_profiles::{self, PowerProfile};

/// Paths power-profiles-daemon publishes its properties on (new and old
/// bus names, see [`power_profiles`]).
const PROFILE_PATHS: [&str; 2] = [
    "/org/freedesktop/UPower/PowerProfiles",
    "/net/hadess/PowerProfiles",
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

/// Whether the active power profile is `power-saver` (false without
/// power-profiles-daemon).
pub async fn power_saver() -> bool {
    power_profiles::state()
        .await
        .is_some_and(|s| s.active == PowerProfile::PowerSaver)
}

/// Light mode right now.
pub async fn light() -> bool {
    software_rendering() || power_saver().await
}

/// The light-mode state now and after every power-profile change (only
/// changes are sent).
pub fn stream() -> impl Stream<Item = bool> {
    iced::stream::channel(4, async |mut output| {
        use futures::SinkExt;

        let mut last = light().await;
        if output.send(last).await.is_err() {
            return;
        }
        let signals = async {
            let conn = crate::dbus::system_bus().await?;
            let mut streams = Vec::new();
            for path in PROFILE_PATHS {
                let rule = MatchRule::builder()
                    .msg_type(zbus::message::Type::Signal)
                    .path(path)?
                    .interface("org.freedesktop.DBus.Properties")?
                    .member("PropertiesChanged")?
                    .build();
                streams.push(MessageStream::for_match_rule(rule, conn, Some(4)).await?);
            }
            zbus::Result::Ok(futures::stream::select_all(streams))
        };
        let mut signals = match signals.await {
            Ok(s) => s,
            Err(err) => {
                log::warn!("power profile changes unavailable: {err}");
                return;
            }
        };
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
