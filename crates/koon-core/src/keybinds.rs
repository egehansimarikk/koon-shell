//! Keyboard shortcuts of the session's `wayfire.ini`: list them in a
//! readable form and rebind one in place.
//!
//! Two kinds of bindings are listed: the `[command]` plugin's
//! `binding_<name>` (also `repeatable_` / `always_` / `release_binding_`)
//! with its `command_<name>`, and the activators of the plugins Kōon uses
//! (close window, switcher, expo, workspaces, …; see [`PLUGIN_BINDINGS`]).
//! Bindings set to `none` / `disabled` are left out.
//!
//! Like [`crate::wayfire`] this edits the file textually, so comments,
//! ordering and everything it does not touch stay verbatim. Wayfire picks
//! the change up by itself.

use crate::wayfire;

/// One binding of `wayfire.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keybind {
    /// Section of the option, e.g. `command`, `expo`.
    pub section: String,
    /// Option name, e.g. `binding_terminal`, `toggle`.
    pub option: String,
    /// Wayfire syntax, e.g. `<super> <shift> KEY_1`.
    pub key: String,
    /// Fires when the key is released (a lone modifier such as `<super>`,
    /// or a `release_binding_`).
    pub on_release: bool,
    /// What it does, e.g. `Open the launcher`.
    pub action: String,
}

impl Keybind {
    /// `<super> <shift> KEY_1` → `Super + Shift + 1`.
    pub fn pretty_key(&self) -> String {
        pretty_key(&self.key)
    }
}

/// Plugin activators listed besides `[command]`: section, option, text.
pub const PLUGIN_BINDINGS: [(&str, &str, &str); 30] = [
    ("core", "close_top_view", "Close the window"),
    ("switcher", "next_view", "Switch windows"),
    ("switcher", "prev_view", "Switch windows (backwards)"),
    ("fast-switcher", "activate", "Quick window switch"),
    ("expo", "toggle", "Show all workspaces"),
    ("scale", "toggle", "Show the windows of this workspace"),
    ("scale", "toggle_all", "Show all windows"),
    ("grid", "slot_l", "Snap to the left half"),
    ("grid", "slot_r", "Snap to the right half"),
    ("grid", "slot_c", "Maximize"),
    ("grid", "restore", "Restore the window size"),
    ("wm-actions", "toggle_fullscreen", "Toggle fullscreen"),
    ("wm-actions", "toggle_maximize", "Toggle maximize"),
    ("wm-actions", "minimize", "Minimize"),
    ("wm-actions", "toggle_always_on_top", "Toggle always on top"),
    ("wm-actions", "toggle_showdesktop", "Show the desktop"),
    ("vswitch", "binding_left", "Previous workspace"),
    ("vswitch", "binding_right", "Next workspace"),
    (
        "vswitch",
        "with_win_left",
        "Move the window to the previous workspace",
    ),
    (
        "vswitch",
        "with_win_right",
        "Move the window to the next workspace",
    ),
    ("vswitch", "binding_1", "Go to workspace 1"),
    ("vswitch", "binding_2", "Go to workspace 2"),
    ("vswitch", "binding_3", "Go to workspace 3"),
    ("vswitch", "binding_4", "Go to workspace 4"),
    ("vswitch", "send_win_1", "Send the window to workspace 1"),
    ("vswitch", "send_win_2", "Send the window to workspace 2"),
    ("vswitch", "send_win_3", "Send the window to workspace 3"),
    ("vswitch", "send_win_4", "Send the window to workspace 4"),
    ("oswitch", "next_output", "Focus the next monitor"),
    ("invert", "toggle", "Invert colours"),
];

/// Prefixes of `[command]` binding options, longest first.
const COMMAND_PREFIXES: [&str; 4] = [
    "repeatable_binding_",
    "release_binding_",
    "always_binding_",
    "binding_",
];

