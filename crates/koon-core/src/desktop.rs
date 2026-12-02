//! Freedesktop `.desktop` entry discovery, parsing and search.
//!
//! Only the subset of the Desktop Entry Specification the shell needs is
//! implemented: the `[Desktop Entry]` group, localised `Name`/`GenericName`/
//! `Comment`/`Keywords`, and the visibility keys.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// A launchable application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopEntry {
    /// Desktop file ID, e.g. `org.gnome.Nautilus.desktop`.
    pub id: String,
    pub path: PathBuf,
    pub name: String,
    pub generic_name: Option<String>,
    pub comment: Option<String>,
    pub exec: String,
    pub icon: Option<String>,
    pub terminal: bool,
    pub keywords: Vec<String>,
    pub categories: Vec<String>,
    pub startup_wm_class: Option<String>,
    /// Working directory (`Path=` key).
    pub working_dir: Option<PathBuf>,
}

impl DesktopEntry {
    /// The ID without the `.desktop` suffix.
    pub fn stem(&self) -> &str {
        self.id.strip_suffix(".desktop").unwrap_or(&self.id)
    }

    /// Does a Wayland `app_id` belong to this entry?
    pub fn matches_app_id(&self, app_id: &str) -> bool {
        if app_id.is_empty() {
            return false;
        }
        let stem = self.stem();
        let eq = |a: &str| a.eq_ignore_ascii_case(app_id);
        eq(stem)
            || self.startup_wm_class.as_deref().is_some_and(eq)
            // `org.mozilla.firefox` vs `firefox`
            || stem.rsplit('.').next().is_some_and(eq)
            || app_id.rsplit('.').next().is_some_and(|tail| tail.eq_ignore_ascii_case(stem))
            || self
                .exec
                .split_whitespace()
                .next()
                .and_then(|bin| Path::new(bin).file_name())
                .and_then(|b| b.to_str())
                .is_some_and(eq)
    }
}

/// `$XDG_DATA_HOME` (default `~/.local/share`).
pub fn data_home() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".local/share")
        })
}

