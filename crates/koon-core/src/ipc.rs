//! Minimal line-based IPC between shell components over Unix sockets in
//! `$XDG_RUNTIME_DIR`.
//!
//! Each component that wants to be addressable calls [`serve`] with a name;
//! others (or a second instance of itself) call [`send`]. Sockets are scoped
//! per Wayland display so nested test sessions don't interfere.
//!
//! Used today for launcher toggling: the second `koon-launcher` invocation
//! sends `toggle` to the running one and exits.

use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::time::Duration;

/// Socket path for component `name`.
pub fn socket_path(name: &str) -> PathBuf {
    let runtime = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    let display = std::env::var("WAYLAND_DISPLAY").unwrap_or_else(|_| "wayland-0".into());
    let display = display
        .rsplit('/')
        .next()
        .unwrap_or("wayland-0")
        .to_string();
    runtime.join(format!("koon-{name}-{display}.sock"))
}

/// Send one message to a running component. Fails if nobody is listening.
pub fn send(name: &str, message: &str) -> io::Result<()> {
    let mut stream = UnixStream::connect(socket_path(name))?;
    stream.set_write_timeout(Some(Duration::from_millis(500)))?;
    stream.write_all(message.as_bytes())?;
    stream.write_all(b"\n")
}

/// Bind the socket for `name` and handle each received line on a background
/// thread. A stale socket left by a crashed instance is replaced.
pub fn serve<F>(name: &str, handler: F) -> io::Result<()>
where
    F: Fn(String) + Send + 'static,
{
    let path = socket_path(name);
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                format!("{} is already served", path.display()),
            ));
        }
        std::fs::remove_file(&path)?;
    }
    let listener = UnixListener::bind(&path)?;
    std::thread::Builder::new()
        .name(format!("koon-ipc-{name}"))
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                for line in BufReader::new(stream).lines().map_while(Result::ok) {
                    let line = line.trim().to_string();
                    if !line.is_empty() {
                        handler(line);
                    }
                }
            }
        })?;
    Ok(())
}

/// Remove the socket for `name` (call on clean shutdown).
pub fn cleanup(name: &str) {
    let _ = std::fs::remove_file(socket_path(name));
}
