//! The D-Bus side: registers with polkitd as this session's authentication
//! agent and serves `org.freedesktop.PolicyKit1.AuthenticationAgent`.
//!
//! polkitd accepts one agent per session, which is what makes a second
//! `koon-polkit-agent` (or one next to another desktop's agent) harmless: it
//! is refused, says so and exits. polkitd forgets its agents when it
//! restarts, so the registration is repeated whenever it reappears on the
//! bus, and until it succeeds.

use std::collections::HashMap;
use std::time::Duration;

use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::{SinkExt, Stream, StreamExt};
use koon_core::dbus::system_bus;
use koon_core::users;
use tokio::time::Instant;
use zbus::fdo::DBusProxy;
use zbus::message::Header;
use zbus::names::BusName;
use zbus::zvariant::{OwnedObjectPath, OwnedValue, Value};

use crate::request::{Outcome, Reply, Request, sanitize, sort_accounts, target};

const AUTHORITY: &str = "org.freedesktop.PolicyKit1";
const AUTHORITY_PATH: &str = "/org/freedesktop/PolicyKit1/Authority";
const AUTHORITY_INTERFACE: &str = "org.freedesktop.PolicyKit1.Authority";
/// First wait before registering again after a failure; doubles up to
/// [`LONGEST_RETRY`].
const RETRY: Duration = Duration::from_secs(1);
const LONGEST_RETRY: Duration = Duration::from_secs(60);
const AGENT_PATH: &str = "/org/koon/PolicyKit1/AuthenticationAgent";

#[derive(Debug, Clone)]
pub enum AgentEvent {
    Begin(Box<Request>),
    /// polkitd no longer needs the answer to this cookie.
    Cancel(String),
    /// Another agent already serves this session.
    AlreadyServed,
    /// The agent can't serve anyone any more.
    Failed(String),
}

/// Whose requests the agent answers.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// The login session this process belongs to.
    Session,
    /// One process only, like `pkttyagent --process` (development).
    Process(u32),
}

#[derive(Debug, zbus::DBusError)]
#[zbus(prefix = "org.freedesktop.PolicyKit1.Error")]
enum AgentError {
    #[zbus(error)]
    ZBus(zbus::Error),
    Failed(String),
    Cancelled(String),
}

struct Agent {
    tx: UnboundedSender<AgentEvent>,
}

/// Only polkitd may open the password dialog.
async fn check_sender(conn: &zbus::Connection, header: &Header<'_>) -> Result<(), AgentError> {
    let owner = DBusProxy::new(conn)
        .await?
        .get_name_owner(BusName::try_from(AUTHORITY).map_err(zbus::Error::from)?)
        .await
        .map_err(zbus::Error::from)?;
    if header.sender().is_some_and(|s| *s == *owner) {
        Ok(())
    } else {
        log::warn!("ignoring a request from {:?}, not polkitd", header.sender());
        Err(AgentError::Failed("only polkitd may call the agent".into()))
    }
}

#[zbus::interface(name = "org.freedesktop.PolicyKit1.AuthenticationAgent")]
impl Agent {
    /// Returns once the user has authenticated or closed the dialog.
    #[allow(clippy::too_many_arguments)]
    async fn begin_authentication(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        action_id: String,
        message: String,
        _icon_name: String,
        details: HashMap<String, String>,
        cookie: String,
        identities: Vec<(String, HashMap<String, OwnedValue>)>,
    ) -> Result<(), AgentError> {
        check_sender(conn, &header).await?;
        log::info!("authentication requested for {action_id}");
        let uids = unix_users(&identities);
        let (reply, outcome) = Reply::new();
        // NSS and procfs lookups may block.
        let request = tokio::task::spawn_blocking(move || {
            let mut accounts: Vec<_> = uids.into_iter().filter_map(users::by_uid).collect();
            let me = users::current_user().map_or(u32::MAX, |u| u.uid);
            sort_accounts(&mut accounts, me);
            Request {
                cookie,
                message: sanitize(&message),
                target: target(&details),
                requester: requester(&details),
                action_id: sanitize(&action_id),
                accounts,
                reply,
            }
        })
        .await
        .map_err(|e| AgentError::Failed(e.to_string()))?;
        if request.accounts.is_empty() {
            log::error!("no local account may authorise {}", request.action_id);
            return Err(AgentError::Failed("no usable identity".into()));
        }
        let _ = self.tx.unbounded_send(AgentEvent::Begin(Box::new(request)));
        match outcome.await {
            Ok(Outcome::Authorized) => Ok(()),
            Ok(Outcome::Cancelled) | Err(_) => Err(AgentError::Cancelled(
                "the authentication dialog was dismissed".into(),
            )),
        }
    }

