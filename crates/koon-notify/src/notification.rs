//! Notification model: turning raw `Notify` arguments into something the UI
//! can render (plain text, resolved icon, actions, urgency, timeout).

use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use iced::widget::image;
use koon_core::icons::IconHandle;
use zbus::zvariant::{OwnedValue, Value};

/// Arguments of `org.freedesktop.Notifications.Notify`.
pub struct RawNotification {
    pub id: u32,
    pub app_name: String,
    pub app_icon: String,
    pub summary: String,
    pub body: String,
    pub actions: Vec<String>,
    pub hints: HashMap<String, OwnedValue>,
    pub expire_timeout: i32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Urgency {
    Low,
    Normal,
    Critical,
}

/// What to draw as the notification's picture.
#[derive(Debug, Clone)]
pub enum Picture {
    None,
    Icon(IconHandle),
    Image(image::Handle),
}

#[derive(Debug, Clone)]
pub struct Notification {
    pub id: u32,
    pub app_name: String,
    pub summary: String,
    pub body: String,
    pub picture: Picture,
    /// `(key, label)` pairs; the `default` action is triggered by clicking
    /// the card and not shown as a button.
    pub actions: Vec<(String, String)>,
    pub urgency: Urgency,
    /// `None`: stays until dismissed. `Some(ZERO)`: use the configured
    /// default (resolved by the UI).
    pub timeout: Option<Duration>,
    /// Don't keep in history (`transient` hint).
    pub transient: bool,
    pub received: DateTime<Local>,
    /// When the popup was (last) shown; the timeout counts from here.
    pub shown_at: Instant,
}

impl Notification {
    pub fn from_raw(raw: RawNotification) -> Self {
        let hint = |k: &str| raw.hints.get(k).map(|v| &**v);
        let urgency = match hint("urgency") {
            Some(Value::U8(0)) => Urgency::Low,
            Some(Value::U8(2)) => Urgency::Critical,
            _ => Urgency::Normal,
        };
        let transient = matches!(hint("transient"), Some(Value::Bool(true)));

        let picture = ["image-data", "image_data"]
            .iter()
            .find_map(|k| hint(k).and_then(image_from_hint))
            .map(Picture::Image)
            .or_else(|| {
                ["image-path", "image_path"]
                    .iter()
                    .find_map(|k| match hint(k) {
                        Some(Value::Str(s)) => icon_from_name(s.as_str()),
                        _ => None,
                    })
            })
            .or_else(|| icon_from_name(&raw.app_icon))
            .or_else(|| {
                hint("icon_data")
                    .and_then(image_from_hint)
                    .map(Picture::Image)
            })
            .or_else(|| match hint("desktop-entry") {
                Some(Value::Str(s)) => icon_from_name(s.as_str()),
                _ => None,
            })
            .unwrap_or(Picture::None);

        let timeout = match raw.expire_timeout {
            _ if urgency == Urgency::Critical => None,
            0 => None,
            t if t < 0 => Some(Duration::ZERO),
            t => Some(Duration::from_millis(t as u64)),
        };

        Notification {
            id: raw.id,
            app_name: raw.app_name.trim().to_string(),
            summary: strip_markup(&raw.summary),
            body: strip_markup(&raw.body),
            picture,
            actions: parse_actions(&raw.actions),
            urgency,
            timeout,
            transient,
            received: Local::now(),
            shown_at: Instant::now(),
        }
    }

    pub fn has_default_action(&self) -> bool {
        self.actions.iter().any(|(k, _)| k == "default")
    }

    /// Actions shown as buttons (everything but `default`, at most three).
    pub fn buttons(&self) -> impl Iterator<Item = &(String, String)> {
        self.actions.iter().filter(|(k, _)| k != "default").take(3)
    }
}

fn icon_from_name(name: &str) -> Option<Picture> {
    let name = name.trim();
    if name.is_empty() {
        return None;
    }
    let name = koon_core::dbus::mpris::file_url_to_path(name)
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| name.to_string());
    let path = Path::new(&name);
    if path.is_absolute() {
        if !path.is_file() {
            return None;
        }
        let svg = path.extension().is_some_and(|e| e == "svg" || e == "svgz");
        return Some(if svg {
            Picture::Icon(IconHandle::from_icon_name(Some(&name), 48))
        } else {
            Picture::Image(image::Handle::from_path(path))
        });
    }
    match IconHandle::from_icon_name(Some(&name), 48) {
        IconHandle::Fallback => None,
        handle => Some(Picture::Icon(handle)),
    }
}

/// `["default", "Open", "reply", "Reply"]` → pairs.
fn parse_actions(raw: &[String]) -> Vec<(String, String)> {
    raw.as_chunks::<2>()
        .0
        .iter()
        .map(|pair| {
            let label = if pair[1].trim().is_empty() {
                pair[0].clone()
            } else {
                pair[1].clone()
            };
            (pair[0].clone(), label)
        })
        .collect()
}

