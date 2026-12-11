//! Spawning applications fully detached from the shell process.
//!
//! Commands are run through `sh -c '<cmd> &'`: the intermediate shell exits
//! immediately (and is reaped right away), so launched apps are re-parented
//! and never become zombies of the long-running panel or dock.

use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::desktop::DesktopEntry;

/// Strip desktop-entry field codes (`%f`, `%U`, …) from an `Exec=` value.
/// `%%` becomes a literal `%`.
pub fn strip_field_codes(exec: &str) -> String {
    let mut out = String::with_capacity(exec.len());
    let mut chars = exec.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '%' {
            // `%%` is a literal percent; any other field code is dropped.
            if chars.next() == Some('%') {
                out.push('%');
            }
        } else {
            out.push(c);
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Run a shell command line detached from the caller.
pub fn spawn_shell(cmdline: &str, cwd: Option<&Path>) -> io::Result<()> {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("{cmdline} &"))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    if let Some(dir) = cwd.filter(|d| d.is_dir()) {
        cmd.current_dir(dir);
    }
    // Detach from our process group so signals to the shell don't propagate.
    std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
    let status = cmd.spawn()?.wait()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other(format!(
            "`{cmdline}` failed to start: {status}"
        )))
    }
}

/// Full path of executable `name` in `$PATH`, if any. Cheap enough to call
/// while building UI state (a few `stat`s).
pub fn find_in_path(name: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join(name))
        .find(|p| {
            p.metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
}

/// The command line of a desktop entry, wrapped in `terminal` for terminal
/// apps.
pub fn entry_command(entry: &DesktopEntry, terminal: &str) -> String {
    let exec = strip_field_codes(&entry.exec);
    if entry.terminal {
        format!("{terminal} -e {exec}")
    } else {
        exec
    }
}

/// Launch a desktop entry, wrapping terminal apps in `terminal`.
pub fn launch_entry(entry: &DesktopEntry, terminal: &str) -> io::Result<()> {
    let cmdline = entry_command(entry, terminal);
    log::info!("launching {} ({cmdline})", entry.id);
    spawn_shell(&cmdline, entry.working_dir.as_deref())
}

/// Quote `s` as a single POSIX shell word.
pub fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

/// Run a user-typed command line (the launcher's `>` mode). With
/// `in_terminal`, it runs inside `terminal` and waits for Enter afterwards
/// so the output stays readable.
pub fn run_command(cmdline: &str, in_terminal: bool, terminal: &str) -> io::Result<()> {
    let cmdline = cmdline.trim();
    if cmdline.is_empty() {
        return Err(io::Error::other("empty command"));
    }
    log::info!("running command `{cmdline}` (terminal: {in_terminal})");
    if in_terminal {
        let script = format!(
            "{cmdline}; printf '\\n[%s] ' \"$?\"; printf 'Press Enter to close…'; read -r _"
        );
        spawn_shell(
            &format!("{terminal} -e sh -c {}", shell_quote(&script)),
            None,
        )
    } else {
        spawn_shell(cmdline, None)
    }
}

/// Put `text` on the Wayland clipboard with `wl-copy` (wl-clipboard).
pub fn copy_to_clipboard(text: &str) -> io::Result<()> {
    if find_in_path("wl-copy").is_none() {
        return Err(io::Error::other("wl-copy (wl-clipboard) is not installed"));
    }
    spawn_shell(&format!("wl-copy -- {}", shell_quote(text)), None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_shell_words() {
        assert_eq!(shell_quote("htop"), "'htop'");
        assert_eq!(shell_quote("it's"), r"'it'\''s'");
    }

    #[test]
    fn strips_field_codes() {
        assert_eq!(strip_field_codes("firefox %u"), "firefox");
        assert_eq!(strip_field_codes("app --x %F --y"), "app --x --y");
        assert_eq!(strip_field_codes("echo 100%%"), "echo 100%");
    }
}
