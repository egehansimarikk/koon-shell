//! Monitors via `wlr-randr` (wlr-output-management, which Wayfire speaks).
//!
//! [`outputs`] parses `wlr-randr --json`; [`apply`] sets one output's mode
//! and scale for the running session. Wayfire keeps no output store for them,
//! so [`crate::kanshi::apply`] also saves the layout as a `kanshi` profile.

use serde::Deserialize;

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

    /// `1920x1080@60.000Hz`, as `wlr-randr --mode` and `kanshi` take it.
    /// Virtual and nested outputs report no refresh rate; it is left out.
    pub(crate) fn arg(&self) -> String {
        let size = format!("{}x{}", self.width, self.height);
        if self.refresh > 0.0 {
            format!("{size}@{:.3}Hz", self.refresh)
        } else {
            size
        }
    }
}

/// Top-left corner of an output in the global layout.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
pub struct Position {
    pub x: i32,
    pub y: i32,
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
    /// Absent for disabled outputs.
    #[serde(default)]
    pub position: Position,
    /// `normal`, `90`, `flipped-180`, …
    #[serde(default)]
    pub transform: String,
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

/// Set `output` to `mode` at `scale`.
pub async fn apply(output: &str, mode: Mode, scale: f64) -> Result<(), String> {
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
        assert_eq!(o.position, Position { x: 0, y: 0 });
        assert_eq!(o.transform, "normal");
        assert_eq!(o.current_mode().unwrap().hz(), 60);
        assert_eq!(o.resolutions(), vec![(2560, 1600), (1920, 1200)]);
        let hz: Vec<u32> = o.modes_for(2560, 1600).iter().map(Mode::hz).collect();
        assert_eq!(hz, vec![165, 60]);
        assert_eq!(o.current_mode().unwrap().arg(), "2560x1600@60.000Hz");
        let mut unrated = o.current_mode().unwrap();
        unrated.refresh = 0.0;
        assert_eq!(unrated.arg(), "2560x1600");
    }
}
