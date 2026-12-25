//! The conversation with polkit's authentication helper.
//!
//! An agent never checks a password itself: it relays PAM's prompts between
//! the user and `polkit-agent-helper-1`, which runs as root and reports the
//! result to polkitd directly. The helper is reached through its systemd
//! socket (polkit 127+) or, failing that, as the setuid program.
//!
//! Protocol: the cookie goes in first (on the socket the user name before
//! it), then the helper writes one line per event, C-escaped:
//! `PAM_PROMPT_ECHO_OFF text`, `PAM_PROMPT_ECHO_ON text`, `PAM_ERROR_MSG
//! text`, `PAM_TEXT_INFO text`, `SUCCESS` or `FAILURE`. Each prompt is
//! answered with one line.

use std::path::Path;
use std::process::Stdio;

use futures::channel::mpsc::{Sender, UnboundedReceiver};
use futures::{SinkExt, Stream, StreamExt};
use koon_core::pam::Secret;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::UnixStream;
use tokio::process::Command;

const SOCKET: &str = "/run/polkit/agent-helper.socket";
/// Where distributions install the setuid helper.
const HELPERS: [&str; 4] = [
    "/usr/lib/polkit-1/polkit-agent-helper-1",
    "/usr/libexec/polkit-agent-helper-1",
    "/usr/libexec/polkit-1/polkit-agent-helper-1",
    "/usr/lib/policykit-1/polkit-agent-helper-1",
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HelperEvent {
    /// PAM wants an answer; `echo` ones (a one-time code) may be shown.
    Prompt { text: String, echo: bool },
    /// Something to do or know ("Touch the fingerprint reader").
    Info(String),
    /// Why it is about to fail ("Account locked for 10 minutes").
    Error(String),
    /// The conversation ended; `true` means authenticated.
    Finished(bool),
    /// The helper could not be started at all.
    Unavailable(String),
}

/// Authenticate `user` for the polkit request `cookie`. Every prompt takes
/// one item from `answers`; closing `answers` ends the conversation.
pub fn run(
    user: String,
    cookie: String,
    answers: UnboundedReceiver<Secret>,
) -> impl Stream<Item = HelperEvent> {
    iced::stream::channel(8, async move |mut output| {
        let result = match UnixStream::connect(SOCKET).await {
            Ok(stream) => {
                let (read, write) = stream.into_split();
                let hello = format!("{user}\n{cookie}\n");
                converse(read, write, &hello, answers, &mut output).await
            }
            Err(err) => {
                log::debug!("{SOCKET}: {err}; using the setuid helper");
                setuid(&user, &cookie, answers, &mut output).await
            }
        };
        let last = match result {
            Ok(true) => HelperEvent::Finished(true),
            Ok(false) => HelperEvent::Finished(false),
            Err(err) => HelperEvent::Unavailable(err),
        };
        let _ = output.send(last).await;
    })
}

async fn setuid(
    user: &str,
    cookie: &str,
    answers: UnboundedReceiver<Secret>,
    output: &mut Sender<HelperEvent>,
) -> Result<bool, String> {
    let helper = HELPERS
        .into_iter()
        .find(|p| Path::new(p).is_file())
        .ok_or("polkit-agent-helper-1 is not installed")?;
    let mut child = Command::new(helper)
        .arg(user)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("{helper}: {e}"))?;
    let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return Err(format!("{helper}: no pipes"));
    };
    converse(stdout, stdin, &format!("{cookie}\n"), answers, output).await
}

