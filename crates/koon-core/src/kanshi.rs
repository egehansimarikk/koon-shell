//! Persisting the monitor layout as `kanshi` profiles.
//!
//! Wayfire keeps no store for `wlr-randr` changes (only hand-written
//! `[output:NAME]` sections of `wayfire.ini`), so they are lost at logout and
//! when a monitor is plugged in again. After applying one, [`apply`] writes
//! the active layout to `~/.config/kanshi/config` and (re)loads `kanshi`.
//!
//! The file may hold the user's own profiles, so only the section between
//! [`BEGIN`] and [`END`] is rewritten; it holds one profile per set of
//! connected monitors and sits at the top, ahead of hand-written profiles for
//! the same monitors.

use std::io;
use std::path::{Path, PathBuf};

use crate::display::{self, Mode, Output};

const BEGIN: &str = "# >>> koon-settings: rewritten on Apply, edit outside this section >>>";
const END: &str = "# <<< koon-settings <<<";

/// Transform names shared by `wlr-randr` and `kanshi`.
const TRANSFORMS: [&str; 8] = [
    "normal",
    "90",
    "180",
    "270",
    "flipped",
    "flipped-90",
    "flipped-180",
    "flipped-270",
];

/// `$XDG_CONFIG_HOME/kanshi/config`, where `kanshi` looks.
pub fn config_path() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| {
            PathBuf::from(std::env::var_os("HOME").unwrap_or_default()).join(".config")
        })
        .join("kanshi/config")
}

/// Whether `kanshi` is installed (without it a layout is saved but not
/// restored).
pub fn installed() -> bool {
    crate::launch::find_in_path("kanshi").is_some()
}

fn output_line(output: &Output) -> Result<String, String> {
    let name = &output.name;
    if name.is_empty() || name.contains(['"', '\\', '{', '}']) || name.contains(char::is_control) {
        return Err(format!("unsupported output name {name:?}"));
    }
    if !output.enabled {
        return Ok(format!("    output \"{name}\" disable\n"));
    }
    let mut line = format!("    output \"{name}\" enable");
    if let Some(mode) = output.current_mode() {
        line.push_str(&format!(" mode {}", mode.arg()));
    }
    let transform = TRANSFORMS
        .into_iter()
        .find(|t| *t == output.transform)
        .unwrap_or("normal");
    line.push_str(&format!(
        " position {},{} scale {} transform {transform}\n",
        output.position.x, output.position.y, output.scale
    ));
    Ok(line)
}

/// The `profile` block describing `outputs`. Its name lists the monitors, so
/// the same set always maps to the same profile.
pub fn profile(outputs: &[Output]) -> Result<String, String> {
    // An all-off profile would restore a black screen.
    if !outputs.iter().any(|o| o.enabled) {
        return Err("no enabled output".into());
    }
    let mut sorted: Vec<&Output> = outputs.iter().collect();
    sorted.sort_by(|a, b| a.name.cmp(&b.name));
    let id: String = sorted
        .iter()
        .map(|o| {
            o.name
                .replace(|c: char| !c.is_ascii_alphanumeric() && c != '-', "_")
        })
        .collect::<Vec<_>>()
        .join("+");
    let lines = sorted
        .into_iter()
        .map(output_line)
        .collect::<Result<String, _>>()?;
    Ok(format!("profile koon-{id} {{\n{lines}}}\n"))
}

/// The profile blocks of our section (we wrote it, one `}` line closes each).
fn blocks(section: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut block = String::new();
    for line in section.lines() {
        if block.is_empty() && !line.starts_with("profile ") {
            continue;
        }
        block.push_str(line);
        block.push('\n');
        if line.trim() == "}" {
            out.push(std::mem::take(&mut block));
        }
    }
    out
}

