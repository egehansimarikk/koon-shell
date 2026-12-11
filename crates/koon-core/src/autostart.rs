//! Apps started at login, kept in the session's `autostart` script.
//!
//! The script is the user's: only the section between [`BEGIN`] and [`END`]
//! (added at the end of the file) is rewritten. It holds two lines per app,
//! its name and the command:
//!
//! ```sh
//! # app: Firefox
//! sh -c 'firefox' >/dev/null 2>&1 &
//! # app: Discord
//! #off sh -c 'discord' >/dev/null 2>&1 &
//! ```
//!
//! Commands are quoted for `sh -c`, so a typo in one can't break the rest of
//! the script.

use std::io;
use std::path::PathBuf;

use crate::launch::shell_quote;
use crate::wayfire;

const BEGIN: &str = "# >>> koon-settings: startup apps, edit outside this section >>>";
const END: &str = "# <<< koon-settings <<<";
const NAME: &str = "# app: ";
const OFF: &str = "#off ";
const RUN: &str = "sh -c ";
const DETACH: &str = " >/dev/null 2>&1 &";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    pub command: String,
    pub enabled: bool,
}

/// The session's `autostart` script.
pub fn path() -> PathBuf {
    wayfire::config_dir().join("autostart")
}

/// Undo [`shell_quote`].
fn unquote(s: &str) -> Option<String> {
    let inner = s.strip_prefix('\'')?.strip_suffix('\'')?;
    Some(inner.replace(r"'\''", "'"))
}

/// The managed section: start and end line (exclusive), markers included.
fn section(lines: &[&str]) -> Result<Option<(usize, usize)>, String> {
    let Some(begin) = lines.iter().position(|l| l.trim() == BEGIN) else {
        return Ok(None);
    };
    match lines[begin..].iter().position(|l| l.trim() == END) {
        Some(len) => Ok(Some((begin, begin + len + 1))),
        None => Err("the startup section has no end marker; fix the autostart file".into()),
    }
}

/// The apps of the managed section.
pub fn parse(script: &str) -> Vec<App> {
    let lines: Vec<&str> = script.lines().collect();
    let Ok(Some((begin, end))) = section(&lines) else {
        return Vec::new();
    };
    let mut name = None;
    let mut apps = Vec::new();
    for line in &lines[begin + 1..end - 1] {
        let line = line.trim();
        if let Some(n) = line.strip_prefix(NAME) {
            name = Some(n.to_string());
            continue;
        }
        let (enabled, line) = match line.strip_prefix(OFF) {
            Some(rest) => (false, rest),
            None => (true, line),
        };
        let command = line
            .strip_prefix(RUN)
            .and_then(|l| l.strip_suffix(DETACH))
            .and_then(unquote);
        if let Some(command) = command {
            apps.push(App {
                name: name.take().unwrap_or_else(|| command.clone()),
                command,
                enabled,
            });
        }
    }
    apps
}

/// `script` with the managed section holding `apps` (removed when empty).
pub fn patch(script: &str, apps: &[App]) -> Result<String, String> {
    let one_line = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut block = Vec::new();
    if !apps.is_empty() {
        block.push(BEGIN.to_string());
        for app in apps {
            let off = if app.enabled { "" } else { OFF };
            let command = shell_quote(&app.command.replace(['\n', '\r'], " "));
            block.push(format!("{NAME}{}", one_line(&app.name)));
            block.push(format!("{off}{RUN}{command}{DETACH}"));
        }
        block.push(END.to_string());
    }
    let mut lines: Vec<&str> = script.lines().collect();
    let at = match section(&lines)? {
        Some((begin, end)) => {
            lines.drain(begin..end);
            begin
        }
        None => {
            if !block.is_empty() && lines.last().is_some_and(|l| !l.trim().is_empty()) {
                lines.push("");
            }
            lines.len()
        }
    };
    lines.splice(at..at, block.iter().map(String::as_str));
    let mut out = lines.join("\n");
    out.truncate(out.trim_end().len());
    out.push('\n');
    Ok(out)
}

fn read_script() -> io::Result<String> {
    match std::fs::read_to_string(path()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// The apps started at login.
pub async fn read() -> Vec<App> {
    tokio::task::spawn_blocking(|| read_script().map(|s| parse(&s)).unwrap_or_default())
        .await
        .unwrap_or_default()
}

/// Save the apps started at login.
pub async fn write(apps: Vec<App>) -> Result<(), String> {
    tokio::task::spawn_blocking(move || {
        let old = read_script().map_err(|e| e.to_string())?;
        let new = patch(&old, &apps)?;
        if new == old {
            return Ok(());
        }
        let path = path();
        let save = || {
            if let Some(dir) = path.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&path, new)
        };
        save().map_err(|e| format!("{}: {e}", path.display()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> Vec<App> {
        vec![
            App {
                name: "Firefox".into(),
                command: "firefox --new-window".into(),
                enabled: true,
            },
            App {
                name: "Odd one".into(),
                command: r#"echo 'it'"'"'s (broken; $HOME"#.into(),
                enabled: false,
            },
        ]
    }

    #[test]
    fn round_trip_keeps_the_users_script() {
        let script = include_str!("../../../assets/wayfire/autostart");
        let out = patch(script, &apps()).unwrap();
        assert!(out.starts_with(script));
        assert_eq!(parse(&out), apps());
        // Rewriting replaces the section instead of adding a second one.
        let again = patch(&out, &apps()[..1]).unwrap();
        assert_eq!(again.matches(BEGIN).count(), 1);
        assert_eq!(parse(&again), &apps()[..1]);
        assert_eq!(patch(&again, &[]).unwrap(), script);
    }

    #[test]
    fn the_result_is_valid_shell() {
        let script = patch("echo start\n", &apps()).unwrap();
        let status = std::process::Command::new("sh")
            .args(["-n", "-c", &script])
            .status()
            .unwrap();
        assert!(status.success(), "{script}");
    }

    #[test]
    fn keeps_text_after_the_section_and_refuses_a_torn_one() {
        let script = format!("a\n{BEGIN}\n# app: X\nsh -c 'x' >/dev/null 2>&1 &\n{END}\nb\n");
        let out = patch(&script, &apps()).unwrap();
        assert!(out.starts_with("a\n") && out.ends_with(&format!("{END}\nb\n")));
        assert!(patch(&format!("{BEGIN}\nuser text\n"), &apps()).is_err());
    }
}