/// Relay one conversation over `read` / `write`; `Ok(true)` on `SUCCESS`.
async fn converse(
    read: impl AsyncRead + Unpin,
    mut write: impl AsyncWrite + Unpin,
    hello: &str,
    mut answers: UnboundedReceiver<Secret>,
    output: &mut Sender<HelperEvent>,
) -> Result<bool, String> {
    let io = |e: std::io::Error| format!("polkit helper: {e}");
    write.write_all(hello.as_bytes()).await.map_err(io)?;
    write.flush().await.map_err(io)?;

    let mut lines = BufReader::new(read).lines();
    let mut prompts = 0_u32;
    loop {
        tokio::select! {
            line = lines.next_line() => {
                let Some(line) = line.map_err(io)? else {
                    log::warn!("the polkit helper closed the connection without a result");
                    return Ok(false);
                };
                let line = unescape(&line);
                let event = match parse(&line) {
                    Line::Done(ok) => return Ok(ok),
                    Line::Unknown => {
                        log::warn!("unexpected line from the polkit helper");
                        return Ok(false);
                    }
                    Line::Event(event) => event,
                };
                if matches!(event, HelperEvent::Prompt { .. }) {
                    prompts += 1;
                }
                if output.send(event).await.is_err() {
                    return Ok(false);
                }
            }
            answer = answers.next(), if prompts > 0 => {
                // The dialog is gone.
                let Some(answer) = answer else { return Ok(false) };
                prompts -= 1;
                write.write_all(answer.expose()).await.map_err(io)?;
                write.write_all(b"\n").await.map_err(io)?;
                write.flush().await.map_err(io)?;
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Line {
    Event(HelperEvent),
    Done(bool),
    Unknown,
}

fn parse(line: &str) -> Line {
    let (kind, text) = line.split_once(' ').unwrap_or((line, ""));
    let text = text.trim().to_string();
    match kind {
        "PAM_PROMPT_ECHO_OFF" => Line::Event(HelperEvent::Prompt { text, echo: false }),
        "PAM_PROMPT_ECHO_ON" => Line::Event(HelperEvent::Prompt { text, echo: true }),
        "PAM_ERROR_MSG" => Line::Event(HelperEvent::Error(text)),
        "PAM_TEXT_INFO" => Line::Event(HelperEvent::Info(text)),
        "SUCCESS" => Line::Done(true),
        "FAILURE" => Line::Done(false),
        _ => Line::Unknown,
    }
}

/// Undo GLib's `g_strescape` (non-ASCII text arrives as octal UTF-8 bytes).
fn unescape(line: &str) -> String {
    let mut out = Vec::with_capacity(line.len());
    let mut bytes = line.bytes().peekable();
    while let Some(b) = bytes.next() {
        if b != b'\\' {
            out.push(b);
            continue;
        }
        match bytes.next() {
            Some(d @ b'0'..=b'7') => {
                let mut value = u32::from(d - b'0');
                for _ in 0..2 {
                    match bytes.peek() {
                        Some(&d @ b'0'..=b'7') => {
                            value = value * 8 + u32::from(d - b'0');
                            bytes.next();
                        }
                        _ => break,
                    }
                }
                out.push((value & 0xff) as u8);
            }
            Some(b'n') => out.push(b'\n'),
            Some(b't') => out.push(b'\t'),
            Some(b'r') => out.push(b'\r'),
            Some(b'b') => out.push(8),
            Some(b'f') => out.push(12),
            Some(b'v') => out.push(11),
            Some(other) => out.push(other),
            None => {}
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use futures::channel::mpsc;

    #[test]
    fn unescapes_glib_strings() {
        assert_eq!(unescape("Password: "), "Password: ");
        assert_eq!(unescape(r"\304\260kinci fakt\303\266r:"), "İkinci faktör:");
        assert_eq!(unescape(r#"a\"b\\c\n"#), "a\"b\\c\n");
        assert_eq!(unescape(r"tail\"), "tail");
    }

    #[test]
    fn parses_helper_lines() {
        assert_eq!(
            parse("PAM_PROMPT_ECHO_OFF Password: "),
            Line::Event(HelperEvent::Prompt {
                text: "Password:".into(),
                echo: false
            })
        );
        assert_eq!(parse("SUCCESS"), Line::Done(true));
        assert_eq!(parse("FAILURE"), Line::Done(false));
        assert_eq!(parse("garbage in"), Line::Unknown);
    }

    /// Runs `converse` against a scripted helper; returns its events and
    /// result plus everything the helper received.
    async fn scripted(
        script: &'static [&'static str],
        given: &[&str],
    ) -> (Vec<HelperEvent>, Result<bool, String>, String) {
        let (ours, theirs) = tokio::io::duplex(1024);
        let (read, write) = tokio::io::split(ours);
        let (answer_tx, answers) = mpsc::unbounded();
        for a in given {
            answer_tx.unbounded_send(Secret::new(a)).unwrap();
        }
        let helper = tokio::spawn(async move {
            let (read, mut write) = tokio::io::split(theirs);
            let mut lines = BufReader::new(read).lines();
            let mut got = String::new();
            // User and cookie.
            for _ in 0..2 {
                got += &format!("{}|", lines.next_line().await.unwrap().unwrap());
            }
            for line in script {
                write.write_all(line.as_bytes()).await.unwrap();
                write.write_all(b"\n").await.unwrap();
                if line.starts_with("PAM_PROMPT") {
                    got += &format!("{}|", lines.next_line().await.unwrap().unwrap());
                }
            }
            got
        });
        let (mut tx, rx) = mpsc::channel(16);
        let result = converse(read, write, "ege\n1-abc\n", answers, &mut tx).await;
        drop(tx);
        drop(answer_tx);
        (rx.collect().await, result, helper.await.unwrap())
    }

    #[tokio::test]
    async fn sends_cookie_then_answers() {
        let (events, result, got) =
            scripted(&["PAM_PROMPT_ECHO_OFF Password: ", "SUCCESS"], &["s3cret"]).await;
        assert_eq!(result, Ok(true));
        assert_eq!(got, "ege|1-abc|s3cret|");
        assert_eq!(events.len(), 1);
    }

    #[tokio::test]
    async fn relays_two_factor_prompts_and_messages() {
        let (events, result, got) = scripted(
            &[
                "PAM_PROMPT_ECHO_OFF Password: ",
                "PAM_TEXT_INFO Check your phone",
                "PAM_PROMPT_ECHO_ON Code: ",
                "PAM_ERROR_MSG Code expired",
                "FAILURE",
            ],
            &["pw", "123456"],
        )
        .await;
        assert_eq!(result, Ok(false));
        assert_eq!(got, "ege|1-abc|pw|123456|");
        assert_eq!(
            events[1..],
            [
                HelperEvent::Info("Check your phone".into()),
                HelperEvent::Prompt {
                    text: "Code:".into(),
                    echo: true
                },
                HelperEvent::Error("Code expired".into()),
            ]
        );
    }
}
