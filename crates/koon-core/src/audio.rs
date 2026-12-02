//! Default audio sink volume.
//!
//! PipeWire (and pipewire-pulse) expose no standard D-Bus volume API, so this
//! module talks to the sound server through its CLI: `wpctl` first, `pactl`
//! as a fallback for PulseAudio systems. Both are async so the UI thread
//! never blocks.

use tokio::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// 0–150 (PipeWire allows boosting above 100 %).
    pub percent: u8,
    pub muted: bool,
}

async fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(program).args(args).output().await.ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Parse `wpctl get-volume` output, e.g. `Volume: 0.45 [MUTED]`.
pub fn parse_wpctl(s: &str) -> Option<Volume> {
    let rest = s.trim().strip_prefix("Volume:")?.trim();
    let level: f32 = rest.split_whitespace().next()?.parse().ok()?;
    Some(Volume {
        percent: (level * 100.0).round().clamp(0.0, 150.0) as u8,
        muted: rest.contains("[MUTED]"),
    })
}

/// Parse the first percentage in `pactl get-sink-volume` output.
fn parse_pactl_percent(s: &str) -> Option<u8> {
    s.split_whitespace()
        .find_map(|tok| tok.strip_suffix('%'))
        .and_then(|n| n.parse::<u16>().ok())
        .map(|n| n.min(150) as u8)
}

/// Current default-sink volume, or `None` if no sound server is reachable.
pub async fn get() -> Option<Volume> {
    if let Some(out) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SINK@"]).await {
        return parse_wpctl(&out);
    }
    let vol = output("pactl", &["get-sink-volume", "@DEFAULT_SINK@"]).await?;
    let mute = output("pactl", &["get-sink-mute", "@DEFAULT_SINK@"])
        .await
        .unwrap_or_default();
    Some(Volume {
        percent: parse_pactl_percent(&vol)?,
        muted: mute.contains("yes"),
    })
}

/// Change volume by `delta` percent (clamped to 0–100 %).
pub async fn change(delta: i8) {
    let sign = if delta >= 0 { '+' } else { '-' };
    let step = delta.unsigned_abs();
    let wp = format!("{step}%{sign}");
    if output(
        "wpctl",
        &["set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", &wp],
    )
    .await
    .is_none()
    {
        let pa = format!("{sign}{step}%");
        let _ = output("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pa]).await;
    }
}

/// Toggle mute on the default sink.
pub async fn toggle_mute() {
    if output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SINK@", "toggle"])
        .await
        .is_none()
    {
        let _ = output("pactl", &["set-sink-mute", "@DEFAULT_SINK@", "toggle"]).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_wpctl() {
        assert_eq!(
            parse_wpctl("Volume: 0.45\n"),
            Some(Volume {
                percent: 45,
                muted: false
            })
        );
        assert_eq!(
            parse_wpctl("Volume: 1.00 [MUTED]"),
            Some(Volume {
                percent: 100,
                muted: true
            })
        );
        assert_eq!(parse_wpctl("garbage"), None);
    }

    #[test]
    fn parses_pactl() {
        let s =
            "Volume: front-left: 29491 /  45% / -20.81 dB,   front-right: 29491 /  45% / -20.81 dB";
        assert_eq!(parse_pactl_percent(s), Some(45));
    }
}