/// Decode an `image-data` hint: `(iiibiiay)` = width, height, rowstride,
/// has_alpha, bits_per_sample, channels, data.
fn image_from_hint(value: &Value<'_>) -> Option<image::Handle> {
    let Value::Structure(s) = value else {
        return None;
    };
    let f = s.fields();
    let int = |i: usize| match f.get(i) {
        Some(Value::I32(v)) => Some(*v),
        _ => None,
    };
    let (width, height, rowstride) = (int(0)?, int(1)?, int(2)?);
    let has_alpha = matches!(f.get(3), Some(Value::Bool(true)));
    let (bits, channels) = (int(4)?, int(5)?);
    let data: Vec<u8> = match f.get(6) {
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|b| match b {
                Value::U8(b) => Some(*b),
                _ => None,
            })
            .collect(),
        _ => return None,
    };
    if bits != 8 {
        return None;
    }
    let rgba = to_rgba(
        width as u32,
        height as u32,
        rowstride as usize,
        has_alpha,
        channels as usize,
        &data,
    )?;
    Some(image::Handle::from_rgba(width as u32, height as u32, rgba))
}

/// Repack raw pixel rows (RGB or RGBA, with padding) into tight RGBA.
pub fn to_rgba(
    width: u32,
    height: u32,
    rowstride: usize,
    has_alpha: bool,
    channels: usize,
    data: &[u8],
) -> Option<Vec<u8>> {
    let expected = if has_alpha { 4 } else { 3 };
    if width == 0 || height == 0 || channels != expected || width > 4096 || height > 4096 {
        return None;
    }
    let row_bytes = width as usize * channels;
    if rowstride < row_bytes {
        return None;
    }
    let mut out = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height as usize {
        let row = data.get(y * rowstride..y * rowstride + row_bytes)?;
        for px in row.chunks_exact(channels) {
            out.extend_from_slice(&px[..3]);
            out.push(if has_alpha { px[3] } else { 255 });
        }
    }
    Some(out)
}

/// Notification bodies may contain a small HTML subset (`<b>`, `<i>`,
/// `<a href>`, `<img>`); render them as plain text.
pub fn strip_markup(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut in_tag = false;
    for c in s.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(out.trim())
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        let tail = &rest[pos..];
        let Some(end) = tail.find(';').filter(|e| *e <= 10) else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        let entity = &tail[1..end];
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some('\u{a0}'),
            e if e.starts_with("#x") || e.starts_with("#X") => u32::from_str_radix(&e[2..], 16)
                .ok()
                .and_then(char::from_u32),
            e if e.starts_with('#') => e[1..].parse().ok().and_then(char::from_u32),
            _ => None,
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &tail[end + 1..];
            }
            None => {
                out.push('&');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn raw(expire_timeout: i32, hints: HashMap<String, OwnedValue>) -> RawNotification {
        RawNotification {
            id: 7,
            app_name: " Firefox ".into(),
            app_icon: String::new(),
            summary: "<b>Hi</b>".into(),
            body: "a &amp; b".into(),
            actions: vec!["default".into(), "Open".into(), "reply".into(), "".into()],
            hints,
            expire_timeout,
        }
    }

    #[test]
    fn strips_markup_and_entities() {
        assert_eq!(strip_markup("<b>Bold</b> &amp; <i>it</i>"), "Bold & it");
        assert_eq!(strip_markup("x &lt; y &#65;&#x42;"), "x < y AB");
        assert_eq!(strip_markup("R&D"), "R&D");
        assert_eq!(strip_markup("<a href=\"https://x\">link</a>"), "link");
    }

    #[test]
    fn converts_notify_arguments() {
        let n = Notification::from_raw(raw(-1, HashMap::new()));
        assert_eq!(n.app_name, "Firefox");
        assert_eq!(n.summary, "Hi");
        assert_eq!(n.body, "a & b");
        assert_eq!(n.timeout, Some(Duration::ZERO));
        assert!(n.has_default_action());
        let buttons: Vec<_> = n.buttons().collect();
        assert_eq!(buttons, [&("reply".to_string(), "reply".to_string())]);
    }

    #[test]
    fn critical_and_zero_timeout_persist() {
        let mut hints = HashMap::new();
        hints.insert("urgency".into(), OwnedValue::from(2u8));
        let n = Notification::from_raw(raw(3000, hints));
        assert_eq!(n.urgency, Urgency::Critical);
        assert_eq!(n.timeout, None);
        assert_eq!(Notification::from_raw(raw(0, HashMap::new())).timeout, None);
        assert_eq!(
            Notification::from_raw(raw(2500, HashMap::new())).timeout,
            Some(Duration::from_millis(2500))
        );
    }

    #[test]
    fn repacks_rgb_with_padding() {
        // 2×1 RGB image with 2 padding bytes per row.
        let data = [1, 2, 3, 4, 5, 6, 0, 0];
        assert_eq!(
            to_rgba(2, 1, 8, false, 3, &data),
            Some(vec![1, 2, 3, 255, 4, 5, 6, 255])
        );
        assert_eq!(to_rgba(2, 1, 4, false, 3, &data), None);
    }
}
