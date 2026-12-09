//! Default audio sink volume and output-device selection.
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

/// Set the default-sink volume to `percent` (0–100).
pub async fn set_volume(percent: u8) {
    let percent = percent.min(100);
    let level = format!("{:.2}", f32::from(percent) / 100.0);
    if output("wpctl", &["set-volume", "@DEFAULT_AUDIO_SINK@", &level])
        .await
        .is_none()
    {
        let pa = format!("{percent}%");
        let _ = output("pactl", &["set-sink-volume", "@DEFAULT_SINK@", &pa]).await;
    }
}

/// An audio output device (DAC, headphones, HDMI, speakers…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sink {
    /// `wpctl` node id or `pactl` sink name; pass to [`set_default_sink`].
    pub key: String,
    /// Human-readable description.
    pub name: String,
    pub default: bool,
}

/// All output devices, default first.
pub async fn sinks() -> Vec<Sink> {
    let mut list = match output("wpctl", &["status"]).await {
        Some(status) => parse_wpctl_sinks(&status),
        None => pactl_sinks().await,
    };
    list.sort_by_key(|s| !s.default);
    list
}

/// Make `key` (from [`Sink::key`]) the default output.
pub async fn set_default_sink(key: &str) -> Result<(), String> {
    if key.parse::<u32>().is_ok() && output("wpctl", &["set-default", key]).await.is_some() {
        return Ok(());
    }
    output("pactl", &["set-default-sink", key])
        .await
        .map(|_| ())
        .ok_or_else(|| format!("cannot switch output to {key}"))
}

/// Parse the `Audio → Sinks` section of `wpctl status`.
pub fn parse_wpctl_sinks(status: &str) -> Vec<Sink> {
    let tree = |c: char| matches!(c, '│' | '├' | '└' | '─' | ' ' | '\t');
    let mut in_audio = false;
    let mut in_sinks = false;
    let mut sinks = Vec::new();
    for line in status.lines() {
        if !line.starts_with([' ', '│', '├', '└']) {
            // Top-level section header: "Audio", "Video", "Settings"…
            in_audio = line.trim() == "Audio";
            in_sinks = false;
            continue;
        }
        if !in_audio {
            continue;
        }
        let body = line.trim_start_matches(tree);
        if body.is_empty() {
            continue;
        }
        if body.ends_with(':') {
            in_sinks = body == "Sinks:";
            continue;
        }
        if !in_sinks {
            continue;
        }
        let (default, rest) = match body.strip_prefix('*') {
            Some(rest) => (true, rest.trim_start()),
            None => (false, body),
        };
        let Some((id, rest)) = rest.split_once('.') else {
            continue;
        };
        if id.trim().parse::<u32>().is_err() {
            continue;
        }
        let name = rest.split(" [vol:").next().unwrap_or(rest).trim();
        sinks.push(Sink {
            key: id.trim().to_string(),
            name: name.to_string(),
            default,
        });
    }
    sinks
}

async fn pactl_sinks() -> Vec<Sink> {
    let default = output("pactl", &["get-default-sink"])
        .await
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let Some(list) = output("pactl", &["list", "sinks"]).await else {
        return Vec::new();
    };
    parse_pactl_sinks(&list, &default)
}

/// Parse `pactl list sinks` (`Name:` / `Description:` pairs).
fn parse_pactl_sinks(list: &str, default: &str) -> Vec<Sink> {
    let mut sinks = Vec::new();
    let mut name: Option<String> = None;
    for line in list.lines().map(str::trim) {
        if let Some(n) = line.strip_prefix("Name:") {
            name = Some(n.trim().to_string());
        } else if let Some(desc) = line.strip_prefix("Description:")
            && let Some(key) = name.take()
        {
            sinks.push(Sink {
                default: key == default,
                name: desc.trim().to_string(),
                key,
            });
        }
    }
    sinks
}

