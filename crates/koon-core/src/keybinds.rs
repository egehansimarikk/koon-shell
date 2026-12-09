//! Keyboard shortcuts of labwc's `rc.xml`: list the `<keybind>` blocks in a
//! readable form and rebind a key in place.
//!
//! Like [`crate::setup`] this edits the file textually (no XML crate), so
//! comments, ordering and everything it does not touch stay verbatim.

use crate::setup::{rc_xml_path, reconfigure_labwc};

/// One `<keybind>` of `rc.xml`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keybind {
    /// labwc syntax, e.g. `W-S-1`.
    pub key: String,
    /// Triggers on key release (`onRelease="yes"`).
    pub on_release: bool,
    /// What it does, e.g. `Open the launcher`.
    pub action: String,
}

impl Keybind {
    /// `W-S-1` → `Super + Shift + 1`.
    pub fn pretty_key(&self) -> String {
        pretty_key(&self.key)
    }
}

/// `W-S-1` → `Super + Shift + 1`; `XF86_AudioMute` stays as is.
pub fn pretty_key(key: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut rest = key;
    // Modifier prefixes are a single letter followed by '-'.
    while let Some((m, tail)) = rest.split_once('-') {
        let name = match m {
            "W" => "Super",
            "A" => "Alt",
            "C" => "Ctrl",
            "S" => "Shift",
            "M" => "Meta",
            "H" => "Hyper",
            _ => break,
        };
        parts.push(name.into());
        rest = tail;
    }
    parts.push(rest.strip_prefix("XF86_").unwrap_or(rest).to_string());
    parts.join(" + ")
}

/// Byte ranges of `<!-- … -->` comments.
fn comment_ranges(xml: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find("<!--") {
        let start = at + i;
        let end = xml[start..]
            .find("-->")
            .map_or(xml.len(), |j| start + j + 3);
        out.push((start, end));
        at = end;
    }
    out
}

/// Byte spans of every `<keybind …>…</keybind>` outside comments.
fn spans(xml: &str) -> Vec<(usize, usize)> {
    let comments = comment_ranges(xml);
    let in_comment = |p: usize| comments.iter().any(|&(a, b)| p >= a && p < b);
    let mut out = Vec::new();
    let mut at = 0;
    while let Some(i) = xml[at..].find("<keybind") {
        let start = at + i;
        at = start + "<keybind".len();
        let next = xml[at..].chars().next();
        if in_comment(start) || !next.is_some_and(char::is_whitespace) {
            continue;
        }
        let Some(tag_end) = xml[start..].find('>').map(|j| start + j + 1) else {
            break;
        };
        let end = if xml[..tag_end].ends_with("/>") {
            tag_end
        } else {
            match xml[tag_end..].find("</keybind>") {
                Some(j) => tag_end + j + "</keybind>".len(),
                None => break,
            }
        };
        out.push((start, end));
        at = end;
    }
    out
}

/// Value of `name="…"` inside `tag`.
fn attr<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let pat = format!("{name}=\"");
    let mut from = 0;
    while let Some(i) = tag[from..].find(&pat) {
        let at = from + i;
        // Whole attribute name only (`key=` must not match `xkey=`).
        if at == 0 || tag.as_bytes()[at - 1].is_ascii_whitespace() {
            let v = &tag[at + pat.len()..];
            return v.find('"').map(|e| &v[..e]);
        }
        from = at + pat.len();
    }
    None
}

fn unescape(s: &str) -> String {
    s.replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&amp;", "&")
}

/// Friendly text for a command line of an `Execute` action.
fn describe_command(cmd: &str) -> String {
    const KNOWN: [(&str, &str); 14] = [
        ("koon-launcher", "Open the launcher"),
        ("koon-lock", "Lock the screen"),
        ("koon-panel --ctl quick-settings", "Toggle Quick Settings"),
        (
            "koon-panel --ctl notifications",
            "Toggle the notification drawer",
        ),
        ("koon-panel --ctl volume-up", "Volume up"),
        ("koon-panel --ctl volume-down", "Volume down"),
        ("koon-panel --ctl volume-mute", "Mute / unmute"),
        ("koon-panel --ctl mic-mute", "Mute / unmute the microphone"),
        ("koon-panel --ctl brightness-up", "Brightness up"),
        ("koon-panel --ctl brightness-down", "Brightness down"),
        ("$TERMINAL", "Open a terminal"),
        ("xdg-open", "Open the home folder"),
        ("koon-capture", "Take a screenshot"),
        ("koon-clip", "Clipboard history"),
    ];
    KNOWN
        .iter()
        .find(|(needle, _)| cmd.contains(needle))
        .map_or_else(|| format!("Run {cmd}"), |(_, text)| (*text).to_string())
}

/// `ToggleMaximize` → `Toggle maximize`, with its target when it has one.
fn describe_action(tag: &str) -> Option<String> {
    let name = attr(tag, "name")?;
    if name == "Execute" {
        let cmd = unescape(attr(tag, "command").unwrap_or_default());
        return Some(describe_command(&cmd));
    }
    let mut words = String::new();
    for (i, c) in name.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            words.push(' ');
            words.push(c.to_ascii_lowercase());
        } else {
            words.push(c);
        }
    }
    Some(match attr(tag, "to") {
        Some(to) => format!("{words} {to}"),
        None => words,
    })
}