/// `<super> <shift> KEY_1` → `Super + Shift + 1`; alternatives joined by
/// ` / `.
pub fn pretty_key(key: &str) -> String {
    let mut keys: Vec<String> = Vec::new();
    for alt in key.split('|') {
        let tokens: Vec<_> = alt.split_whitespace().map(pretty_token).collect();
        let pretty = tokens.join(" + ");
        // Two key codes can share a name (`KEY_SYSRQ | KEY_PRINT`).
        if !pretty.is_empty() && !keys.contains(&pretty) {
            keys.push(pretty);
        }
    }
    keys.join(" / ")
}

fn pretty_token(token: &str) -> String {
    if let Some(m) = token.strip_prefix('<').and_then(|t| t.strip_suffix('>')) {
        return match m {
            "super" => "Super".into(),
            "alt" => "Alt".into(),
            "ctrl" => "Ctrl".into(),
            "shift" => "Shift".into(),
            other => other.into(),
        };
    }
    if let Some(button) = token.strip_prefix("BTN_") {
        return format!("Mouse {}", button.to_ascii_lowercase());
    }
    let name = token.strip_prefix("KEY_").unwrap_or(token);
    match name {
        "SYSRQ" | "PRINT" => "Print".into(),
        "ENTER" => "Enter".into(),
        "ESC" => "Esc".into(),
        "VOLUMEUP" => "Volume Up".into(),
        "VOLUMEDOWN" => "Volume Down".into(),
        "MUTE" => "Mute".into(),
        "MICMUTE" => "Mic Mute".into(),
        "BRIGHTNESSUP" => "Brightness Up".into(),
        "BRIGHTNESSDOWN" => "Brightness Down".into(),
        n if n.len() == 1 => n.into(),
        n => {
            let lower = n.to_ascii_lowercase();
            let mut chars = lower.chars();
            chars
                .next()
                .map(|c| c.to_ascii_uppercase().to_string() + chars.as_str())
                .unwrap_or_default()
        }
    }
}

/// Friendly text for a `[command]` command line.
fn describe_command(cmd: &str) -> String {
    const KNOWN: [(&str, &str); 16] = [
        ("koon-launcher", "Open the launcher"),
        ("koon-lock", "Lock the screen"),
        ("koon-panel --ctl quick-settings", "Toggle Quick Settings"),
        (
            "koon-panel --ctl notifications",
            "Toggle the notification drawer",
        ),
        ("koon-panel --ctl volume-up", "Volume up"),
        ("koon-panel --ctl volume-down", "Volume down"),
        ("koon-panel --ctl volume-mute", "Mute / unmute"),
        ("@DEFAULT_AUDIO_SOURCE@", "Mute / unmute the microphone"),
        ("koon-panel --ctl brightness-up", "Brightness up"),
        ("koon-panel --ctl brightness-down", "Brightness down"),
        ("TERMINAL", "Open a terminal"),
        ("nautilus", "Open the file manager"),
        ("--save-replay", "Save the instant replay"),
        (
            "koon-capture --fullscreen",
            "Screenshot of the whole screen",
        ),
        ("koon-capture", "Take a screenshot"),
        ("koon-clip", "Clipboard history"),
    ];
    KNOWN
        .iter()
        .find(|(needle, _)| cmd.contains(needle))
        .map_or_else(|| format!("Run {cmd}"), |(_, text)| (*text).to_string())
}

fn disabled(value: &str) -> bool {
    matches!(value.trim(), "" | "none" | "disabled")
}

/// A lone modifier (`<super>`) fires on release in Wayfire.
fn modifier_only(key: &str) -> bool {
    key.split('|').any(|alt| {
        let mut toks = alt.split_whitespace().peekable();
        toks.peek().is_some() && toks.all(|t| t.starts_with('<'))
    })
}

