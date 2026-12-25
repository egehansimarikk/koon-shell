//! What polkit asks the agent: which action, for whom, and who may approve.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use koon_core::icons::symbolic;
use koon_core::users::UserAccount;
use tokio::sync::oneshot;

/// How a request ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// The helper told polkitd that the user is who they claim to be.
    Authorized,
    /// The user closed the dialog.
    Cancelled,
}

/// The pending D-Bus reply. Dropping every clone without an answer counts
/// as [`Outcome::Cancelled`].
#[derive(Clone)]
pub struct Reply(Arc<Mutex<Option<oneshot::Sender<Outcome>>>>);

impl Reply {
    pub fn new() -> (Self, oneshot::Receiver<Outcome>) {
        let (tx, rx) = oneshot::channel();
        (Reply(Arc::new(Mutex::new(Some(tx)))), rx)
    }

    pub fn send(&self, outcome: Outcome) {
        let sender = self.0.lock().ok().and_then(|mut guard| guard.take());
        if let Some(sender) = sender {
            // polkitd may have cancelled in the meantime.
            let _ = sender.send(outcome);
        }
    }
}

impl std::fmt::Debug for Reply {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Reply")
    }
}

/// One `BeginAuthentication` call.
#[derive(Debug, Clone)]
pub struct Request {
    pub cookie: String,
    pub action_id: String,
    /// polkit's sentence, already in the user's language.
    pub message: String,
    /// The command, unit or device the action is about.
    pub target: Option<String>,
    /// Name of the program that asked.
    pub requester: Option<String>,
    /// Accounts that may approve, the preferred one first. Never empty.
    pub accounts: Vec<UserAccount>,
    pub reply: Reply,
}

/// Kind of task, for the dialog's heading and icon.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Category {
    Updates,
    Command,
    Services,
    Network,
    Storage,
    Power,
    Accounts,
    Admin,
}

/// Action id prefixes, most specific first.
const CATEGORIES: [(&str, Category); 19] = [
    ("org.freedesktop.packagekit.", Category::Updates),
    ("org.projectatomic.rpmostree1.", Category::Updates),
    ("org.containers.bootc", Category::Updates),
    ("org.freedesktop.Flatpak.", Category::Updates),
    ("org.freedesktop.fwupd.", Category::Updates),
    ("org.debian.apt.", Category::Updates),
    ("org.rpm.dnf.", Category::Updates),
    ("com.ubuntu.pkexec.synaptic", Category::Updates),
    ("org.freedesktop.policykit.exec", Category::Command),
    ("org.freedesktop.systemd1.", Category::Services),
    ("org.freedesktop.NetworkManager.", Category::Network),
    ("org.fedoraproject.FirewallD1.", Category::Network),
    ("org.bluez.", Category::Network),
    ("org.freedesktop.udisks2.", Category::Storage),
    ("org.freedesktop.UDisks2.", Category::Storage),
    ("org.gnome.gparted", Category::Storage),
    ("org.freedesktop.login1.", Category::Power),
    ("org.freedesktop.accounts.", Category::Accounts),
    ("org.freedesktop.home1.", Category::Accounts),
];

impl Category {
    pub fn of(action_id: &str) -> Self {
        CATEGORIES
            .iter()
            .find(|(prefix, _)| action_id.starts_with(prefix))
            .map_or(Category::Admin, |(_, category)| *category)
    }

    pub fn icon(self) -> &'static [u8] {
        match self {
            Category::Updates => symbolic::PACKAGE,
            Category::Command => symbolic::TERMINAL,
            Category::Services => symbolic::GEAR,
            Category::Network => symbolic::ETHERNET,
            Category::Storage => symbolic::DISK,
            Category::Power => symbolic::POWER,
            Category::Accounts => symbolic::USER,
            Category::Admin => symbolic::SHIELD,
        }
    }
}

/// Drop control characters and the invisible direction marks that could
/// make a command look like another one; line breaks become spaces.
pub fn sanitize(text: &str) -> String {
    text.chars()
        .filter_map(|c| match c {
            '\n' | '\r' | '\t' => Some(' '),
            '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' => None,
            c if c.is_control() => None,
            c => Some(c),
        })
        .collect::<String>()
        .trim()
        .to_string()
}

