//! First-run setup shared by `koon-welcome` and the session script.
//!
//! * The labwc session environment file (`<labwc config>/environment`,
//!   `KEY=value` lines) holds the system language (`LANG`) and keyboard
//!   layout (`XKB_DEFAULT_LAYOUT`). [`read_environment`] / [`write_environment`]
//!   edit it in place, keeping comments and unrelated lines.
//! * `~/.config/koon/welcome-shown` ([`welcome_flag`]) stops
//!   `start-koon-desktop` from opening the welcome window at login.
//! * `koon-settings` also sets the wallpaper (`KOON_WALLPAPER` in the
//!   environment file + a fresh `swaybg`, [`set_wallpaper`]) and the
//!   pointer options in labwc's `rc.xml` ([`set_libinput`]).
//!
//! The labwc config directory is `$KOON_LABWC_CONFIG_DIR` (exported by
//! `start-koon-desktop`, so a source-checkout test session edits its own
//! throwaway copy), else `~/.config/koon/labwc`.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use crate::config::config_home;

pub const LANG: &str = "LANG";
pub const XKB_LAYOUT: &str = "XKB_DEFAULT_LAYOUT";
/// Desktop wallpaper read by labwc's `autostart` (swaybg) and the lock
/// screen.
pub const WALLPAPER: &str = "KOON_WALLPAPER";

/// Folders searched for wallpapers (plus `~/.local/share/wallpapers`).
const WALLPAPER_DIRS: [&str; 2] = ["/usr/share/backgrounds", "/usr/share/wallpapers"];
/// Most wallpapers listed (thumbnails are decoded for each).
const WALLPAPER_LIMIT: usize = 60;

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

/// The labwc `rc.xml` of the running Kōon session.
pub fn rc_xml_path() -> PathBuf {
    labwc_config_dir().join("rc.xml")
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
/// labwc's `autostart` at the next login and by the lock screen) and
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

/// Pointer settings of `rc.xml`: natural scrolling and pointer speed.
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

/// The pointer settings in the active `rc.xml` (defaults without one).
pub async fn read_libinput() -> Libinput {
    blocking(|| match std::fs::read_to_string(rc_xml_path()) {
        Ok(xml) => Ok(parse_libinput(&xml)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Libinput::default()),
        Err(e) => Err(e),
    })
    .await
    .unwrap_or_default()
}

/// Write the pointer settings into `rc.xml` and reconfigure labwc.
pub async fn set_libinput(settings: Libinput) -> Result<(), String> {
    blocking(move || {
        let path = rc_xml_path();
        let xml = std::fs::read_to_string(&path)?;
        std::fs::write(&path, patch_libinput(&xml, settings))
    })
    .await?;
    reconfigure_labwc().map_err(|e| e.to_string())
}

/// Read the settings: speed from the `default` device block, natural
/// scrolling from it (else from any device block).
pub fn parse_libinput(xml: &str) -> Libinput {
    let Some(section) = element(xml, "libinput") else {
        return Libinput::default();
    };
    let default = default_device(section).map(|(start, end)| &section[start..end]);
    let natural_scroll = default
        .and_then(|d| element(d, "naturalScroll"))
        .or_else(|| element(section, "naturalScroll"))
        .is_some_and(|v| v.trim() == "yes");
    let pointer_speed = default
        .and_then(|d| element(d, "pointerSpeed"))
        .and_then(|v| v.trim().parse::<f32>().ok())
        .unwrap_or(0.0)
        .clamp(-1.0, 1.0);
    Libinput {
        natural_scroll,
        pointer_speed,
    }
}

/// Return `xml` with a `<device category="default">` block holding the
/// settings (replacing an existing one), and every other device block's
/// `<naturalScroll>` set the same way so the switch affects touchpads too.
/// Creates `<libinput>` if missing. Everything else stays verbatim.
pub fn patch_libinput(xml: &str, settings: Libinput) -> String {
    let natural = if settings.natural_scroll { "yes" } else { "no" };
    let block = format!(
        "<device category=\"default\">\n      <naturalScroll>{natural}</naturalScroll>\n      \
         <pointerSpeed>{:.2}</pointerSpeed>\n    </device>",
        settings.pointer_speed.clamp(-1.0, 1.0)
    );
    let Some((open, close)) = element_span(xml, "libinput") else {
        let section = format!("  <libinput>\n    {block}\n  </libinput>\n\n");
        return match xml.rfind("</labwc_config>") {
            Some(i) => format!("{}{section}{}", &xml[..i], &xml[i..]),
            None => format!("{xml}{section}"),
        };
    };
    let inner = &xml[open..close];
    let mut new_inner = match default_device(inner) {
        Some((start, end)) => format!("{}{block}{}", &inner[..start], &inner[end..]),
        None => format!("\n    {block}{inner}"),
    };
    new_inner = replace_all_elements(&new_inner, "naturalScroll", natural);
    format!("{}{new_inner}{}", &xml[..open], &xml[close..])
}

/// Text between `<tag…>` and `</tag>` (first occurrence).
fn element<'a>(xml: &'a str, tag: &str) -> Option<&'a str> {
    element_span(xml, tag).map(|(a, b)| &xml[a..b])
}

