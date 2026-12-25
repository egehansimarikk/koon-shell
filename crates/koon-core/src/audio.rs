//! Volume and device selection of outputs and inputs, and PipeWire's buffer
//! size ([`set_quantum`]).
//!
//! PipeWire (and pipewire-pulse) expose no standard D-Bus volume API, so this
//! module talks to the sound server through its CLI: `wpctl` first, `pactl`
//! as a fallback for PulseAudio systems. Both are async so the UI thread
//! never blocks.

use std::io;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use futures::{FutureExt, SinkExt, Stream};
use tokio::io::{AsyncBufReadExt, BufReader, Lines};
use tokio::process::{Child, ChildStdout, Command};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Volume {
    /// 0–150 (PipeWire allows boosting above 100 %).
    pub percent: u8,
    pub muted: bool,
}

/// `program` with untranslated output (its text is parsed).
fn command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.env("LC_ALL", "C.UTF-8");
    command
}

async fn output(program: &str, args: &[&str]) -> Option<String> {
    let out = command(program).args(args).output().await.ok()?;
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

/// `pactl subscribe`: a line per event of the sound server.
struct Events {
    lines: Lines<BufReader<ChildStdout>>,
    /// Killed when dropped.
    _child: Child,
}

impl Events {
    fn open() -> Option<Self> {
        let mut child = command("pactl")
            .arg("subscribe")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .ok()?;
        let lines = BufReader::new(child.stdout.take()?).lines();
        Some(Self {
            lines,
            _child: child,
        })
    }

    /// Wait for an event that may change the output volume; `false` when
    /// the sound server went away.
    async fn volume_event(&mut self) -> bool {
        while let Ok(Some(line)) = self.lines.next_line().await {
            if concerns_volume(&line) {
                return true;
            }
        }
        false
    }
}

/// Is a `pactl subscribe` line about an output device or the choice of the
/// default one? (Not about a playing stream, a `sink-input`.)
fn concerns_volume(line: &str) -> bool {
    line.contains(" on sink #") || line.contains(" on server")
}

/// The output volume now and after every change, whoever made it. Without
/// `pactl` (or while the sound server is down) it is read every `poll`.
pub fn stream(poll: Duration) -> impl Stream<Item = Option<Volume>> {
    iced::stream::channel(4, async move |mut output| {
        let mut events = Events::open();
        if events.is_none() {
            log::warn!("pactl not found: reading the volume every {poll:?}");
        }
        let mut last = None;
        loop {
            let now = get().await;
            if last != Some(now) {
                last = Some(now);
                if output.send(now).await.is_err() {
                    return;
                }
            }
            let alive = match &mut events {
                Some(events) => events.volume_event().await,
                None => false,
            };
            if alive {
                // One key press or slider step is several events.
                tokio::time::sleep(Duration::from_millis(40)).await;
                while let Some(events) = &mut events
                    && events.volume_event().now_or_never() == Some(true)
                {}
            } else {
                tokio::time::sleep(poll).await;
                events = Events::open();
            }
        }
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
    parse_wpctl_devices(status, "Sinks:")
}

/// Parse one section (`Sinks:` or `Sources:`) of `wpctl status`'s `Audio`.
fn parse_wpctl_devices(status: &str, section: &str) -> Vec<Sink> {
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
            in_sinks = body == section;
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

/// Default input (microphone) volume, or `None` without one.
pub async fn get_input() -> Option<Volume> {
    if let Some(out) = output("wpctl", &["get-volume", "@DEFAULT_AUDIO_SOURCE@"]).await {
        return parse_wpctl(&out);
    }
    let vol = output("pactl", &["get-source-volume", "@DEFAULT_SOURCE@"]).await?;
    let mute = output("pactl", &["get-source-mute", "@DEFAULT_SOURCE@"])
        .await
        .unwrap_or_default();
    Some(Volume {
        percent: parse_pactl_percent(&vol)?,
        muted: mute.contains("yes"),
    })
}

/// Set the default input's volume to `percent` (0–100).
pub async fn set_input_volume(percent: u8) {
    let percent = percent.min(100);
    let level = format!("{:.2}", f32::from(percent) / 100.0);
    if output("wpctl", &["set-volume", "@DEFAULT_AUDIO_SOURCE@", &level])
        .await
        .is_none()
    {
        let pa = format!("{percent}%");
        let _ = output("pactl", &["set-source-volume", "@DEFAULT_SOURCE@", &pa]).await;
    }
}

/// Toggle mute on the default input.
pub async fn toggle_input_mute() {
    if output("wpctl", &["set-mute", "@DEFAULT_AUDIO_SOURCE@", "toggle"])
        .await
        .is_none()
    {
        let _ = output("pactl", &["set-source-mute", "@DEFAULT_SOURCE@", "toggle"]).await;
    }
}

/// All input devices, default first (monitors of outputs are left out).
pub async fn sources() -> Vec<Sink> {
    let mut list = match output("wpctl", &["status"]).await {
        Some(status) => parse_wpctl_devices(&status, "Sources:"),
        None => {
            let default = output("pactl", &["get-default-source"])
                .await
                .unwrap_or_default();
            let list = output("pactl", &["list", "sources"])
                .await
                .unwrap_or_default();
            let mut sources = parse_pactl_sinks(&list, default.trim());
            sources.retain(|s| !s.key.ends_with(".monitor"));
            sources
        }
    };
    list.sort_by_key(|s| !s.default);
    list
}

/// Make `key` (from [`sources`]) the default input.
pub async fn set_default_source(key: &str) -> Result<(), String> {
    if key.parse::<u32>().is_ok() && output("wpctl", &["set-default", key]).await.is_some() {
        return Ok(());
    }
    output("pactl", &["set-default-source", key])
        .await
        .map(|_| ())
        .ok_or_else(|| format!("cannot switch input to {key}"))
}

// ---------------------------------------------------------------------------
// Buffer size (PipeWire quantum)
// ---------------------------------------------------------------------------

/// Buffer sizes offered, in samples: low latency first, safest last. Slow
/// CPUs miss the deadline of small buffers while a browser plays audio, which
/// is heard as dropouts.
pub const QUANTA: [u32; 4] = [256, 512, 1024, 2048];

/// Written by [`set_quantum`]. Sorted last, so it wins over the user's own
/// snippets.
fn quantum_conf_path() -> PathBuf {
    crate::config::config_home().join("pipewire/pipewire.conf.d/99-koon-quantum.conf")
}

/// PipeWire reads the snippet when it starts. `clock.force-quantum` exists
/// only at run time; pinning default, minimum and maximum does the same.
fn quantum_conf(quantum: u32) -> String {
    format!(
        "# Written by Kōon Settings (Sound: audio buffer). \"Automatic\" there\n\
         # removes this file.\n\
         context.properties = {{\n    \
             default.clock.quantum     = {quantum}\n    \
             default.clock.min-quantum = {quantum}\n    \
             default.clock.max-quantum = {quantum}\n\
         }}\n"
    )
}

fn parse_quantum_conf(conf: &str) -> Option<u32> {
    conf.lines().find_map(|l| {
        let (key, value) = l.split_once('=')?;
        (key.trim() == "default.clock.quantum")
            .then(|| value.trim().parse().ok())
            .flatten()
    })
}

/// `key` in `pw-metadata -n settings` output
/// (`update: id:0 key:'clock.quantum' value:'1024' type:''`).
fn parse_metadata(out: &str, key: &str) -> Option<u32> {
    let key = format!("key:'{key}'");
    out.lines()
        .find(|l| l.contains(&key))?
        .split("value:'")
        .nth(1)?
        .split('\'')
        .next()?
        .parse()
        .ok()
}

/// The fixed buffer size: the one forced in the running PipeWire, else the
/// saved one. `Some(None)` = automatic, `None` = PipeWire is not reachable.
pub async fn quantum() -> Option<Option<u32>> {
    let out = output("pw-metadata", &["-n", "settings", "0"]).await?;
    let forced = parse_metadata(&out, "clock.force-quantum")?;
    if forced > 0 {
        return Some(Some(forced));
    }
    let saved = tokio::fs::read_to_string(quantum_conf_path()).await.ok();
    Some(saved.as_deref().and_then(parse_quantum_conf))
}

async fn set_metadata(key: &str, value: u32) -> Result<(), String> {
    let value = value.to_string();
    output("pw-metadata", &["-n", "settings", "0", key, &value])
        .await
        .map(|_| ())
        .ok_or_else(|| "pw-metadata failed (is PipeWire running?)".to_string())
}

/// Use a fixed buffer size (`None`: automatic), now and after every restart
/// of PipeWire.
pub async fn set_quantum(quantum: Option<u32>) -> Result<(), String> {
    set_metadata("clock.force-quantum", quantum.unwrap_or(0)).await?;
    let path = quantum_conf_path();
    let Some(quantum) = quantum else {
        let pinned = tokio::fs::read_to_string(&path)
            .await
            .ok()
            .as_deref()
            .and_then(parse_quantum_conf);
        match tokio::fs::remove_file(&path).await {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        // PipeWire started with the snippet: release its limits now as well
        // (these are PipeWire's own defaults).
        let now = output("pw-metadata", &["-n", "settings", "0"])
            .await
            .unwrap_or_default();
        let (min, max) = (
            parse_metadata(&now, "clock.min-quantum"),
            parse_metadata(&now, "clock.max-quantum"),
        );
        if pinned.is_some() && min == max {
            set_metadata("clock.min-quantum", 32).await?;
            set_metadata("clock.max-quantum", 2048).await?;
            set_metadata("clock.quantum", 1024).await?;
        }
        return Ok(());
    };
    let save = async {
        if let Some(dir) = path.parent() {
            tokio::fs::create_dir_all(dir).await?;
        }
        tokio::fs::write(&path, quantum_conf(quantum)).await
    };
    save.await.map_err(|e| format!("{}: {e}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_output_events_refresh_the_volume() {
        assert!(concerns_volume("Event 'change' on sink #54"));
        assert!(concerns_volume("Event 'change' on server #4294967295"));
        assert!(!concerns_volume("Event 'change' on sink-input #181"));
        assert!(!concerns_volume("Event 'new' on client #181"));
        assert!(!concerns_volume("Event 'change' on source #55"));
    }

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
    fn parses_wpctl_sources() {
        let sources = parse_wpctl_devices(WPCTL_STATUS, "Sources:");
        assert_eq!(sources.len(), 1);
        assert_eq!(sources[0].key, "48");
        assert!(sources[0].default);
    }

    #[test]
    fn quantum_metadata_and_conf() {
        let out = "Found \"settings\" metadata 32\n\
                   update: id:0 key:'clock.quantum' value:'1024' type:''\n\
                   update: id:0 key:'clock.force-quantum' value:'2048' type:''\n";
        assert_eq!(parse_metadata(out, "clock.force-quantum"), Some(2048));
        assert_eq!(parse_metadata(out, "clock.quantum"), Some(1024));
        assert_eq!(parse_metadata(out, "clock.min-quantum"), None);
        for q in QUANTA {
            assert_eq!(parse_quantum_conf(&quantum_conf(q)), Some(q));
        }
        assert!(quantum_conf(1024).contains("context.properties = {\n"));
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
