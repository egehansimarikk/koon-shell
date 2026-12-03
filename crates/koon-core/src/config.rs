//! User configuration (`~/.config/koon/shell.toml`).
//!
//! Lookup order: `$XDG_CONFIG_HOME/koon/shell.toml`, then
//! `/etc/xdg/koon/shell.toml`, then `/usr/share/koon-shell/shell.toml`.
//! Missing keys fall back to the defaults below, so a partial file is fine.

use std::path::PathBuf;

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Terminal used for `Terminal=true` apps (invoked as `<terminal> -e <cmd>`).
    pub terminal: String,
    /// Command for the "Lock" entry of the session menu.
    pub lock_command: String,
    pub panel: PanelConfig,
    pub dock: DockConfig,
    pub launcher: LauncherConfig,
    pub notify: NotifyConfig,
    pub osd: OsdConfig,
    pub lock: LockConfig,
    pub greeter: GreeterConfig,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PanelConfig {
    /// `strftime` format of the clock.
    pub clock_format: String,
    /// `strftime` format of the date next to the clock.
    pub date_format: String,
    /// Seconds between network / battery / volume refreshes.
    pub status_interval_secs: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct DockConfig {
    /// Desktop file IDs pinned to the dock, in order. Entries that are not
    /// installed are skipped silently.
    pub pinned: Vec<String>,
    /// Icon size in logical pixels.
    pub icon_size: u16,
    /// Reserve screen space so maximised windows don't cover the dock.
    pub exclusive: bool,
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
    /// Start with Do Not Disturb enabled.
    pub do_not_disturb: bool,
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
            terminal: "foot".into(),
            lock_command: "koon-lock".into(),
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
            status_interval_secs: 3,
        }
    }
}

impl Default for DockConfig {
    fn default() -> Self {
        Self {
            pinned: [
                "org.gnome.Nautilus.desktop",
                "org.kde.dolphin.desktop",
                "pcmanfm-qt.desktop",
                "firefox.desktop",
                "org.mozilla.firefox.desktop",
                "foot.desktop",
                "org.gnome.Console.desktop",
                "org.kde.konsole.desktop",
                "org.gnome.TextEditor.desktop",
                "org.kde.kate.desktop",
                "code.desktop",
            ]
            .into_iter()
            .map(String::from)
            .collect(),
            icon_size: 44,
            exclusive: true,
        }
    }
}

impl Default for LauncherConfig {
    fn default() -> Self {
        Self {
            width: 640,
            height: 460,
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
        assert_eq!(cfg.terminal, "foot");
        assert_eq!(cfg.lock_command, "koon-lock");
        assert_eq!(cfg.notify.max_visible, 3);
        assert_eq!(cfg.osd.timeout_ms, 1500);
    }

    #[test]
    fn shipped_example_parses() {
        let raw = include_str!("../../../assets/config/shell.toml");
        toml::from_str::<Config>(raw).expect("assets/config/shell.toml must parse");
    }
}
