//! First-run setup shared by `koon-welcome` and the session script.
//!
//! * The session environment file (`<wayfire config>/environment`,
//!   `KEY=value` lines read by `start-koon-desktop` at login) holds the
//!   system language (`LANG`) and keyboard layout (`XKB_DEFAULT_LAYOUT`).
//!   [`read_environment`] / [`write_environment`] edit it in place, keeping
//!   comments and unrelated lines; the keyboard layout and options are
//!   mirrored into `wayfire.ini` (`[input] xkb_layout` / `xkb_options`),
//!   which Wayfire applies at once.
//! * `~/.config/koon/welcome-shown` ([`welcome_flag`]) stops
//!   `start-koon-desktop` from opening the welcome window at login.
//! * `koon-settings` also sets the wallpaper (`KOON_WALLPAPER` in the
//!   environment file + a fresh `swaybg`, [`set_wallpaper`]) and the
//!   pointer options in `wayfire.ini`'s `[input]` ([`set_libinput`]).
//!
//! The files live in [`crate::wayfire::config_dir`].

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::config_home;
use crate::wayfire;

pub const LANG: &str = "LANG";
pub const XKB_LAYOUT: &str = "XKB_DEFAULT_LAYOUT";
/// Keyboard options (`caps:escape`, …), mirrored like [`XKB_LAYOUT`].
pub const XKB_OPTIONS: &str = "XKB_DEFAULT_OPTIONS";
/// Desktop wallpaper read by the session's `autostart` (swaybg) and the
/// lock screen.
pub const WALLPAPER: &str = "KOON_WALLPAPER";

/// Folders searched for wallpapers (plus `~/.local/share/wallpapers`).
const WALLPAPER_DIRS: [&str; 2] = ["/usr/share/backgrounds", "/usr/share/wallpapers"];
/// Most wallpapers listed (thumbnails are decoded for each).
const WALLPAPER_LIMIT: usize = 60;

/// The session environment file `start-koon-desktop` reads at login.
pub fn environment_path() -> PathBuf {
    wayfire::config_dir().join("environment")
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
/// its path. A keyboard layout or options among them also go to
/// `wayfire.ini`, so the running session switches at once.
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
        let input: Vec<(&str, &str, &str)> = vars
            .iter()
            .filter_map(|(k, v)| match *k {
                XKB_LAYOUT => Some(("input", "xkb_layout", *v)),
                XKB_OPTIONS => Some(("input", "xkb_options", *v)),
                _ => None,
            })
            .collect();
        if !input.is_empty() {
            wayfire::update(&input)?;
        }
        Ok(path)
    })
    .await
}

/// Images (PNG/JPEG) under `/usr/share/backgrounds`, `/usr/share/wallpapers`
/// and `~/.local/share/wallpapers`, up to three folders deep, sorted by
/// file name.
pub async fn list_wallpapers() -> Vec<PathBuf> {
    blocking(|| {
        let mut dirs: Vec<PathBuf> = WALLPAPER_DIRS.iter().map(PathBuf::from).collect();
        if let Some(home) = std::env::var_os("HOME") {
            dirs.push(PathBuf::from(home).join(".local/share/wallpapers"));
        }
        let mut found = Vec::new();
        for dir in dirs {
            collect_images(&dir, 3, &mut found);
        }
        found.sort_by_key(|p| p.file_name().map(|n| n.to_ascii_lowercase()));
        found.dedup();
        found.truncate(WALLPAPER_LIMIT);
        Ok(found)
    })
    .await
    .unwrap_or_default()
}

fn collect_images(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_images(&path, depth - 1, out);
            }
        } else if is_image(&path) {
            out.push(path);
        }
    }
}

/// PNG or JPEG by extension (the codecs `image` is built with).
pub fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| matches!(e.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg"))
}