    async fn cancel_authentication(
        &self,
        #[zbus(header)] header: Header<'_>,
        #[zbus(connection)] conn: &zbus::Connection,
        cookie: String,
    ) -> Result<(), AgentError> {
        check_sender(conn, &header).await?;
        let _ = self.tx.unbounded_send(AgentEvent::Cancel(cookie));
        Ok(())
    }
}

/// polkitd expands groups itself, so only `unix-user` matters.
fn unix_users(identities: &[(String, HashMap<String, OwnedValue>)]) -> Vec<u32> {
    identities
        .iter()
        .filter(|(kind, _)| kind == "unix-user")
        .filter_map(|(_, details)| u32::try_from(details.get("uid")?).ok())
        .collect()
}

/// Name of the program the request is made for.
fn requester(details: &HashMap<String, String>) -> Option<String> {
    ["polkit.subject-pid", "polkit.caller-pid"]
        .into_iter()
        .filter_map(|key| details.get(key)?.parse::<u32>().ok())
        .find_map(|pid| std::fs::read_to_string(format!("/proc/{pid}/comm")).ok())
        .map(|name| sanitize(&name))
        .filter(|name| !name.is_empty())
}

async fn session_id(conn: &zbus::Connection) -> zbus::Result<String> {
    if let Some(id) = std::env::var("XDG_SESSION_ID")
        .ok()
        .filter(|id| !id.is_empty())
    {
        return Ok(id);
    }
    // Started without the login environment: ask logind.
    let manager = zbus::Proxy::new(
        conn,
        "org.freedesktop.login1",
        "/org/freedesktop/login1",
        "org.freedesktop.login1.Manager",
    )
    .await?;
    let path: OwnedObjectPath = manager
        .call("GetSessionByPID", &(std::process::id(),))
        .await?;
    zbus::Proxy::new(
        conn,
        "org.freedesktop.login1",
        path,
        "org.freedesktop.login1.Session",
    )
    .await?
    .get_property("Id")
    .await
}

/// Start time of a process in clock ticks (field 22 of `/proc/pid/stat`).
fn start_time(stat: &str) -> Option<u64> {
    // The command name (field 2) may contain spaces and parentheses.
    let after = &stat[stat.rfind(')')? + 1..];
    after.split_whitespace().nth(19)?.parse().ok()
}

async fn register(conn: &zbus::Connection, subject: &Subject) -> zbus::Result<()> {
    let subject: (&str, HashMap<&str, Value<'_>>) = match subject {
        Subject::Session => (
            "unix-session",
            HashMap::from([("session-id", Value::from(session_id(conn).await?))]),
        ),
        Subject::Process(pid) => {
            let start = std::fs::read_to_string(format!("/proc/{pid}/stat"))
                .ok()
                .and_then(|stat| start_time(&stat))
                .ok_or_else(|| zbus::Error::Failure(format!("no process {pid}")))?;
            (
                "unix-process",
                HashMap::from([
                    ("pid", Value::from(*pid)),
                    ("start-time", Value::from(start)),
                ]),
            )
        }
    };
    let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "C".into());
    zbus::Proxy::new(conn, AUTHORITY, AUTHORITY_PATH, AUTHORITY_INTERFACE)
        .await?
        .call::<_, _, ()>(
            "RegisterAuthenticationAgent",
            &(subject, locale.as_str(), AGENT_PATH),
        )
        .await
}

fn already_served(err: &zbus::Error) -> bool {
    matches!(err, zbus::Error::MethodError(_, Some(text), _) if text.contains("already exists"))
}

