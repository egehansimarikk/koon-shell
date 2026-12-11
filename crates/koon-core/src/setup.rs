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
//!   environment file + a fresh `swaybg`, [`set_wallpaper`]), the pointer
//!   options in `wayfire.ini`'s `[input]` ([`set_libinput`]), the screen-off
//!   timeout in `[idle]` ([`set_idle_minutes`]) and the light or dark style
//!   of apps (`gsettings`, [`set_prefers_dark`]).
//!
//! The files live in [`crate::wayfire::config_dir`].

use std::collections::{HashMap, HashSet};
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
        // Folders may link to each other: list every picture once.
        let mut seen = HashSet::new();
        found.retain(|p| seen.insert(p.canonicalize().unwrap_or_else(|_| p.clone())));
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
    let mut images = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            if depth > 0 {
                collect_images(&path, depth - 1, out);
            }
        } else if is_image(&path) {
            images.push(path);
        }
    }
    // Plasma wallpaper packages hold one picture in many sizes
    // (`contents/images/1920x1080.png`, …) and a preview next to them: list
    // the largest landscape size only.
    let named = |p: Option<&Path>, name: &str| {
        p.and_then(Path::file_name)
            .is_some_and(|n| n.to_string_lossy().starts_with(name))
    };
    if named(Some(dir), "contents") {
        return;
    }
    if named(Some(dir), "images") && named(dir.parent(), "contents") {
        images = images
            .into_iter()
            .max_by_key(|p| image_size(p))
            .into_iter()
            .collect();
    }
    out.append(&mut images);
}

/// Sort key from a `<width>x<height>` file name: 16:9-like sizes first, then
/// by area.
fn image_size(path: &Path) -> (bool, u64) {
    path.file_stem()
        .and_then(|s| s.to_str()?.split_once('x'))
        .and_then(|(w, h)| Some((w.parse::<u64>().ok()?, h.parse::<u64>().ok()?)))
        .map_or((false, 0), |(w, h)| (w > h && w <= 2 * h, w * h))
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

/// Pointer settings of `wayfire.ini`'s `[input]`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Libinput {
    /// `-1.0` (slow) … `1.0` (fast).
    pub mouse_speed: f32,
    pub mouse_natural_scroll: bool,
    pub touchpad_speed: f32,
    pub touchpad_natural_scroll: bool,
    pub tap_to_click: bool,
}

/// Wayfire's defaults.
impl Default for Libinput {
    fn default() -> Self {
        Self {
            mouse_speed: 0.0,
            mouse_natural_scroll: false,
            touchpad_speed: 0.0,
            touchpad_natural_scroll: false,
            tap_to_click: true,
        }
    }
}

/// The `[input]` settings Kōon Settings shows.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Input {
    pub pointer: Libinput,
    /// `xkb_layout`, e.g. `tr` or `tr,us`.
    pub layout: Option<String>,
}

fn read_ini() -> io::Result<String> {
    match std::fs::read_to_string(wayfire::ini_path()) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        other => other,
    }
}

