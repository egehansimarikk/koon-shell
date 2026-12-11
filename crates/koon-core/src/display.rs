//! Monitors via `wlr-randr` (wlr-output-management, which Wayfire speaks).
//!
//! [`outputs`] parses `wlr-randr --json`; [`apply`] sets one output's mode
//! and scale and saves them to `[output:NAME]` of `wayfire.ini`. Wayfire
//! reads that section at login, on hotplug and after every edit of the file,
//! so a change made with `wlr-randr` alone would be lost at the next edit.

use std::io;

use serde::Deserialize;

use crate::wayfire;

/// One video mode of an output.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub struct Mode {
    pub width: u32,
    pub height: u32,
    /// Refresh rate in Hz.
    pub refresh: f64,
    #[serde(default)]
    pub preferred: bool,
    #[serde(default)]
    pub current: bool,
}

impl Mode {
    /// `1920×1080`.
    pub fn resolution(&self) -> String {
        format!("{}×{}", self.width, self.height)
    }

    /// Refresh rounded to whole Hz (`59.951` → `60`).
    pub fn hz(&self) -> u32 {
        self.refresh.round() as u32
    }

    /// `1920x1080@60.000Hz`, as `wlr-randr --mode` takes it.
    /// Virtual and nested outputs report no refresh rate; it is left out.
    fn arg(&self) -> String {
        let size = format!("{}x{}", self.width, self.height);
        if self.refresh > 0.0 {
            format!("{size}@{:.3}Hz", self.refresh)
        } else {
            size
        }
    }

    /// `1920x1080@60000` (mHz), as `wayfire.ini` takes it.
    fn ini(&self) -> String {
        let size = format!("{}x{}", self.width, self.height);
        if self.refresh > 0.0 {
            format!("{size}@{:.0}", self.refresh * 1000.0)
        } else {
            size
        }
    }
}

/// A connected monitor.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Output {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub modes: Vec<Mode>,
    #[serde(default = "one")]
    pub scale: f64,
}

fn one() -> f64 {
    1.0
}

impl Output {
    pub fn current_mode(&self) -> Option<Mode> {
        self.modes
            .iter()
            .copied()
            .find(|m| m.current)
            .or_else(|| self.modes.iter().copied().find(|m| m.preferred))
    }

    /// Distinct resolutions, largest first.
    pub fn resolutions(&self) -> Vec<(u32, u32)> {
        let mut out: Vec<(u32, u32)> = Vec::new();
        for m in &self.modes {
            if !out.contains(&(m.width, m.height)) {
                out.push((m.width, m.height));
            }
        }
        out.sort_by(|a, b| (b.0 * b.1).cmp(&(a.0 * a.1)).then(b.0.cmp(&a.0)));
        out
    }

    /// Modes of one resolution, fastest refresh first.
    pub fn modes_for(&self, width: u32, height: u32) -> Vec<Mode> {
        let mut out: Vec<Mode> = self
            .modes
            .iter()
            .copied()
            .filter(|m| m.width == width && m.height == height)
            .collect();
        out.sort_by(|a, b| b.refresh.total_cmp(&a.refresh));
        out.dedup_by_key(|m| m.hz());
        out
    }
}

/// Scales offered in the settings (100 %, 125 %, 150 %, 175 %, 200 %).
pub const SCALES: [f64; 5] = [1.0, 1.25, 1.5, 1.75, 2.0];

/// Parse `wlr-randr --json`.
pub fn parse(json: &str) -> Result<Vec<Output>, String> {
    serde_json::from_str(json).map_err(|e| e.to_string())
}

/// Connected outputs. `Err` explains why there are none (no `wlr-randr`,
/// or a compositor without wlr-output-management).
pub async fn outputs() -> Result<Vec<Output>, String> {
    if crate::launch::find_in_path("wlr-randr").is_none() {
        return Err("wlr-randr is not installed".into());
    }
    let out = tokio::process::Command::new("wlr-randr")
        .arg("--json")
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        return Err(if err.is_empty() {
            "wlr-randr failed".into()
        } else {
            err
        });
    }
    parse(&String::from_utf8_lossy(&out.stdout))
}

