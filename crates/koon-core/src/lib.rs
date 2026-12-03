//! Shared building blocks for the Kōon desktop shell.
//!
//! Every shell component (`koon-panel`, `koon-dock`, `koon-launcher`,
//! `koon-notify`, `koon-lock`, `koon-greeter`, `koon-welcome`) depends on this crate so that
//! colours, widget styles, desktop-entry handling and system integration
//! behave identically everywhere.
//!
//! | Module         | Responsibility                                              |
//! |----------------|-------------------------------------------------------------|
//! | [`theme`]      | Kōon Dark palette, iced `Theme` and widget style functions  |
//! | [`widgets`]    | Reusable tiles, sliders, clock header, avatar, media card   |
//! | [`icons`]      | Built-in symbolic SVG icons + freedesktop icon-theme lookup |
//! | [`desktop`]    | `.desktop` file discovery, parsing and search scoring       |
//! | [`sessions`]   | Wayland session discovery for the greeter                   |
//! | [`launch`]     | Detached process spawning (desktop entries, shell commands) |
//! | [`config`]     | `~/.config/koon/shell.toml` loading                         |
//! | [`ipc`]        | Unix-socket IPC between shell components                    |
//! | [`dbus`]       | NetworkManager, UPower, logind, BlueZ, power profiles, MPRIS2, notification centre, system tray (SNI) |
//! | [`audio`]      | Volume and output devices via PipeWire (`wpctl`) / `pactl`  |
//! | [`brightness`] | Backlight via sysfs + logind (`brightnessctl` fallback)     |
//! | [`pam`]        | Password checks through runtime-loaded Linux-PAM            |
//! | [`users`]      | Local accounts and avatars                                  |
//! | [`keyboard`]   | Caps Lock detection and keyboard layout name                |
//! | [`locale`]     | System locale for localised dates                           |
//! | [`toplevel`]   | Open windows via `wlr-foreign-toplevel-management`          |
//! | [`setup`]      | First-run setup: session language/keyboard, welcome flag   |

// Version pins only: see the WORKAROUND note in the workspace Cargo.toml.
use winit_common as _;
use winit_core as _;

pub mod audio;
pub mod brightness;
pub mod config;
pub mod dbus;
pub mod desktop;
pub mod icons;
pub mod ipc;
pub mod keyboard;
pub mod launch;
pub mod locale;
pub mod pam;
pub mod sessions;
pub mod setup;
pub mod theme;
pub mod toplevel;
pub mod users;
pub mod widgets;

/// Initialise logging for a shell component. Honours `RUST_LOG`
/// (defaults to `info` for Kōon crates, `warn` for everything else).
pub fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,koon_core=info,koon_panel=info,koon_dock=info,koon_launcher=info,\
         koon_notify=info,koon_lock=info,koon_greeter=info,koon_welcome=info",
    ))
    .init();
}