/// The input settings in the active `wayfire.ini` (defaults without one).
pub async fn read_input() -> Input {
    blocking(|| {
        let ini = read_ini()?;
        Ok(Input {
            pointer: parse_libinput(&ini),
            layout: wayfire::get(&ini, "input", "xkb_layout").filter(|l| !l.is_empty()),
        })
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

pub fn parse_libinput(ini: &str) -> Libinput {
    let default = Libinput::default();
    let flag = |key, or| wayfire::get(ini, "input", key).map_or(or, |v| is_true(&v));
    let speed = |key| {
        wayfire::get(ini, "input", key)
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(0.0)
            .clamp(-1.0, 1.0)
    };
    Libinput {
        mouse_speed: speed("mouse_cursor_speed"),
        mouse_natural_scroll: flag("mouse_natural_scroll", default.mouse_natural_scroll),
        touchpad_speed: speed("touchpad_cursor_speed"),
        touchpad_natural_scroll: flag("natural_scroll", default.touchpad_natural_scroll),
        tap_to_click: flag("tap_to_click", default.tap_to_click),
    }
}

/// The `[input]` options for `settings`.
pub fn libinput_edits(settings: Libinput) -> Vec<(&'static str, &'static str, String)> {
    let speed = |v: f32| format!("{:.2}", v.clamp(-1.0, 1.0));
    vec![
        ("input", "mouse_cursor_speed", speed(settings.mouse_speed)),
        (
            "input",
            "mouse_natural_scroll",
            settings.mouse_natural_scroll.to_string(),
        ),
        (
            "input",
            "touchpad_cursor_speed",
            speed(settings.touchpad_speed),
        ),
        (
            "input",
            "natural_scroll",
            settings.touchpad_natural_scroll.to_string(),
        ),
        ("input", "tap_to_click", settings.tap_to_click.to_string()),
    ]
}

/// Minutes of inactivity until the screens go off (`[idle] dpms_timeout`);
/// `None` = never.
pub async fn idle_minutes() -> Option<u32> {
    blocking(|| Ok(parse_idle(&read_ini()?)))
        .await
        .ok()
        .flatten()
}

fn parse_idle(ini: &str) -> Option<u32> {
    let seconds: i64 = wayfire::get(ini, "idle", "dpms_timeout")?
        .trim()
        .parse()
        .ok()?;
    // Under a minute still means "on", so it never shows as "never".
    (seconds > 0).then(|| u32::try_from(seconds / 60).unwrap_or(u32::MAX).max(1))
}

/// Set the screen-off timeout (Wayfire applies it at once).
pub async fn set_idle_minutes(minutes: Option<u32>) -> Result<(), String> {
    blocking(move || {
        let seconds = minutes.map_or(-1, |m| i64::from(m) * 60).to_string();
        wayfire::update(&[("idle", "dpms_timeout", &seconds)])
    })
    .await
}

// ---------------------------------------------------------------------------
// Light / dark apps
// ---------------------------------------------------------------------------

const GTK_SCHEMA: &str = "org.gnome.desktop.interface";

async fn gsettings(args: &[&str]) -> Result<String, String> {
    let out = tokio::process::Command::new("gsettings")
        .args(args)
        .output()
        .await
        .map_err(|e| format!("gsettings: {e}"))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout)
            .trim()
            .trim_matches('\'')
            .to_string())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Whether apps are asked to use their dark style; `None` without
/// `gsettings` or its schema.
pub async fn prefers_dark() -> Option<bool> {
    gsettings(&["get", GTK_SCHEMA, "color-scheme"])
        .await
        .ok()
        .map(|v| v == "prefer-dark")
}

/// Ask apps (GTK, Qt, browsers; live) for their dark or light style.
pub async fn set_prefers_dark(dark: bool) -> Result<(), String> {
    let scheme = if dark { "prefer-dark" } else { "prefer-light" };
    gsettings(&["set", GTK_SCHEMA, "color-scheme", scheme]).await?;
    // GTK 3 ignores color-scheme; its stock themes come in pairs.
    if let Ok(theme) = gsettings(&["get", GTK_SCHEMA, "gtk-theme"]).await
        && let Some(other) = theme_variant(&theme, dark)
    {
        gsettings(&["set", GTK_SCHEMA, "gtk-theme", &other]).await?;
    }
    Ok(())
}

/// The dark or light sibling of a GTK 3 theme that is known to have one.
fn theme_variant(theme: &str, dark: bool) -> Option<String> {
    let base = theme.strip_suffix("-dark").unwrap_or(theme);
    if !matches!(base, "Adwaita" | "adw-gtk3") {
        return None;
    }
    let wanted = if dark {
        format!("{base}-dark")
    } else {
        base.to_string()
    };
    (wanted != theme).then_some(wanted)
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
            mouse_speed: 0.4,
            mouse_natural_scroll: true,
            touchpad_speed: -0.2,
            touchpad_natural_scroll: true,
            tap_to_click: false,
        };
        let out = libinput_edits(settings)
            .iter()
            .fold(ini.to_string(), |ini, (s, k, v)| {
                wayfire::set(&ini, s, k, v)
            });
        assert!(out.contains("mouse_cursor_speed = 0.40\n"));
        assert!(out.contains("touchpad_cursor_speed = -0.20\n"));
        assert!(out.contains("\nnatural_scroll = true\n"));
        assert!(out.contains("tap_to_click = false\n"));
        assert!(out.starts_with("[input]\nxkb_layout = us\n"));
        assert_eq!(parse_libinput(&out), settings);
    }

    #[test]
    fn idle_timeout() {
        assert_eq!(parse_idle("[idle]\ndpms_timeout = 900\n"), Some(15));
        assert_eq!(parse_idle("[idle]\ndpms_timeout = 20\n"), Some(1));
        assert_eq!(parse_idle("[idle]\ndpms_timeout = -1\n"), None);
        assert_eq!(parse_idle(""), None);
    }

    #[test]
    fn gtk_theme_pairs() {
        assert_eq!(
            theme_variant("Adwaita", true).as_deref(),
            Some("Adwaita-dark")
        );
        assert_eq!(
            theme_variant("adw-gtk3-dark", false).as_deref(),
            Some("adw-gtk3")
        );
        assert_eq!(theme_variant("Adwaita-dark", true), None);
        assert_eq!(theme_variant("Papirus", true), None);
    }

    #[test]
    fn one_image_per_plasma_wallpaper() {
        let root = std::env::temp_dir().join(format!("koon-walls-{}", std::process::id()));
        let images = root.join("Next/contents/images");
        std::fs::create_dir_all(&images).unwrap();
        for f in ["1440x2960.png", "5120x2880.png", "1920x1080.png"] {
            std::fs::write(images.join(f), "").unwrap();
        }
        std::fs::write(root.join("Next/contents/screenshot.png"), "").unwrap();
        std::fs::write(root.join("plain.jpg"), "").unwrap();
        let mut found = Vec::new();
        collect_images(&root, 3, &mut found);
        found.sort();
        assert_eq!(
            found,
            [images.join("5120x2880.png"), root.join("plain.jpg")]
        );
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn appends_missing_keys() {
        assert_eq!(set_vars("", &[(LANG, "en_US.UTF-8")]), "LANG=en_US.UTF-8\n");
        assert_eq!(set_vars("A=1", &[(LANG, "x")]), "A=1\nLANG=x\n");
    }
}
