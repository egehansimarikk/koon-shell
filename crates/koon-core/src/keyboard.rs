//! Keyboard state for password fields: Caps Lock and the active layout.
//!
//! iced's `Modifiers` has no Caps Lock flag, so the lock screen and greeter
//! combine two sources: the Caps Lock LED in sysfs (real hardware) and a
//! heuristic on typed letters ([`caps_from_typed`]) that also works in
//! nested sessions.

use std::path::Path;
use std::time::Duration;

/// State of the Caps Lock LED; `None` if the machine exposes none.
pub fn caps_lock_led() -> Option<bool> {
    let mut found = None;
    for entry in std::fs::read_dir("/sys/class/leds").ok()?.flatten() {
        if !entry.file_name().to_string_lossy().ends_with("::capslock") {
            continue;
        }
        let lit = std::fs::read_to_string(entry.path().join("brightness"))
            .ok()
            .and_then(|s| s.trim().parse::<u32>().ok())
            .is_some_and(|b| b > 0);
        found = Some(found.unwrap_or(false) || lit);
    }
    found
}

/// How long the LED takes to follow the Caps Lock key.
pub const CAPS_LED_DELAY: Duration = Duration::from_millis(60);

/// [`caps_lock_led`] after `delay`, off the calling thread.
pub async fn caps_lock(delay: Duration) -> Option<bool> {
    tokio::time::sleep(delay).await;
    tokio::task::spawn_blocking(caps_lock_led)
        .await
        .ok()
        .flatten()
}

/// Infer Caps Lock from a typed character: an uppercase letter without Shift
/// (or lowercase with Shift) means it is on. Non-letters say nothing.
pub fn caps_from_typed(text: &str, shift: bool) -> Option<bool> {
    let mut chars = text.chars();
    let c = chars.next()?;
    if chars.next().is_some() || !c.is_alphabetic() || c.is_uppercase() == c.is_lowercase() {
        return None;
    }
    Some(c.is_uppercase() != shift)
}

/// Short name of the active keyboard layout, e.g. `TR` or `US`.
pub fn layout_label() -> String {
    let layout = std::env::var("XKB_DEFAULT_LAYOUT")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| read_kv("/etc/default/keyboard", "XKBLAYOUT"))
        .or_else(|| read_kv("/etc/vconsole.conf", "XKBLAYOUT"))
        .or_else(|| read_xorg_layout("/etc/X11/xorg.conf.d/00-keyboard.conf"))
        .or_else(|| read_kv("/etc/vconsole.conf", "KEYMAP"))
        .unwrap_or_else(|| "us".into());
    format_layout(&layout)
}

/// First layout of a comma list, upper-cased (`tr,us` → `TR`,
/// `trq` keymap → `TRQ`).
pub fn format_layout(raw: &str) -> String {
    raw.split(',')
        .next()
        .unwrap_or("us")
        .trim()
        .trim_matches('"')
        .to_uppercase()
}

fn read_kv(path: impl AsRef<Path>, key: &str) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    parse_kv(&content, key)
}

/// `KEY="value"` shell-style assignment lookup.
pub fn parse_kv(content: &str, key: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let (k, v) = line.trim().split_once('=')?;
        (k.trim() == key)
            .then(|| v.trim().trim_matches('"').trim_matches('\'').to_string())
            .filter(|v| !v.is_empty())
    })
}

fn read_xorg_layout(path: &str) -> Option<String> {
    let content = std::fs::read_to_string(path).ok()?;
    parse_xorg_layout(&content)
}

/// `Option "XkbLayout" "tr"` from an xorg.conf.d snippet (written by
/// `localectl set-x11-keymap`).
pub fn parse_xorg_layout(content: &str) -> Option<String> {
    content.lines().find_map(|line| {
        let mut parts = line.split('"').map(str::trim).filter(|p| !p.is_empty());
        (parts.next()? == "Option" && parts.next()? == "XkbLayout")
            .then(|| parts.next().map(str::to_string))
            .flatten()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caps_heuristic() {
        assert_eq!(caps_from_typed("A", false), Some(true));
        assert_eq!(caps_from_typed("a", false), Some(false));
        assert_eq!(caps_from_typed("A", true), Some(false));
        assert_eq!(caps_from_typed("a", true), Some(true));
        assert_eq!(caps_from_typed("İ", false), Some(true));
        assert_eq!(caps_from_typed("1", false), None);
        assert_eq!(caps_from_typed("ab", false), None);
    }

    #[test]
    fn layout_sources() {
        assert_eq!(format_layout("tr,us"), "TR");
        assert_eq!(
            parse_kv("XKBMODEL=\"pc105\"\nXKBLAYOUT=\"tr\"\n", "XKBLAYOUT"),
            Some("tr".into())
        );
        assert_eq!(
            parse_xorg_layout("Section \"InputClass\"\n        Option \"XkbLayout\" \"de\"\n"),
            Some("de".into())
        );
    }
}
