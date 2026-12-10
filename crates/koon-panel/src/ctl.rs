//! `koon-panel --ctl <command>`: remote control for the running panel.
//!
//! The media keys of `wayfire.ini` (`[command]`) run e.g. `koon-panel --ctl volume-up`. The command is
//! sent over the panel's IPC socket so the panel can change the level and
//! show its OSD. If no panel is running, the action is performed directly
//! (without an OSD) so the keys keep working.

use koon_core::{audio, brightness, ipc};

use crate::osd::OsdKind;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    VolumeUp,
    VolumeDown,
    VolumeMute,
    BrightnessUp,
    BrightnessDown,
    QuickSettings,
    Notifications,
    /// Re-read `shell.toml` (koon-settings broadcasts this over D-Bus too).
    ReloadConfig,
}

impl Command {
    pub const ALL: [(&'static str, Command); 8] = [
        ("volume-up", Command::VolumeUp),
        ("volume-down", Command::VolumeDown),
        ("volume-mute", Command::VolumeMute),
        ("brightness-up", Command::BrightnessUp),
        ("brightness-down", Command::BrightnessDown),
        ("quick-settings", Command::QuickSettings),
        ("notifications", Command::Notifications),
        ("reload-config", Command::ReloadConfig),
    ];

    pub fn parse(s: &str) -> Option<Command> {
        Self::ALL
            .iter()
            .find(|(name, _)| *name == s.trim())
            .map(|(_, c)| *c)
    }
}

/// Client entry point; returns the process exit code.
pub fn run(arg: Option<&str>) -> i32 {
    let Some(cmd) = arg.and_then(Command::parse) else {
        let names: Vec<&str> = Command::ALL.iter().map(|(n, _)| *n).collect();
        eprintln!("usage: koon-panel --ctl <{}>", names.join("|"));
        return 2;
    };
    let name = arg.unwrap_or_default();
    if ipc::send(crate::IPC_NAME, name).is_ok() {
        return 0;
    }
    // No panel: do it ourselves.
    match cmd {
        Command::QuickSettings => {
            eprintln!("koon-panel is not running");
            1
        }
        // Nothing running to reload.
        Command::ReloadConfig => 0,
        cmd => {
            let runtime = match tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    eprintln!("cannot start runtime: {err}");
                    return 1;
                }
            };
            runtime.block_on(async {
                if cmd == Command::Notifications {
                    let _ = koon_core::dbus::notify_center::toggle_drawer().await;
                } else {
                    execute(cmd, 5).await;
                }
            });
            0
        }
    }
}

/// Perform a level command; returns what the OSD should show.
pub async fn execute(cmd: Command, step: i8) -> (OsdKind, Option<u8>, bool) {
    match cmd {
        Command::VolumeUp | Command::VolumeDown | Command::VolumeMute => {
            match cmd {
                Command::VolumeUp => audio::change(step).await,
                Command::VolumeDown => audio::change(-step).await,
                _ => audio::toggle_mute().await,
            }
            let vol = audio::get().await;
            (
                OsdKind::Volume,
                vol.map(|v| v.percent.min(100)),
                vol.is_some_and(|v| v.muted),
            )
        }
        Command::BrightnessUp => (OsdKind::Brightness, brightness::change(step).await, false),
        Command::BrightnessDown => (OsdKind::Brightness, brightness::change(-step).await, false),
        Command::QuickSettings | Command::Notifications | Command::ReloadConfig => {
            (OsdKind::Volume, None, false)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(Command::parse("volume-up"), Some(Command::VolumeUp));
        assert_eq!(
            Command::parse(" brightness-down\n"),
            Some(Command::BrightnessDown)
        );
        assert_eq!(Command::parse("reboot"), None);
    }
}