/// `text` with its middle cut out if it is longer than `max` characters, so
/// both the program and its last arguments stay visible.
pub fn elide_middle(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let keep = max.saturating_sub(1);
    let head = keep.div_ceil(2);
    let tail = keep - head;
    let mut out: String = chars[..head].iter().collect();
    out.push('…');
    out.extend(&chars[chars.len() - tail..]);
    out
}

/// The subject of the action, from polkit's `details`.
pub fn target(details: &HashMap<String, String>) -> Option<String> {
    let get = |key: &str| {
        details
            .get(key)
            .map(|v| sanitize(v))
            .filter(|v| !v.is_empty())
    };
    if let Some(unit) = get("unit") {
        return Some(match get("verb") {
            Some(verb) => format!("{verb} {unit}"),
            None => unit,
        });
    }
    ["command_line", "program", "device", "drive", "id", "name"]
        .into_iter()
        .find_map(get)
}

/// The order accounts are offered in: whoever is logged in, then other
/// people, then `root`.
pub fn sort_accounts(accounts: &mut [UserAccount], current_uid: u32) {
    accounts.sort_by_key(|a| (a.uid != current_uid, a.uid == 0, a.uid));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn details(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect()
    }

    fn account(uid: u32) -> UserAccount {
        UserAccount {
            name: format!("u{uid}"),
            real_name: String::new(),
            uid,
            home: "/".into(),
            avatar: None,
        }
    }

    #[test]
    fn categories_follow_the_action_id() {
        for (id, category) in [
            (
                "org.freedesktop.packagekit.system-update",
                Category::Updates,
            ),
            ("org.projectatomic.rpmostree1.upgrade", Category::Updates),
            ("org.freedesktop.policykit.exec", Category::Command),
            ("org.freedesktop.systemd1.manage-units", Category::Services),
            ("com.example.anything", Category::Admin),
        ] {
            assert_eq!(Category::of(id), category, "{id}");
        }
    }

    #[test]
    fn target_prefers_the_full_command() {
        let d = details(&[
            ("program", "/usr/bin/true"),
            ("command_line", "/usr/bin/true --x"),
        ]);
        assert_eq!(target(&d).as_deref(), Some("/usr/bin/true --x"));
        let d = details(&[("unit", "sshd.service"), ("verb", "restart")]);
        assert_eq!(target(&d).as_deref(), Some("restart sshd.service"));
        assert_eq!(target(&details(&[("polkit.message", "x")])), None);
        assert_eq!(target(&details(&[("program", " ")])), None);
    }

    #[test]
    fn sanitize_removes_lookalike_tricks() {
        assert_eq!(sanitize("rm\n-rf\t/"), "rm -rf /");
        assert_eq!(sanitize("a\u{202E}b\u{200B}c\u{1b}[31m"), "abc[31m");
        assert_eq!(sanitize("güncelleme"), "güncelleme");
    }

    #[test]
    fn long_commands_keep_both_ends() {
        assert_eq!(elide_middle("short", 10), "short");
        let cut = elide_middle("/usr/bin/tool --with a very long tail.sh", 15);
        assert_eq!(cut.chars().count(), 15);
        assert!(cut.starts_with("/usr/bi"));
        assert!(cut.ends_with("tail.sh"));
    }

    #[test]
    fn the_logged_in_user_comes_first_and_root_last() {
        let mut accounts = [account(0), account(1001), account(1000)];
        sort_accounts(&mut accounts, 1000);
        assert_eq!(accounts.map(|a| a.uid), [1000, 1001, 0]);
    }

    #[tokio::test]
    async fn a_dropped_reply_is_a_closed_channel() {
        let (reply, rx) = Reply::new();
        drop(reply);
        assert!(rx.await.is_err());
        let (reply, rx) = Reply::new();
        reply.send(Outcome::Authorized);
        reply.send(Outcome::Cancelled);
        assert_eq!(rx.await, Ok(Outcome::Authorized));
    }
}
