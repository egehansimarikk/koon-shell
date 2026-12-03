//! Live config reload: `org.koon.Shell.ReloadConfig`.
//!
//! After `koon-settings` writes `shell.toml` (or the dock pins), it
//! broadcasts the signal `ReloadConfig` of interface [`INTERFACE`] at
//! [`OBJECT_PATH`] on the session bus. No one owns a name for it: any
//! process may send it (`busctl --user emit /org/koon/Shell org.koon.Shell
//! ReloadConfig` works from a script too) and every running component that
//! follows [`reload_stream`] reloads its config without a session restart.

use futures::{Stream, StreamExt};
use zbus::{MatchRule, MessageStream};

use super::session_bus;

pub const OBJECT_PATH: &str = "/org/koon/Shell";
pub const INTERFACE: &str = "org.koon.Shell";
pub const RELOAD_SIGNAL: &str = "ReloadConfig";

/// Tell every running shell component to reload its config.
pub async fn emit_reload() -> Result<(), String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    conn.emit_signal(None::<&str>, OBJECT_PATH, INTERFACE, RELOAD_SIGNAL, &())
        .await
        .map_err(|e| e.to_string())
}

/// One item per `ReloadConfig` signal (use with `Subscription::run`).
pub fn reload_stream() -> impl Stream<Item = ()> {
    iced::stream::channel(4, async |mut output| {
        use futures::SinkExt;

        let signals = async {
            let conn = session_bus().await?;
            let rule = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .path(OBJECT_PATH)?
                .interface(INTERFACE)?
                .member(RELOAD_SIGNAL)?
                .build();
            MessageStream::for_match_rule(rule, conn, Some(4)).await
        };
        let mut signals = match signals.await {
            Ok(s) => s,
            Err(err) => {
                log::warn!("live config reload unavailable: {err}");
                return;
            }
        };
        while signals.next().await.is_some() {
            if output.send(()).await.is_err() {
                return;
            }
        }
    })
}