/// `existing` with the profile for `outputs` added or replaced. Everything
/// outside our section is kept as it is.
pub fn merge(existing: &str, outputs: &[Output]) -> Result<String, String> {
    let new = profile(outputs)?;
    let header = new.lines().next().unwrap_or_default().to_owned();

    let mut before = String::new();
    let mut section = String::new();
    let mut after = String::new();
    // 0: before the section, 1: inside, 2: after.
    let mut part = 0;
    for line in existing.split_inclusive('\n') {
        match (part, line.trim()) {
            (0, BEGIN) => part = 1,
            (1, END) => part = 2,
            (0, _) => before.push_str(line),
            (1, _) => section.push_str(line),
            _ => after.push_str(line),
        }
    }
    if part == 1 {
        return Err("the koon-settings section has no end marker".into());
    }
    if part == 0 {
        // No section yet: put it on top.
        after = std::mem::take(&mut before);
    }

    let mut profiles = blocks(&section);
    profiles.retain(|p| p.lines().next() != Some(header.as_str()));
    // kanshi only applies a profile naming exactly the connected monitors, so
    // their order does not matter.
    profiles.push(new);

    Ok(format!(
        "{before}{BEGIN}\n{}{END}\n{after}",
        profiles.concat()
    ))
}

/// Atomically merge `outputs` into the config at `path`, creating parent
/// directories. A symlinked config (dotfiles) stays a symlink.
pub fn save_to(path: &Path, outputs: &[Output]) -> Result<(), String> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let fail = |e: io::Error| format!("{}: {e}", path.display());
    let existing = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(e) if e.kind() == io::ErrorKind::NotFound => String::new(),
        Err(e) => return Err(fail(e)),
    };
    let content = merge(&existing, outputs)?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(fail)?;
    }
    let tmp = path.with_extension("koon.tmp");
    std::fs::write(&tmp, content).map_err(fail)?;
    std::fs::rename(&tmp, &path).map_err(fail)
}

/// Tell a running `kanshi` to reread its config, or start it. Does nothing
/// when it is not installed.
fn reload_or_start() -> io::Result<()> {
    if !installed() {
        return Ok(());
    }
    crate::launch::spawn_shell(
        "kanshictl reload || pkill -HUP -x -u \"$(id -u)\" kanshi || exec kanshi",
        None,
    )
}

/// Make the reported layout match what was just applied, in case it was read
/// before the compositor (or a `kanshi` still holding the old profile)
/// settled.
fn overlay(outputs: &mut [Output], name: &str, mode: Mode, scale: f64) {
    for output in outputs.iter_mut().filter(|o| o.name == name) {
        output.enabled = true;
        output.scale = scale;
        for m in &mut output.modes {
            m.current =
                (m.width, m.height) == (mode.width, mode.height) && m.refresh == mode.refresh;
        }
    }
}

async fn persist(name: &str, mode: Mode, scale: f64) -> Result<(), String> {
    let mut outputs = display::outputs().await?;
    overlay(&mut outputs, name, mode, scale);
    tokio::task::spawn_blocking(move || save_to(&config_path(), &outputs))
        .await
        .map_err(|e| e.to_string())??;
    reload_or_start().map_err(|e| e.to_string())
}

