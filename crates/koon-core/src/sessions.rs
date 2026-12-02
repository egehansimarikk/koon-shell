//! Wayland session discovery (`/usr/share/wayland-sessions/*.desktop`) for
//! the greeter's session picker.

use std::collections::HashSet;
use std::path::PathBuf;

/// The session started by default: the Kōon Desktop.
pub const DEFAULT_SESSION_ID: &str = "koon-desktop";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// File stem, e.g. `koon-desktop`.
    pub id: String,
    pub name: String,
    pub comment: Option<String>,
    /// `Exec=` command line.
    pub exec: String,
    /// `DesktopNames=` (`;`-separated), used for `XDG_CURRENT_DESKTOP`.
    pub desktop_names: Option<String>,
}

impl Session {
    /// Value for `XDG_CURRENT_DESKTOP` (colon-separated).
    pub fn current_desktop(&self) -> String {
        match &self.desktop_names {
            Some(names) => names
                .split(';')
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(":"),
            None => self.id.clone(),
        }
    }
}

fn session_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = crate::desktop::data_dirs()
        .into_iter()
        .map(|d| d.join("wayland-sessions"))
        .collect();
    for fixed in [
        "/usr/local/share/wayland-sessions",
        "/usr/share/wayland-sessions",
    ] {
        let p = PathBuf::from(fixed);
        if !dirs.contains(&p) {
            dirs.push(p);
        }
    }
    dirs
}

/// Installed Wayland sessions, Kōon Desktop first, then by name.
pub fn wayland_sessions() -> Vec<Session> {
    let locales = crate::desktop::locale_candidates();
    let mut seen = HashSet::new();
    let mut sessions = Vec::new();
    for dir in session_dirs() {
        let Ok(read) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut files: Vec<PathBuf> = read
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "desktop"))
            .collect();
        files.sort();
        for path in files {
            let Some(id) = path.file_stem().map(|s| s.to_string_lossy().into_owned()) else {
                continue;
            };
            if !seen.insert(id.clone()) {
                continue; // shadowed by an earlier directory
            }
            let Ok(content) = std::fs::read_to_string(&path) else {
                continue;
            };
            if let Some(s) = parse_session(&id, &content, &locales)
                && s.exec
                    .split_whitespace()
                    .next()
                    .is_some_and(|bin| bin == "env" || crate::desktop::binary_exists(bin))
            {
                sessions.push(s);
            }
        }
    }
    sort_sessions(&mut sessions);
    sessions
}

fn sort_sessions(sessions: &mut [Session]) {
    sessions.sort_by(|a, b| {
        (b.id == DEFAULT_SESSION_ID)
            .cmp(&(a.id == DEFAULT_SESSION_ID))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
}

/// Parse a session `.desktop` file. Hidden entries and entries whose
/// `TryExec` binary is missing return `None`.
pub fn parse_session(id: &str, content: &str, locales: &[String]) -> Option<Session> {
    let keys = crate::desktop::main_group(content);
    let get = |k: &str| keys.get(k).map(String::as_str);
    let localized = |k: &str| {
        locales
            .iter()
            .find_map(|l| get(&format!("{k}[{l}]")))
            .or_else(|| get(k))
            .map(str::to_string)
    };
    let truthy = |k: &str| get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    if truthy("Hidden") || truthy("NoDisplay") {
        return None;
    }
    if get("TryExec").is_some_and(|b| !crate::desktop::binary_exists(b)) {
        return None;
    }
    Some(Session {
        id: id.to_string(),
        name: localized("Name")?,
        comment: localized("Comment"),
        exec: get("Exec").filter(|e| !e.is_empty())?.to_string(),
        desktop_names: get("DesktopNames").map(str::to_string),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_koon_session_file() {
        let raw = include_str!("../../../assets/session/koon-desktop.desktop");
        // TryExec points at start-koon-desktop, which isn't on PATH in tests:
        // check the fields with TryExec removed.
        let raw: String = raw
            .lines()
            .filter(|l| !l.starts_with("TryExec"))
            .collect::<Vec<_>>()
            .join("\n");
        let s = parse_session("koon-desktop", &raw, &["tr".into()]).unwrap();
        assert_eq!(s.name, "Kōon Masaüstü");
        assert_eq!(s.exec, "start-koon-desktop");
        assert_eq!(s.current_desktop(), "Koon");
    }

    #[test]
    fn koon_desktop_sorts_first() {
        let mk = |id: &str, name: &str| Session {
            id: id.into(),
            name: name.into(),
            comment: None,
            exec: "x".into(),
            desktop_names: None,
        };
        let mut list = vec![
            mk("sway", "Sway"),
            mk("koon-desktop", "Kōon"),
            mk("gnome", "GNOME"),
        ];
        sort_sessions(&mut list);
        let ids: Vec<&str> = list.iter().map(|s| s.id.as_str()).collect();
        assert_eq!(ids, ["koon-desktop", "gnome", "sway"]);
    }

    #[test]
    fn hidden_sessions_are_skipped() {
        assert!(
            parse_session("x", "[Desktop Entry]\nName=X\nExec=x\nHidden=true\n", &[]).is_none()
        );
    }
}