/// Make `path` the desktop wallpaper: save it as `KOON_WALLPAPER` (read by
/// the session's `autostart` at the next login and by the lock screen) and
/// restart `swaybg` with it now.
pub async fn set_wallpaper(path: PathBuf) -> Result<(), String> {
    if !path.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    let value = path.to_string_lossy().into_owned();
    write_environment(vec![(WALLPAPER.into(), value.clone())]).await?;
    if crate::launch::find_in_path("swaybg").is_none() {
        return Err("swaybg is not installed".into());
    }
    // Only our own swaybg; the new one starts once the old one is gone.
    let cmd = format!(
        "pkill -x -u \"$(id -u)\" swaybg; swaybg -m fill -i {}",
        crate::launch::shell_quote(&value)
    );
    crate::launch::spawn_shell(&cmd, None).map_err(|e| e.to_string())
}

/// Pointer settings of `wayfire.ini`'s `[input]`: natural scrolling and
/// pointer speed.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Libinput {
    pub natural_scroll: bool,
    /// `-1.0` (slow) … `1.0` (fast).
    pub pointer_speed: f32,
}

impl Default for Libinput {
    fn default() -> Self {
        Self {
            natural_scroll: false,
            pointer_speed: 0.0,
        }
    }
}

/// The pointer settings in the active `wayfire.ini` (defaults without one).
pub async fn read_libinput() -> Libinput {
    blocking(|| match std::fs::read_to_string(wayfire::ini_path()) {
        Ok(ini) => Ok(parse_libinput(&ini)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Libinput::default()),
        Err(e) => Err(e),
    })
    .await
    .unwrap_or_default()
}

/// Write the pointer settings into `wayfire.ini` (Wayfire applies them at
/// once).
pub async fn set_libinput(settings: Libinput) -> Result<(), String> {
    blocking(move || {
        let edits = libinput_edits(settings);
        let edits: Vec<(&str, &str, &str)> =
            edits.iter().map(|(s, k, v)| (*s, *k, v.as_str())).collect();
        wayfire::update(&edits)
    })
    .await
}

/// Read the settings: the mouse values (`mouse_natural_scroll`,
/// `mouse_cursor_speed`).
pub fn parse_libinput(ini: &str) -> Libinput {
    let natural_scroll =
        wayfire::get(ini, "input", "mouse_natural_scroll").is_some_and(|v| is_true(&v));
    let pointer_speed = wayfire::get(ini, "input", "mouse_cursor_speed")
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0);
    Libinput {
        natural_scroll,
        pointer_speed,
    }
}

/// The `[input]` options for `settings`: mice and touchpads alike, so the
/// switch and the slider affect both.
pub fn libinput_edits(settings: Libinput) -> Vec<(&'static str, &'static str, String)> {
    let natural = settings.natural_scroll.to_string();
    let speed = format!("{:.2}", settings.pointer_speed.clamp(-1.0, 1.0));
    vec![
        ("input", "mouse_natural_scroll", natural.clone()),
        ("input", "natural_scroll", natural),
        ("input", "mouse_cursor_speed", speed.clone()),
        ("input", "touchpad_cursor_speed", speed),
    ]
}

fn is_true(v: &str) -> bool {
    matches!(
        v.trim().to_ascii_lowercase().as_str(),
        "true" | "1" | "yes" | "on"
    )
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

/// Active (uncommented) assignments; later lines win, as in the session script.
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
    fn libinput_round_trip() {
        let ini = "[input]\nxkb_layout = us\nmouse_cursor_speed = 0.000000\n";
        assert_eq!(parse_libinput(ini), Libinput::default());
        let settings = Libinput {
            natural_scroll: true,
            pointer_speed: 0.4,
        };
        let out = libinput_edits(settings)
            .iter()
            .fold(ini.to_string(), |ini, (s, k, v)| {
                wayfire::set(&ini, s, k, v)
            });
        assert!(out.contains("mouse_cursor_speed = 0.40\n"));
        assert!(out.contains("touchpad_cursor_speed = 0.40\n"));
        assert!(out.contains("natural_scroll = true\n"));
        assert!(out.starts_with("[input]\nxkb_layout = us\n"));
        assert_eq!(
            parse_libinput(&out),
            Libinput {
                natural_scroll: true,
                pointer_speed: 0.4
            }
        );
    }

    #[test]
    fn appends_missing_keys() {
        assert_eq!(set_vars("", &[(LANG, "en_US.UTF-8")]), "LANG=en_US.UTF-8\n");
        assert_eq!(set_vars("A=1", &[(LANG, "x")]), "A=1\nLANG=x\n");
    }
}
