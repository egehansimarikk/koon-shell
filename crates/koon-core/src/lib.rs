//! Shared building blocks for the Kōon desktop shell.
//!
//! Every shell component (`koon-panel`, `koon-dock`, `koon-launcher`) depends
//! on this crate so that colours, widget styles, desktop-entry handling and
//! system integration behave identically everywhere.
//!
//! | Module       | Responsibility                                              |
//! |--------------|-------------------------------------------------------------|
//! | [`theme`]    | Kōon Dark palette, iced `Theme` and widget style functions  |
//! | [`icons`]    | Built-in symbolic SVG icons + freedesktop icon-theme lookup |
//! | [`desktop`]  | `.desktop` file discovery, parsing and search scoring       |
//! | [`launch`]   | Detached process spawning (desktop entries, shell commands) |
//! | [`config`]   | `~/.config/koon/shell.toml` loading                         |
//! | [`ipc`]      | Unix-socket IPC between shell components                    |
//! | [`dbus`]     | NetworkManager, UPower and logind over the system bus       |
//! | [`audio`]    | Default sink volume via PipeWire (`wpctl`) / `pactl`        |
//! | [`toplevel`] | Open windows via `wlr-foreign-toplevel-management`          |

// Version pins only: see the WORKAROUND note in the workspace Cargo.toml.
use winit_common as _;
use winit_core as _;

pub mod audio;
pub mod config;
pub mod dbus;
pub mod desktop;
pub mod icons;
pub mod ipc;
pub mod launch;
pub mod theme;
pub mod toplevel;

/// Initialise logging for a shell component. Honours `RUST_LOG`
/// (defaults to `info` for Kōon crates, `warn` for everything else).
pub fn init_logging() {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(
        "warn,koon_core=info,koon_panel=info,koon_dock=info,koon_launcher=info",
    ))
    .init();
}
