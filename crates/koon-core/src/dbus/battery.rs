//! Battery state from UPower's composite display device.

use super::{property, static_path};

const UPOWER: &str = "org.freedesktop.UPower";
const DISPLAY_DEVICE: &str = "/org/freedesktop/UPower/devices/DisplayDevice";
const DEVICE: &str = "org.freedesktop.UPower.Device";

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Battery {
    pub percent: u8,
    pub charging: bool,
}

/// `None` on desktops without a battery or without UPower.
pub async fn status() -> Option<Battery> {
    let present: bool = property(UPOWER, static_path(DISPLAY_DEVICE), DEVICE, "IsPresent")
        .await
        .ok()?;
    if !present {
        return None;
    }
    let percent: f64 = property(UPOWER, static_path(DISPLAY_DEVICE), DEVICE, "Percentage")
        .await
        .ok()?;
    // 1 = charging, 4 = fully charged, 5 = pending charge
    let state: u32 = property(UPOWER, static_path(DISPLAY_DEVICE), DEVICE, "State")
        .await
        .unwrap_or(0);
    Some(Battery {
        percent: percent.round().clamp(0.0, 100.0) as u8,
        charging: matches!(state, 1 | 4 | 5),
    })
}
