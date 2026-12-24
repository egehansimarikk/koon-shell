//! User configuration (`~/.config/koon/shell.toml`).
//!
//! Lookup order: `$XDG_CONFIG_HOME/koon/shell.toml`, then
//! `/etc/xdg/koon/shell.toml`, then `/usr/share/koon-shell/shell.toml`.
//! Missing keys fall back to the defaults below, so a partial file is fine.
//!
//! `koon-settings` writes the user file with [`save_patch`], which edits
//! single keys in place (comments and layout survive), then broadcasts
//! `org.koon.Shell.ReloadConfig` ([`crate::dbus::shell`]) so the running
//! panel, dock and notification centre call [`Config::load`] again.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Terminal used for `Terminal=true` apps (invoked as `<terminal> -e <cmd>`).
    pub terminal: String,
    /// Command for the "Lock" entry of the session menu.
    pub lock_command: String,
    pub appearance: AppearanceConfig,
    pub panel: PanelConfig,
    pub dock: DockConfig,
    pub launcher: LauncherConfig,
    pub notify: NotifyConfig,
    pub osd: OsdConfig,
    pub lock: LockConfig,
    pub greeter: GreeterConfig,
}

/// Accent colour: follow the wallpaper, or pin a preset (the colours live in
/// `theme::palette`) or any `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(try_from = "String")]
pub enum Accent {
    /// The `koon-wall` wallpaper accent ([`crate::accent`]), the neutral
    /// fallback without one.
    #[default]
    Auto,
    Sky,
    Indigo,
    Emerald,
    Rose,
    Amber,
    /// `0xRRGGBB`.
    Custom(u32),
}

impl Accent {
    /// Everything `koon-settings` offers as a swatch.
    pub const ALL: [Accent; 6] = [
        Accent::Auto,
        Accent::Sky,
        Accent::Indigo,
        Accent::Emerald,
        Accent::Rose,
        Accent::Amber,
    ];

    /// The value written to `shell.toml`.
    pub fn as_str(self) -> Cow<'static, str> {
        Cow::Borrowed(match self {
            Accent::Auto => "auto",
            Accent::Sky => "sky",
            Accent::Indigo => "indigo",
            Accent::Emerald => "emerald",
            Accent::Rose => "rose",
            Accent::Amber => "amber",
            Accent::Custom(rgb) => return Cow::Owned(format!("#{rgb:06x}")),
        })
    }
}

impl TryFrom<String> for Accent {
    type Error = String;

    fn try_from(value: String) -> Result<Self, Self::Error> {
        let value = value.trim();
        Accent::ALL
            .into_iter()
            .find(|a| a.as_str() == value)
            .or_else(|| {
                value
                    .starts_with('#')
                    .then(|| crate::accent::parse_hex(value))
                    .flatten()
                    .map(Accent::Custom)
            })
            .ok_or_else(|| {
                format!(
                    "unknown accent \"{value}\": expected auto, sky, indigo, emerald, rose, \
                     amber or #rrggbb"
                )
            })
    }
}

/// How animations play.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Motion {
    /// The tuned springs and durations.
    #[default]
    Smooth,
    /// Snappier: shorter durations, stiffer springs.
    Fast,
    /// No motion: every animation jumps to its end.
    Reduced,
}

impl Motion {
    pub const ALL: [Motion; 3] = [Motion::Smooth, Motion::Fast, Motion::Reduced];

    pub fn as_str(self) -> &'static str {
        match self {
            Motion::Smooth => "smooth",
            Motion::Fast => "fast",
            Motion::Reduced => "reduced",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct AppearanceConfig {
    pub accent: Accent,
    /// Opacity of the blurred surfaces (panel, dock, launcher, lock card),
    /// 0.50–0.95.
    pub glass_opacity: f32,
    /// Compositor blur. Without it those surfaces are nearly opaque.
    pub blur: bool,
    /// UI font family; empty = Inter ([`crate::fonts`]). Read at start-up.
    pub font: String,
    pub motion: Motion,
    /// Performance mode for old hardware: always run in light mode
    /// ([`crate::perf`]).
    pub performance_mode: bool,
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            accent: Accent::Auto,
            glass_opacity: GLASS_OPACITY_DEFAULT,
            blur: true,
            font: String::new(),
            motion: Motion::Smooth,
            performance_mode: false,
        }
    }
}

