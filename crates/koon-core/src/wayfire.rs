//! Wayfire, the compositor of the Kōon session.
//!
//! * The session's config directory ([`config_dir`]): `wayfire.ini`, the
//!   `environment` file and `autostart` script. It is
//!   `$KOON_WAYFIRE_CONFIG_DIR` (exported by `start-koon-desktop`, so a
//!   source-checkout test session edits its own throwaway copy), else
//!   `~/.config/koon/wayfire`.
//! * A small textual editor for `wayfire.ini` ([`get`], [`set`],
//!   [`update`]): comments, ordering and every line it does not touch stay
//!   verbatim. Wayfire watches the file and applies changes by itself, so
//!   there is no reload command.
//! * Ending the session ([`exit_session`]): SIGTERM to the compositor.
//! * The light-effects switch ([`set_light_effects`]) used under software
//!   rendering and the power-saver profile.

use std::io;
use std::path::PathBuf;

use crate::config::config_home;

/// Wayfire configuration directory of the running Kōon session.
pub fn config_dir() -> PathBuf {
    std::env::var_os("KOON_WAYFIRE_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_home().join("koon/wayfire"))
}

/// The `wayfire.ini` of the running Kōon session.
pub fn ini_path() -> PathBuf {
    config_dir().join("wayfire.ini")
}

// ---------------------------------------------------------------------------
// wayfire.ini editing
// ---------------------------------------------------------------------------

/// One `key = value` option: its line range (a value continued with a
/// trailing `\` spans several lines) and the joined value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub section: String,
    pub key: String,
    pub value: String,
    /// First line (index into `ini.lines()`).
    pub line: usize,
    /// Number of lines, continuations included.
    pub lines: usize,
}

/// Every option of `ini`, in file order. Comment lines (`#`) and blank
/// lines are skipped; continued values are joined with single spaces.
pub fn entries(ini: &str) -> Vec<Entry> {
    let lines: Vec<&str> = ini.lines().collect();
    let mut out = Vec::new();
    let mut section = String::new();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();
        let start = i;
        i += 1;
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let mut value = value.trim().to_string();
        while value.ends_with('\\') && i < lines.len() {
            value.pop();
            let next = lines[i].trim();
            i += 1;
            value = format!("{} {}", value.trim_end(), next).trim().to_string();
        }
        out.push(Entry {
            section: section.clone(),
            key: key.trim().to_string(),
            value,
            line: start,
            lines: i - start,
        });
    }
    out
}

/// The value of `key` in `[section]` (the last one wins, as in Wayfire).
pub fn get(ini: &str, section: &str, key: &str) -> Option<String> {
    entries(ini)
        .into_iter()
        .rev()
        .find(|e| e.section == section && e.key == key)
        .map(|e| e.value)
}

/// `ini` with `key = value` in `[section]`: the first occurrence is
/// rewritten (later duplicates dropped), otherwise the line is added after
/// the section's last option, otherwise a new section is appended.
pub fn set(ini: &str, section: &str, key: &str, value: &str) -> String {
    let mut lines: Vec<Option<String>> = ini.lines().map(|l| Some(l.to_string())).collect();
    let new_line = format!("{key} = {value}");
    let all = entries(ini);
    let hits: Vec<&Entry> = all
        .iter()
        .filter(|e| e.section == section && e.key == key)
        .collect();
    if let Some((first, rest)) = hits.split_first() {
        lines[first.line] = Some(new_line);
        for l in &mut lines[first.line + 1..first.line + first.lines] {
            *l = None;
        }
        for e in rest {
            for l in &mut lines[e.line..e.line + e.lines] {
                *l = None;
            }
        }
    } else if let Some(last) = all.iter().rev().find(|e| e.section == section) {
        lines.insert(last.line + last.lines, Some(new_line));
    } else if let Some(header) = section_header(ini, section) {
        lines.insert(header + 1, Some(new_line));
    } else {
        if lines.last().is_some_and(|l| l.as_deref() != Some("")) {
            lines.push(Some(String::new()));
        }
        lines.push(Some(format!("[{section}]")));
        lines.push(Some(new_line));
    }
    let mut out = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    out.push('\n');
    out
}

/// Line index of an (empty) `[section]` header.
fn section_header(ini: &str, section: &str) -> Option<usize> {
    ini.lines().position(|l| {
        l.trim()
            .strip_prefix('[')
            .and_then(|l| l.strip_suffix(']'))
            .is_some_and(|name| name.trim() == section)
    })
}

