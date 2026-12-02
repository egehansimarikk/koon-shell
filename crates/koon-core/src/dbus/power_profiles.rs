//! Power profiles via power-profiles-daemon (system bus).
//!
//! Newer releases own `org.freedesktop.UPower.PowerProfiles`; older ones
//! only `net.hadess.PowerProfiles`. Both expose the same API, so the first
//! one that answers is used.

use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use super::{property, set_property, static_path};

const SERVICES: [(&str, &str); 2] = [
    (
        "org.freedesktop.UPower.PowerProfiles",
        "/org/freedesktop/UPower/PowerProfiles",
    ),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PowerProfile {
    PowerSaver,
    Balanced,
    Performance,
}

impl PowerProfile {
    pub const ALL: [PowerProfile; 3] = [
        PowerProfile::PowerSaver,
        PowerProfile::Balanced,
        PowerProfile::Performance,
    ];

    pub fn id(self) -> &'static str {
        match self {
            PowerProfile::PowerSaver => "power-saver",
            PowerProfile::Balanced => "balanced",
            PowerProfile::Performance => "performance",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.id() == id)
    }

    pub fn label(self) -> &'static str {
        match self {
            PowerProfile::PowerSaver => "Power Saver",
            PowerProfile::Balanced => "Balanced",
            PowerProfile::Performance => "Performance",
        }
    }

    /// The next profile in the cycle, skipping unavailable ones.
    pub fn next(self, available: &[PowerProfile]) -> PowerProfile {
        let start = Self::ALL.iter().position(|p| *p == self).unwrap_or(0);
        (1..=Self::ALL.len())
            .map(|i| Self::ALL[(start + i) % Self::ALL.len()])
            .find(|p| available.contains(p))
            .unwrap_or(self)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerProfiles {
    pub active: PowerProfile,
    pub available: Vec<PowerProfile>,
}

/// `None` when power-profiles-daemon is not running.
pub async fn state() -> Option<PowerProfiles> {
    for (name, path) in SERVICES {
        let Ok(active) = property::<String>(name, static_path(path), name, "ActiveProfile").await
        else {
            continue;
        };
        let profiles: Vec<std::collections::HashMap<String, OwnedValue>> =
            property(name, static_path(path), name, "Profiles")
                .await
                .unwrap_or_default();
        let mut available: Vec<PowerProfile> = profiles
            .iter()
            .filter_map(|p| match p.get("Profile").map(|v| &**v) {
                Some(Value::Str(s)) => PowerProfile::from_id(s.as_str()),
                _ => None,
            })
            .collect();
        if available.is_empty() {
            available = vec![PowerProfile::PowerSaver, PowerProfile::Balanced];
        }
        return Some(PowerProfiles {
            active: PowerProfile::from_id(&active).unwrap_or(PowerProfile::Balanced),
            available,
        });
    }
    None
}

/// Switch the active profile.
pub async fn set(profile: PowerProfile) -> Result<(), String> {
    let mut last = String::from("power-profiles-daemon is not running");
    for (name, path) in SERVICES {
        match set_property(
            name,
            ObjectPath::from_static_str_unchecked(path),
            name,
            "ActiveProfile",
            profile.id(),
        )
        .await
        {
            Ok(()) => return Ok(()),
            Err(err) => last = err,
        }
    }
    Err(last)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycles_through_available_profiles() {
        let all = PowerProfile::ALL;
        assert_eq!(PowerProfile::Balanced.next(&all), PowerProfile::Performance);
        assert_eq!(
            PowerProfile::Performance.next(&all),
            PowerProfile::PowerSaver
        );
        let no_perf = [PowerProfile::PowerSaver, PowerProfile::Balanced];
        assert_eq!(
            PowerProfile::Balanced.next(&no_perf),
            PowerProfile::PowerSaver
        );
    }
}
