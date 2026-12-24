//! A listening socket means "starting". Only a positive reply means "locked".
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

use koon_core::ipc;
use rustix::fs::{FlockOperation, flock};

const NAME: &str = "lock";
// Leave margin inside logind's usual five-second delay inhibitor.
const TIMEOUT: Duration = Duration::from_secs(4);

// Never trust the generic IPC fallback in a shared temporary directory.
fn socket_path() -> io::Result<std::path::PathBuf> {
    let path = ipc::socket_path(NAME);
    if std::env::var_os("XDG_RUNTIME_DIR").is_none() || !path.is_absolute() {
        return Err(io::Error::other(
            "an absolute XDG_RUNTIME_DIR is required for lock confirmation",
        ));
    }
    Ok(path)
}

pub struct Instance(File);

impl Instance {
    pub fn acquire() -> io::Result<Option<Self>> {
        let path = socket_path()?;
        // Serialize stale socket replacement even when manual and idle locks race.
        let guard = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(path.with_extension("guard"))?;
        match flock(&guard, FlockOperation::NonBlockingLockExclusive) {
            Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
            result => result?,
        }
        // A pre-upgrade locker may still own the socket without a guard.
        if UnixStream::connect(&path).is_ok() {
            return Ok(None);
        }
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        let listener = UnixListener::bind(path)?;
        std::thread::Builder::new()
            .name("lock-status".into())
            .spawn(move || {
                for mut client in listener.incoming().flatten() {
                    let _ = client.write_all(&[u8::from(sessionlockev::is_locked())]);
                }
            })?;
        Ok(Some(Self(guard)))
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        ipc::cleanup(NAME);
        // Keep the guard until the socket has been removed.
        let _ = flock(&self.0, FlockOperation::Unlock);
    }
}

fn confirmed(mut stream: impl Read) -> io::Result<bool> {
    let mut status = [0];
    stream.read_exact(&mut status)?;
    match status[0] {
        1 => Ok(true),
        0 => Ok(false),
        _ => Err(io::Error::other("invalid lock status")),
    }
}

fn wait(path: &Path) -> io::Result<()> {
    let mut child = None;
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => {
                if confirmed(stream)? {
                    return Ok(());
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if child.is_none() {
                    child = Some(
                        Command::new(std::env::current_exe()?)
                            .stdin(Stdio::null())
                            .stdout(Stdio::null())
                            .spawn()?,
                    );
                }
            }
            Err(e) => return Err(e),
        }
        if let Some(process) = &mut child
            && let Some(status) = process.try_wait()?
            && !status.success()
        {
            return Err(io::Error::other(format!("locker exited with {status}")));
        }
        std::thread::sleep(Duration::from_millis(25));
    }
}

pub fn wait_locked() -> io::Result<()> {
    // Bound the entire operation, including a stalled or pre-upgrade IPC peer.
    // Never kill the locker on timeout: it may already own the session.
    let path = socket_path()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(wait(&path));
    });
    rx.recv_timeout(TIMEOUT).map_err(|_| {
        io::Error::new(
            io::ErrorKind::TimedOut,
            "no compositor lock confirmation within 4 seconds",
        )
    })?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_positive_reply_confirms_the_lock() {
        assert!(confirmed(&[1][..]).unwrap());
        assert!(!confirmed(&[0][..]).unwrap());
        assert!(confirmed(&[][..]).is_err());
        assert!(confirmed(&[2][..]).is_err());
    }

    #[test]
    fn waits_for_confirmation_from_existing_instance() {
        let path = std::env::temp_dir().join(format!("koon-lock-test-{}", std::process::id()));
        let listener = UnixListener::bind(&path).unwrap();
        let server = std::thread::spawn(move || {
            for status in [0, 1] {
                listener.accept().unwrap().0.write_all(&[status]).unwrap();
            }
        });
        wait(&path).unwrap();
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }
}