/// `$XDG_DATA_DIRS` (default `/usr/local/share:/usr/share`).
pub fn data_dirs() -> Vec<PathBuf> {
    let raw = std::env::var("XDG_DATA_DIRS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "/usr/local/share:/usr/share".into());
    let mut dirs: Vec<PathBuf> = raw
        .split(':')
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .collect();
    // Flatpak exports are often missing from XDG_DATA_DIRS in bare sessions.
    let flatpak = PathBuf::from("/var/lib/flatpak/exports/share");
    if !dirs.contains(&flatpak) {
        dirs.push(flatpak);
    }
    dirs
}

/// Application directories in priority order (user first).
pub fn application_dirs() -> Vec<PathBuf> {
    let mut dirs = vec![data_home().join("applications")];
    dirs.extend(data_dirs().into_iter().map(|d| d.join("applications")));
    dirs
}

/// Locale candidates for localised keys, most specific first
/// (`tr_TR.UTF-8` → `["tr_TR", "tr"]`).
pub(crate) fn locale_candidates() -> Vec<String> {
    let raw = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_default();
    let base = raw.split(['.', '@']).next().unwrap_or("");
    let mut out = Vec::new();
    if !base.is_empty() && base != "C" && base != "POSIX" {
        out.push(base.to_string());
        if let Some((lang, _)) = base.split_once('_') {
            out.push(lang.to_string());
        }
    }
    out
}

/// Load all visible applications, de-duplicated by desktop ID and sorted by
/// name.
pub fn load_all() -> Vec<DesktopEntry> {
    let locales = locale_candidates();
    let mut seen: HashMap<String, ()> = HashMap::new();
    let mut entries = Vec::new();
    for dir in application_dirs() {
        collect_dir(&dir, &dir, &locales, &mut seen, &mut entries);
    }
    entries.sort_by_key(|e| e.name.to_lowercase());
    entries
}

fn collect_dir(
    root: &Path,
    dir: &Path,
    locales: &[String],
    seen: &mut HashMap<String, ()>,
    out: &mut Vec<DesktopEntry>,
) {
    let Ok(read) = std::fs::read_dir(dir) else {
        return;
    };
    for item in read.flatten() {
        let path = item.path();
        if path.is_dir() {
            collect_dir(root, &path, locales, seen, out);
            continue;
        }
        if path.extension().is_none_or(|e| e != "desktop") {
            continue;
        }
        // Desktop file ID: path relative to the applications dir, `/` → `-`.
        let id = path
            .strip_prefix(root)
            .unwrap_or(&path)
            .to_string_lossy()
            .replace('/', "-");
        if seen.contains_key(&id) {
            continue; // shadowed by a higher-priority directory
        }
        seen.insert(id.clone(), ());
        let Ok(content) = std::fs::read_to_string(&path) else {
            continue;
        };
        if let Some(entry) = parse(&id, &path, &content, locales) {
            out.push(entry);
        }
    }
}

/// Parse a desktop file. Returns `None` for hidden, non-application or
/// otherwise unlaunchable entries.
pub fn parse(id: &str, path: &Path, content: &str, locales: &[String]) -> Option<DesktopEntry> {
    let keys = main_group(content);
    let get = |k: &str| keys.get(k).map(String::as_str);
    let localized = |k: &str| -> Option<String> {
        locales
            .iter()
            .find_map(|l| get(&format!("{k}[{l}]")))
            .or_else(|| get(k))
            .map(unescape)
    };
    let truthy = |k: &str| get(k).is_some_and(|v| v.eq_ignore_ascii_case("true"));
    let list = |v: Option<String>| -> Vec<String> {
        v.map(|s| {
            s.split(';')
                .filter(|x| !x.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
    };

    if get("Type") != Some("Application") || truthy("NoDisplay") || truthy("Hidden") {
        return None;
    }
    // Respect OnlyShowIn / NotShowIn for our desktop name.
    let desktops: Vec<String> = std::env::var("XDG_CURRENT_DESKTOP")
        .unwrap_or_else(|_| "Koon".into())
        .split(':')
        .map(str::to_string)
        .collect();
    let shown_in = |list: &str| list.split(';').any(|d| desktops.iter().any(|x| x == d));
    if get("OnlyShowIn").is_some_and(|l| !shown_in(l))
        || get("NotShowIn").is_some_and(shown_in)
        || get("TryExec").is_some_and(|b| !binary_exists(b))
    {
        return None;
    }

    Some(DesktopEntry {
        id: id.to_string(),
        path: path.to_path_buf(),
        name: localized("Name")?,
        generic_name: localized("GenericName"),
        comment: localized("Comment"),
        exec: get("Exec")?.to_string(),
        icon: get("Icon").filter(|s| !s.is_empty()).map(str::to_string),
        terminal: truthy("Terminal"),
        keywords: list(localized("Keywords")),
        categories: list(get("Categories").map(str::to_string)),
        startup_wm_class: get("StartupWMClass").map(str::to_string),
        working_dir: get("Path").filter(|s| !s.is_empty()).map(PathBuf::from),
    })
}

/// Key/value pairs of the `[Desktop Entry]` group (first occurrence wins).
pub(crate) fn main_group(content: &str) -> HashMap<String, String> {
    let mut in_main = false;
    let mut keys = HashMap::new();
    for line in content.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            in_main = line == "[Desktop Entry]";
            continue;
        }
        if !in_main {
            continue;
        }
        if let Some((k, v)) = line.split_once('=') {
            keys.entry(k.trim().to_string())
                .or_insert_with(|| v.trim().to_string());
        }
    }
    keys
}

fn unescape(s: &str) -> String {
    s.replace("\\s", " ")
        .replace("\\n", "\n")
        .replace("\\t", "\t")
        .replace("\\\\", "\\")
}

/// Is `bin` an absolute existing path or found on `$PATH`?
pub fn binary_exists(bin: &str) -> bool {
    let p = Path::new(bin);
    if p.is_absolute() {
        return p.exists();
    }
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| d.join(bin).is_file()))
        .unwrap_or(false)
}