/// Byte range of the content of the first `<tag…>…</tag>`.
fn element_span(xml: &str, tag: &str) -> Option<(usize, usize)> {
    let open = format!("<{tag}");
    let mut from = 0;
    while let Some(i) = xml[from..].find(&open) {
        let start = from + i;
        let after = xml[start + open.len()..].chars().next()?;
        if after == '>' || after.is_whitespace() {
            let content = start + xml[start..].find('>')? + 1;
            let end = content + xml[content..].find(&format!("</{tag}>"))?;
            return Some((content, end));
        }
        from = start + open.len();
    }
    None
}

/// Byte range of the whole `<device category="default">…</device>` block.
fn default_device(xml: &str) -> Option<(usize, usize)> {
    let start = xml
        .find("<device category=\"default\">")
        .or_else(|| xml.find("<device category='default'>"))?;
    let end = start + xml[start..].find("</device>")? + "</device>".len();
    Some((start, end))
}

/// Set the text of every `<tag>…</tag>` to `value`.
fn replace_all_elements(xml: &str, tag: &str, value: &str) -> String {
    let (open, close) = (format!("<{tag}>"), format!("</{tag}>"));
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(i) = rest.find(&open) {
        let content = i + open.len();
        let Some(j) = rest[content..].find(&close) else {
            break;
        };
        out.push_str(&rest[..content]);
        out.push_str(value);
        rest = &rest[content + j..];
    }
    out.push_str(rest);
    out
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

    const RC: &str = "<labwc_config>\n  <libinput>\n    <device category=\"touchpad\">\n      \
                      <naturalScroll>yes</naturalScroll>\n      <tap>yes</tap>\n    </device>\n  \
                      </libinput>\n\n</labwc_config>\n";

    #[test]
    fn libinput_patch_adds_default_block() {
        let out = patch_libinput(
            RC,
            Libinput {
                natural_scroll: false,
                pointer_speed: 0.4,
            },
        );
        assert!(out.contains("<device category=\"default\">"));
        assert!(out.contains("<pointerSpeed>0.40</pointerSpeed>"));
        // The touchpad block follows the switch and keeps its other options.
        assert!(!out.contains("<naturalScroll>yes</naturalScroll>"));
        assert!(out.contains("<tap>yes</tap>"));
        assert_eq!(
            parse_libinput(&out),
            Libinput {
                natural_scroll: false,
                pointer_speed: 0.4
            }
        );
        // Patching again replaces the block instead of adding another.
        let again = patch_libinput(
            &out,
            Libinput {
                natural_scroll: true,
                pointer_speed: -1.5,
            },
        );
        assert_eq!(again.matches("category=\"default\"").count(), 1);
        assert_eq!(
            parse_libinput(&again),
            Libinput {
                natural_scroll: true,
                pointer_speed: -1.0
            }
        );
    }

    #[test]
    fn libinput_patch_creates_section() {
        let out = patch_libinput("<labwc_config>\n</labwc_config>\n", Libinput::default());
        assert!(out.contains("<libinput>"));
        assert!(out.trim_end().ends_with("</labwc_config>"));
        assert_eq!(parse_libinput(&out), Libinput::default());
        assert!(parse_libinput(RC).natural_scroll);
    }

    #[test]
    fn appends_missing_keys() {
        assert_eq!(set_vars("", &[(LANG, "en_US.UTF-8")]), "LANG=en_US.UTF-8\n");
        assert_eq!(set_vars("A=1", &[(LANG, "x")]), "A=1\nLANG=x\n");
    }
}
