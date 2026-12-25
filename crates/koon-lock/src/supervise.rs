//! Keeps a locker on screen while the session is locked.
//!
//! The compositor keeps the session locked when its locker dies, but then
//! nothing can unlock it. `koon-lock` therefore runs the lock screen in a
//! child process and starts another one if that crashes. The child reports the
//! lock state on its standard output, so a crash after unlocking doesn't lock
//! the session again.

use std::io::{self, Read};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// What the child writes when it asks the compositor to lock the session, when
/// that is refused, and when the session has been locked and unlocked.
pub const REQUESTED: u8 = b'R';
pub const REFUSED: u8 = b'F';
pub const LOCKED: u8 = b'L';
pub const UNLOCKED: u8 = b'U';

/// Starts of a locker that never locks anything before giving up.
const TRIES: u32 = 3;
const FIRST_PAUSE: Duration = Duration::from_millis(100);
const LONGEST_PAUSE: Duration = Duration::from_secs(5);
/// A locker that ran this long didn't fail because of the previous one.
const HEALTHY: Duration = Duration::from_secs(60);

/// Run `locker` until the session is unlocked, replacing it when it dies
/// while the session is locked. Ends when `compositor` says that the one it
/// started on is gone.
pub fn run(
    mut locker: impl FnMut() -> Command,
    compositor: impl Fn() -> bool,
    mut pause: impl FnMut(Duration),
) -> io::Result<()> {
    // Or may be: the compositor can have granted a request that the child
    // didn't live to see answered. A later refusal says nothing about that.
    let mut locked = false;
    let mut failures = 0;
    loop {
        let started = Instant::now();
        let ended = locker().stdout(Stdio::piped()).spawn().and_then(follow);
        let error = match ended {
            Ok((Some(UNLOCKED), _)) => return Ok(()),
            // Another locker is already running.
            Ok((None, Ok(()))) => return Ok(()),
            Ok((state, result)) => {
                locked |= matches!(state, Some(REQUESTED | LOCKED));
                result.err().unwrap_or_else(|| "it ended".into())
            }
            Err(err) => err.to_string(),
        };
        if started.elapsed() >= HEALTHY {
            failures = 0;
        }
        failures += 1;
        if !compositor() || (!locked && failures >= TRIES) {
            return Err(io::Error::other(format!("lock screen failed: {error}")));
        }
        log::error!("lock screen failed ({error}); starting it again");
        let wait = FIRST_PAUSE.saturating_mul(1 << (failures - 1).min(16));
        pause(wait.min(LONGEST_PAUSE));
        if !compositor() {
            return Err(io::Error::other("the compositor has ended"));
        }
    }
}

/// Wait for `child`: the last state it reported and how it ended.
fn follow(mut child: Child) -> io::Result<(Option<u8>, Result<(), String>)> {
    let output = child.stdout.take();
    let state = output
        .into_iter()
        .flat_map(Read::bytes)
        .map_while(Result::ok)
        .last();
    let status = child.wait()?;
    let result = if status.success() {
        Ok(())
    } else {
        Err(status.to_string())
    };
    Ok((state, result))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Run a locker whose n-th start executes `scripts[n]` (the last one
    /// repeats); the result and the pauses taken between starts.
    fn supervise(scripts: &[&str], compositor: bool) -> (bool, usize, Vec<Duration>) {
        let mut starts = 0;
        let mut pauses = Vec::new();
        let result = run(
            || {
                let script = scripts[starts.min(scripts.len() - 1)];
                starts += 1;
                assert!(starts < 50, "never stops");
                let mut command = Command::new("sh");
                command.args(["-c", script]);
                command
            },
            || compositor,
            |pause| pauses.push(pause),
        );
        (result.is_ok(), starts, pauses)
    }

    #[test]
    fn unlocking_ends_it() {
        let (ok, starts, _) = supervise(&["printf LU"], true);
        assert!(ok);
        assert_eq!(starts, 1);
    }

    #[test]
    fn a_locker_that_dies_while_locked_is_replaced() {
        // Once locked, refused and failing starts are retried as well.
        let crash = "printf L; kill -9 $$";
        let (ok, starts, pauses) = supervise(
            &[crash, "exit 1", "exit 1", "exit 1", "exit 1", "printf LU"],
            true,
        );
        assert!(ok);
        assert_eq!(starts, 6);
        assert!(pauses.is_sorted() && pauses[0] < pauses[4], "{pauses:?}");
    }

    /// The compositor may have locked the session without the locker living
    /// long enough to hear of it.
    #[test]
    fn a_locker_that_dies_while_locking_is_replaced() {
        let crash = "printf R; kill -9 $$";
        let (ok, starts, _) = supervise(&[crash, crash, crash, crash, "printf RLU"], true);
        assert!(ok);
        assert_eq!(starts, 5);
    }

    #[test]
    fn a_refused_lock_is_given_up() {
        let (ok, starts, _) = supervise(&["printf RF; exit 1"], true);
        assert!(!ok);
        assert_eq!(starts, 3);
    }

    #[test]
    fn a_refusal_does_not_end_an_earlier_lock() {
        let refused = "printf RF; exit 1";
        let (ok, starts, _) = supervise(
            &[
                "printf RL; exit 1",
                refused,
                refused,
                refused,
                refused,
                "printf RLU",
            ],
            true,
        );
        assert!(ok);
        assert_eq!(starts, 6);
    }

    #[test]
    fn a_locker_that_leaves_the_session_locked_is_replaced() {
        let (ok, starts, _) = supervise(&["printf L", "printf LU"], true);
        assert!(ok);
        assert_eq!(starts, 2);
    }

    #[test]
    fn retries_never_wait_long() {
        let mut scripts = vec!["printf L; exit 1"; 30];
        scripts.push("printf LU");
        let (_, _, pauses) = supervise(&scripts, true);
        assert_eq!(pauses.iter().max(), Some(&Duration::from_secs(5)));
    }

    #[test]
    fn a_crash_after_unlocking_does_not_lock_again() {
        let (ok, starts, _) = supervise(&["printf LU; kill -9 $$"], true);
        assert!(ok);
        assert_eq!(starts, 1);
    }

    #[test]
    fn a_locker_that_never_locks_is_given_up() {
        let (ok, starts, _) = supervise(&["exit 1"], true);
        assert!(!ok);
        assert_eq!(starts, 3);
    }

    #[test]
    fn ends_with_the_compositor() {
        let (ok, starts, _) = supervise(&["printf L; exit 1"], false);
        assert!(!ok);
        assert_eq!(starts, 1);
    }

    /// Another session may have the same socket name by then.
    #[test]
    fn no_locker_is_started_when_the_compositor_ended_during_the_pause() {
        let running = std::cell::Cell::new(true);
        let mut starts = 0;
        let result = run(
            || {
                starts += 1;
                let mut command = Command::new("sh");
                command.args(["-c", "printf RL; exit 1"]);
                command
            },
            || running.get(),
            |_| running.set(false),
        );
        assert!(result.is_err());
        assert_eq!(starts, 1);
    }

    #[test]
    fn another_running_locker_is_fine() {
        let (ok, starts, _) = supervise(&["exit 0"], true);
        assert!(ok);
        assert_eq!(starts, 1);
    }
}