/// Rank entries against `query`. Returns indices into `entries`, best first.
/// An empty query returns every entry in its original (alphabetical) order.
pub fn search(entries: &[DesktopEntry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return (0..entries.len()).collect();
    }
    let mut scored: Vec<(u32, usize)> = entries
        .iter()
        .enumerate()
        .filter_map(|(i, e)| score(e, &q).map(|s| (s, i)))
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i)| i).collect()
}

fn score(entry: &DesktopEntry, q: &str) -> Option<u32> {
    let name = entry.name.to_lowercase();
    if name == q {
        return Some(1000);
    }
    if name.starts_with(q) {
        return Some(800);
    }
    if name.split_whitespace().any(|w| w.starts_with(q)) {
        return Some(650);
    }
    if name.contains(q) {
        return Some(500);
    }
    let in_field = |v: &Option<String>| v.as_ref().is_some_and(|s| s.to_lowercase().contains(q));
    if in_field(&entry.generic_name) {
        return Some(400);
    }
    if entry
        .keywords
        .iter()
        .any(|k| k.to_lowercase().starts_with(q))
    {
        return Some(350);
    }
    if entry.stem().to_lowercase().contains(q) || entry.exec.to_lowercase().contains(q) {
        return Some(250);
    }
    if in_field(&entry.comment) {
        return Some(150);
    }
    if fuzzy_subsequence(&name, q) {
        return Some(100);
    }
    None
}

/// Every character of `q` appears in `hay` in order (`"ffx"` → `"firefox"`).
fn fuzzy_subsequence(hay: &str, q: &str) -> bool {
    let mut it = hay.chars();
    q.chars().all(|c| it.any(|h| h == c))
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIREFOX: &str = "[Desktop Entry]\nType=Application\nName=Firefox\nName[tr]=Firefox Tarayıcı\nGenericName=Web Browser\nExec=firefox %u\nIcon=firefox\nKeywords=web;internet;\nStartupWMClass=firefox\n\n[Desktop Action new-window]\nName=New Window\nExec=firefox --new-window\n";

    fn entry(locales: &[&str]) -> DesktopEntry {
        let locales: Vec<String> = locales.iter().map(|s| s.to_string()).collect();
        parse(
            "firefox.desktop",
            Path::new("/x/firefox.desktop"),
            FIREFOX,
            &locales,
        )
        .unwrap()
    }

    #[test]
    fn parses_main_group_only() {
        let e = entry(&[]);
        assert_eq!(e.name, "Firefox");
        assert_eq!(e.exec, "firefox %u");
        assert_eq!(e.keywords, vec!["web", "internet"]);
    }

    #[test]
    fn picks_localised_name() {
        assert_eq!(entry(&["tr_TR", "tr"]).name, "Firefox Tarayıcı");
    }

    #[test]
    fn hidden_entries_are_skipped() {
        let src = "[Desktop Entry]\nType=Application\nName=X\nExec=x\nNoDisplay=true\n";
        assert!(parse("x.desktop", Path::new("/x"), src, &[]).is_none());
    }

    #[test]
    fn app_id_matching() {
        let e = entry(&[]);
        assert!(e.matches_app_id("firefox"));
        assert!(e.matches_app_id("org.mozilla.firefox"));
        assert!(!e.matches_app_id("thunderbird"));
    }

    #[test]
    fn search_ranks_prefix_first() {
        let mut a = entry(&[]);
        a.name = "Files".into();
        a.id = "files.desktop".into();
        a.exec = "nautilus".into();
        let b = entry(&[]);
        let entries = vec![a, b];
        assert_eq!(search(&entries, "fire"), vec![1]);
        assert_eq!(search(&entries, "web"), vec![0, 1]);
        assert_eq!(search(&entries, "ffx"), vec![1]);
    }
}
