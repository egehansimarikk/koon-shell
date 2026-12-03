//! Launch history for frecency ranking (frequency × recency).
//!
//! Stored as JSON in `$XDG_STATE_HOME/koon-shell/launcher-history.json`
//! (default `~/.local/state/koon-shell/launcher-history.json`):
//!
//! ```json
//! { "apps": { "firefox.desktop": { "count": 12, "last": 1764770000 } } }
//! ```

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Number of launches.
    pub count: u32,
    /// Unix time (seconds) of the last launch.
    pub last: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct History {
    #[serde(default)]
    pub apps: HashMap<String, Usage>,
}

/// `$XDG_STATE_HOME`, else `~/.local/state`.
pub fn state_home() -> PathBuf {
    std::env::var_os("XDG_STATE_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/state")
        })
}

/// Location of the history file.
pub fn path() -> PathBuf {
    state_home().join("koon-shell/launcher-history.json")
}

pub fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

impl History {
    /// Load the history; a missing or corrupt file gives an empty one.
    pub fn load() -> Self {
        std::fs::read_to_string(path())
            .ok()
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default()
    }

    /// Write the history atomically (temp file + rename). Blocking: call it
    /// from `tokio::task::spawn_blocking` in UI code.
    pub fn save(&self) -> std::io::Result<()> {
        let path = path();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, path)
    }

    /// Count one launch of `id` at `now`.
    pub fn record(&mut self, id: &str, now: u64) {
        let usage = self.apps.entry(id.to_string()).or_default();
        usage.count = usage.count.saturating_add(1);
        usage.last = now;
        // Keep the file small: forget the least relevant entries.
        if self.apps.len() > 500 {
            let mut scored: Vec<(String, f64)> = self
                .apps
                .iter()
                .map(|(k, u)| (k.clone(), frecency(*u, now)))
                .collect();
            scored.sort_by(|a, b| b.1.total_cmp(&a.1));
            for (k, _) in scored.into_iter().skip(400) {
                self.apps.remove(&k);
            }
        }
    }

    /// Frecency of `id` at `now` (0 if never launched).
    pub fn score(&self, id: &str, now: u64) -> f64 {
        self.apps.get(id).map_or(0.0, |u| frecency(*u, now))
    }
}

/// Firefox-style frecency: launch count weighted by how recent the last
/// launch was.
pub fn frecency(usage: Usage, now: u64) -> f64 {
    let age = now.saturating_sub(usage.last);
    let weight = match age {
        a if a < 4 * 3600 => 4.0,
        a if a < 24 * 3600 => 2.0,
        a if a < 7 * 24 * 3600 => 1.0,
        a if a < 30 * 24 * 3600 => 0.5,
        _ => 0.25,
    };
    f64::from(usage.count) * weight
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_beats_old_with_same_count() {
        let now = 10_000_000;
        let mut h = History::default();
        h.record("old.desktop", now - 40 * 24 * 3600);
        h.record("new.desktop", now - 60);
        assert!(h.score("new.desktop", now) > h.score("old.desktop", now));
        assert_eq!(h.score("never.desktop", now), 0.0);
    }

    #[test]
    fn frequent_beats_single_launch() {
        let now = 10_000_000;
        let mut h = History::default();
        for _ in 0..5 {
            h.record("often.desktop", now - 2 * 24 * 3600);
        }
        h.record("once.desktop", now - 2 * 24 * 3600);
        assert!(h.score("often.desktop", now) > h.score("once.desktop", now));
    }

    #[test]
    fn json_round_trip() {
        let mut h = History::default();
        h.record("firefox.desktop", 42);
        let json = serde_json::to_string(&h).unwrap();
        let back: History = serde_json::from_str(&json).unwrap();
        assert_eq!(back, h);
        assert_eq!(back.apps["firefox.desktop"].count, 1);
    }
}