/// Apply `(section, key, value)` edits to the session's `wayfire.ini`
/// (creating it if needed) and write it only if something changed.
/// Blocking: call it from `spawn_blocking`.
pub fn update(edits: &[(&str, &str, &str)]) -> io::Result<()> {
    let path = ini_path();
    let old = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(e),
    };
    let new = edits
        .iter()
        .fold(old.clone(), |ini, (s, k, v)| set(&ini, s, k, v));
    if new == old {
        return Ok(());
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    // Written in place (not renamed over), so Wayfire's file watch keeps
    // following it.
    std::fs::write(&path, new)
}

// ---------------------------------------------------------------------------
// Session
// ---------------------------------------------------------------------------

/// SIGTERM to `$KOON_WAYFIRE_PID`, the compositor of this session
/// (exported by `start-koon-desktop` and by the greeter's greetd command;
/// Wayfire shuts down cleanly on it). `Ok(false)` when it is not set, e.g.
/// the greeter's demo mode inside someone's desktop.
pub fn terminate_compositor() -> Result<bool, String> {
    let Some(pid) = std::env::var("KOON_WAYFIRE_PID")
        .ok()
        .and_then(|p| p.trim().parse::<libc::pid_t>().ok())
        .filter(|&p| p > 1)
    else {
        return Ok(false);
    };
    // SAFETY: kill(2) with a positive PID and a valid signal number has no
    // memory-safety preconditions.
    if unsafe { libc::kill(pid, libc::SIGTERM) } == 0 {
        Ok(true)
    } else {
        Err(io::Error::last_os_error().to_string())
    }
}

/// End the Wayfire session (Log Out): [`terminate_compositor`], or, in a
/// session started some other way, our user's `wayfire` processes.
pub fn exit_session() -> Result<(), String> {
    if terminate_compositor()? {
        return Ok(());
    }
    if !running_under_wayfire() {
        return Err("not running in a Wayfire session".into());
    }
    crate::launch::spawn_shell("pkill -TERM -x -u \"$(id -u)\" wayfire", None)
        .map_err(|e| e.to_string())
}

/// Whether `XDG_CURRENT_DESKTOP` or the compositor socket suggests Wayfire.
fn running_under_wayfire() -> bool {
    std::env::var_os("WAYFIRE_SOCKET").is_some()
        || std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|d| {
            d.split(':')
                .any(|s| s.eq_ignore_ascii_case("koon") || s.eq_ignore_ascii_case("wayfire"))
        })
}

// ---------------------------------------------------------------------------
// Light effects
// ---------------------------------------------------------------------------

/// Options switched off while light effects are on, and their light value.
pub const LIGHT_OVERRIDES: [(&str, &str, &str); 4] = [
    ("blur", "blur_by_default", "none"),
    ("animate", "open_animation", "none"),
    ("animate", "close_animation", "none"),
    ("animate", "minimize_animation", "none"),
];

/// Where the user's own values are kept while light effects are on.
pub fn light_state_path() -> PathBuf {
    crate::history::state_home().join("koon-shell/wayfire-light.ini")
}

/// Turn the compositor's blur and window animations off (`light`) or back
/// to what they were. The user's values are saved to
/// [`light_state_path`] on the way in and restored on the way out; a value
/// the user changed in the meantime (no longer the light one) is kept.
/// Blocking: call it from `spawn_blocking`.
pub fn set_light_effects(light: bool) -> io::Result<()> {
    let path = ini_path();
    let ini = match std::fs::read_to_string(&path) {
        Ok(s) => s,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let state_path = light_state_path();
    let saved = std::fs::read_to_string(&state_path).ok();
    let (new, state) = light_patch(&ini, saved.as_deref(), light);
    match state {
        Some(state) => {
            if let Some(dir) = state_path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&state_path, state)?;
        }
        None => match std::fs::remove_file(&state_path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e),
            _ => {}
        },
    }
    if new != ini {
        std::fs::write(&path, new)?;
    }
    Ok(())
}

