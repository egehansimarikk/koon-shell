//! The wallpaper accent published by `koon-wall` (koon-apps).
//!
//! `koon-wall` saves its palette to `~/.config/koon/theme.json` and then
//! broadcasts `org.koon.Wall.ThemeUpdated`. The shell uses only the accent
//! colour, and only while `[appearance].accent` is `"auto"`
//! ([`crate::theme::set_wall_accent`]). A missing or invalid file means Kōon
//! Sky.
//!
//! Components call [`init`] at start-up and follow [`stream`]. The stream
//! listens for the signal and also polls the file's modification time, so a
//! change is picked up without a session bus or a running `koon-wall`.

use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use futures::{Stream, StreamExt, future, stream};
use serde::Deserialize;
use zbus::zvariant::Type;
use zbus::{MatchRule, MessageStream};

use crate::dbus::session_bus;

/// Kōon Sky (`#38bdf8`) as `0xRRGGBB`.
pub const DEFAULT_ACCENT: u32 = 0x38bdf8;

const OBJECT_PATH: &str = "/org/koon/Wall";
const INTERFACE: &str = "org.koon.Wall";
const SIGNAL: &str = "ThemeUpdated";
const POLL_INTERVAL: Duration = Duration::from_secs(2);

/// Argument of `ThemeUpdated`, signature `(ssss)`.
#[derive(Debug, Deserialize, Type)]
struct ThemePalette {
    accent_hex: String,
    _surface_hex: String,
    _bg_hex: String,
    _wallpaper: String,
}

/// The part of `theme.json` the shell reads.
#[derive(Deserialize)]
struct ThemeFile {
    accent_hex: String,
}

/// `$XDG_CONFIG_HOME/koon/theme.json`.
pub fn theme_file() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("koon/theme.json")
}

/// `#rrggbb` or `#rgb` (the `#` is optional) as `0xRRGGBB`.
pub fn parse_hex(hex: &str) -> Option<u32> {
    let hex = hex.trim();
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    if !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let digits = match hex.len() {
        6 => hex.to_owned(),
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    u32::from_str_radix(&digits, 16).ok()
}

/// The accent in `theme.json` contents.
pub fn parse_theme(json: &str) -> Option<u32> {
    parse_hex(&serde_json::from_str::<ThemeFile>(json).ok()?.accent_hex)
}

fn load_from(path: &Path) -> u32 {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|json| parse_theme(&json))
        .unwrap_or(DEFAULT_ACCENT)
}

/// The saved wallpaper accent, or [`DEFAULT_ACCENT`].
pub fn load() -> u32 {
    load_from(&theme_file())
}

/// Apply the saved accent (call once at start-up).
pub fn init() {
    crate::theme::set_wall_accent(load());
}

fn modified(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

/// The accent from `theme.json`: once now, then after every change.
fn file_updates(path: PathBuf) -> impl Stream<Item = u32> + Send {
    stream::unfold(None, move |seen: Option<Option<SystemTime>>| {
        let path = path.clone();
        async move {
            loop {
                let now = modified(&path);
                if seen != Some(now) {
                    return Some((load_from(&path), Some(now)));
                }
                tokio::time::sleep(POLL_INTERVAL).await;
            }
        }
    })
}

/// The accent of each `ThemeUpdated` signal.
///
/// The match rule names no sender: the `koon-wall` command line owns its bus
/// name for only a moment while it emits.
async fn signals() -> zbus::Result<MessageStream> {
    let conn = session_bus().await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(OBJECT_PATH)?
        .interface(INTERFACE)?
        .member(SIGNAL)?
        .build();
    MessageStream::for_match_rule(rule, conn, Some(8)).await
}

fn signal_accent(message: &zbus::Message) -> Option<u32> {
    let palette: ThemePalette = message.body().deserialize().ok()?;
    parse_hex(&palette.accent_hex)
}

fn signal_updates() -> impl Stream<Item = u32> + Send {
    stream::once(signals()).flat_map(|result| match result {
        Ok(signals) => signals
            .filter_map(|m| future::ready(m.ok().and_then(|m| signal_accent(&m))))
            .boxed(),
        Err(err) => {
            log::debug!("wallpaper accent signal unavailable: {err}");
            stream::empty().boxed()
        }
    })
}

/// The wallpaper accent, now and on every change (use with
/// `Subscription::run`); consecutive duplicates are skipped.
pub fn stream() -> impl Stream<Item = u32> + Send {
    stream::select(file_updates(theme_file()), signal_updates())
        .scan(None, |last, now| {
            future::ready(Some((last.replace(now) != Some(now)).then_some(now)))
        })
        .filter_map(future::ready)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex() {
        assert_eq!(parse_hex("#38bdf8"), Some(DEFAULT_ACCENT));
        assert_eq!(parse_hex(" F97316 "), Some(0xf97316));
        assert_eq!(parse_hex("#fff"), Some(0xff_ffff));
        for bad in ["", "#12345", "#zzzzzz", "+12345", "##38bdf8", "orange"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn reads_theme_json() {
        let json = r##"{"accent_hex":"#a855f7","surface_hex":"#18122b","bg_hex":"#0d0a18"}"##;
        assert_eq!(parse_theme(json), Some(0xa855f7));
        assert_eq!(parse_theme(r#"{"accent_hex":"purple"}"#), None);
        assert_eq!(parse_theme("not json"), None);
        assert_eq!(
            load_from(Path::new("/nonexistent/theme.json")),
            DEFAULT_ACCENT
        );
    }

    #[test]
    fn decodes_the_signal_body() {
        // What koon-wall sends: one struct argument of four strings.
        let message = zbus::Message::signal(OBJECT_PATH, INTERFACE, SIGNAL)
            .unwrap()
            .build(&(("#f97316", "#1c1410", "#120c08", "/w.png"),))
            .unwrap();
        assert_eq!(message.body().signature().to_string(), "(ssss)");
        assert_eq!(signal_accent(&message), Some(0xf97316));
    }
}
