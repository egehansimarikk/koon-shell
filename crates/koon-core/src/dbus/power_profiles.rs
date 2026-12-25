//! Power profiles via the power profiles service and TuneD (system bus).
//!
//! * power-profiles-daemon or `tuned-ppd`: newer releases own
//!   `org.freedesktop.UPower.PowerProfiles`, older ones only
//!   `net.hadess.PowerProfiles`. Both expose the same API, so the first one
//!   that answers is used.
//! * TuneD itself (`com.redhat.tuned`, what `tuned-adm` talks to). It works
//!   on any hardware: laptops without `/sys/firmware/acpi/platform_profile`
//!   may have no working profile service, or one without a performance
//!   profile. While TuneD runs, all three profiles are available and the ones
//!   the service can't set are switched through TuneD ([`PowerProfile::tuned`]).

use zbus::fdo::DBusProxy;
use zbus::names::BusName;
use zbus::zvariant::{OwnedValue, Value};

use super::{patient_system_bus, property, proxy, set_property, static_path, system_bus};

const TUNED: &str = "com.redhat.tuned";
const TUNED_PATH: &str = "/Tuned";
const TUNED_IFACE: &str = "com.redhat.tuned.control";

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

    /// The TuneD profile behind it.
    pub fn tuned(self) -> &'static str {
        match self {
            PowerProfile::PowerSaver => "powersave",
            PowerProfile::Balanced => "balanced",
            PowerProfile::Performance => "throughput-performance",
        }
    }

    /// The closest profile for any TuneD profile name (`tuned-adm list`).
    pub fn from_tuned(name: &str) -> Self {
        let has = |words: &[&str]| words.iter().any(|w| name.contains(w));
        if has(&["powersave"]) {
            PowerProfile::PowerSaver
        } else if has(&["performance", "latency", "throughput", "realtime", "hpc"]) {
            PowerProfile::Performance
        } else {
            PowerProfile::Balanced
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
    /// The active TuneD profile, while TuneD runs.
    pub tuned: Option<String>,
}

/// What the power profiles service reports.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Service {
    /// `None` for a name we don't know (`tuned-ppd` says `unknown` after a
    /// plain `tuned-adm profile …`).
    active: Option<PowerProfile>,
    available: Vec<PowerProfile>,
}

/// `None` when neither a power profiles service nor TuneD is running.
pub async fn state() -> Option<PowerProfiles> {
    let tuned = tuned_profile().await;
    merge(service(tuned.is_some()).await, tuned)
}

fn merge(service: Option<Service>, tuned: Option<String>) -> Option<PowerProfiles> {
    let from_tuned = tuned.as_deref().map(PowerProfile::from_tuned);
    let active = service
        .as_ref()
        .and_then(|s| s.active)
        .or(from_tuned)
        .or(service.as_ref().map(|_| PowerProfile::Balanced))?;
    Some(PowerProfiles {
        active,
        available: match service {
            Some(s) if tuned.is_none() => s.available,
            _ => PowerProfile::ALL.to_vec(),
        },
        tuned,
    })
}

async fn has_owner(name: &'static str) -> bool {
    let check = async {
        let bus = DBusProxy::new(system_bus().await?).await?;
        let owned = bus.name_has_owner(BusName::try_from(name)?).await?;
        zbus::Result::Ok(owned)
    };
    check.await.unwrap_or(false)
}

/// Query the power profiles service. With `running_only` it is not D-Bus
/// activated: a service that can't start on this machine would hold the call
/// up until the bus gives up.
async fn service(running_only: bool) -> Option<Service> {
    for (name, path) in SERVICES {
        if running_only && !has_owner(name).await {
            continue;
        }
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
        return Some(Service {
            active: PowerProfile::from_id(&active),
            available,
        });
    }
    None
}

/// The active TuneD profile (`tuned-adm active`), or `None` unless TuneD
/// runs. Empty when no profile is active.
async fn tuned_profile() -> Option<String> {
    if !has_owner(TUNED).await {
        return None;
    }
    let conn = system_bus().await.ok()?;
    proxy(conn, TUNED, static_path(TUNED_PATH), TUNED_IFACE)
        .await
        .ok()?
        .call("active_profile", &())
        .await
        .ok()
}

/// Switch the active profile: through the power profiles service if it
/// offers `profile`, otherwise (or if that fails) through TuneD.
pub async fn set(profile: PowerProfile) -> Result<(), String> {
    let has_tuned = has_owner(TUNED).await;
    let mut last = String::from("no power profile service is running");
    if let Some(s) = service(has_tuned).await
        && s.available.contains(&profile)
    {
        for (name, path) in SERVICES {
            if has_tuned && !has_owner(name).await {
                continue;
            }
            match set_property(name, static_path(path), name, "ActiveProfile", profile.id()).await {
                Ok(()) => return Ok(()),
                Err(err) => last = err,
            }
        }
    }
    if has_tuned {
        return set_tuned(profile).await;
    }
    Err(last)
}

/// `tuned-adm profile <name>`: the same call over D-Bus, then the command
/// itself if the daemon refuses it.
async fn set_tuned(profile: PowerProfile) -> Result<(), String> {
    let name = profile.tuned();
    let switch = async {
        let conn = patient_system_bus().await?;
        proxy(conn, TUNED, static_path(TUNED_PATH), TUNED_IFACE)
            .await?
            .call::<_, _, (bool, String)>("switch_profile", &(name,))
            .await
    };
    let err = match switch.await {
        Ok((true, _)) => return Ok(()),
        Ok((false, why)) => why,
        Err(err) => err.to_string(),
    };
    let out = tokio::process::Command::new("tuned-adm")
        .args(["profile", name])
        .output()
        .await;
    match out {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err(format!("TuneD: {err}")),
    }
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

    #[test]
    fn classifies_tuned_profiles() {
        use PowerProfile::*;
        for (name, want) in [
            ("throughput-performance", Performance),
            ("accelerator-performance", Performance),
            ("network-latency", Performance),
            ("balanced", Balanced),
            ("balanced-battery", Balanced),
            ("desktop", Balanced),
            ("", Balanced),
            ("powersave", PowerSaver),
            ("laptop-battery-powersave", PowerSaver),
        ] {
            assert_eq!(PowerProfile::from_tuned(name), want, "{name}");
        }
        for p in PowerProfile::ALL {
            assert_eq!(PowerProfile::from_tuned(p.tuned()), p);
        }
    }

    #[test]
    fn tuned_makes_every_profile_available() {
        let limited = Service {
            active: Some(PowerProfile::Balanced),
            available: vec![PowerProfile::PowerSaver, PowerProfile::Balanced],
        };
        assert_eq!(merge(None, None), None);
        // TuneD alone (no platform_profile, no tuned-ppd).
        let s = merge(None, Some("powersave".into())).unwrap();
        assert_eq!(s.active, PowerProfile::PowerSaver);
        assert_eq!(s.available, PowerProfile::ALL);
        // A limited service next to TuneD.
        let s = merge(Some(limited.clone()), Some("balanced".into())).unwrap();
        assert_eq!(s.available, PowerProfile::ALL);
        // `unknown` from tuned-ppd: TuneD knows better.
        let unknown = Service {
            active: None,
            ..limited.clone()
        };
        let s = merge(Some(unknown), Some("latency-performance".into())).unwrap();
        assert_eq!(s.active, PowerProfile::Performance);
        // Without TuneD the service's own list counts.
        assert_eq!(merge(Some(limited), None).unwrap().available.len(), 2);
    }
}
