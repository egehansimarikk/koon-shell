//! The wallpaper accent published by `koon-wall` (koon-apps).
//!
//! `koon-wall` saves its palette to `~/.config/koon/theme.json` and then
//! broadcasts `org.koon.Wall.ThemeUpdated`. The shell uses only the accent
//! colour, and only while `[appearance].accent` is `"auto"`
//! ([`crate::theme::set_wall_accent`]). A missing or invalid file means the
//! neutral fallback ([`DEFAULT_ACCENT`]).
//!
//! Components call [`init`] at start-up and follow [`stream`]. The stream
//! listens for the signal and also watches the file (inotify, no polling),
//! so a change is picked up without a session bus or a running `koon-wall`.

use std::ffi::CString;
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use futures::{Stream, StreamExt, future, stream};
use serde::Deserialize;
use tokio::io::unix::AsyncFd;
use zbus::zvariant::Type;
use zbus::{MatchRule, MessageStream};

use crate::dbus::session_bus;

/// The neutral fallback accent (`#8ab4f8`) as `0xRRGGBB`.
pub const DEFAULT_ACCENT: u32 = 0x8ab4f8;

const OBJECT_PATH: &str = "/org/koon/Wall";
const INTERFACE: &str = "org.koon.Wall";
const SIGNAL: &str = "ThemeUpdated";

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

/// An inotify watch on one directory.
struct DirWatch {
    fd: AsyncFd<OwnedFd>,
}

impl DirWatch {
    /// Watch files being written, replaced or removed in `dir`. The
    /// directory is watched rather than the file: writers rename a new file
    /// over the old one, which would end a watch on the file itself.
    fn new(dir: &Path) -> io::Result<Self> {
        let path = CString::new(dir.as_os_str().as_bytes())?;
        // SAFETY: plain flags; the result is checked before use.
        let raw = unsafe { libc::inotify_init1(libc::IN_NONBLOCK | libc::IN_CLOEXEC) };
        if raw < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `raw` is a valid descriptor that nothing else owns.
        let fd = unsafe { OwnedFd::from_raw_fd(raw) };
        let mask = libc::IN_CLOSE_WRITE | libc::IN_MOVED_TO | libc::IN_DELETE | libc::IN_ONLYDIR;
        // SAFETY: `fd` is open and `path` is NUL-terminated.
        if unsafe { libc::inotify_add_watch(fd.as_raw_fd(), path.as_ptr(), mask) } < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` owns an open descriptor and keeps it, unchanged, for
        // as long as the `AsyncFd` that takes it.
        let fd = unsafe { AsyncFd::register(fd) }.map_err(io::Error::from)?;
        Ok(Self { fd })
    }

    /// Wait until something changed. Which file it was doesn't matter:
    /// [`stream`] drops repeated colours.
    async fn changed(&self) -> io::Result<()> {
        let mut buffer = [0u8; 4096];
        loop {
            let mut guard = self.fd.readable().await?;
            let read = guard.try_io(|fd| {
                // SAFETY: the buffer outlives the call and its length is
                // passed along.
                let n = unsafe {
                    libc::read(
                        fd.get_ref().as_raw_fd(),
                        buffer.as_mut_ptr().cast(),
                        buffer.len(),
                    )
                };
                if n < 0 {
                    Err(io::Error::last_os_error())
                } else {
                    Ok(())
                }
            });
            if let Ok(result) = read {
                return result;
            }
        }
    }
}

/// The accent from `theme.json`: once now, then after every change.
fn file_updates(path: PathBuf) -> impl Stream<Item = u32> + Send {
    stream::once(async move {
        let watch = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::NotFound))
            .and_then(|dir| {
                std::fs::create_dir_all(dir)?;
                DirWatch::new(dir)
            })
            .inspect_err(|err| log::warn!("cannot watch {}: {err}", path.display()))
            .ok();
        let now = load_from(&path);
        stream::once(future::ready(now)).chain(stream::unfold(
            (path, watch),
            |(path, watch)| async move {
                let watch = watch?;
                match watch.changed().await {
                    Ok(()) => Some((load_from(&path), (path, Some(watch)))),
                    Err(err) => {
                        log::warn!("stopped watching {}: {err}", path.display());
                        None
                    }
                }
            },
        ))
    })
    .flatten()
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
        assert_eq!(parse_hex("#8ab4f8"), Some(DEFAULT_ACCENT));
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

    #[tokio::test]
    async fn follows_the_file() {
        let dir = std::env::temp_dir().join(format!("koon-accent-{}", std::process::id()));
        // The directory doesn't exist yet: the first login.
        let path = dir.join("theme.json");
        let mut updates = Box::pin(file_updates(path.clone()));
        assert_eq!(updates.next().await, Some(DEFAULT_ACCENT));
        std::fs::write(&path, r##"{"accent_hex":"#a855f7"}"##).unwrap();
        assert_eq!(updates.next().await, Some(0xa855f7));
        // Replaced by a rename, as koon-wall and most editors do.
        let new = dir.join("theme.json.new");
        std::fs::write(&new, r##"{"accent_hex":"#f97316"}"##).unwrap();
        std::fs::rename(&new, &path).unwrap();
        let mut last = None;
        while last != Some(0xf97316) {
            last = updates.next().await;
        }
        std::fs::remove_dir_all(&dir).unwrap();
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