/// Set `output` to `mode` at `scale` now, then save the layout for the next
/// login and monitor hotplug.
pub async fn apply(output: &str, mode: Mode, scale: f64) -> Result<(), String> {
    display::apply(output, mode, scale).await?;
    persist(output, mode, scale)
        .await
        .map_err(|e| format!("Applied, but not saved: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn outputs(json: &str) -> Vec<Output> {
        display::parse(json).unwrap()
    }

    const LAPTOP: &str = r#"{"name":"eDP-1","enabled":true,"scale":1.25,
        "position":{"x":0,"y":0},"transform":"normal",
        "modes":[{"width":2560,"height":1600,"refresh":165.002,"current":true}]}"#;
    const EXTERNAL: &str = r#"{"name":"DP-2","enabled":true,"scale":1.0,
        "position":{"x":2048,"y":-120},"transform":"90",
        "modes":[{"width":1920,"height":1080,"refresh":59.951,"current":true}]}"#;
    const OFF: &str = r#"{"name":"HDMI-A-1","enabled":false,
        "modes":[{"width":1920,"height":1080,"refresh":60.0,"preferred":true}]}"#;

    const LAPTOP_LINE: &str = "    output \"eDP-1\" enable mode 2560x1600@165.002Hz \
                               position 0,0 scale 1.25 transform normal\n";

    fn single() -> Vec<Output> {
        outputs(&format!("[{LAPTOP}]"))
    }

    fn dual() -> Vec<Output> {
        outputs(&format!("[{LAPTOP},{EXTERNAL}]"))
    }

    #[test]
    fn serialises_a_single_monitor_with_scale() {
        assert_eq!(
            profile(&single()).unwrap(),
            format!("profile koon-eDP-1 {{\n{LAPTOP_LINE}}}\n")
        );
    }

    #[test]
    fn serialises_several_monitors_with_position_and_transform() {
        let external = "    output \"DP-2\" enable mode 1920x1080@59.951Hz \
                        position 2048,-120 scale 1 transform 90\n";
        // Sorted by name, whatever order wlr-randr used.
        assert_eq!(
            profile(&dual()).unwrap(),
            format!("profile koon-DP-2+eDP-1 {{\n{external}{LAPTOP_LINE}}}\n")
        );
    }

    #[test]
    fn serialises_a_disabled_output() {
        let text = profile(&outputs(&format!("[{LAPTOP},{OFF}]"))).unwrap();
        assert!(text.contains("    output \"HDMI-A-1\" disable\n"), "{text}");
        assert!(profile(&outputs(&format!("[{OFF}]"))).is_err());
    }

    #[test]
    fn omits_an_unknown_refresh_rate() {
        let virtual_output = outputs(
            r#"[{"name":"WL-1","enabled":true,
                "modes":[{"width":1280,"height":720,"refresh":0.0,"current":true}]}]"#,
        );
        let text = profile(&virtual_output).unwrap();
        assert!(text.contains("mode 1280x720 position"), "{text}");
    }

    #[test]
    fn rejects_names_that_would_break_the_syntax() {
        let bad = outputs(r#"[{"name":"a\" }","enabled":true}]"#);
        assert!(profile(&bad).is_err());
    }

    #[test]
    fn keeps_user_content_and_one_profile_per_monitor_set() {
        let user = "# mine\nprofile desk {\n    output DP-9 scale 2\n}\n";
        let first = merge(user, &single()).unwrap();
        assert!(first.starts_with(BEGIN), "{first}");
        assert!(first.ends_with(user), "{first}");

        let both = merge(&first, &dual()).unwrap();
        assert_eq!(both.matches("profile koon-").count(), 2);

        let mut changed = single();
        changed[0].scale = 2.0;
        let third = merge(&both, &changed).unwrap();
        // The replaced profile moves last; the other one is untouched.
        assert!(third.contains("koon-DP-2+eDP-1"));
        assert_eq!(third.matches("profile koon-").count(), 2);
        assert!(third.contains("scale 2 transform"));
        assert!(third.ends_with(user), "{third}");
        // Applying the same layout again changes nothing.
        assert_eq!(merge(&third, &changed).unwrap(), third);
    }

    #[test]
    fn keeps_content_around_a_moved_section() {
        let first = merge("", &single()).unwrap();
        let wrapped = format!("include /etc/x\n{first}profile own {{\n}}\n");
        assert_eq!(merge(&wrapped, &single()).unwrap(), wrapped);
    }

    #[test]
    fn refuses_a_section_without_an_end() {
        assert!(merge(&format!("{BEGIN}\nprofile own {{\n}}\n"), &single()).is_err());
    }

    #[test]
    fn writes_the_file_and_its_directories() {
        let dir = std::env::temp_dir().join(format!("koon-kanshi-{}", std::process::id()));
        let path = dir.join("nested/kanshi/config");
        save_to(&path, &single()).unwrap();
        let content = std::fs::read_to_string(&path).unwrap();
        assert_eq!(content, merge("", &single()).unwrap());
        assert!(!path.with_extension("koon.tmp").exists());

        let link = dir.join("link");
        std::os::unix::fs::symlink(&path, &link).unwrap();
        save_to(&link, &dual()).unwrap();
        assert!(link.is_symlink());
        assert!(std::fs::read_to_string(&path).unwrap().contains("DP-2"));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn overlays_the_applied_mode() {
        let mut outs = outputs(
            r#"[{"name":"eDP-1","enabled":true,"modes":[
                {"width":2560,"height":1600,"refresh":60.0,"current":true},
                {"width":1920,"height":1200,"refresh":60.0}]}]"#,
        );
        let mode = outs[0].modes[1];
        overlay(&mut outs, "eDP-1", mode, 1.5);
        assert!(profile(&outs).unwrap().contains("mode 1920x1200@60.000Hz"));
        assert_eq!(outs[0].scale, 1.5);
    }
}