/// Default and allowed range of `[appearance].glass_opacity`.
pub const GLASS_OPACITY_DEFAULT: f32 = 0.78;
pub const GLASS_OPACITY_RANGE: (f32, f32) = (0.50, 0.95);

impl AppearanceConfig {
    /// `glass_opacity` clamped to [`GLASS_OPACITY_RANGE`].
    pub fn glass(&self) -> f32 {
        let (lo, hi) = GLASS_OPACITY_RANGE;
        if self.glass_opacity.is_finite() {
            self.glass_opacity.clamp(lo, hi)
        } else {
            GLASS_OPACITY_DEFAULT
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    /// `strftime` format of the clock.
    pub clock_format: String,
    /// `strftime` format of the date next to the clock.
    pub date_format: String,
    /// Show the date next to the clock.
    pub show_date: bool,
    /// Workspace pills (when the compositor has more than one workspace).
    pub show_workspaces: bool,
    /// System tray icons.
    pub show_tray: bool,
    /// Percentage next to the battery icon.
    pub show_battery_percent: bool,
    /// Network icon.
    pub show_network: bool,
    /// Volume icon.
    pub show_volume: bool,
    /// Seconds between volume refreshes on systems without `pactl`, the only
    /// ones where the panel can't follow the changes as they happen.
    pub status_interval_secs: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    /// Desktop file IDs pinned to the dock, in order. Entries that are not
    /// installed are skipped silently; `a.desktop|b.desktop` pins the first
    /// installed alternative ([`crate::dock_pins::resolve`]).
    pub pinned: Vec<String>,
    /// Icon size in logical pixels; the dock is 12 px taller.
    pub icon_size: u16,
    /// Reserve screen space so maximised windows don't cover the dock.
    /// Ignored when `intelli_hide` is on.
    pub exclusive: bool,
    /// Slide the dock off-screen while the focused window is maximised or
    /// fullscreen; touching the bottom screen edge brings it back.
    pub intelli_hide: bool,
    /// Icons near the pointer grow and lift (the "wave").
    pub magnification: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LauncherConfig {
    pub width: u32,
    pub height: u32,
    pub max_results: usize,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct NotifyConfig {
    /// Popup lifetime when the sender doesn't set one (milliseconds).
    pub default_timeout_ms: u32,
    /// Popups shown at once; older ones stay in history only.
    pub max_visible: usize,
    /// Notifications kept in the history drawer.
    pub history_limit: usize,
    /// Do Not Disturb at first start. Afterwards the last toggle is kept
    /// in `~/.local/state/koon-shell/dnd-state.json` ([`crate::state`]).
    pub do_not_disturb: bool,
    /// Corner of the popup stack.
    pub position: NotifyPosition,
}

/// Where notification popups appear.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum NotifyPosition {
    #[default]
    TopRight,
    BottomRight,
}

impl NotifyPosition {
    pub fn as_str(self) -> &'static str {
        match self {
            NotifyPosition::TopRight => "top-right",
            NotifyPosition::BottomRight => "bottom-right",
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct OsdConfig {
    /// How long the volume/brightness OSD stays up (milliseconds).
    pub timeout_ms: u64,
    /// Percentage step of the volume and brightness keys.
    pub step: u8,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LockConfig {
    /// PAM service; `/etc/pam.d/<service>` must exist, otherwise `login`
    /// is used.
    pub pam_service: String,
    /// Background image; empty uses `$KOON_WALLPAPER`, then a gradient.
    pub wallpaper: String,
    pub clock_format: String,
    pub date_format: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct GreeterConfig {
    /// Session (file stem in `/usr/share/wayland-sessions`) preselected.
    pub default_session: String,
    /// Background image; empty uses a gradient.
    pub wallpaper: String,
    pub clock_format: String,
    pub date_format: String,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            terminal: "kitty".into(),
            lock_command: "koon-lock".into(),
            appearance: AppearanceConfig::default(),
            panel: PanelConfig::default(),
            dock: DockConfig::default(),
            launcher: LauncherConfig::default(),
            notify: NotifyConfig::default(),
            osd: OsdConfig::default(),
            lock: LockConfig::default(),
            greeter: GreeterConfig::default(),
        }
    }
}

impl Default for PanelConfig {
    fn default() -> Self {
        Self {
            clock_format: "%H:%M".into(),
            date_format: "%a %e %b".into(),
            show_date: true,
            show_workspaces: true,
            show_tray: true,
            show_battery_percent: true,
            show_network: true,
            show_volume: true,
            status_interval_secs: 3,
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            pinned: [
                "koon-settings.desktop",
                // File manager.
                "org.gnome.Nautilus.desktop|org.kde.dolphin.desktop|pcmanfm-qt.desktop\
                 |thunar.desktop|nemo.desktop",
                // Browser: distribution packages first, then Flatpaks.
                "firefox.desktop|firefox-esr.desktop|org.mozilla.firefox.desktop\
                 |chromium.desktop|chromium-browser.desktop|org.chromium.Chromium.desktop\
                 |google-chrome.desktop|com.google.Chrome.desktop\
                 |brave-browser.desktop|com.brave.Browser.desktop\
                 |librewolf.desktop|io.gitlab.librewolf-community.desktop\
                 |zen.desktop|app.zen_browser.zen.desktop\
                 |vivaldi-stable.desktop|org.gnome.Epiphany.desktop",
                // Terminal.
                "kitty.desktop|foot.desktop|org.gnome.Ptyxis.desktop|org.gnome.Console.desktop\
                 |org.kde.konsole.desktop|Alacritty.desktop",
                // Text editor.
                "org.gnome.TextEditor.desktop|org.kde.kate.desktop",
                "code.desktop",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            icon_size: 42,
            exclusive: true,
            intelli_hide: false,
            magnification: true,
        }
    }
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            width: 600,
            height: 480,
            max_results: 50,
        }
    }
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self {
            default_timeout_ms: 5000,
            max_visible: 3,
            history_limit: 100,
            do_not_disturb: false,
            position: NotifyPosition::TopRight,
        }
    }
}

impl Default for OsdConfig {
    fn default() -> Self {
        Self {
            timeout_ms: 1500,
            step: 5,
        }
    }
}

impl Default for LockConfig {
    fn default() -> Self {
        Self {
            pam_service: "koon-lock".into(),
            wallpaper: String::new(),
            clock_format: "%H:%M".into(),
            date_format: "%A, %e %B".into(),
        }
    }
}

impl Default for GreeterConfig {
    fn default() -> Self {
        Self {
            default_session: crate::sessions::DEFAULT_SESSION_ID.into(),
            wallpaper: String::new(),
            clock_format: "%H:%M".into(),
            date_format: "%A, %e %B".into(),
        }
    }
}

/// Resolve a wallpaper setting: the configured path, then `$KOON_WALLPAPER`.
pub fn wallpaper_path(configured: &str) -> Option<PathBuf> {
    let configured = configured.trim();
    let from_env = std::env::var("KOON_WALLPAPER").unwrap_or_default();
    [configured, from_env.trim()]
        .into_iter()
        .filter(|p| !p.is_empty())
        .map(PathBuf::from)
        .find(|p| p.is_file())
}

/// `$XDG_CONFIG_HOME`, else `~/.config`.
pub(crate) fn config_home() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
}

/// Candidate config files, highest priority first.
pub fn candidate_paths() -> Vec<PathBuf> {
    vec![
        config_home().join("koon/shell.toml"),
        PathBuf::from("/etc/xdg/koon/shell.toml"),
        PathBuf::from("/usr/share/koon-shell/shell.toml"),
    ]
}

/// The per-user config file, the one [`save_patch`] writes.
pub fn user_path() -> PathBuf {
    config_home().join("koon/shell.toml")
}

/// A value written by [`save_patch`].
#[derive(Debug, Clone, PartialEq)]
pub enum ConfigValue {
    Bool(bool),
    Int(i64),
    Float(f64),
    Str(String),
}

impl From<bool> for ConfigValue {
    fn from(v: bool) -> Self {
        ConfigValue::Bool(v)
    }
}

impl From<i64> for ConfigValue {
    fn from(v: i64) -> Self {
        ConfigValue::Int(v)
    }
}

impl From<f64> for ConfigValue {
    fn from(v: f64) -> Self {
        ConfigValue::Float(v)
    }
}

impl From<&str> for ConfigValue {
    fn from(v: &str) -> Self {
        ConfigValue::Str(v.into())
    }
}

impl From<Cow<'_, str>> for ConfigValue {
    fn from(v: Cow<'_, str>) -> Self {
        ConfigValue::Str(v.into_owned())
    }
}

impl From<String> for ConfigValue {
    fn from(v: String) -> Self {
        ConfigValue::Str(v)
    }
}

/// One key to set: `section` (`""` for top-level keys), `key`, value.
#[derive(Debug, Clone, PartialEq)]
pub struct ConfigEdit {
    pub section: &'static str,
    pub key: &'static str,
    pub value: ConfigValue,
}

impl ConfigEdit {
    pub fn new(section: &'static str, key: &'static str, value: impl Into<ConfigValue>) -> Self {
        Self {
            section,
            key,
            value: value.into(),
        }
    }
}

/// Apply `edits` to the TOML text `src`, keeping comments, key order and
/// formatting of everything else. Missing sections and keys are appended.
pub fn patch_document(src: &str, edits: &[ConfigEdit]) -> Result<String, String> {
    let mut doc: toml_edit::DocumentMut = src.parse().map_err(|e| format!("{e}"))?;
    for edit in edits {
        let value = match &edit.value {
            ConfigValue::Bool(v) => toml_edit::value(*v),
            ConfigValue::Int(v) => toml_edit::value(*v),
            // Two decimals: sliders don't need more, and 0.8200000047 is ugly.
            ConfigValue::Float(v) => toml_edit::value((v * 100.0).round() / 100.0),
            ConfigValue::Str(v) => toml_edit::value(v.as_str()),
        };
        let table = if edit.section.is_empty() {
            doc.as_table_mut()
        } else {
            let entry = doc
                .entry(edit.section)
                .or_insert_with(toml_edit::table)
                .as_table_mut()
                .ok_or_else(|| format!("[{}] is not a table", edit.section))?;
            entry.set_implicit(false);
            entry
        };
        match table.get_mut(edit.key) {
            // Replace the value but keep its surrounding whitespace/comment.
            Some(item) if item.is_value() => {
                let decor = item.as_value().map(|v| v.decor().clone());
                *item = value;
                if let (Some(decor), Some(v)) = (decor, item.as_value_mut()) {
                    *v.decor_mut() = decor;
                }
            }
            _ => {
                table.insert(edit.key, value);
            }
        }
    }
    let out = doc.to_string();
    // Never write something the shell would reject.
    toml::from_str::<Config>(&out).map_err(|e| format!("result does not parse: {e}"))?;
    Ok(out)
}

/// Write `edits` to [`user_path`] atomically (temp file + rename). Without
/// a user file, the active system file (or nothing) is the starting point,
/// so its documented defaults carry over. Blocking: call it from
/// `tokio::task::spawn_blocking`.
pub fn save_patch(edits: &[ConfigEdit]) -> Result<PathBuf, String> {
    // Two changes in quick succession must not start from the same file.
    static WRITING: Mutex<()> = Mutex::new(());
    let _writing = WRITING.lock().unwrap_or_else(|e| e.into_inner());
    let path = user_path();
    let src = match std::fs::read_to_string(&path) {
        Ok(src) => src,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => candidate_paths()
            .iter()
            .skip(1)
            .find_map(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default(),
        Err(err) => return Err(format!("{}: {err}", path.display())),
    };
    let out = patch_document(&src, edits)?;
    write_atomic(&path, &out).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
}

fn write_atomic(path: &Path, data: &str) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("toml.tmp");
    std::fs::write(&tmp, data)?;
    std::fs::rename(&tmp, path)
}

impl Config {
    /// Load the first config file that exists; log and fall back to
    /// defaults on parse errors so a typo never takes the shell down.
    pub fn load() -> Self {
        for path in candidate_paths() {
            let Ok(raw) = std::fs::read_to_string(&path) else {
                continue;
            };
            match toml::from_str::<Config>(&raw) {
                Ok(cfg) => {
                    log::info!("loaded config from {}", path.display());
                    return cfg;
                }
                Err(err) => {
                    log::error!("ignoring invalid config {}: {err}", path.display());
                    break;
                }
            }
        }
        Config::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_config_uses_defaults() {
        let cfg: Config = toml::from_str("[dock]\nicon_size = 32\n").unwrap();
        assert_eq!(cfg.dock.icon_size, 32);
        assert_eq!(cfg.panel.clock_format, "%H:%M");
        assert_eq!(cfg.terminal, "kitty");
        assert_eq!(cfg.lock_command, "koon-lock");
        assert_eq!(cfg.notify.max_visible, 3);
        assert_eq!(cfg.osd.timeout_ms, 1500);
    }

    #[test]
    fn new_sections_parse() {
        let cfg: Config = toml::from_str(
            "[appearance]\naccent = \"rose\"\nglass_opacity = 2.0\nmotion = \"reduced\"\n\
             performance_mode = true\n\
             [notify]\nposition = \"bottom-right\"\n",
        )
        .unwrap();
        assert_eq!(cfg.appearance.accent, Accent::Rose);
        assert_eq!(cfg.appearance.motion, Motion::Reduced);
        assert!(cfg.appearance.performance_mode);
        assert_eq!(cfg.appearance.glass(), GLASS_OPACITY_RANGE.1);
        assert_eq!(cfg.notify.position, NotifyPosition::BottomRight);
        assert!(cfg.dock.magnification);
        assert!(cfg.panel.show_tray);
    }

    #[test]
    fn patch_keeps_comments_and_adds_keys() {
        let src = "# my config\nterminal = \"foot\" # keep me\n\n[dock]\n# size\nicon_size = 44\n";
        let out = patch_document(
            src,
            &[
                ConfigEdit::new("dock", "icon_size", 52_i64),
                ConfigEdit::new("dock", "magnification", false),
                ConfigEdit::new("appearance", "accent", Accent::Amber.as_str()),
                ConfigEdit::new("appearance", "glass_opacity", 0.7000001_f64),
                ConfigEdit::new("", "terminal", "kitty"),
            ],
        )
        .unwrap();
        assert!(out.contains("# my config"));
        assert!(out.contains("# keep me"));
        assert!(out.contains("# size"));
        let cfg: Config = toml::from_str(&out).unwrap();
        assert_eq!(cfg.dock.icon_size, 52);
        assert!(!cfg.dock.magnification);
        assert_eq!(cfg.appearance.accent, Accent::Amber);
        assert_eq!(cfg.appearance.glass_opacity, 0.7);
        assert_eq!(cfg.terminal, "kitty");
    }

    #[test]
    fn patch_rejects_invalid_results() {
        // A string where a number belongs would make the shell fall back to
        // defaults, so it must not be written.
        assert!(patch_document("", &[ConfigEdit::new("dock", "icon_size", "big")]).is_err());
        assert!(patch_document("not = [valid", &[]).is_err());
    }

    #[test]
    fn shipped_example_parses() {
        let raw = include_str!("../../../assets/config/shell.toml");
        toml::from_str::<Config>(raw).expect("assets/config/shell.toml must parse");
    }
}