/// All listed bindings of `ini`: `[command]` first, in file order, then
/// [`PLUGIN_BINDINGS`] in table order.
pub fn parse(ini: &str) -> Vec<Keybind> {
    let all = wayfire::entries(ini);
    let mut out = Vec::new();
    for e in all.iter().filter(|e| e.section == "command") {
        let Some((prefix, name)) = COMMAND_PREFIXES
            .iter()
            .find_map(|p| e.key.strip_prefix(p).map(|n| (*p, n)))
        else {
            continue;
        };
        if disabled(&e.value) {
            continue;
        }
        let command = wayfire::get(ini, "command", &format!("command_{name}")).unwrap_or_default();
        out.push(Keybind {
            section: e.section.clone(),
            option: e.key.clone(),
            key: e.value.clone(),
            on_release: prefix == "release_binding_" || modifier_only(&e.value),
            action: if command.is_empty() {
                "—".into()
            } else {
                describe_command(&command)
            },
        });
    }
    for (section, option, text) in PLUGIN_BINDINGS {
        if let Some(value) = wayfire::get(ini, section, option)
            && !disabled(&value)
        {
            out.push(Keybind {
                section: section.into(),
                option: option.into(),
                on_release: modifier_only(&value),
                key: value,
                action: text.into(),
            });
        }
    }
    out
}

/// Wayfire binding syntax: alternatives separated by `|`, each made of
/// `<super>` / `<alt>` / `<ctrl>` / `<shift>` and at most one `KEY_*` or
/// `BTN_*` code (upper case, digits, `_`), at least one token.
pub fn valid_key(key: &str) -> bool {
    !key.trim().is_empty()
        && key.split('|').all(|alt| {
            let toks: Vec<&str> = alt.split_whitespace().collect();
            let codes = toks.iter().filter(|t| !t.starts_with('<')).count();
            !toks.is_empty()
                && codes <= 1
                && toks.iter().all(|t| {
                    matches!(*t, "<super>" | "<alt>" | "<ctrl>" | "<shift>")
                        || ((t.starts_with("KEY_") || t.starts_with("BTN_"))
                            && t.len() > 4
                            && t.chars()
                                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_'))
                })
        })
}

/// Normalised form for duplicate checks: tokens in one order, single spaces.
fn normalise(key: &str) -> Vec<String> {
    let mut alts: Vec<String> = key
        .split('|')
        .map(|alt| {
            let mut toks: Vec<&str> = alt.split_whitespace().collect();
            toks.sort_unstable();
            toks.join(" ")
        })
        .collect();
    alts.sort();
    alts
}

/// `ini` with the `index`-th binding (as numbered by [`parse`]) set to
/// `new_key`.
pub fn rebind(ini: &str, index: usize, new_key: &str) -> Result<String, String> {
    let new_key = new_key.split_whitespace().collect::<Vec<_>>().join(" ");
    if !valid_key(&new_key) {
        return Err(format!(
            "“{new_key}” is not a valid key (example: <super> <shift> KEY_T)"
        ));
    }
    let list = parse(ini);
    let target = list.get(index).ok_or("that shortcut no longer exists")?;
    let wanted = normalise(&new_key);
    if list
        .iter()
        .enumerate()
        .any(|(i, k)| i != index && normalise(&k.key).iter().any(|a| wanted.contains(a)))
    {
        return Err(format!(
            "{} is already used by another shortcut",
            pretty_key(&new_key)
        ));
    }
    Ok(wayfire::set(ini, &target.section, &target.option, &new_key))
}

async fn blocking<T: Send + 'static>(
    f: impl FnOnce() -> std::io::Result<T> + Send + 'static,
) -> std::io::Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .unwrap_or_else(|e| Err(std::io::Error::other(e)))
}

/// Bindings of the active `wayfire.ini` (empty without one).
pub async fn read() -> Vec<Keybind> {
    blocking(|| std::fs::read_to_string(wayfire::ini_path()).map(|ini| parse(&ini)))
        .await
        .unwrap_or_default()
}

