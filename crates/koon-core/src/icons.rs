//! Icons: a handful of built-in symbolic SVGs for shell chrome, plus a small
//! freedesktop icon-theme resolver for application icons.
//!
//! Themes are searched in order: `$KOON_ICON_THEME`, the GTK icon theme
//! (`gtk-icon-theme-name` in `~/.config/gtk-{4,3}.0/settings.ini`), the
//! themes they inherit from (`Inherits=` in `index.theme`), a few popular
//! themes and `hicolor`, then `/usr/share/pixmaps`. Inside a theme the
//! directories come from its `index.theme` (so layouts like WhiteSur's
//! `apps/scalable` are found); themes without one are probed with the common
//! layouts. Results are cached per process.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use iced::widget::{image, svg};
use iced::{Element, Length};

/// Built-in monochrome icons (24×24, white strokes; tint with
/// [`crate::theme::svg_tint`]).
pub mod symbolic {
    macro_rules! icon {
        ($body:literal) => {
            concat!(
                r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="white" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</svg>"
            )
            .as_bytes()
        };
    }

    /// Kōon logo: an open ring around a bright core.
    pub const LOGO: &[u8] = include_bytes!("../../../assets/icons/koon-logo.svg");

    pub const VOLUME: &[u8] = icon!(
        r#"<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16.5 9a4 4 0 0 1 0 6"/><path d="M19 6.5a8 8 0 0 1 0 11"/>"#
    );
    pub const VOLUME_MUTED: &[u8] =
        icon!(r#"<path d="M4 9h4l5-4v14l-5-4H4z"/><path d="M16 9l5 6"/><path d="M21 9l-5 6"/>"#);
    pub const WIFI: &[u8] = icon!(
        r#"<path d="M2.5 8.5a14 14 0 0 1 19 0"/><path d="M5.5 12a9.5 9.5 0 0 1 13 0"/><path d="M8.7 15.4a5 5 0 0 1 6.6 0"/><circle cx="12" cy="19" r="0.8" fill="white"/>"#
    );
    /// Wi-Fi with a fair and a weak signal: the missing arcs are faint.
    const WIFI_FAIR: &[u8] = icon!(
        r#"<path d="M2.5 8.5a14 14 0 0 1 19 0" stroke-opacity="0.3"/><path d="M5.5 12a9.5 9.5 0 0 1 13 0"/><path d="M8.7 15.4a5 5 0 0 1 6.6 0"/><circle cx="12" cy="19" r="0.8" fill="white"/>"#
    );
    const WIFI_WEAK: &[u8] = icon!(
        r#"<path d="M2.5 8.5a14 14 0 0 1 19 0" stroke-opacity="0.3"/><path d="M5.5 12a9.5 9.5 0 0 1 13 0" stroke-opacity="0.3"/><path d="M8.7 15.4a5 5 0 0 1 6.6 0"/><circle cx="12" cy="19" r="0.8" fill="white"/>"#
    );
    /// Wi-Fi icon for a signal strength in percent.
    pub fn wifi(strength: u8) -> &'static [u8] {
        match crate::dbus::network::signal_level(strength) {
            1 => WIFI_WEAK,
            2 => WIFI_FAIR,
            _ => WIFI,
        }
    }
    pub const ETHERNET: &[u8] = icon!(
        r#"<rect x="9" y="3" width="6" height="5" rx="1"/><rect x="3" y="16" width="6" height="5" rx="1"/><rect x="15" y="16" width="6" height="5" rx="1"/><path d="M12 8v4M6 16v-4h12v4"/>"#
    );
    pub const OFFLINE: &[u8] = icon!(
        r#"<path d="M2.5 8.5a14 14 0 0 1 6-3.3"/><path d="M15 5.3a14 14 0 0 1 6.5 3.2"/><path d="M8.7 15.4a5 5 0 0 1 6.6 0"/><path d="M3 3l18 18"/>"#
    );
    pub const BATTERY: &[u8] =
        icon!(r#"<rect x="2.5" y="7" width="16" height="10" rx="2"/><path d="M21.5 11v2"/>"#);
    pub const BATTERY_CHARGING: &[u8] = icon!(
        r#"<rect x="2.5" y="7" width="16" height="10" rx="2"/><path d="M21.5 11v2"/><path d="M11 9l-2.5 3h4L10 15"/>"#
    );
    /// Battery filled to a quarter, half, three quarters and completely.
    const BATTERY_LEVELS: [&[u8]; 4] = [
        icon!(
            r#"<rect x="2.5" y="7" width="16" height="10" rx="2.5"/><path d="M21.5 11v2"/><rect x="5" y="9.5" width="2.75" height="5" rx="0.8" fill="white" stroke="none"/>"#
        ),
        icon!(
            r#"<rect x="2.5" y="7" width="16" height="10" rx="2.5"/><path d="M21.5 11v2"/><rect x="5" y="9.5" width="5.5" height="5" rx="0.8" fill="white" stroke="none"/>"#
        ),
        icon!(
            r#"<rect x="2.5" y="7" width="16" height="10" rx="2.5"/><path d="M21.5 11v2"/><rect x="5" y="9.5" width="8.25" height="5" rx="0.8" fill="white" stroke="none"/>"#
        ),
        icon!(
            r#"<rect x="2.5" y="7" width="16" height="10" rx="2.5"/><path d="M21.5 11v2"/><rect x="5" y="9.5" width="11" height="5" rx="0.8" fill="white" stroke="none"/>"#
        ),
    ];
    /// Battery icon for a charge in percent.
    pub fn battery(percent: u8, charging: bool) -> &'static [u8] {
        match percent {
            _ if charging => BATTERY_CHARGING,
            0..=9 => BATTERY,
            10..=37 => BATTERY_LEVELS[0],
            38..=62 => BATTERY_LEVELS[1],
            63..=87 => BATTERY_LEVELS[2],
            _ => BATTERY_LEVELS[3],
        }
    }
    pub const POWER: &[u8] = icon!(r#"<path d="M12 3v8"/><path d="M6.3 6.3a8 8 0 1 0 11.4 0"/>"#);
    pub const LOCK: &[u8] = icon!(
        r#"<rect x="5" y="11" width="14" height="10" rx="2"/><path d="M8 11V8a4 4 0 0 1 8 0v3"/>"#
    );
    pub const SUSPEND: &[u8] =
        icon!(r#"<path d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"/>"#);
    pub const LOGOUT: &[u8] = icon!(
        r#"<path d="M9 21H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2h4"/><path d="M16 17l5-5-5-5"/><path d="M21 12H9"/>"#
    );
    pub const RESTART: &[u8] = icon!(r#"<path d="M3 12a9 9 0 1 0 3-6.7"/><path d="M3 4v5h5"/>"#);
    pub const CLOSE: &[u8] = icon!(r#"<path d="M6 6l12 12M18 6L6 18"/>"#);
    pub const SEARCH: &[u8] = icon!(r#"<circle cx="11" cy="11" r="7"/><path d="M20 20l-4-4"/>"#);
    pub const APPS: &[u8] = icon!(
        r#"<circle cx="5" cy="5" r="1.4" fill="white"/><circle cx="12" cy="5" r="1.4" fill="white"/><circle cx="19" cy="5" r="1.4" fill="white"/><circle cx="5" cy="12" r="1.4" fill="white"/><circle cx="12" cy="12" r="1.4" fill="white"/><circle cx="19" cy="12" r="1.4" fill="white"/><circle cx="5" cy="19" r="1.4" fill="white"/><circle cx="12" cy="19" r="1.4" fill="white"/><circle cx="19" cy="19" r="1.4" fill="white"/>"#
    );
    pub const BELL: &[u8] = icon!(
        r#"<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0"/>"#
    );
    /// Muted bell (Do Not Disturb on).
    pub const BELL_OFF: &[u8] = icon!(
        r#"<path d="M6 16V11a6 6 0 0 1 12 0v5l1.5 2h-15z"/><path d="M10 20.5a2.2 2.2 0 0 0 4 0"/><path d="M3.5 3.5l17 17"/>"#
    );
    /// Do Not Disturb (crescent moon).
    pub const MOON: &[u8] =
        icon!(r#"<path d="M19.5 14.5A8 8 0 1 1 9.5 4.5a6.5 6.5 0 0 0 10 10z"/>"#);
    pub const BLUETOOTH: &[u8] = icon!(r#"<path d="M7 7l10 10-5 4V3l5 4L7 17"/>"#);
    /// Brightness (sun).
    pub const SUN: &[u8] = icon!(
        r#"<circle cx="12" cy="12" r="4"/><path d="M12 2.5v2M12 19.5v2M2.5 12h2M19.5 12h2M5.3 5.3l1.4 1.4M17.3 17.3l1.4 1.4M5.3 18.7l1.4-1.4M17.3 6.7l1.4-1.4"/>"#
    );
    /// Power profile (gauge).
    pub const GAUGE: &[u8] = icon!(
        r#"<path d="M4.5 17a8.5 8.5 0 1 1 15 0"/><path d="M12 13l4-4"/><circle cx="12" cy="13" r="1.2" fill="white"/>"#
    );
    pub const LEAF: &[u8] =
        icon!(r#"<path d="M5 19c0-9 5-14 15-14 0 10-5 15-14 15"/><path d="M5 19l7-7"/>"#);
    pub const MUSIC: &[u8] = icon!(
        r#"<path d="M9 18V6l11-2v12"/><circle cx="6.5" cy="18" r="2.5"/><circle cx="17.5" cy="16" r="2.5"/>"#
    );
    pub const PLAY: &[u8] = icon!(r#"<path d="M7 4.5v15l12-7.5z" fill="white"/>"#);
    pub const PAUSE: &[u8] = icon!(
        r#"<rect x="6" y="4.5" width="4" height="15" rx="1" fill="white"/><rect x="14" y="4.5" width="4" height="15" rx="1" fill="white"/>"#
    );
    pub const NEXT: &[u8] = icon!(r#"<path d="M5 5v14l10-7z" fill="white"/><path d="M19 5v14"/>"#);
    pub const PREVIOUS: &[u8] =
        icon!(r#"<path d="M19 5v14L9 12z" fill="white"/><path d="M5 5v14"/>"#);
    pub const CHEVRON_RIGHT: &[u8] = icon!(r#"<path d="M9 5l7 7-7 7"/>"#);
    pub const CHEVRON_LEFT: &[u8] = icon!(r#"<path d="M15 5l-7 7 7 7"/>"#);
    pub const CHEVRON_DOWN: &[u8] = icon!(r#"<path d="M5 9l7 7 7-7"/>"#);
    pub const CHEVRON_UP: &[u8] = icon!(r#"<path d="M5 15l7-7 7 7"/>"#);
    /// Appearance (painter's palette).
    pub const PALETTE: &[u8] = icon!(
        r#"<path d="M12 3a9 9 0 0 0 0 18c1.2 0 1.8-.9 1.8-1.8 0-.5-.2-.9-.5-1.3-.3-.3-.5-.8-.5-1.3 0-1 .8-1.8 1.8-1.8H17a4 4 0 0 0 4-4C21 6.6 17 3 12 3z"/><circle cx="7.5" cy="11" r="1" fill="white"/><circle cx="10" cy="7" r="1" fill="white"/><circle cx="15" cy="7.5" r="1" fill="white"/>"#
    );
    /// Monitor.
    pub const DISPLAY: &[u8] =
        icon!(r#"<rect x="3" y="4" width="18" height="12" rx="2"/><path d="M8 20h8M12 16v4"/>"#);
    /// Information (About).
    pub const INFO: &[u8] = icon!(
        r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5"/><circle cx="12" cy="7.8" r="0.6" fill="white"/>"#
    );
    pub const FOLDER: &[u8] = icon!(
        r#"<path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z"/>"#
    );
    /// Source code (`</>`).
    pub const CODE: &[u8] = icon!(r#"<path d="M8 7l-5 5 5 5M16 7l5 5-5 5M13.5 4l-3 16"/>"#);
    /// Support / donate.
    pub const HEART: &[u8] = icon!(
        r#"<path d="M12 20s-7.5-4.6-7.5-10A4.3 4.3 0 0 1 12 7.4 4.3 4.3 0 0 1 19.5 10c0 5.4-7.5 10-7.5 10z"/>"#
    );
    /// Opens in the browser.
    pub const EXTERNAL: &[u8] = icon!(
        r#"<path d="M14 4h6v6"/><path d="M20 4l-9 9"/><path d="M18 14v4a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h4"/>"#
    );
    pub const CHECK: &[u8] = icon!(r#"<path d="M4.5 12.5l5 5L19.5 7"/>"#);
    pub const ARROW_RIGHT: &[u8] = icon!(r#"<path d="M4 12h15"/><path d="M13 6l6 6-6 6"/>"#);
    pub const HEADPHONES: &[u8] = icon!(
        r#"<path d="M4 17v-5a8 8 0 0 1 16 0v5"/><rect x="3" y="14" width="4" height="7" rx="1.5"/><rect x="17" y="14" width="4" height="7" rx="1.5"/>"#
    );
    pub const KEYBOARD: &[u8] = icon!(
        r#"<rect x="2.5" y="6" width="19" height="12" rx="2"/><path d="M6 10h.01M10 10h.01M14 10h.01M18 10h.01M7 14h10"/>"#
    );
    pub const USER: &[u8] =
        icon!(r#"<circle cx="12" cy="8" r="4"/><path d="M4 21a8 8 0 0 1 16 0"/>"#);
    /// Warning triangle (Caps Lock on, errors).
    pub const ALERT: &[u8] = icon!(
        r#"<path d="M12 3.5L2.5 20h19z"/><path d="M12 10v4.5"/><circle cx="12" cy="17.3" r="0.6" fill="white"/>"#
    );
    pub const TRASH: &[u8] =
        icon!(r#"<path d="M4 7h16"/><path d="M9 7V4.5h6V7"/><path d="M6 7l1 13h10l1-13"/>"#);
    pub const SETTINGS: &[u8] = icon!(
        r#"<path d="M4 7h10M18 7h2M4 17h4M12 17h8"/><circle cx="16" cy="7" r="2"/><circle cx="10" cy="17" r="2"/>"#
    );
    /// Cog wheel: opens Kōon Settings.
    pub const GEAR: &[u8] = icon!(
        r#"<path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/>"#
    );
    /// Show password.
    pub const EYE: &[u8] = icon!(
        r#"<path d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12z"/><circle cx="12" cy="12" r="3"/>"#
    );
    /// Hide password.
    pub const EYE_OFF: &[u8] = icon!(
        r#"<path d="M9.9 5.2A10 10 0 0 1 12 5c6.5 0 10 7 10 7a17 17 0 0 1-2.6 3.5"/><path d="M6.6 6.6A17 17 0 0 0 2 12s3.5 7 10 7a9.7 9.7 0 0 0 5.4-1.6"/><path d="M9.9 9.9a3 3 0 0 0 4.2 4.2"/><path d="M3 3l18 18"/>"#
    );
    /// Busy indicator: a faint ring with a bright quarter arc (rotate it).
    pub const SPINNER: &[u8] = icon!(
        r#"<circle cx="12" cy="12" r="9" stroke-opacity="0.22"/><path d="M12 3a9 9 0 0 1 9 9"/>"#
    );
    /// Headset (headphones with a boom microphone).
    pub const HEADSET: &[u8] = icon!(
        r#"<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="13" width="4" height="6" rx="1.5"/><rect x="17" y="13" width="4" height="6" rx="1.5"/><path d="M19 19a4 4 0 0 1-4 3h-2"/>"#
    );
    pub const MOUSE: &[u8] =
        icon!(r#"<rect x="6" y="3" width="12" height="18" rx="6"/><path d="M12 7v4"/>"#);
    pub const GAMEPAD: &[u8] = icon!(
        r#"<path d="M7 7h10a5 5 0 0 1 4.8 6.4l-1 3.4a2.5 2.5 0 0 1-4.3.9L14.5 16h-5l-2 1.7a2.5 2.5 0 0 1-4.3-.9l-1-3.4A5 5 0 0 1 7 7z"/><path d="M8 10v4M6 12h4"/><circle cx="16" cy="11" r="0.8" fill="white"/><circle cx="18" cy="13" r="0.8" fill="white"/>"#
    );
    pub const PHONE: &[u8] =
        icon!(r#"<rect x="6.5" y="2.5" width="11" height="19" rx="2.5"/><path d="M11 18.5h2"/>"#);
    /// Administrator access (polkit dialog).
    pub const SHIELD: &[u8] = icon!(
        r#"<path d="M12 3l7.5 2.8v5.4c0 4.6-3 8-7.5 9.8-4.5-1.8-7.5-5.2-7.5-9.8V5.8z"/><path d="M8.8 12l2.3 2.3 4.2-4.6"/>"#
    );
    /// Software installation and updates.
    pub const PACKAGE: &[u8] = icon!(
        r#"<path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z"/><path d="M4 7.5l8 4.5 8-4.5M12 12v9"/>"#
    );
    /// A command run in a shell.
    pub const TERMINAL: &[u8] = icon!(
        r#"<rect x="3" y="4.5" width="18" height="15" rx="3"/><path d="M7 9.5l3 2.5-3 2.5M12.5 15H17"/>"#
    );
    /// Disks and storage.
    pub const DISK: &[u8] = icon!(
        r#"<rect x="3.5" y="13" width="17" height="7" rx="2"/><path d="M3.8 14L7 4.5h10l3.2 9.5M7 16.5h5"/><circle cx="16.8" cy="16.5" r="0.7" fill="white"/>"#
    );
    /// "More" (three dots, vertical).
    pub const MORE: &[u8] = icon!(
        r#"<circle cx="12" cy="5" r="1.3" fill="white"/><circle cx="12" cy="12" r="1.3" fill="white"/><circle cx="12" cy="19" r="1.3" fill="white"/>"#
    );
    /// Fallback for applications without a resolvable icon.
    pub const APP_FALLBACK: &[u8] =
        icon!(r#"<rect x="3.5" y="3.5" width="17" height="17" rx="4"/><path d="M8 12h8M12 8v8"/>"#);
}

/// Convenience: a tinted built-in symbolic icon as an element.
pub fn symbolic<'a, M: 'a>(bytes: &'static [u8], size: f32, color: iced::Color) -> Element<'a, M> {
    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .style(crate::theme::svg_tint(color))
        .into()
}

/// [`symbolic`] rotated by `radians` around its centre (spinners).
pub fn symbolic_rotated<'a, M: 'a>(
    bytes: &'static [u8],
    size: f32,
    color: iced::Color,
    radians: f32,
) -> Element<'a, M> {
    svg(svg::Handle::from_memory(bytes))
        .width(Length::Fixed(size))
        .height(Length::Fixed(size))
        .rotation(radians)
        .style(crate::theme::svg_tint(color))
        .into()
}

/// A ready-to-render application icon. Cheap to clone (handles are
/// reference-counted), so build once and reuse in `view`.
#[derive(Debug, Clone)]
pub enum IconHandle {
    Svg(svg::Handle),
    Raster(image::Handle),
    Fallback,
}

impl IconHandle {
    /// Resolve an icon from a desktop entry's `Icon=` value.
    pub fn from_icon_name(name: Option<&str>, size: u16) -> Self {
        match name.and_then(|n| lookup(n, size)) {
            Some(path) => Self::from_path(path),
            None => IconHandle::Fallback,
        }
    }

    /// An icon file on disk (SVG or a raster format).
    pub fn from_path(path: PathBuf) -> Self {
        if path.extension().is_some_and(|e| e == "svg" || e == "svgz") {
            IconHandle::Svg(svg::Handle::from_path(path))
        } else {
            IconHandle::Raster(image::Handle::from_path(path))
        }
    }

    /// Raw RGBA8 pixels (`width * height * 4` bytes).
    pub fn from_rgba(width: u32, height: u32, rgba: Vec<u8>) -> Self {
        IconHandle::Raster(image::Handle::from_rgba(width, height, rgba))
    }

    /// [`IconHandle::view`] with an opacity (fade animations).
    pub fn view_faded<'a, M: 'a>(&self, size: f32, opacity: f32) -> Element<'a, M> {
        let len = Length::Fixed(size);
        let opacity = opacity.clamp(0.0, 1.0);
        match self {
            IconHandle::Svg(h) => svg(h.clone())
                .width(len)
                .height(len)
                .opacity(opacity)
                .into(),
            IconHandle::Raster(h) => image(h.clone())
                .width(len)
                .height(len)
                .opacity(opacity)
                .into(),
            IconHandle::Fallback => symbolic(
                symbolic::APP_FALLBACK,
                size,
                crate::anim::fade(crate::theme::palette::TEXT_SECONDARY, opacity),
            ),
        }
    }

    pub fn view<'a, M: 'a>(&self, size: f32) -> Element<'a, M> {
        let len = Length::Fixed(size);
        match self {
            IconHandle::Svg(h) => svg(h.clone()).width(len).height(len).into(),
            IconHandle::Raster(h) => image(h.clone()).width(len).height(len).into(),
            IconHandle::Fallback => symbolic(
                symbolic::APP_FALLBACK,
                size,
                crate::theme::palette::TEXT_SECONDARY,
            ),
        }
    }
}

/// Themes probed in order after `$KOON_ICON_THEME`.
const FALLBACK_THEMES: &[&str] = &[
    "Papirus-Dark",
    "Papirus",
    "breeze-dark",
    "breeze",
    "Adwaita",
    "hicolor",
];

fn icon_base_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
        dirs.push(home.join(".icons"));
    }
    dirs.push(crate::desktop::data_home().join("icons"));
    for d in crate::desktop::data_dirs() {
        dirs.push(d.join("icons"));
    }
    dirs
}

/// Theme names in search order (computed once per process).
fn themes() -> &'static [String] {
    static THEMES: OnceLock<Vec<String>> = OnceLock::new();
    THEMES.get_or_init(|| {
        let mut wanted = Vec::new();
        if let Ok(t) = std::env::var("KOON_ICON_THEME")
            && !t.is_empty()
        {
            wanted.push(t);
        }
        wanted.extend(gtk_icon_theme());
        wanted.extend(FALLBACK_THEMES.iter().map(|s| s.to_string()));
        let bases = icon_base_dirs();
        theme_chain(wanted, |name| {
            bases
                .iter()
                .find_map(|b| std::fs::read_to_string(b.join(name).join("index.theme")).ok())
                .map(|data| parse_index(&data).inherits)
                .unwrap_or_default()
        })
    })
}

/// `wanted` with each theme followed by what it inherits (breadth-first,
/// no duplicates); `hicolor` always comes last, as the spec requires.
fn theme_chain(wanted: Vec<String>, inherits: impl Fn(&str) -> Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut queue: std::collections::VecDeque<String> = wanted.into();
    while let Some(name) = queue.pop_front() {
        if name == "hicolor" || out.contains(&name) {
            continue;
        }
        queue.extend(inherits(&name));
        out.push(name);
    }
    out.push("hicolor".into());
    out
}

/// The icon theme chosen in the GTK settings, if any.
fn gtk_icon_theme() -> Option<String> {
    let config = crate::config::config_home();
    ["gtk-4.0", "gtk-3.0"].iter().find_map(|dir| {
        let data = std::fs::read_to_string(config.join(dir).join("settings.ini")).ok()?;
        data.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            let value = value.trim().trim_matches('"');
            (key.trim() == "gtk-icon-theme-name" && !value.is_empty()).then(|| value.to_string())
        })
    })
}

/// The parts of an `index.theme` the resolver uses.
#[derive(Debug, Default, Clone, PartialEq)]
struct ThemeIndex {
    inherits: Vec<String>,
    /// `Directories=` (and `ScaledDirectories=`) with their nominal size;
    /// `None` for scalable ones.
    dirs: Vec<(String, Option<u16>)>,
}

fn parse_index(data: &str) -> ThemeIndex {
    let mut index = ThemeIndex::default();
    let mut listed: Vec<String> = Vec::new();
    let mut sizes: HashMap<String, (Option<u16>, bool)> = HashMap::new();
    let mut section = String::new();
    for line in data.lines().map(str::trim) {
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = name.to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let (key, value) = (key.trim(), value.trim());
        let list = || {
            value
                .split(',')
                .map(str::trim)
                .filter(|v| !v.is_empty())
                .map(String::from)
        };
        if section == "Icon Theme" {
            match key {
                "Inherits" => index.inherits = list().collect(),
                "Directories" | "ScaledDirectories" => listed.extend(list()),
                _ => {}
            }
        } else {
            let entry = sizes.entry(section.clone()).or_insert((None, false));
            match key {
                "Size" => entry.0 = value.parse().ok(),
                "Type" => entry.1 = value.eq_ignore_ascii_case("Scalable"),
                _ => {}
            }
        }
    }
    for dir in listed {
        let (size, scalable) = sizes.get(&dir).copied().unwrap_or_default();
        let scalable = scalable || dir.split('/').any(|c| c == "scalable");
        if !index.dirs.iter().any(|(d, _)| *d == dir) {
            index.dirs.push((dir, if scalable { None } else { size }));
        }
    }
    index
}

/// Sub-directories of a theme with this `index` to probe for `contexts`,
/// best first: per context scalable, then the closest size that is not
/// smaller, then smaller ones, symbolic last.
fn index_subdirs(index: &ThemeIndex, size: u16, contexts: &[&str]) -> Vec<String> {
    let rank = |dir: &str, s: Option<u16>| match s {
        _ if dir.split('/').any(|c| c == "symbolic") => (3, 0),
        None => (0, 0),
        Some(s) if s >= size => (1, s - size),
        Some(s) => (2, size - s),
    };
    let mut out = Vec::new();
    for ctx in contexts {
        let mut dirs: Vec<(&str, (u8, u16))> = index
            .dirs
            .iter()
            .filter(|(d, _)| {
                d.split('/')
                    .any(|c| c == *ctx || c.strip_suffix("@2x") == Some(ctx))
            })
            .map(|(d, s)| (d.as_str(), rank(d, *s)))
            .collect();
        dirs.sort_by_key(|(_, r)| *r);
        out.extend(dirs.into_iter().map(|(d, _)| d.to_string()));
    }
    out
}

/// The directories to probe inside `theme_dir`, from its `index.theme`
/// (cached) or, without one, the common layouts.
fn subdirs_for(theme_dir: &Path, size: u16, contexts: &[&str]) -> Vec<String> {
    type Cache = Mutex<HashMap<PathBuf, Option<ThemeIndex>>>;
    static INDEXES: OnceLock<Cache> = OnceLock::new();
    let cache = INDEXES.get_or_init(Default::default);
    let index = cache.lock().ok().and_then(|mut c| {
        c.entry(theme_dir.to_path_buf())
            .or_insert_with(|| {
                std::fs::read_to_string(theme_dir.join("index.theme"))
                    .ok()
                    .map(|d| parse_index(&d))
                    .filter(|i| !i.dirs.is_empty())
            })
            .clone()
    });
    match index {
        Some(index) => index_subdirs(&index, size, contexts),
        None => theme_subdirs(size, contexts),
    }
}

/// Icon-theme contexts probed by [`lookup`] (application icons).
const APP_CONTEXTS: &[&str] = &["apps"];
/// Contexts probed by [`lookup_status`]: tray icons live in `status` or
/// `panel` (Papirus) as often as in `apps`.
const STATUS_CONTEXTS: &[&str] = &["status", "panel", "apps", "devices"];

/// Find the best file for application icon `name` at roughly `size` pixels.
pub fn lookup(name: &str, size: u16) -> Option<PathBuf> {
    lookup_cached(name, size, APP_CONTEXTS)
}

/// Like [`lookup`], but for status/tray icons (`status`, `panel`, `apps`
/// and `devices` contexts).
pub fn lookup_status(name: &str, size: u16) -> Option<PathBuf> {
    lookup_cached(name, size, STATUS_CONTEXTS)
}

fn lookup_cached(name: &str, size: u16, contexts: &'static [&'static str]) -> Option<PathBuf> {
    type Cache = Mutex<HashMap<(String, u16, usize), Option<PathBuf>>>;
    static CACHE: OnceLock<Cache> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    // The context list is a static, so its address identifies it.
    let key = (name.to_string(), size, contexts.as_ptr() as usize);
    if let Some(hit) = cache.lock().ok().and_then(|c| c.get(&key).cloned()) {
        return hit;
    }
    let found = lookup_uncached(name, size, contexts);
    if let Ok(mut c) = cache.lock() {
        c.insert(key, found.clone());
    }
    found
}

fn lookup_uncached(name: &str, size: u16, contexts: &[&str]) -> Option<PathBuf> {
    let as_path = Path::new(name);
    if as_path.is_absolute() {
        return as_path.exists().then(|| as_path.to_path_buf());
    }
    // Some entries wrongly include an extension in `Icon=`.
    let stem = name
        .strip_suffix(".png")
        .or_else(|| name.strip_suffix(".svg"))
        .or_else(|| name.strip_suffix(".xpm"))
        .unwrap_or(name);

    let bases = icon_base_dirs();
    for theme in themes() {
        for base in &bases {
            let theme_dir = base.join(theme);
            if !theme_dir.is_dir() {
                continue;
            }
            for sub in &subdirs_for(&theme_dir, size, contexts) {
                for ext in ["svg", "png"] {
                    let candidate = theme_dir.join(sub).join(format!("{stem}.{ext}"));
                    if candidate.is_file() {
                        return Some(candidate);
                    }
                }
            }
        }
    }
    for dir in crate::desktop::data_dirs() {
        for ext in ["svg", "png"] {
            let candidate = dir.join("pixmaps").join(format!("{stem}.{ext}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
    }
    None
}

/// Find icon `name` inside one directory: directly in it, or in an
/// icon-theme layout below it (`22x22/apps/…`, `hicolor/22x22/status/…`).
/// Used for a tray item's private `IconThemePath`; not cached.
pub fn lookup_in_dir(dir: &Path, name: &str, size: u16) -> Option<PathBuf> {
    let mut candidates = vec![dir.to_path_buf()];
    for sub in theme_subdirs(size, STATUS_CONTEXTS) {
        candidates.push(dir.join(&sub));
        candidates.push(dir.join("hicolor").join(&sub));
    }
    candidates.into_iter().find_map(|base| {
        ["svg", "png"]
            .into_iter()
            .map(|ext| base.join(format!("{name}.{ext}")))
            .find(|c| c.is_file())
    })
}

/// Sub-directories of an icon theme to probe for `contexts`, best size first.
fn theme_subdirs(size: u16, contexts: &[&str]) -> Vec<String> {
    let sizes = preferred_sizes(size);
    let mut subdirs = Vec::new();
    for ctx in contexts {
        subdirs.push(format!("scalable/{ctx}"));
        for s in &sizes {
            subdirs.push(format!("{s}x{s}/{ctx}")); // hicolor, Papirus, Adwaita
            subdirs.push(format!("{ctx}/{s}")); // breeze
        }
        subdirs.push(format!("{ctx}/scalable")); // WhiteSur, Tela
        subdirs.push(format!("symbolic/{ctx}"));
    }
    subdirs
}

/// Sizes to probe, closest-but-not-smaller first, then larger, then smaller.
fn preferred_sizes(size: u16) -> Vec<u16> {
    const KNOWN: &[u16] = &[16, 22, 24, 32, 48, 64, 96, 128, 256, 512];
    let mut bigger: Vec<u16> = KNOWN.iter().copied().filter(|s| *s >= size).collect();
    let mut smaller: Vec<u16> = KNOWN.iter().copied().filter(|s| *s < size).collect();
    smaller.reverse();
    bigger.append(&mut smaller);
    bigger
}

#[cfg(test)]
mod tests {
    use super::*;

    const INDEX: &str = "[Icon Theme]\nName=WhiteSur-dark\nInherits=WhiteSur,hicolor\n\
        Directories=apps/22,apps/scalable,apps/symbolic,status/16,48x48/apps\n\n\
        [apps/22]\nSize=22\nContext=Applications\n\n\
        [apps/scalable]\nSize=48\nType=Scalable\nMinSize=16\nMaxSize=512\n\n\
        [apps/symbolic]\nSize=16\nType=Scalable\n\n\
        [48x48/apps]\nSize=48\n\n[status/16]\nSize=16\n";

    #[test]
    fn index_theme_directories_and_inherits() {
        let index = parse_index(INDEX);
        assert_eq!(index.inherits, ["WhiteSur", "hicolor"]);
        assert_eq!(
            index_subdirs(&index, 44, &["apps"]),
            ["apps/scalable", "48x48/apps", "apps/22", "apps/symbolic"]
        );
        assert_eq!(index_subdirs(&index, 16, &["status"]), ["status/16"]);
    }

    #[test]
    fn theme_chain_follows_inherits_with_hicolor_last() {
        let chain = theme_chain(
            vec!["WhiteSur-dark".into(), "Papirus".into()],
            |name| match name {
                "WhiteSur-dark" => vec!["hicolor".into(), "breeze".into()],
                "breeze" => vec!["hicolor".into()],
                _ => Vec::new(),
            },
        );
        assert_eq!(chain, ["WhiteSur-dark", "Papirus", "breeze", "hicolor"]);
    }

    #[test]
    fn size_preference_prefers_exact_then_larger() {
        assert_eq!(&preferred_sizes(48)[..3], &[48, 64, 96]);
        assert_eq!(*preferred_sizes(48).last().unwrap(), 16);
    }
}
