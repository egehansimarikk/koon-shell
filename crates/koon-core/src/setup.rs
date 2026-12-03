//! First-run setup shared by `koon-welcome` and the session script.
//!
//! * The labwc session environment file (`<labwc config>/environment`,
//!   `KEY=value` lines) holds the system language (`LANG`) and keyboard
//!   layout (`XKB_DEFAULT_LAYOUT`). [`read_environment`] / [`write_environment`]
//!   edit it in place, keeping comments and unrelated lines.
//! * `~/.config/koon/welcome-shown` ([`welcome_flag`]) stops
//!   `start-koon-desktop` from opening the welcome window at login.
//!
//! The labwc config directory is `$KOON_LABWC_CONFIG_DIR` (exported by
//! `start-koon-desktop`, so a source-checkout test session edits its own
//! throwaway copy), else `~/.config/koon/labwc`.

use std::collections::HashMap;
use std::io;
use std::path::PathBuf;

use crate::config::config_home;

pub const LANG: &str = "LANG";
pub const XKB_LAYOUT: &str = "XKB_DEFAULT_LAYOUT";

/// labwc configuration directory of the running Kōon session.
pub fn labwc_config_dir() -> PathBuf {
    std::env::var_os("KOON_LABWC_CONFIG_DIR")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| config_home().join("koon/labwc"))
}

/// The session environment file labwc reads at start-up and on reconfigure.
pub fn environment_path() -> PathBuf {
    labwc_config_dir().join("environment")
}

/// Flag file: present = don't show `koon-welcome` at login.
pub fn welcome_flag() -> PathBuf {
    config_home().join("koon/welcome-shown")
}

/// Whether `koon-welcome` should open at the next login.
pub fn welcome_at_startup() -> bool {
    !welcome_flag().exists()
}

/// Create or remove the welcome flag.
pub async fn set_welcome_at_startup(show: bool) -> Result<(), String> {
    blocking(move || {
        let flag = welcome_flag();
        if show {
            match std::fs::remove_file(&flag) {
                Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            }
        } else {
            if let Some(dir) = flag.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::write(&flag, "")
        }
    })
    .await
}

/// Active `KEY=value` assignments of the environment file.
pub async fn read_environment() -> HashMap<String, String> {
    blocking(|| match std::fs::read_to_string(environment_path()) {
        Ok(content) => Ok(parse_environment(&content)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(HashMap::new()),
        Err(e) => Err(e),
    })
    .await
    .unwrap_or_default()
}

/// Set `vars` in the environment file (creating it if needed) and return
/// its path.
pub async fn write_environment(vars: Vec<(String, String)>) -> Result<PathBuf, String> {
    blocking(move || {
        let path = environment_path();
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
            Err(e) => return Err(e),
        };
        let vars: Vec<(&str, &str)> = vars.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        std::fs::write(&path, set_vars(&content, &vars))?;
        Ok(path)
    })
    .await
}

/// Ask the running labwc to reload its configuration, which re-applies
/// `XKB_DEFAULT_*` from the environment file.
pub fn reconfigure_labwc() -> io::Result<()> {
    crate::launch::spawn_shell("labwc --reconfigure", None)
}

async fn blocking<T, F>(f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> io::Result<T> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| e.to_string())
}

/// Active (uncommented) assignments; later lines win, as in labwc.
pub fn parse_environment(content: &str) -> HashMap<String, String> {
    content
        .lines()
        .filter_map(assignment)
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}

fn assignment(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with('#') {
        return None;
    }
    let (key, value) = line.split_once('=')?;
    let key = key.trim();
    (!key.is_empty() && !key.contains(char::is_whitespace)).then(|| (key, value.trim()))
}

/// A commented-out assignment of `key` (`# KEY=…`), as shipped in the
/// default environment file.
fn is_commented(line: &str, key: &str) -> bool {
    line.trim()
        .strip_prefix('#')
        .and_then(|rest| assignment(rest.trim_start()))
        .is_some_and(|(k, _)| k == key)
}

/// Return `content` with every key of `vars` set. The first active line of a
/// key is replaced and later duplicates dropped; otherwise the first
/// commented example (`# KEY=…`) is replaced; otherwise the line is
/// appended. Everything else is kept verbatim.
pub fn set_vars(content: &str, vars: &[(&str, &str)]) -> String {
    let mut lines: Vec<Option<String>> = content.lines().map(|l| Some(l.to_string())).collect();
    for (key, value) in vars {
        let new_line = format!("{key}={value}");
        let active: Vec<usize> = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| {
                l.as_deref()
                    .and_then(assignment)
                    .is_some_and(|(k, _)| k == *key)
            })
            .map(|(i, _)| i)
            .collect();
        if let Some((first, rest)) = active.split_first() {
            lines[*first] = Some(new_line);
            for i in rest {
                lines[*i] = None;
            }
        } else if let Some(i) = lines
            .iter()
            .position(|l| l.as_deref().is_some_and(|l| is_commented(l, key)))
        {
            lines[i] = Some(new_line);
        } else {
            lines.push(Some(new_line));
        }
    }
    let mut out: String = lines.into_iter().flatten().collect::<Vec<_>>().join("\n");
    out.push('\n');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = "# Kōon\nXDG_CURRENT_DESKTOP=Koon\n\n# Keyboard layout\n# XKB_DEFAULT_LAYOUT=tr\n# XKB_DEFAULT_OPTIONS=caps:escape\n";

    #[test]
    fn parses_active_assignments_only() {
        let env = parse_environment(SAMPLE);
        assert_eq!(
            env.get("XDG_CURRENT_DESKTOP").map(String::as_str),
            Some("Koon")
        );
        assert!(!env.contains_key(XKB_LAYOUT));
    }

    #[test]
    fn replaces_commented_example() {
        let out = set_vars(SAMPLE, &[(XKB_LAYOUT, "us")]);
        assert!(out.contains("\nXKB_DEFAULT_LAYOUT=us\n"));
        assert!(!out.contains("# XKB_DEFAULT_LAYOUT=tr"));
        assert!(out.contains("# XKB_DEFAULT_OPTIONS=caps:escape"));
    }

    #[test]
    fn replaces_active_line_and_drops_duplicates() {
        let out = set_vars("LANG=C\nA=1\nLANG=de_DE.UTF-8\n", &[(LANG, "tr_TR.UTF-8")]);
        assert_eq!(out, "LANG=tr_TR.UTF-8\nA=1\n");
    }

    #[test]
    fn appends_missing_keys() {
        assert_eq!(set_vars("", &[(LANG, "en_US.UTF-8")]), "LANG=en_US.UTF-8\n");
        assert_eq!(set_vars("A=1", &[(LANG, "x")]), "A=1\nLANG=x\n");
    }
}
