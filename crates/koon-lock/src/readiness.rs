//! A listening socket means "starting". Only a positive reply means "locked".
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use koon_core::ipc;
use rustix::fs::{FlockOperation, flock};

const NAME: &str = "lock";
// Leave margin inside logind's usual five-second delay inhibitor.
const TIMEOUT: Duration = Duration::from_secs(4);
const PAUSE: Duration = Duration::from_millis(25);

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
    /// Become the locker of this session, or `None` if another one has
    /// locked it. One that is just closing after an unlock is waited for.
    pub fn enter() -> io::Result<Option<Self>> {
        let path = socket_path()?;
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(instance) = Self::acquire()? {
                return Ok(Some(instance));
            }
            if is_locked(&path).unwrap_or(false) {
                return Ok(None);
            }
            if Instant::now() >= deadline {
                return Err(io::Error::other("another locker neither locks nor ends"));
            }
            std::thread::sleep(PAUSE);
        }
    }

    fn acquire() -> io::Result<Option<Self>> {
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
                for client in listener.incoming() {
                    match client {
                        Ok(mut client) => {
                            let _ = client.write_all(&[u8::from(sessionlockev::is_locked())]);
                        }
                        // Out of file descriptors, say.
                        Err(_) => std::thread::sleep(PAUSE),
                    }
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

fn is_locked(path: &Path) -> io::Result<bool> {
    let stream = UnixStream::connect(path)?;
    stream.set_read_timeout(Some(Duration::from_secs(1)))?;
    confirmed(stream)
}

fn wait(path: &Path, mut locker: impl FnMut() -> io::Result<Command>) -> io::Result<()> {
    let mut child = None;
    loop {
        match UnixStream::connect(path) {
            Ok(stream) => match confirmed(stream) {
                Ok(true) => return Ok(()),
                Ok(false) => {}
                // It ended before it answered. Its socket goes next.
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::UnexpectedEof | io::ErrorKind::ConnectionReset
                    ) => {}
                Err(e) => return Err(e),
            },
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::NotFound | io::ErrorKind::ConnectionRefused
                ) =>
            {
                if child.is_none() {
                    child = Some(
                        locker()?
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
        {
            if !status.success() {
                return Err(io::Error::other(format!("locker exited with {status}")));
            }
            // It found another locker, or was unlocked already. If nothing
            // answers next time, start a new one.
            child = None;
        }
        std::thread::sleep(PAUSE);
    }
}

pub fn wait_locked() -> io::Result<()> {
    // Bound the entire operation, including a stalled or pre-upgrade IPC peer.
    // Never kill the locker on timeout: it may already own the session.
    let path = socket_path()?;
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(wait(&path, || {
            let mut locker = Command::new(std::env::current_exe()?);
            // This process reports the failure.
            locker.arg("--quiet");
            Ok(locker)
        }));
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
        wait(&path, || unreachable!()).unwrap();
        server.join().unwrap();
        std::fs::remove_file(path).unwrap();
    }

    /// A locker that is ending takes the connection, but doesn't answer.
    #[test]
    fn a_locker_that_hangs_up_is_replaced() {
        let path = std::env::temp_dir().join(format!("koon-lock-hangup-{}", std::process::id()));
        let listener = UnixListener::bind(&path).unwrap();
        let socket = path.clone();
        let ending = std::thread::spawn(move || {
            let client = listener.accept().unwrap();
            std::fs::remove_file(socket).unwrap();
            drop((client, listener));
        });
        let (tx, rx) = mpsc::channel();
        let socket = path.clone();
        std::thread::spawn(move || {
            let result = wait(&socket, || {
                let listener = UnixListener::bind(&socket)?;
                std::thread::spawn(move || listener.accept().unwrap().0.write_all(&[1]));
                Ok(Command::new("true"))
            });
            let _ = tx.send(result);
        });
        let result = rx.recv_timeout(Duration::from_secs(3));
        ending.join().unwrap();
        let _ = std::fs::remove_file(path);
        result.expect("still waiting").unwrap();
    }

    /// The first locker finds the previous one still closing and leaves;
    /// nothing is locked until another is started.
    #[test]
    fn starts_another_locker_when_the_first_one_leaves() {
        let path = std::env::temp_dir().join(format!("koon-lock-race-{}", std::process::id()));
        let (tx, rx) = mpsc::channel();
        let socket = path.clone();
        std::thread::spawn(move || {
            let mut starts = 0;
            let result = wait(&socket, || {
                starts += 1;
                if starts == 2 {
                    let listener = UnixListener::bind(&socket)?;
                    std::thread::spawn(move || listener.accept().unwrap().0.write_all(&[1]));
                }
                Ok(Command::new("true"))
            });
            let _ = tx.send(result.map(|()| starts));
        });
        let starts = rx.recv_timeout(Duration::from_secs(3));
        let _ = std::fs::remove_file(path);
        assert_eq!(starts.expect("still waiting").unwrap(), 2);
    }
}