/// `ini` with the mode and scale of `output` saved. The other options of its
/// section (position, transform, …) are the user's and stay.
fn saved(ini: &str, output: &str, mode: Mode, scale: f64) -> io::Result<String> {
    if output.is_empty() || output.contains([']', '#', '\\']) || output.contains(char::is_control) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("unsupported output name {output:?}"),
        ));
    }
    let section = format!("output:{output}");
    let ini = wayfire::set(ini, &section, "mode", &mode.ini());
    Ok(wayfire::set(&ini, &section, "scale", &scale.to_string()))
}

/// Set `output` to `mode` at `scale` now (`wlr-randr` reports a refused
/// mode), then save it for the next login.
pub async fn apply(output: &str, mode: Mode, scale: f64) -> Result<(), String> {
    set_now(output, mode, scale).await?;
    let output = output.to_owned();
    tokio::task::spawn_blocking(move || wayfire::edit(|ini| saved(ini, &output, mode, scale)))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("Applied, but not saved: {e}"))
}

async fn set_now(output: &str, mode: Mode, scale: f64) -> Result<(), String> {
    let out = tokio::process::Command::new("wlr-randr")
        .args(["--output", output, "--mode", &mode.arg(), "--scale"])
        .arg(format!("{scale:.2}"))
        .output()
        .await
        .map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"[
      {"name": "eDP-1", "description": "BOE 0x0ABC", "make": "BOE", "model": "0x0ABC",
       "serial": null, "physical_size": {"width": 340, "height": 190}, "enabled": true,
       "modes": [
         {"width": 2560, "height": 1600, "refresh": 165.002, "preferred": true, "current": false},
         {"width": 2560, "height": 1600, "refresh": 60.0, "preferred": false, "current": true},
         {"width": 2560, "height": 1600, "refresh": 59.98, "preferred": false, "current": false},
         {"width": 1920, "height": 1200, "refresh": 60.0, "preferred": false, "current": false}
       ],
       "position": {"x": 0, "y": 0}, "transform": "normal", "scale": 1.25, "adaptive_sync": false}
    ]"#;

    #[test]
    fn parses_wlr_randr_json() {
        let outs = parse(SAMPLE).unwrap();
        assert_eq!(outs.len(), 1);
        let o = &outs[0];
        assert_eq!(o.name, "eDP-1");
        assert!(o.enabled);
        assert_eq!(o.scale, 1.25);
        assert_eq!(o.current_mode().unwrap().hz(), 60);
        assert_eq!(o.resolutions(), vec![(2560, 1600), (1920, 1200)]);
        let hz: Vec<u32> = o.modes_for(2560, 1600).iter().map(Mode::hz).collect();
        assert_eq!(hz, vec![165, 60]);
        assert_eq!(o.current_mode().unwrap().arg(), "2560x1600@60.000Hz");
        let mut unrated = o.current_mode().unwrap();
        unrated.refresh = 0.0;
        assert_eq!(unrated.arg(), "2560x1600");
        assert_eq!(unrated.ini(), "2560x1600");
    }

    #[test]
    fn saves_mode_and_scale_in_the_output_section() {
        let mode = Mode {
            width: 1920,
            height: 1080,
            refresh: 59.951,
            preferred: false,
            current: true,
        };
        let ini = "[idle]\ndpms_timeout = 900\n\n[output:DP-1]\nmode = auto\nposition = 0,0\n";
        let one = saved(ini, "DP-1", mode, 1.25).unwrap();
        assert_eq!(
            one,
            "[idle]\ndpms_timeout = 900\n\n[output:DP-1]\nmode = 1920x1080@59951\n\
             position = 0,0\nscale = 1.25\n"
        );
        let two = saved(&one, "HDMI-A-1", mode, 1.0).unwrap();
        assert!(two.starts_with(&one), "{two}");
        assert!(two.ends_with("[output:HDMI-A-1]\nmode = 1920x1080@59951\nscale = 1\n"));
        assert_eq!(saved(&two, "DP-1", mode, 1.25).unwrap(), two);
        assert!(saved(ini, "a]\n[core", mode, 1.0).is_err());
    }
}
