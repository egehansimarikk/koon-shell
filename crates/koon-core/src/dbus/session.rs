//! Session and power actions.
//!
//! Suspend / reboot / power-off go through `org.freedesktop.login1` on the
//! system bus (polkit decides whether the user may do it). Locking runs the
//! configured locker; logging out asks labwc to exit, which ends the session.

use super::system_bus;

const LOGIN1: &str = "org.freedesktop.login1";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SessionAction {
    Lock,
    Logout,
    Suspend,
    Reboot,
    PowerOff,
}

impl SessionAction {
    pub const ALL: [SessionAction; 5] = [
        SessionAction::Lock,
        SessionAction::Suspend,
        SessionAction::Logout,
        SessionAction::Reboot,
        SessionAction::PowerOff,
    ];

    pub fn label(self) -> &'static str {
        match self {
            SessionAction::Lock => "Lock",
            SessionAction::Logout => "Log Out",
            SessionAction::Suspend => "Suspend",
            SessionAction::Reboot => "Restart",
            SessionAction::PowerOff => "Shut Down",
        }
    }
}

/// Perform `action`. `lock_command` is the shell command used for locking.
pub async fn perform(action: SessionAction, lock_command: &str) -> Result<(), String> {
    match action {
        SessionAction::Lock => {
            crate::launch::spawn_shell(lock_command, None).map_err(|e| e.to_string())
        }
        SessionAction::Logout => {
            // labwc exits cleanly on SIGTERM; `labwc --exit` uses $LABWC_PID.
            crate::launch::spawn_shell("labwc --exit", None).map_err(|e| e.to_string())
        }
        SessionAction::Suspend => login1("Suspend").await,
        SessionAction::Reboot => login1("Reboot").await,
        SessionAction::PowerOff => login1("PowerOff").await,
    }
}

async fn login1(method: &str) -> Result<(), String> {
    let conn = system_bus().await.map_err(|e| e.to_string())?;
    let proxy = zbus::Proxy::new(conn, LOGIN1, LOGIN1_PATH, LOGIN1_MANAGER)
        .await
        .map_err(|e| e.to_string())?;
    // `interactive = true` lets polkit prompt if authentication is required.
    proxy
        .call_method(method, &(true,))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}
