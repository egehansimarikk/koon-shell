//! Runs the shipped session files with stand-ins for the programs they start:
//! whatever protects or opens the session has to come back after a crash.

use std::os::unix::fs::{PermissionsExt, symlink};
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const TOOLS: [&str; 8] = [
    "bash", "sh", "env", "dirname", "readlink", "cat", "wc", "true",
];

/// A directory with a compositor socket and a `PATH` of its own.
struct Session {
    dir: PathBuf,
    socket: Option<UnixListener>,
    compositor: Child,
}

impl Session {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("koon-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        let path = std::env::var_os("PATH").unwrap();
        for tool in TOOLS {
            let program = std::env::split_paths(&path)
                .map(|d| d.join(tool))
                .find(|p| p.exists())
                .unwrap();
            symlink(program, dir.join("bin").join(tool)).unwrap();
        }
        let session = Session {
            socket: Some(UnixListener::bind(dir.join("wayland-t")).unwrap()),
            compositor: Command::new("sleep").arg("60").spawn().unwrap(),
            dir,
        };
        // Restarts are not waited for, only noted.
        session.program("sleep", r#"echo "$1" >>"$DIR/pauses""#);
        session
    }

    /// A program that notes its arguments and then runs `body`, which knows
    /// how often it was started from `$n`.
    fn program(&self, name: &str, body: &str) {
        let path = self.dir.join("bin").join(name);
        let script = format!(
            "#!/bin/sh\necho \"$*\" >>\"$DIR/{name}.log\"\nn=$(wc -l <\"$DIR/{name}.log\")\n{body}\n"
        );
        std::fs::write(&path, script).unwrap();
        std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    }

    fn command(&self, shell_command: &str) -> Command {
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", shell_command])
            .env_clear()
            .env("DIR", &self.dir)
            .env("HOME", &self.dir)
            .env("PATH", self.dir.join("bin"))
            .env("XDG_RUNTIME_DIR", &self.dir)
            .env("WAYLAND_DISPLAY", "wayland-t")
            .env("KOON_WAYFIRE_PID", self.compositor.id().to_string())
            .env("KOON_SESSION_SCRIPT", asset("session/start-koon-desktop"))
            .env("KOON_SUPERVISOR", asset("session/start-koon-desktop"))
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        command
    }

    /// Run to the end; the run fails if that takes too long.
    fn run(&mut self, mut command: Command) {
        let mut child = command.spawn().unwrap();
        let start = Instant::now();
        while child.try_wait().unwrap().is_none() {
            // Reap the compositor when it was ended, as greetd does.
            let _ = self.compositor.try_wait();
            if start.elapsed() > Duration::from_secs(20) {
                child.kill().unwrap();
                panic!("still running");
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn lines(&self, file: &str) -> Vec<String> {
        std::fs::read_to_string(self.dir.join(file))
            .unwrap_or_default()
            .lines()
            .map(String::from)
            .collect()
    }

    fn starts(&self, name: &str) -> Vec<String> {
        self.lines(&format!("{name}.log"))
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.compositor.kill();
        let _ = self.compositor.wait();
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn asset(path: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets")
        .join(path)
}

/// The command of an `[autostart]` entry.
fn autostart(file: &str, key: &str) -> String {
    let ini = std::fs::read_to_string(asset(file)).unwrap();
    koon_core::wayfire::get(&ini, "autostart", key).unwrap()
}

const SUPERVISE: &str = r#""$KOON_SESSION_SCRIPT" --supervise "#;

#[test]
fn supervised_program_is_restarted_until_it_ends_cleanly() {
    let mut session = Session::new("restart");
    session.program("guard", r#"[ "$n" -ge 9 ]"#);
    session.run(session.command(&format!("{SUPERVISE} guard -w 'two words'")));
    assert_eq!(session.starts("guard"), vec!["-w two words"; 9]);
    // It never gives up, but slows down.
    let pauses = session.lines("pauses");
    assert_eq!(pauses, ["1", "2", "4", "8", "16", "30", "30", "30"]);
}

#[test]
fn supervision_ends_with_the_compositor() {
    let mut session = Session::new("ended");
    session.program("guard", "exit 1");
    // A crashed compositor leaves its socket behind.
    session.compositor.kill().unwrap();
    session.compositor.wait().unwrap();
    session.run(session.command(&format!("{SUPERVISE} guard")));
    assert_eq!(session.starts("guard").len(), 1);

    session.socket = None;
    std::fs::remove_file(session.dir.join("wayland-t")).unwrap();
    let mut command = session.command(&format!("{SUPERVISE} guard"));
    command.env_remove("KOON_WAYFIRE_PID");
    session.run(command);
    assert_eq!(session.starts("guard").len(), 2);
}

/// Another session may use the same socket name by then.
#[test]
fn nothing_is_started_after_a_pause_the_compositor_did_not_outlive() {
    let mut session = Session::new("pause");
    session.program("guard", "exit 1");
    session.program(
        "sleep",
        r#"kill "$KOON_WAYFIRE_PID"; while kill -0 "$KOON_WAYFIRE_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(&format!("{SUPERVISE} guard")));
    assert_eq!(session.starts("guard").len(), 1);
}

#[test]
fn polkit_agent_comes_back_after_a_crash() {
    let mut session = Session::new("polkit");
    session.program("agent", r#"[ "$n" -ge 2 ]"#);
    let mut command = session.command(&autostart("wayfire/wayfire.ini", "polkit"));
    command.env("KOON_POLKIT_AGENT", "agent");
    session.run(command);
    assert_eq!(session.starts("agent").len(), 2);
}

#[test]
fn idle_locking_comes_back_after_a_crash() {
    let mut session = Session::new("idle");
    session.program("koon-lock", "");
    session.program("swayidle", r#"[ "$n" -ge 2 ]"#);
    let script = asset("wayfire/autostart");
    // `wait` for the background job the script leaves.
    session.run(session.command(&format!(". '{}'; wait", script.display())));
    let starts = session.starts("swayidle");
    assert_eq!(starts.len(), 2);
    assert!(
        starts[1].contains("before-sleep koon-lock --wait-locked"),
        "{starts:?}"
    );
}

/// The user's copies of these files outlive an image rollback. A session
/// script that doesn't know `--supervise` starts a whole session instead.
#[test]
fn an_older_session_script_is_not_asked_to_supervise() {
    let mut session = Session::new("rollback");
    for name in ["old-script", "agent", "swayidle", "koon-lock"] {
        session.program(name, "exit 1");
    }
    let polkit = autostart("wayfire/wayfire.ini", "polkit");
    let idle = format!(". '{}'; wait", asset("wayfire/autostart").display());
    for entry in [polkit, idle] {
        let mut command = session.command(&entry);
        command
            .env("KOON_SESSION_SCRIPT", "old-script")
            .env("KOON_POLKIT_AGENT", "agent")
            .env_remove("KOON_SUPERVISOR");
        session.run(command);
    }
    assert!(session.starts("old-script").is_empty());
    assert_eq!(session.starts("agent"), [""]);
    assert_eq!(session.starts("swayidle").len(), 1);
}

#[test]
fn an_unknown_option_starts_no_session() {
    let mut session = Session::new("option");
    session.program("wayfire", "");
    for (option, starts) in [("", 1), ("--from-the-future x", 1)] {
        let mut command = session.command(&format!("\"$KOON_SESSION_SCRIPT\" {option}"));
        command
            .env("KOON_WAYFIRE_DIR", &session.dir)
            .env("WLR_DRM_DEVICES", "none");
        session.run(command);
        assert_eq!(session.starts("wayfire").len(), starts, "{option}");
    }
}

#[test]
fn login_screen_comes_back_until_the_compositor_ends() {
    let mut session = Session::new("greeter");
    // Even a clean exit leaves a blank screen; a login ends the compositor.
    session.program(
        "koon-greeter",
        r#"case "$n" in 1) exit 1;; 2) exit 0;; esac; kill "$KOON_WAYFIRE_PID"; while kill -0 "$KOON_WAYFIRE_PID" 2>/dev/null; do :; done"#,
    );
    session.run(session.command(&autostart("greeter/wayfire-greeter.ini", "greeter")));
    assert_eq!(session.starts("koon-greeter").len(), 3);
}

#[test]
fn login_screen_starts_without_a_compositor_pid() {
    let mut session = Session::new("nopid");
    session.program("koon-greeter", "");
    let mut command = session.command(&autostart("greeter/wayfire-greeter.ini", "greeter"));
    command.env_remove("KOON_WAYFIRE_PID");
    session.run(command);
    assert_eq!(session.starts("koon-greeter").len(), 1);
}
