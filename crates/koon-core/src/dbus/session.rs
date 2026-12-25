//! Session and power actions.
//!
//! Suspend / reboot / power-off go through `org.freedesktop.login1` on the
//! system bus (polkit decides whether the user may do it). Locking runs the
//! configured locker; logging out ends Wayfire
//! ([`crate::wayfire::exit_session`]), which ends the session.

use std::process::Stdio;
use std::time::Duration;

use super::patient_system_bus;

const LOGIN1: &str = "org.freedesktop.login1";
const LOGIN1_PATH: &str = "/org/freedesktop/login1";
const LOGIN1_MANAGER: &str = "org.freedesktop.login1.Manager";

const LOCKER: &str = "koon-lock";
/// Longer than `koon-lock --wait-locked` takes at most.
const LOCK_GRACE: Duration = Duration::from_secs(5);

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

/// Perform `action`. `lock_command` is the shell command used for locking;
/// if it fails, a notification says so.
pub async fn perform(action: SessionAction, lock_command: &str) -> Result<(), String> {
    match action {
        SessionAction::Lock => {
            let result = lock(confirming(lock_command), LOCK_GRACE).await;
            if let Err(why) = &result {
                // koon-lock reports its own failures, if it is there.
                let own = lock_command.trim() == LOCKER;
                if !own || crate::launch::find_in_path(LOCKER).is_none() {
                    alert_not_locked(why).await;
                }
            }
            result
        }
        SessionAction::Logout => {
            // Wayfire shuts down cleanly on SIGTERM.
            crate::wayfire::exit_session()
        }
        SessionAction::Suspend => login1("Suspend").await,
        SessionAction::Reboot => login1("Reboot").await,
        SessionAction::PowerOff => login1("PowerOff").await,
    }
}

/// Run the locker. Failing within `grace` is an error; one that is still
/// running then shows its lock screen.
async fn lock(command: &str, grace: Duration) -> Result<(), String> {
    if command.trim().is_empty() {
        return Err("no lock command is set".into());
    }
    let mut locker = tokio::process::Command::new("sh")
        .args(["-c", command])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        // Signals to the shell must not end the locker.
        .process_group(0)
        .spawn()
        .map_err(|e| e.to_string())?;
    match tokio::time::timeout(grace, locker.wait()).await {
        Err(_) => Ok(()),
        Ok(Ok(status)) if status.success() => Ok(()),
        Ok(Ok(status)) if status.code() == Some(127) => Err(format!("`{command}` not found")),
        Ok(Ok(status)) => Err(format!("`{command}` failed ({status})")),
        Ok(Err(err)) => Err(err.to_string()),
    }
}

/// The command that ends once the screen is locked, or fails.
fn confirming(command: &str) -> &str {
    match command.trim() {
        LOCKER => "koon-lock --wait-locked",
        other => other,
    }
}

/// Tell the user that the screen is not locked.
pub async fn alert_not_locked(why: &str) {
    super::notify_center::alert("dialog-warning-symbolic", "The screen is not locked", why).await;
}

async fn login1(method: &str) -> Result<(), String> {
    let conn = patient_system_bus().await.map_err(|e| e.to_string())?;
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

#[cfg(test)]
mod tests {
    use super::*;

    const GRACE: Duration = Duration::from_millis(300);

    #[tokio::test]
    async fn a_locker_that_fails_is_reported() {
        assert!(lock("exit 3", GRACE).await.is_err());
        let missing = lock("koon-no-such-locker --now", GRACE).await;
        assert!(missing.unwrap_err().contains("koon-no-such-locker"));
        assert!(lock("  ", GRACE).await.is_err());
    }

    #[tokio::test]
    async fn a_locker_that_runs_or_has_locked_is_fine() {
        // swaylock stays, `swaylock -f` ends once the screen is locked.
        let started = std::time::Instant::now();
        assert_eq!(lock("exec sleep 2", GRACE).await, Ok(()));
        assert!(started.elapsed() < Duration::from_secs(1));
        assert_eq!(lock("true", GRACE).await, Ok(()));
    }

    #[test]
    fn our_own_locker_confirms_the_lock() {
        assert_eq!(confirming(" koon-lock "), "koon-lock --wait-locked");
        assert_eq!(confirming("swaylock -f"), "swaylock -f");
        assert_eq!(confirming("koon-lock; true"), "koon-lock; true");
    }
}
