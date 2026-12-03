//! Small pieces of runtime state that survive a session restart, stored as
//! JSON under `$XDG_STATE_HOME/koon-shell/` (default `~/.local/state`).
//!
//! Do Not Disturb lives here rather than in `shell.toml`: the daemon writes
//! it on every toggle, and `shell.toml` belongs to the user and
//! `koon-settings`. `[notify].do_not_disturb` stays the initial value for a
//! user who never toggled it.
//!
//! ```json
//! { "do_not_disturb": true }
//! ```

use std::io;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
struct DndFile {
    do_not_disturb: bool,
}

/// Location of the Do Not Disturb state file.
pub fn dnd_path() -> PathBuf {
    crate::history::state_home().join("koon-shell/dnd-state.json")
}

/// The last saved Do Not Disturb value; `None` without a (valid) file.
pub fn load_dnd() -> Option<bool> {
    parse_dnd(&std::fs::read_to_string(dnd_path()).ok()?)
}

/// Save Do Not Disturb atomically (temp file + rename). Blocking: call it
/// from `tokio::task::spawn_blocking`.
pub fn save_dnd(enabled: bool) -> io::Result<()> {
    let path = dnd_path();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serialize_dnd(enabled))?;
    std::fs::rename(&tmp, &path)
}

fn parse_dnd(data: &str) -> Option<bool> {
    serde_json::from_str::<DndFile>(data)
        .ok()
        .map(|f| f.do_not_disturb)
}

fn serialize_dnd(enabled: bool) -> String {
    let mut json = serde_json::to_string_pretty(&DndFile {
        do_not_disturb: enabled,
    })
    .unwrap_or_else(|_| "{}".into());
    json.push('\n');
    json
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dnd_roundtrip() {
        assert_eq!(parse_dnd(&serialize_dnd(true)), Some(true));
        assert_eq!(parse_dnd(&serialize_dnd(false)), Some(false));
        assert_eq!(parse_dnd("garbage"), None);
        assert_eq!(parse_dnd("{}"), None);
    }
}
