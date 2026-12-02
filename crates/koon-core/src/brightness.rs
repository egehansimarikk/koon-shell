//! Screen backlight brightness.
//!
//! The level is read from `/sys/class/backlight`. Writing goes through
//! logind's `Session.SetBrightness` (works unprivileged for the active
//! session); if that fails, `brightnessctl` is tried. Machines without a
//! backlight (most desktops) get `None` from [`get`], and the UI hides the
//! slider.

use std::path::{Path, PathBuf};

use tokio::process::Command;

use crate::dbus::{proxy, static_path, system_bus};

const SYSFS: &str = "/sys/class/backlight";
const LOGIN1: &str = "org.freedesktop.login1";
const SESSION_AUTO: &str = "/org/freedesktop/login1/session/auto";
const SESSION_IFACE: &str = "org.freedesktop.login1.Session";
/// Never go fully dark from the UI: a black screen looks like a crash.
const MIN_PERCENT: u8 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
struct Device {
    name: String,
    dir: PathBuf,
}

/// Pick the backlight to control: firmware beats platform beats raw (the
/// kernel's recommended preference order).
fn pick_device(root: &Path) -> Option<Device> {
    let mut best: Option<(u8, Device)> = None;
    for entry in std::fs::read_dir(root).ok()?.flatten() {
        let dir = entry.path();
        let rank = match std::fs::read_to_string(dir.join("type"))
            .unwrap_or_default()
            .trim()
        {
            "firmware" => 0,
            "platform" => 1,
            _ => 2,
        };
        let device = Device {
            name: entry.file_name().to_string_lossy().into_owned(),
            dir,
        };
        if best
            .as_ref()
            .is_none_or(|(r, d)| rank < *r || (rank == *r && device.name < d.name))
        {
            best = Some((rank, device));
        }
    }
    best.map(|(_, d)| d)
}

fn read_u32(path: &Path) -> Option<u32> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

/// Convert a raw level to a percentage of `max`.
pub fn to_percent(raw: u32, max: u32) -> u8 {
    if max == 0 {
        return 0;
    }
    ((raw as f64 / max as f64) * 100.0)
        .round()
        .clamp(0.0, 100.0) as u8
}

/// Convert a percentage to a raw level (at least 1, so the screen stays lit).
pub fn from_percent(percent: u8, max: u32) -> u32 {
    let p = percent.clamp(MIN_PERCENT, 100) as f64;
    ((p / 100.0) * max as f64).round().max(1.0) as u32
}

/// Current brightness in percent; `None` without a backlight.
pub async fn get() -> Option<u8> {
    let device = pick_device(Path::new(SYSFS))?;
    let max = read_u32(&device.dir.join("max_brightness"))?;
    let raw = read_u32(&device.dir.join("brightness"))?;
    Some(to_percent(raw, max))
}

/// Is there a controllable backlight?
pub fn available() -> bool {
    pick_device(Path::new(SYSFS)).is_some()
}

/// Set brightness to `percent` (clamped to 1–100).
pub async fn set(percent: u8) -> Result<(), String> {
    let device = pick_device(Path::new(SYSFS)).ok_or("no backlight device")?;
    let max = read_u32(&device.dir.join("max_brightness")).ok_or("unreadable max_brightness")?;
    let raw = from_percent(percent, max);

    match set_logind(&device.name, raw).await {
        Ok(()) => return Ok(()),
        Err(err) => log::debug!("logind SetBrightness failed ({err}); trying brightnessctl"),
    }
    let status = Command::new("brightnessctl")
        .args(["--quiet", "--device", &device.name, "set", &raw.to_string()])
        .status()
        .await
        .map_err(|e| format!("brightnessctl: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("brightnessctl exited with {status}"))
    }
}

/// Change brightness by `delta` percentage points.
pub async fn change(delta: i8) -> Option<u8> {
    let current = get().await?;
    let next = (current as i16 + delta as i16).clamp(MIN_PERCENT as i16, 100) as u8;
    if let Err(err) = set(next).await {
        log::warn!("cannot set brightness: {err}");
        return Some(current);
    }
    Some(next)
}

async fn set_logind(device: &str, raw: u32) -> zbus::Result<()> {
    let conn = system_bus().await?;
    proxy(conn, LOGIN1, static_path(SESSION_AUTO), SESSION_IFACE)
        .await?
        .call_method("SetBrightness", &("backlight", device, raw))
        .await
        .map(|_| ())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_round_trip() {
        assert_eq!(to_percent(0, 0), 0);
        assert_eq!(to_percent(960, 1920), 50);
        assert_eq!(from_percent(50, 1920), 960);
        // Never fully dark.
        assert_eq!(from_percent(0, 1920), 19);
        assert_eq!(from_percent(0, 7), 1);
    }

    #[test]
    fn prefers_firmware_backlight() {
        let root = std::env::temp_dir().join(format!("koon-bl-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        for (name, kind) in [("acpi_video0", "firmware"), ("intel_backlight", "raw")] {
            let dir = root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(dir.join("type"), kind).unwrap();
        }
        assert_eq!(pick_device(&root).unwrap().name, "acpi_video0");
        let _ = std::fs::remove_dir_all(&root);
    }
}
