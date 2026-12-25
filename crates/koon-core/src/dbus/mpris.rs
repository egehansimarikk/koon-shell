//! MPRIS2 media players (`org.mpris.MediaPlayer2.*` on the session bus).
//!
//! [`current`] picks the most relevant player (playing beats paused beats
//! stopped) and reads its track metadata; [`command`] sends transport
//! commands to it; [`stream`] follows it. Players come and go, so nothing
//! is cached between calls.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{Stream, StreamExt};
use zbus::zvariant::{OwnedValue, Value};
use zbus::{MatchRule, MessageStream};

use super::{follow, proxy, session_bus, static_path};

const PREFIX: &str = "org.mpris.MediaPlayer2.";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
/// A player that takes longer to describe itself is left out.
const PLAYER_TIMEOUT: Duration = Duration::from_secs(2);

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaybackStatus {
    Playing,
    Paused,
    Stopped,
}

impl PlaybackStatus {
    fn parse(s: &str) -> Self {
        match s {
            "Playing" => PlaybackStatus::Playing,
            "Paused" => PlaybackStatus::Paused,
            _ => PlaybackStatus::Stopped,
        }
    }
}

/// What the active player is doing.
#[derive(Debug, Clone, PartialEq)]
pub struct MediaInfo {
    /// Bus name, e.g. `org.mpris.MediaPlayer2.spotify`.
    pub player: String,
    /// Human-readable player name (`Identity`), e.g. "Spotify".
    pub identity: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Local album art (only `file://` art URLs are supported).
    pub art: Option<PathBuf>,
    pub status: PlaybackStatus,
    pub can_go_previous: bool,
    pub can_go_next: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Previous,
    PlayPause,
    Next,
}

impl MediaCommand {
    fn method(self) -> &'static str {
        match self {
            MediaCommand::Previous => "Previous",
            MediaCommand::PlayPause => "PlayPause",
            MediaCommand::Next => "Next",
        }
    }
}

/// Bus names of all running MPRIS players.
pub async fn players() -> Vec<String> {
    let Ok(conn) = session_bus().await else {
        return Vec::new();
    };
    let Ok(dbus) = zbus::fdo::DBusProxy::new(conn).await else {
        return Vec::new();
    };
    dbus.list_names()
        .await
        .map(|names| {
            names
                .into_iter()
                .map(|n| n.to_string())
                .filter(|n| n.starts_with(PREFIX))
                .collect()
        })
        .unwrap_or_default()
}

/// The most relevant player and its track, or `None` if nothing is playing
/// or paused.
pub async fn current() -> Option<MediaInfo> {
    let mut best: Option<MediaInfo> = None;
    let players = players().await;
    let queries = players
        .iter()
        .map(|player| tokio::time::timeout(PLAYER_TIMEOUT, query(player)));
    for info in futures::future::join_all(queries).await {
        // A frozen player doesn't hide the others.
        let Ok(Some(info)) = info else {
            continue;
        };
        if info.status == PlaybackStatus::Stopped {
            continue;
        }
        if best.as_ref().is_none_or(|b| info.status < b.status) {
            best = Some(info);
        }
    }
    best
}

/// [`current`] now and whenever it changes.
pub fn stream() -> impl Stream<Item = Option<MediaInfo>> {
    // A track change comes as several signals.
    let settle = Duration::from_millis(100);
    follow("media players", changes(), settle, current, |a, b| a == b)
}

/// Players appearing, leaving and changing their properties.
async fn changes() -> zbus::Result<BoxStream<'static, ()>> {
    let conn = session_bus().await?;
    let signal = || MatchRule::builder().msg_type(zbus::message::Type::Signal);
    let players = signal()
        .interface("org.freedesktop.DBus")?
        .member("NameOwnerChanged")?
        .arg0ns(ROOT)?
        .build();
    let properties = signal()
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .path(PATH)?
        .build();
    let players = MessageStream::for_match_rule(players, conn, Some(8)).await?;
    let properties = MessageStream::for_match_rule(properties, conn, Some(32)).await?;
    Ok(stream::select(players, properties).map(|_| ()).boxed())
}

