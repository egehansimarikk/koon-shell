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

impl Default for Config {
    fn default() -> Self {
        Self {
            terminal: "foot".into(),
            lock_command: "swaylock -f -c 111217".into(),
            panel: PanelConfig::default(),
            dock: DockConfig::default(),
            launcher: LauncherConfig::default(),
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

fn config_home() -> PathBuf {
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
    }

    #[test]
    fn shipped_example_parses() {
        let raw = include_str!("../../../assets/config/shell.toml");
        toml::from_str::<Config>(raw).expect("assets/config/shell.toml must parse");
    }
}
