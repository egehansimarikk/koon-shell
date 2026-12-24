//! Battery state from UPower's composite display device.

use std::time::Duration;

use futures::Stream;

use super::{property, static_path, watch};

const UPOWER: &str = "org.freedesktop.UPower";
const UPOWER_PATH: &str = "/org/freedesktop/UPower";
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

/// The battery now and after every change UPower reports.
pub fn stream() -> impl Stream<Item = Option<Battery>> {
    watch(
        UPOWER,
        UPOWER_PATH,
        Duration::from_millis(200),
        status,
        Option::eq,
    )
}

/// Below this charge (while discharging) the panel sends a desktop
/// notification.
pub const LOW_PERCENT: u8 = 15;
/// The warning re-arms once the battery is charging or back above this.
const REARM_PERCENT: u8 = 20;

/// Edge-triggered low-battery warning: returns `true` exactly once per
/// discharge below [`LOW_PERCENT`]. `warned` is the caller's latch.
pub fn should_warn(bat: Option<Battery>, warned: &mut bool) -> bool {
    let Some(bat) = bat else {
        return false;
    };
    if bat.charging || bat.percent >= REARM_PERCENT {
        *warned = false;
        return false;
    }
    if bat.percent < LOW_PERCENT && !*warned {
        *warned = true;
        return true;
    }
    false
}

/// Send the low-battery notification to whichever daemon owns
/// `org.freedesktop.Notifications` (koon-notify), as a critical one.
pub async fn notify_low(percent: u8) {
    use std::collections::HashMap;
    use zbus::zvariant::Value;

    let Ok(conn) = super::session_bus().await else {
        return;
    };
    let Ok(p) = super::proxy(
        conn,
        "org.freedesktop.Notifications",
        static_path("/org/freedesktop/Notifications"),
        "org.freedesktop.Notifications",
    )
    .await
    else {
        return;
    };
    let hints: HashMap<&str, Value<'_>> = HashMap::from([("urgency", Value::U8(2))]);
    let body = format!("{percent}% remaining. Plug in the charger.");
    let reply: zbus::Result<u32> = p
        .call(
            "Notify",
            &(
                "Kōon Shell",
                0u32,
                "battery-caution-symbolic",
                "Battery low",
                body.as_str(),
                Vec::<&str>::new(),
                hints,
                -1i32,
            ),
        )
        .await;
    if let Err(err) = reply {
        log::warn!("low-battery notification failed: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bat(percent: u8, charging: bool) -> Option<Battery> {
        Some(Battery { percent, charging })
    }

    #[test]
    fn low_battery_warns_once_and_rearms() {
        let mut warned = false;
        assert!(!should_warn(bat(40, false), &mut warned));
        assert!(!should_warn(bat(15, false), &mut warned));
        assert!(should_warn(bat(14, false), &mut warned));
        assert!(!should_warn(bat(13, false), &mut warned));
        assert!(!should_warn(bat(17, false), &mut warned)); // hysteresis
        assert!(!should_warn(bat(10, true), &mut warned)); // charging re-arms
        assert!(should_warn(bat(9, false), &mut warned));
        assert!(!should_warn(None, &mut warned));
    }
}