async fn query(player: &str) -> Option<MediaInfo> {
    let conn = session_bus().await.ok()?;
    let p = proxy(conn, player, static_path(PATH), PLAYER).await.ok()?;
    let status: String = p.get_property("PlaybackStatus").await.ok()?;
    let metadata: HashMap<String, OwnedValue> =
        p.get_property("Metadata").await.unwrap_or_default();
    let can_go_previous: bool = p.get_property("CanGoPrevious").await.unwrap_or(false);
    let can_go_next: bool = p.get_property("CanGoNext").await.unwrap_or(false);
    let identity: String = match proxy(conn, player, static_path(PATH), ROOT).await {
        Ok(root) => root.get_property("Identity").await.unwrap_or_default(),
        Err(_) => String::new(),
    };
    let meta = Metadata::from_map(&metadata);
    Some(MediaInfo {
        player: player.to_string(),
        identity: if identity.is_empty() {
            player.trim_start_matches(PREFIX).to_string()
        } else {
            identity
        },
        title: meta.title,
        artist: meta.artist,
        album: meta.album,
        art: meta.art_url.as_deref().and_then(file_url_to_path),
        status: PlaybackStatus::parse(&status),
        can_go_previous,
        can_go_next,
    })
}

/// Send a transport command to `player`.
pub async fn command(player: &str, cmd: MediaCommand) -> Result<(), String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    proxy(conn, player, static_path(PATH), PLAYER)
        .await
        .map_err(|e| e.to_string())?
        .call_method(cmd.method(), &())
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// The fields of `xesam`/`mpris` metadata the shell displays.
#[derive(Debug, Default, PartialEq)]
struct Metadata {
    title: String,
    artist: String,
    album: String,
    art_url: Option<String>,
}

impl Metadata {
    fn from_map(map: &HashMap<String, OwnedValue>) -> Self {
        let string = |key: &str| -> Option<String> {
            match map.get(key).map(|v| &**v) {
                Some(Value::Str(s)) => Some(s.to_string()),
                _ => None,
            }
        };
        let strings = |key: &str| -> Vec<String> {
            match map.get(key).map(|v| &**v) {
                Some(Value::Array(items)) => items
                    .iter()
                    .filter_map(|v| match v {
                        Value::Str(s) => Some(s.to_string()),
                        _ => None,
                    })
                    .collect(),
                // Some players wrongly send a plain string.
                Some(Value::Str(s)) => vec![s.to_string()],
                _ => Vec::new(),
            }
        };
        Metadata {
            title: string("xesam:title").unwrap_or_default(),
            artist: strings("xesam:artist").join(", "),
            album: string("xesam:album").unwrap_or_default(),
            art_url: string("mpris:artUrl").filter(|s| !s.is_empty()),
        }
    }
}

/// `file:///home/u/My%20Art.png` → `/home/u/My Art.png`. Other schemes
/// (http art from streaming services) return `None`.
pub fn file_url_to_path(url: &str) -> Option<PathBuf> {
    let rest = url.strip_prefix("file://")?;
    let bytes = rest.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(hex) = rest.get(i + 1..i + 3)
            && let Ok(b) = u8::from_str_radix(hex, 16)
        {
            out.push(b);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    let path = PathBuf::from(String::from_utf8(out).ok()?);
    path.is_absolute().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::Array;

    fn owned(v: Value<'_>) -> OwnedValue {
        OwnedValue::try_from(v).unwrap()
    }

    #[test]
    fn decodes_file_urls() {
        assert_eq!(
            file_url_to_path("file:///home/u/My%20Art.png"),
            Some(PathBuf::from("/home/u/My Art.png"))
        );
        assert_eq!(file_url_to_path("https://i.scdn.co/image/abc"), None);
        assert_eq!(file_url_to_path("file://relative"), None);
    }

    #[test]
    fn parses_metadata() {
        let mut map = HashMap::new();
        map.insert("xesam:title".to_string(), owned(Value::from("Song")));
        map.insert(
            "xesam:artist".to_string(),
            owned(Value::Array(Array::from(vec!["A", "B"]))),
        );
        map.insert("xesam:album".to_string(), owned(Value::from("LP")));
        map.insert(
            "mpris:artUrl".to_string(),
            owned(Value::from("file:///tmp/a.png")),
        );
        assert_eq!(
            Metadata::from_map(&map),
            Metadata {
                title: "Song".into(),
                artist: "A, B".into(),
                album: "LP".into(),
                art_url: Some("file:///tmp/a.png".into()),
            }
        );
    }

    #[test]
    fn status_ordering_prefers_playing() {
        assert!(PlaybackStatus::Playing < PlaybackStatus::Paused);
        assert!(PlaybackStatus::Paused < PlaybackStatus::Stopped);
    }
}