/// Sample rate (Hz) of the default output, from `pactl list sinks`
/// (`Sample Specification: s32le 2ch 192000Hz`); works on pipewire-pulse too.
pub async fn default_sample_rate() -> Option<u32> {
    let default = output("pactl", &["get-default-sink"]).await?;
    let list = output("pactl", &["list", "sinks"]).await?;
    parse_sample_rate(&list, default.trim())
}

/// Rate of the sink named `default` in `pactl list sinks` output.
pub fn parse_sample_rate(list: &str, default: &str) -> Option<u32> {
    let mut current = false;
    for line in list.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix("Name:") {
            current = name.trim() == default;
        } else if current && let Some(spec) = line.strip_prefix("Sample Specification:") {
            return spec
                .split_whitespace()
                .find_map(|t| t.strip_suffix("Hz"))
                .and_then(|n| n.parse().ok());
        }
    }
    None
}

/// `48000` → `48 kHz`, `44100` → `44.1 kHz`, `192000` → `192 kHz`.
pub fn format_rate(hz: u32) -> String {
    // (`is_multiple_of` needs Rust 1.90; MSRV is 1.88.)
    if hz.rem_euclid(1000) == 0 {
        format!("{} kHz", hz / 1000)
    } else {
        format!("{:.1} kHz", f64::from(hz) / 1000.0)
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
    fn parses_sample_rate() {
        let list = "Sink #1\n\tName: a\n\tSample Specification: s16le 2ch 44100Hz\n\
                    Sink #2\n\tName: b\n\tSample Specification: s32le 2ch 192000Hz\n";
        assert_eq!(parse_sample_rate(list, "b"), Some(192_000));
        assert_eq!(parse_sample_rate(list, "a"), Some(44_100));
        assert_eq!(parse_sample_rate(list, "zz"), None);
        assert_eq!(format_rate(48_000), "48 kHz");
        assert_eq!(format_rate(44_100), "44.1 kHz");
        assert_eq!(format_rate(192_000), "192 kHz");
    }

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

    const WPCTL_STATUS: &str = "PipeWire 'pipewire-0' [1.2.7, u@host, cookie:1]
 └─ Clients:
        33. WirePlumber                         [1.2.7, u@host, pid:1]

Audio
 ├─ Devices:
 │      45. Built-in Audio                      [alsa]
 │  
 ├─ Sinks:
 │  *   47. Built-in Audio Analog Stereo        [vol: 0.45]
 │      52. FiiO K3 DAC                         [vol: 1.00 MUTED]
 │  
 ├─ Sources:
 │  *   48. Built-in Audio Analog Stereo        [vol: 1.00]
 │  
 └─ Streams:

Video
 ├─ Devices:
 ├─ Sinks:
 │      60. Fake video sink
";

    #[test]
    fn parses_wpctl_sinks() {
        let sinks = parse_wpctl_sinks(WPCTL_STATUS);
        assert_eq!(
            sinks,
            vec![
                Sink {
                    key: "47".into(),
                    name: "Built-in Audio Analog Stereo".into(),
                    default: true
                },
                Sink {
                    key: "52".into(),
                    name: "FiiO K3 DAC".into(),
                    default: false
                },
            ]
        );
    }

    #[test]
    fn parses_pactl_sinks() {
        let list = "Sink #1\n\tState: RUNNING\n\tName: alsa_output.a\n\tDescription: Speakers\n\nSink #2\n\tName: bluez.b\n\tDescription: Buds\n";
        let sinks = parse_pactl_sinks(list, "bluez.b");
        assert_eq!(sinks.len(), 2);
        assert_eq!(sinks[1].name, "Buds");
        assert!(sinks[1].default && !sinks[0].default);
    }

    #[test]
    fn parses_pactl() {
        let s =
            "Volume: front-left: 29491 /  45% / -20.81 dB,   front-right: 29491 /  45% / -20.81 dB";
        assert_eq!(parse_pactl_percent(s), Some(45));
    }
}
