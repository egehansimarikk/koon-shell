//! greetd IPC client (`$GREETD_SOCK`, length-prefixed JSON via `greetd_ipc`).
//!
//! The login conversation is driven by greetd/PAM: after `CreateSession`
//! greetd may ask any number of questions (password, OTP, "password
//! expired, new password"…). [`Client::begin`] answers the first secret
//! prompt with the password the user already typed; any further prompt is
//! handed back to the UI as [`Step::Prompt`]. Informational messages are
//! acknowledged and collected for display.
//!
//! All calls block on the socket; run them on tokio's blocking pool.

use std::os::unix::net::UnixStream;
use std::time::Duration;

use greetd_ipc::codec::SyncCodec;
use greetd_ipc::{AuthMessageType, ErrorType, Request, Response};

/// Where the login conversation stands after a call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    /// greetd needs an answer to `message`; `secret` means hide the input.
    Prompt {
        message: String,
        secret: bool,
        notes: Vec<String>,
    },
    /// Authentication succeeded; call [`Client::start`].
    Authenticated { notes: Vec<String> },
}

pub struct Client {
    stream: UnixStream,
    /// greetd may hold a session that was not started or cancelled. It
    /// refuses to create another one until that is cancelled.
    pending: bool,
}

impl Client {
    /// Connect to the daemon named by `$GREETD_SOCK`.
    pub fn connect() -> Result<Self, String> {
        let path = std::env::var("GREETD_SOCK")
            .map_err(|_| "GREETD_SOCK is not set (not started by greetd)".to_string())?;
        let stream = UnixStream::connect(&path).map_err(|e| format!("{path}: {e}"))?;
        // Generous: PAM may sleep after failures, sssd may be slow.
        let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
        Ok(Client::new(stream))
    }

    fn new(stream: UnixStream) -> Self {
        Client {
            stream,
            // A lost connection (or a crashed greeter) leaves its session.
            pending: true,
        }
    }

    fn request(&mut self, req: Request) -> Result<Response, String> {
        req.write_to(&mut self.stream)
            .map_err(|e| format!("greetd: {e}"))?;
        Response::read_from(&mut self.stream).map_err(|e| format!("greetd: {e}"))
    }

    /// Follow the conversation until greetd asks a real question or is done.
    fn advance(&mut self, mut response: Response) -> Result<Step, String> {
        let mut notes = Vec::new();
        loop {
            match response {
                Response::Success => return Ok(Step::Authenticated { notes }),
                Response::Error {
                    error_type,
                    description,
                } => {
                    // greetd keeps a failed session until it is cancelled.
                    self.cancel()?;
                    return Err(match error_type {
                        ErrorType::AuthError => {
                            if description.trim().is_empty() {
                                "Authentication failed".into()
                            } else {
                                description
                            }
                        }
                        ErrorType::Error => description,
                    });
                }
                Response::AuthMessage {
                    auth_message_type,
                    auth_message,
                } => match auth_message_type {
                    AuthMessageType::Secret | AuthMessageType::Visible => {
                        return Ok(Step::Prompt {
                            message: auth_message.trim().to_string(),
                            secret: matches!(auth_message_type, AuthMessageType::Secret),
                            notes,
                        });
                    }
                    AuthMessageType::Info | AuthMessageType::Error => {
                        if !auth_message.trim().is_empty() {
                            notes.push(auth_message.trim().to_string());
                        }
                        response =
                            self.request(Request::PostAuthMessageResponse { response: None })?;
                    }
                },
            }
        }
    }

    /// Start logging in `username`, answering the first password prompt
    /// with `password`.
    pub fn begin(&mut self, username: &str, password: String) -> Result<Step, String> {
        self.cancel()?;
        let response = self.request(Request::CreateSession {
            username: username.to_string(),
        })?;
        self.pending = true;
        match self.advance(response)? {
            Step::Prompt {
                secret: true,
                notes,
                ..
            } => {
                let response = self.request(Request::PostAuthMessageResponse {
                    response: Some(password),
                })?;
                let mut step = self.advance(response)?;
                let (Step::Prompt { notes: n, .. } | Step::Authenticated { notes: n }) = &mut step;
                n.splice(0..0, notes);
                Ok(step)
            }
            other => Ok(other),
        }
    }

    /// Answer the prompt greetd is waiting on.
    pub fn respond(&mut self, answer: String) -> Result<Step, String> {
        let response = self.request(Request::PostAuthMessageResponse {
            response: Some(answer),
        })?;
        self.advance(response)
    }