/// Rebind a shortcut in `wayfire.ini`; Wayfire applies it at once. The file
/// is only written when the result still lists the same number of
/// bindings.
pub async fn set_key(index: usize, new_key: String) -> Result<(), String> {
    blocking(move || {
        wayfire::edit(|ini| {
            let patched = rebind(ini, index, &new_key).map_err(std::io::Error::other)?;
            if parse(&patched).len() != parse(ini).len() {
                return Err(std::io::Error::other(
                    "refusing to write a broken wayfire.ini",
                ));
            }
            Ok(patched)
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    const INI: &str = "[core]\nclose_top_view = <super> KEY_Q | <alt> KEY_F4\n\n\
        [command]\n# binding_old = <super> KEY_Z\nbinding_launcher = <super>\n\
        command_launcher = koon-launcher\nbinding_files = <super> KEY_E\n\
        command_files = exec nautilus\nrepeatable_binding_volume_up = KEY_VOLUMEUP\n\
        command_volume_up = koon-panel --ctl volume-up\nbinding_off = none\ncommand_off = x\n\n\
        [vswitch]\nbinding_1 = <super> KEY_1\nbinding_up = none\n";

    #[test]
    fn parses_commands_and_plugins() {
        let k = parse(INI);
        let actions: Vec<&str> = k.iter().map(|k| k.action.as_str()).collect();
        assert_eq!(
            actions,
            [
                "Open the launcher",
                "Open the file manager",
                "Volume up",
                "Close the window",
                "Go to workspace 1"
            ]
        );
        assert!(k[0].on_release);
        assert!(!k[1].on_release);
        assert_eq!(k[3].section, "core");
    }

    #[test]
    fn pretty_keys() {
        assert_eq!(pretty_key("<super> <shift> KEY_1"), "Super + Shift + 1");
        assert_eq!(pretty_key("KEY_VOLUMEUP"), "Volume Up");
        assert_eq!(
            pretty_key("<super> KEY_Q | <alt> KEY_F4"),
            "Super + Q / Alt + F4"
        );
        assert_eq!(pretty_key("KEY_SYSRQ | KEY_PRINT"), "Print");
        assert_eq!(pretty_key("<alt> KEY_SPACE"), "Alt + Space");
        assert_eq!(pretty_key("<super>"), "Super");
    }

    #[test]
    fn validates_keys() {
        assert!(valid_key("<super> <shift> KEY_T"));
        assert!(valid_key("<super>"));
        assert!(valid_key("KEY_SYSRQ | KEY_PRINT"));
        assert!(!valid_key("W-S-t"));
        assert!(!valid_key("<super> KEY_A KEY_B"));
        assert!(!valid_key("<hyper> KEY_A"));
        assert!(!valid_key(""));
        assert!(!valid_key("<super> KEY_a"));
    }

    #[test]
    fn rebinds_one_key_only() {
        let out = rebind(INI, 1, "<super>  <shift> KEY_E").unwrap();
        assert!(out.contains("binding_files = <super> <shift> KEY_E\n"));
        assert!(out.contains("# binding_old = <super> KEY_Z\n"));
        assert_eq!(parse(&out).len(), 5);
        let out = rebind(INI, 4, "<super> KEY_F1").unwrap();
        assert!(out.contains("[vswitch]\nbinding_1 = <super> KEY_F1\n"));
    }

    #[test]
    fn shipped_config_is_valid() {
        let ini = include_str!("../../../assets/wayfire/wayfire.ini");
        let list = parse(ini);
        assert!(list.len() > 30, "only {} bindings", list.len());
        let mut seen: Vec<String> = Vec::new();
        for k in &list {
            assert!(
                valid_key(&k.key),
                "[{}] {} = {}",
                k.section,
                k.option,
                k.key
            );
            assert_ne!(k.action, "—", "{} has no command", k.option);
            for alt in normalise(&k.key) {
                assert!(!seen.contains(&alt), "{alt} is bound twice");
                seen.push(alt);
            }
        }
        assert!(list.iter().any(|k| k.key == "<super>" && k.on_release));
    }

    #[test]
    fn rejects_bad_and_duplicate_keys() {
        assert!(rebind(INI, 1, "W-x").is_err());
        assert!(rebind(INI, 1, "").is_err());
        assert!(rebind(INI, 1, "<shift>  <super> KEY_1").is_ok());
        assert!(rebind(INI, 1, "KEY_1 <super>").is_err());
        assert!(rebind(INI, 1, "<alt> KEY_F4").is_err());
        assert!(rebind(INI, 9, "<super> KEY_X").is_err());
    }
}