/// Pure part of [`set_light_effects`]: the new ini and the new state file
/// (`None` = delete it). The state file is itself ini-formatted.
pub fn light_patch(ini: &str, saved: Option<&str>, light: bool) -> (String, Option<String>) {
    if light {
        // Already light: keep the values saved the first time.
        let mut state = saved.map(str::to_string).unwrap_or_default();
        let mut out = ini.to_string();
        for (section, key, value) in LIGHT_OVERRIDES {
            let current = get(&out, section, key);
            if current.as_deref() != Some(value) && saved.is_none() {
                // Absent options are saved as empty and removed again later.
                state = set(&state, section, key, current.as_deref().unwrap_or(""));
            }
            out = set(&out, section, key, value);
        }
        (out, Some(state))
    } else {
        let Some(saved) = saved else {
            return (ini.to_string(), None);
        };
        let mut out = ini.to_string();
        for e in entries(saved) {
            let light_value = LIGHT_OVERRIDES
                .iter()
                .find(|(s, k, _)| *s == e.section && *k == e.key)
                .map(|o| o.2);
            if light_value.is_some() && get(&out, &e.section, &e.key).as_deref() == light_value {
                out = if e.value.is_empty() {
                    remove(&out, &e.section, &e.key)
                } else {
                    set(&out, &e.section, &e.key, &e.value)
                };
            }
        }
        (out, None)
    }
}

/// `ini` without any `key` line in `[section]`.
fn remove(ini: &str, section: &str, key: &str) -> String {
    let mut lines: Vec<Option<&str>> = ini.lines().map(Some).collect();
    for e in entries(ini) {
        if e.section == section && e.key == key {
            for l in &mut lines[e.line..e.line + e.lines] {
                *l = None;
            }
        }
    }
    let mut out = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "# Kōon\n[core]\nplugins = \\\n  alpha \\\n  blur\nvwidth = 4\n\n\
                       [blur]\n# behind panels\nblur_by_default = type is \"toplevel\"\n\
                       method = kawase\n\n[command]\nbinding_terminal = <super> KEY_ENTER\n";
    const ANIMATE: &str = "[animate]\nopen_animation = zoom\nclose_animation = zoom\n\
                           minimize_animation = squeezimize\n";

    #[test]
    fn joins_continued_values() {
        assert_eq!(get(INI, "core", "plugins").as_deref(), Some("alpha blur"));
        assert_eq!(get(INI, "core", "vwidth").as_deref(), Some("4"));
        assert_eq!(get(INI, "blur", "method").as_deref(), Some("kawase"));
        assert_eq!(get(INI, "blur", "vwidth"), None);
    }

    #[test]
    fn set_rewrites_in_place_and_keeps_comments() {
        let out = set(INI, "core", "plugins", "alpha");
        assert!(out.contains("plugins = alpha\nvwidth = 4\n"));
        assert!(out.contains("# behind panels\n"));
        let out = set(INI, "blur", "method", "box");
        assert_eq!(out.len(), INI.len() - 3);
        assert_eq!(get(&out, "blur", "method").as_deref(), Some("box"));
    }

    #[test]
    fn set_adds_keys_and_sections() {
        let out = set(INI, "blur", "kawase_offset", "4");
        assert!(out.contains("method = kawase\nkawase_offset = 4\n\n[command]"));
        let out = set(INI, "input", "xkb_layout", "tr");
        assert!(out.ends_with("KEY_ENTER\n\n[input]\nxkb_layout = tr\n"));
        let out = set("[input]\n", "input", "natural_scroll", "true");
        assert_eq!(out, "[input]\nnatural_scroll = true\n");
    }

    #[test]
    fn light_effects_round_trip() {
        let ini = format!("{INI}\n{ANIMATE}");
        let ini = ini.as_str();
        let (light, state) = light_patch(ini, None, true);
        assert_eq!(
            get(&light, "blur", "blur_by_default").as_deref(),
            Some("none")
        );
        assert_eq!(
            get(&light, "animate", "open_animation").as_deref(),
            Some("none")
        );
        let state = state.unwrap();
        // Switching on twice keeps the first saved values.
        let (again, state2) = light_patch(&light, Some(&state), true);
        assert_eq!(again, light);
        assert_eq!(state2.as_deref(), Some(state.as_str()));
        let (back, gone) = light_patch(&light, Some(&state), false);
        assert_eq!(back, ini);
        assert!(gone.is_none());
    }

    #[test]
    fn light_off_keeps_user_changes() {
        let (light, state) = light_patch(INI, None, true);
        let edited = set(&light, "blur", "blur_by_default", "app_id is \"kitty\"");
        let (back, _) = light_patch(&edited, state.as_deref(), false);
        assert_eq!(
            get(&back, "blur", "blur_by_default").as_deref(),
            Some("app_id is \"kitty\"")
        );
        assert_eq!(get(&back, "animate", "open_animation"), None);
    }
}