    /// Start the session; greetd launches it once the greeter exits.
    pub fn start(&mut self, cmd: Vec<String>, env: Vec<String>) -> Result<(), String> {
        match self.request(Request::StartSession { cmd, env })? {
            Response::Success => {
                self.pending = false;
                Ok(())
            }
            Response::Error { description, .. } => Err(description),
            Response::AuthMessage { .. } => Err("unexpected authentication message".into()),
        }
    }

    /// Abandon the current login attempt, if any. An error means the
    /// connection is unusable.
    pub fn cancel(&mut self) -> Result<(), String> {
        if self.pending {
            // greetd forgets the session whatever it replies.
            self.request(Request::CancelSession)?;
            self.pending = false;
        }
        Ok(())
    }
}

/// Command and environment for a session `.desktop` entry. The command goes
/// through `sh -c` so `Exec=` lines with quoting or variables work.
pub fn session_command(session: &koon_core::sessions::Session) -> (Vec<String>, Vec<String>) {
    let cmd = vec![
        "/bin/sh".into(),
        "-c".into(),
        format!("exec {}", session.exec),
    ];
    let env = vec![
        "XDG_SESSION_TYPE=wayland".into(),
        format!("XDG_SESSION_DESKTOP={}", session.id),
        format!("XDG_CURRENT_DESKTOP={}", session.current_desktop()),
    ];
    (cmd, env)
}

#[cfg(test)]
mod tests {
    use super::*;
    use koon_core::sessions::Session;

    /// greetd as the client sees it: a failed session stays configured until
    /// it is cancelled, even by a later connection (greetd 0.9 and 0.10).
    fn fake_greetd(mut stream: UnixStream, mut configured: bool) {
        std::thread::spawn(move || {
            let error = |error_type, description: &str| Response::Error {
                error_type,
                description: description.into(),
            };
            while let Ok(request) = Request::read_from(&mut stream) {
                let response = match request {
                    Request::CreateSession { .. } if configured => {
                        error(ErrorType::Error, "a session is already being configured")
                    }
                    Request::CreateSession { .. } => {
                        configured = true;
                        Response::AuthMessage {
                            auth_message_type: AuthMessageType::Secret,
                            auth_message: "Password: ".into(),
                        }
                    }
                    Request::PostAuthMessageResponse { response }
                        if response.as_deref() == Some("right") =>
                    {
                        Response::Success
                    }
                    Request::PostAuthMessageResponse { .. } => error(ErrorType::AuthError, ""),
                    Request::CancelSession => {
                        configured = false;
                        Response::Success
                    }
                    Request::StartSession { .. } => Response::Success,
                };
                if response.write_to(&mut stream).is_err() {
                    return;
                }
            }
        });
    }

    fn client(configured: bool) -> Client {
        let (ours, theirs) = UnixStream::pair().unwrap();
        fake_greetd(theirs, configured);
        Client::new(ours)
    }

    #[test]
    fn right_password_works_after_wrong_ones() {
        let mut client = client(false);
        for _ in 0..2 {
            assert_eq!(
                client.begin("koon", "wrong".into()),
                Err("Authentication failed".into())
            );
        }
        assert!(matches!(
            client.begin("koon", "right".into()),
            Ok(Step::Authenticated { .. })
        ));
    }

    #[test]
    fn new_connection_replaces_the_session_a_lost_one_left() {
        assert!(matches!(
            client(true).begin("koon", "right".into()),
            Ok(Step::Authenticated { .. })
        ));
    }

    #[test]
    fn builds_session_command() {
        let s = Session {
            id: "koon-shell".into(),
            name: "Kōon Desktop".into(),
            comment: None,
            exec: "start-koon-desktop".into(),
            desktop_names: Some("Koon".into()),
        };
        let (cmd, env) = session_command(&s);
        assert_eq!(cmd, ["/bin/sh", "-c", "exec start-koon-desktop"]);
        assert!(env.contains(&"XDG_CURRENT_DESKTOP=Koon".to_string()));
        assert!(env.contains(&"XDG_SESSION_DESKTOP=koon-shell".to_string()));
    }

    #[test]
    fn connect_without_greetd_fails_cleanly() {
        if std::env::var_os("GREETD_SOCK").is_none() {
            assert!(Client::connect().is_err());
        }
    }
}