async fn serve(
    conn: &zbus::Connection,
    subject: Subject,
    retry: Duration,
    output: &mut futures::channel::mpsc::Sender<AgentEvent>,
) -> zbus::Result<()> {
    let (tx, mut events) = unbounded();
    conn.object_server().at(AGENT_PATH, Agent { tx }).await?;
    // Subscribed before registering, so a restart in between isn't missed.
    let mut owners = DBusProxy::new(conn)
        .await?
        .receive_name_owner_changed_with_args(&[(0, AUTHORITY)])
        .await?;

    let mut registered = false;
    let mut first = true;
    let mut wait = retry;
    let mut due = Instant::now();
    loop {
        tokio::select! {
            event = events.next() => {
                let Some(event) = event else { return Ok(()) };
                if output.send(event).await.is_err() {
                    return Ok(());
                }
            }
            change = owners.next() => {
                let Some(change) = change else {
                    return Err(zbus::Error::Failure("lost the system bus".into()));
                };
                // polkitd forgets its agents when it restarts.
                if change.args().is_ok_and(|a| a.new_owner().is_some()) {
                    registered = false;
                    wait = retry;
                    due = Instant::now();
                }
            }
            () = tokio::time::sleep_until(due), if !registered => {
                match register(conn, &subject).await {
                    Ok(()) => {
                        log::info!("registered as the authentication agent ({subject:?})");
                        registered = true;
                    }
                    Err(err) if already_served(&err) => {
                        if first {
                            let _ = output.send(AgentEvent::AlreadyServed).await;
                            return Ok(());
                        }
                        // By us: an earlier call may have started polkitd,
                        // whose appearance is announced here as well.
                        registered = true;
                    }
                    Err(err) => {
                        log::warn!("cannot register with polkit, trying again in {wait:?}: {err}");
                        due = Instant::now() + wait;
                        wait = (wait * 2).min(LONGEST_RETRY);
                    }
                }
                first = false;
            }
        }
    }
}

/// Serve `subject` and yield requests (use with `Subscription::run_with`).
pub fn stream(subject: Subject) -> impl Stream<Item = AgentEvent> {
    iced::stream::channel(8, async move |mut output| {
        let result = async { serve(system_bus().await?, subject, RETRY, &mut output).await };
        if let Err(err) = result.await {
            let _ = output.send(AgentEvent::Failed(err.to_string())).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// polkitd that refuses the first registrations.
    struct Authority {
        refusals: u32,
        registered: tokio::sync::mpsc::UnboundedSender<()>,
    }

    #[zbus::interface(name = "org.freedesktop.PolicyKit1.Authority")]
    impl Authority {
        fn register_authentication_agent(
            &mut self,
            _subject: (String, HashMap<String, OwnedValue>),
            _locale: String,
            _path: String,
        ) -> zbus::fdo::Result<()> {
            if self.refusals > 0 {
                self.refusals -= 1;
                return Err(zbus::fdo::Error::Failed("not yet".into()));
            }
            let _ = self.registered.send(());
            Ok(())
        }
    }

    async fn peers(authority: Authority) -> (zbus::Connection, zbus::Connection) {
        let (ours, theirs) = tokio::net::UnixStream::pair().unwrap();
        let polkitd = zbus::connection::Builder::unix_stream(theirs)
            .server(zbus::Guid::generate())
            .unwrap()
            .p2p()
            .serve_at(AUTHORITY_PATH, authority)
            .unwrap()
            .build();
        let agent = zbus::connection::Builder::unix_stream(ours).p2p().build();
        tokio::try_join!(polkitd, agent).unwrap()
    }

    #[tokio::test]
    async fn registers_again_after_a_refusal() {
        let (registered, mut registrations) = tokio::sync::mpsc::unbounded_channel();
        let (_polkitd, conn) = peers(Authority {
            refusals: 3,
            registered,
        })
        .await;
        let (mut output, _events) = futures::channel::mpsc::channel(8);
        let subject = Subject::Process(std::process::id());
        let serving = serve(&conn, subject, Duration::from_millis(1), &mut output);
        let registered =
            async { tokio::time::timeout(Duration::from_secs(5), registrations.recv()).await };
        tokio::select! {
            result = serving => panic!("stopped serving: {result:?}"),
            result = registered => assert_eq!(result, Ok(Some(()))),
        }
    }

    #[test]
    fn reads_only_unix_users() {
        let uid = |v: u32| {
            HashMap::from([(
                "uid".to_string(),
                OwnedValue::try_from(Value::from(v)).unwrap(),
            )])
        };
        let ids = [
            ("unix-user".to_string(), uid(1000)),
            ("unix-group".to_string(), uid(10)),
            ("unix-user".to_string(), uid(0)),
        ];
        assert_eq!(unix_users(&ids), [1000, 0]);
    }

    #[test]
    fn start_time_survives_odd_process_names() {
        let stat = "42 (a) b (c)) S 1 42 42 0 -1 4194304 1 2 3 4 5 6 7 8 20 0 1 0 98765 1 2";
        assert_eq!(start_time(stat), Some(98765));
        let own = std::fs::read_to_string("/proc/self/stat").unwrap();
        assert!(start_time(&own).is_some());
    }
}
