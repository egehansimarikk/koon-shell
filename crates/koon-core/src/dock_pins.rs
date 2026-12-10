//! Dock pins changed from the dock itself (right click → Pin / Unpin),
//! stored in `$XDG_CONFIG_HOME/koon-shell/dock-pins.json`.
//!
//! When the file exists it replaces `[dock].pinned` from `shell.toml`; the
//! config value stays the default for users who never pin from the dock.
//!
//! ```json
//! { "pinned": ["firefox.desktop", "foot.desktop"] }
//! ```
//!
//! A `shell.toml` pin may list alternatives separated by `|`
//! (`"org.gnome.Nautilus.desktop|org.kde.dolphin.desktop"`): [`resolve`]
//! keeps the first one that is installed, so the default list pins one file
//! manager, one browser and one terminal whichever of them a system has.
//! The pins file only ever holds plain ids.

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct PinsFile {
    pinned: Vec<String>,
}

/// Location of the pins file.
pub fn path() -> PathBuf {
    crate::config::config_home().join("koon-shell/dock-pins.json")
}

/// Pinned desktop ids from the pins file; `None` when there is no file
/// (or it cannot be read), so the caller falls back to `shell.toml`.
pub fn load() -> Option<Vec<String>> {
    let path = path();
    let data = std::fs::read_to_string(&path).ok()?;
    match parse(&data) {
        Some(pins) => Some(pins),
        None => {
            log::warn!("ignoring malformed {}", path.display());
            None
        }
    }
}

/// Write `pins` atomically (temp file + rename). Blocking: call it from
/// `tokio::task::spawn_blocking`.
pub fn save(pins: &[String]) -> io::Result<()> {
    let path = path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serialize(pins))?;
    std::fs::rename(&tmp, &path)
}

/// Separator between alternatives inside one pin.
pub const ALTERNATIVES: char = '|';

/// Turn configured pins into plain desktop ids, in order and without
/// duplicates. A pin with alternatives becomes its first installed id (or
/// nothing when none is installed); a plain pin stays even if it is not
/// installed right now, so an uninstalled app keeps its place.
pub fn resolve(pins: &[String], installed: impl Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for pin in pins {
        let id = if pin.contains(ALTERNATIVES) {
            pin.split(ALTERNATIVES)
                .map(str::trim)
                .find(|alt| !alt.is_empty() && installed(alt))
        } else {
            Some(pin.trim()).filter(|id| !id.is_empty())
        };
        if let Some(id) = id
            && !out.iter().any(|o| o == id)
        {
            out.push(id.to_string());
        }
    }
    out
}

fn parse(data: &str) -> Option<Vec<String>> {
    serde_json::from_str::<PinsFile>(data)
        .ok()
        .map(|f| f.pinned)
}

fn serialize(pins: &[String]) -> String {
    let file = PinsFile {
        pinned: pins.to_vec(),
    };
    let mut json = serde_json::to_string_pretty(&file).unwrap_or_else(|_| "{}".into());
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let pins = vec!["firefox.desktop".to_string(), "foot.desktop".to_string()];
        assert_eq!(parse(&serialize(&pins)), Some(pins));
    }

    #[test]
    fn resolves_alternatives_to_the_first_installed_id() {
        let installed = |id: &str| ["org.mozilla.firefox.desktop", "kitty.desktop"].contains(&id);
        let pins: Vec<String> = [
            "firefox.desktop|org.mozilla.firefox.desktop|chromium.desktop",
            "org.gnome.Nautilus.desktop|org.kde.dolphin.desktop",
            "kitty.desktop | foot.desktop",
            "kitty.desktop",
            "code.desktop",
        ]
        .map(String::from)
        .to_vec();
        assert_eq!(
            resolve(&pins, installed),
            [
                "org.mozilla.firefox.desktop",
                "kitty.desktop",
                "code.desktop"
            ]
        );
    }

    #[test]
    fn rejects_garbage() {
        assert_eq!(parse("not json"), None);
        assert_eq!(parse("{\"pinned\": 3}"), None);
        assert_eq!(parse("{}"), None);
    }
}
