//! `koon-lock --check`, the process that asks PAM.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

fn check() -> Child {
    Command::new(env!("CARGO_BIN_EXE_koon-lock"))
        .args(["--check", "koon-definitely-missing", "koon-nobody"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap()
}

#[test]
fn reports_a_failure() {
    let mut check = check();
    check.stdin.as_mut().unwrap().write_all(b"x\0").unwrap();
    let mut report = Vec::new();
    let mut output = check.stdout.take().unwrap();
    output.read_to_end(&mut report).unwrap();
    check.wait().unwrap();
    let last = report.split_inclusive(|b| *b == 0).next_back().unwrap();
    assert!(matches!(last, [b'F', _, .., 0]), "{report:?}");
}

/// PAM's delay after a failure takes about two seconds.
#[test]
fn ends_with_the_lock_screen_that_wanted_it() {
    let mut check = check();
    let mut input = check.stdin.take().unwrap();
    input.write_all(b"x\0").unwrap();
    std::thread::sleep(Duration::from_millis(200));
    let closed = Instant::now();
    drop(input);
    check.wait().unwrap();
    assert!(closed.elapsed() < Duration::from_secs(1));
}
