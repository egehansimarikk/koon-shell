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

/// Cheap fingerprint of the application directories (modification times of
/// every directory below them). It changes when a `.desktop` file is added
/// or removed, so a long-running launcher can keep its parsed entries and
/// reload only then.
pub fn apps_stamp() -> u64 {
    fn walk(dir: &Path, acc: &mut u64) {
        let Ok(meta) = std::fs::metadata(dir) else {
            return;
        };
        let nanos = meta
            .modified()
            .ok()
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos() as u64);
        *acc = acc.rotate_left(7) ^ nanos ^ 0x9e37_79b9;
        if let Ok(read) = std::fs::read_dir(dir) {
            for item in read.flatten() {
                if item.file_type().is_ok_and(|t| t.is_dir()) {
                    walk(&item.path(), acc);
                }
            }
        }
    }
    let mut acc = 0u64;
    for dir in application_dirs() {
        walk(&dir, &mut acc);
    }
    acc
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
    search_ranked(entries, query, |_| 0.0)
}

/// Like [`search`], with a per-entry `boost` (e.g. launch frecency) added to
/// the match score. With an empty query, entries are ordered by boost and
/// then alphabetically, so frequently used apps come first.
pub fn search_ranked(
    entries: &[DesktopEntry],
    query: &str,
    boost: impl Fn(usize) -> f64,
) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    let mut scored: Vec<(f64, usize)> = if q.is_empty() {
        (0..entries.len()).map(|i| (boost(i), i)).collect()
    } else {
        entries
            .iter()
            .enumerate()
            .filter_map(|(i, e)| score(e, &q).map(|s| (f64::from(s) + boost_points(boost(i)), i)))
            .collect()
    };
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)));
    scored.into_iter().map(|(_, i)| i).collect()
}

/// Turn a raw boost (frecency) into match points: logarithmic and capped at
/// 120, so a much-used app can overtake the next tier (e.g. a word-start
/// match beats a rarely used prefix match) but never an exact name match.
fn boost_points(boost: f64) -> f64 {
    if boost <= 0.0 {
        0.0
    } else {
        (boost.ln_1p() * 30.0).min(120.0)
    }
}

/// Match quality of `entry` for the lower-cased query `q`, or `None`.
/// Name, GenericName, Keywords, the desktop ID / binary and Comment are
/// searched, in that order of weight; a fuzzy subsequence match on the name
/// or generic name is the last resort (`"ffx"` → Firefox).
pub fn score(entry: &DesktopEntry, q: &str) -> Option<u32> {
    let name = entry.name.to_lowercase();
    let word_prefix = |s: &str| {
        s.split(|c: char| !c.is_alphanumeric())
            .any(|w| w.starts_with(q))
    };
    let mut best: Option<u32> = None;
    let mut consider = |v: u32| best = Some(best.map_or(v, |b| b.max(v)));

    if name == q {
        return Some(1200);
    }
    if name.starts_with(q) {
        consider(900);
    } else if word_prefix(&name) {
        consider(800);
    } else if name.contains(q) {
        consider(650);
    }

    if let Some(generic) = entry.generic_name.as_deref().map(str::to_lowercase) {
        if word_prefix(&generic) {
            consider(560);
        } else if generic.contains(q) {
            consider(460);
        }
        if let Some(f) = fuzzy_score(&generic, q) {
            consider(60 + f / 2);
        }
    }

    for keyword in entry.keywords.iter().map(|k| k.to_lowercase()) {
        if keyword == q {
            consider(540);
        } else if keyword.starts_with(q) {
            consider(500);
        } else if keyword.contains(q) {
            consider(380);
        }
    }

    if entry.stem().to_lowercase().contains(q) || entry.exec.to_lowercase().contains(q) {
        consider(300);
    }

    if let Some(comment) = entry.comment.as_deref().map(str::to_lowercase) {
        if word_prefix(&comment) {
            consider(240);
        } else if comment.contains(q) {
            consider(180);
        }
    }

    if let Some(f) = fuzzy_score(&name, q) {
        consider(100 + f);
    }
    best
}

/// Fuzzy subsequence score in `0..=99`: every character of `q` must appear
/// in `hay` in order. Consecutive runs and matches at word starts score
/// higher, gaps lower.
pub fn fuzzy_score(hay: &str, q: &str) -> Option<u32> {
    if q.is_empty() {
        return Some(0);
    }
    let hay: Vec<char> = hay.chars().collect();
    let mut points: i32 = 0;
    let mut pos = 0usize;
    let mut prev: Option<usize> = None;
    for qc in q.chars() {
        let found = (pos..hay.len()).find(|&i| hay[i] == qc)?;
        let word_start = found == 0 || !hay[found - 1].is_alphanumeric();
        points += 4;
        if word_start {
            points += 6;
        }
        match prev {
            Some(p) if found == p + 1 => points += 5,
            Some(p) => points -= ((found - p - 1) as i32).min(6),
            None => points -= (found as i32).min(6),
        }
        prev = Some(found);
        pos = found + 1;
    }
    // Normalise by the best possible score for this query length.
    let max = 15 * q.chars().count() as i32;
    Some(((points.max(0) * 99) / max.max(1)).clamp(0, 99) as u32)
}

impl DesktopEntry {
    /// Does the entry list any of `categories` (freedesktop main or
    /// additional categories, e.g. `"Network"`, `"Development"`)?
    pub fn has_category(&self, categories: &[&str]) -> bool {
        self.categories
            .iter()
            .any(|c| categories.iter().any(|w| c.eq_ignore_ascii_case(w)))
    }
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

    #[test]
    fn searches_generic_name_keywords_and_comment() {
        let mut e = entry(&[]);
        e.comment = Some("Browse the World Wide Web".into());
        let entries = vec![e];
        assert_eq!(search(&entries, "browser"), vec![0]); // GenericName
        assert_eq!(search(&entries, "internet"), vec![0]); // Keywords
        assert_eq!(search(&entries, "world"), vec![0]); // Comment
        assert!(search(&entries, "zzz").is_empty());
    }

    #[test]
    fn frecency_boost_reorders_ties_and_empty_query() {
        let mut a = entry(&[]);
        a.name = "Firefox Nightly".into();
        a.id = "nightly.desktop".into();
        let b = entry(&[]);
        let entries = vec![a, b];
        // Without boost the exact name wins over the prefix match.
        assert_eq!(search(&entries, "firefox"), vec![1, 0]);
        // Empty query: most used first.
        assert_eq!(search_ranked(&entries, "", |i| [5.0, 0.0][i]), vec![0, 1]);
        // A boost never lifts a fuzzy match over an exact one.
        assert_eq!(
            search_ranked(&entries, "firefox", |i| [99.0, 0.0][i]),
            vec![1, 0]
        );
    }

    #[test]
    fn fuzzy_prefers_word_starts_and_runs() {
        let tight = fuzzy_score("visual studio code", "vsc").unwrap();
        let loose = fuzzy_score("devices and settings", "vsc").unwrap_or(0);
        assert!(tight > loose, "{tight} vs {loose}");
        assert!(fuzzy_score("firefox", "xyz").is_none());
    }

    #[test]
    fn category_membership() {
        let mut e = entry(&[]);
        e.categories = vec!["Network".into(), "WebBrowser".into()];
        assert!(e.has_category(&["webbrowser"]));
        assert!(!e.has_category(&["Development"]));
    }
}
