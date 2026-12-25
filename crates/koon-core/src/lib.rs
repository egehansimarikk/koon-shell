//! Shared building blocks for the Kōon desktop shell.
//!
//! Every shell component (`koon-panel`, `koon-dock`, `koon-launcher`,
//! `koon-notify`, `koon-lock`, `koon-greeter`, `koon-polkit-agent`,
//! `koon-welcome`, `koon-settings`) depends on this crate so that colours,
//! widget styles, desktop-entry handling and system integration behave
//! identically everywhere.
//!
//! | Module         | Responsibility                                              |
//! |----------------|-------------------------------------------------------------|
//! | [`autostart`]  | Apps started at login (the session's `autostart` script)  |
//! | [`accent`]     | Wallpaper accent from `koon-wall` (`theme.json` + signal)   |
//! | [`anim`]       | Tweens, easing curves, frame subscription, `Transform` widget |
//! | [`theme`]      | Design tokens, iced `Theme` and widget style functions      |
//! | [`fonts`]      | UI and monospace font selection                             |
//! | [`widgets`]    | Reusable tiles, sliders, clock header, avatar, media card   |
//! | [`icons`]      | Built-in symbolic SVG icons + freedesktop icon-theme lookup |
//! | [`desktop`]    | `.desktop` file discovery, parsing and fuzzy search scoring |
//! | [`history`]    | Launcher frecency history (`~/.local/state/koon-shell`)     |
//! | [`calc`]       | Expression evaluator for the launcher calculator            |
//! | [`sessions`]   | Wayland session discovery for the greeter                   |
//! | [`launch`]     | Detached process spawning (desktop entries, shell commands) |
//! | [`config`]     | `~/.config/koon/shell.toml` loading and comment-preserving edits |
//! | [`ipc`]        | Unix-socket IPC between shell components                    |
//! | [`dbus`]       | NetworkManager, UPower, logind, BlueZ, power profiles, MPRIS2, notification centre, system tray (SNI), live config reload, koon-apps services |
//! | [`audio`]      | Volume and output devices via PipeWire (`wpctl`) / `pactl`  |
//! | [`brightness`] | Backlight via sysfs + logind (`brightnessctl` fallback)     |
//! | [`pam`]        | Password checks through runtime-loaded Linux-PAM            |
//! | [`users`]      | Local accounts and avatars                                  |
//! | [`night_light`] | Colour temperature via `wlsunset`                        |
//! | [`keyboard`]   | Caps Lock detection and keyboard layout name                |
//! | [`locale`]     | System locale for localised dates                           |
//! | [`toplevel`]   | Open windows via `wlr-foreign-toplevel-management`          |
//! | [`workspace`]  | Workspaces via `ext-workspace-v1`                           |
//! | [`setup`]      | Session language/keyboard, wallpaper, pointer, welcome flag |
//! | [`state`]      | Runtime state kept across logins (Do Not Disturb)           |
//! | [`display`]    | Monitors: modes and scale via `wlr-randr`                   |
//! | [`sysinfo`]    | OS / CPU / GPU / memory summary for the About page          |

// Version pins only: see the WORKAROUND note in the workspace Cargo.toml.
use winit_common as _;
use winit_core as _;

pub mod accent;
pub mod anim;
pub mod audio;
pub mod autostart;
pub mod brightness;
pub mod calc;
pub mod clock;
pub mod config;
pub mod dbus;
pub mod desktop;
pub mod display;
pub mod dock_pins;
pub mod fonts;
pub mod history;
pub mod icons;
pub mod ipc;
pub mod keybinds;
pub mod keyboard;
pub mod launch;
pub mod locale;
pub mod night_light;
pub mod outputs;
pub mod pam;
pub mod perf;
pub mod sessions;
pub mod setup;
pub mod state;
pub mod sysinfo;
pub mod theme;
pub mod toplevel;
pub mod users;
pub mod wayfire;
pub mod widgets;
pub mod workspace;

/// Initialise logging for a shell component. Honours `RUST_LOG`
/// (defaults to `info` for Kōon crates, `warn` for everything else).
pub fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,koon_core=info,koon_panel=info,koon_dock=info,koon_launcher=info,\
         koon_notify=info,koon_lock=info,koon_greeter=info,koon_welcome=info,\
         koon_settings=info,koon_polkit_agent=info",
    ))
    .init();
}