/// All keybinds of `xml`, in file order.
pub fn parse(xml: &str) -> Vec<Keybind> {
    spans(xml)
        .into_iter()
        .filter_map(|(start, end)| {
            let block = &xml[start..end];
            let tag_end = block.find('>')? + 1;
            let key = attr(&block[..tag_end], "key")?.to_string();
            let on_release = attr(&block[..tag_end], "onRelease") == Some("yes");
            let mut actions = Vec::new();
            let mut at = tag_end;
            while let Some(i) = block[at..].find("<action") {
                let s = at + i;
                let e = block[s..].find('>').map_or(block.len(), |j| s + j + 1);
                actions.extend(describe_action(&block[s..e]));
                at = e;
            }
            Some(Keybind {
                key,
                on_release,
                action: if actions.is_empty() {
                    "—".into()
                } else {
                    actions.join(", ")
                },
            })
        })
        .collect()
}

/// A labwc key name: modifiers and a key, letters/digits/`_`/`-` only.
pub fn valid_key(key: &str) -> bool {
    !key.is_empty()
        && !key.starts_with('-')
        && key
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `xml` with the `index`-th keybind (as numbered by [`parse`]) rebound to
/// `new_key`.
pub fn rebind(xml: &str, index: usize, new_key: &str) -> Result<String, String> {
    if !valid_key(new_key) {
        return Err(format!("“{new_key}” is not a valid key (example: W-S-t)"));
    }
    let all = spans(xml);
    // `parse` skips keybinds without a key; number the same way.
    let usable: Vec<(usize, usize)> = all
        .into_iter()
        .filter(|&(s, e)| {
            let tag_end = xml[s..e].find('>').map_or(e, |j| s + j + 1);
            attr(&xml[s..tag_end], "key").is_some()
        })
        .collect();
    let &(start, end) = usable.get(index).ok_or("that shortcut no longer exists")?;
    let tag_end = xml[start..end].find('>').map_or(end, |j| start + j + 1);
    let tag = &xml[start..tag_end];
    if parse(xml)
        .iter()
        .enumerate()
        .any(|(i, k)| i != index && k.key == new_key)
    {
        return Err(format!("{new_key} is already used by another shortcut"));
    }
    let old = attr(tag, "key").ok_or("keybind has no key")?;
    let needle = format!("key=\"{old}\"");
    let at = tag.find(&needle).ok_or("keybind has no key")?;
    let mut out = String::with_capacity(xml.len() + new_key.len());
    out.push_str(&xml[..start + at]);
    out.push_str(&format!("key=\"{new_key}\""));
    out.push_str(&xml[start + at + needle.len()..]);
    Ok(out)
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> std::io::Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

/// Keybinds of the active `rc.xml` (empty without one).
pub async fn read() -> Vec<Keybind> {
    blocking(|| std::fs::read_to_string(rc_xml_path()).map(|xml| parse(&xml)))
        .await
        .unwrap_or_default()
}

/// Rebind a shortcut in `rc.xml` and run `labwc --reconfigure`. The file is
/// only written when the result still parses to the same number of keybinds.
pub async fn set_key(index: usize, new_key: String) -> Result<(), String> {
    blocking(move || {
        let path = rc_xml_path();
        let xml = std::fs::read_to_string(&path)?;
        let patched = rebind(&xml, index, &new_key).map_err(std::io::Error::other)?;
        if parse(&patched).len() != parse(&xml).len() {
            return Err(std::io::Error::other("refusing to write a broken rc.xml"));
        }
        std::fs::write(&path, patched)
    })
    .await
    .map_err(|e| e.to_string())?;
    reconfigure_labwc().map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const XML: &str = r#"<labwc_config><keyboard>
    <!-- <keybind key="W-z"><action name="Close" /></keybind> -->
    <keybind key="Super_L" onRelease="yes">
      <action name="Execute" command="koon-launcher" />
    </keybind>
    <keybind key="W-e">
      <action name="Execute" command="sh -c 'xdg-open &quot;$HOME&quot;'" />
    </keybind>
    <keybind key="W-1"><action name="GoToDesktop" to="1" /></keybind>
    <keybind key="W-Up"><action name="ToggleMaximize" /></keybind>
    </keyboard></labwc_config>"#;

    #[test]
    fn parses_and_skips_comments() {
        let k = parse(XML);
        assert_eq!(k.len(), 4);
        assert_eq!(k[0].key, "Super_L");
        assert!(k[0].on_release);
        assert_eq!(k[0].action, "Open the launcher");
        assert_eq!(k[1].action, "Open the home folder");
        assert_eq!(k[2].action, "Go to desktop 1");
        assert_eq!(k[3].action, "Toggle maximize");
    }

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty_key("W-S-1"), "Super + Shift + 1");
        assert_eq!(pretty_key("XF86_AudioMute"), "AudioMute");
        assert_eq!(pretty_key("A-space"), "Alt + space");
    }

    #[test]
    fn rebinds_one_key_only() {
        let out = rebind(XML, 1, "W-S-e").unwrap();
        assert!(out.contains(r#"key="W-S-e""#));
        assert!(out.contains(r#"<!-- <keybind key="W-z">"#));
        assert_eq!(parse(&out).len(), 4);
        assert_eq!(parse(&out)[1].key, "W-S-e");
        assert_eq!(out.len(), XML.len() + 2);
    }

    #[test]
    fn rejects_bad_and_duplicate_keys() {
        assert!(rebind(XML, 1, "W-\"x").is_err());
        assert!(rebind(XML, 1, "").is_err());
        assert!(rebind(XML, 1, "W-Up").is_err());
        assert!(rebind(XML, 9, "W-x").is_err());
    }
}
