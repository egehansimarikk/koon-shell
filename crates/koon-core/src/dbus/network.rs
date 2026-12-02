//! NetworkManager (`org.freedesktop.NetworkManager`): connection status for
//! the panel, plus the Wi-Fi radio switch, access-point list and connecting
//! used by Quick Settings. Privileged calls are authorised by polkit.

use std::collections::{HashMap, HashSet};

use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{property, proxy, set_property, static_path, system_bus};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_AP: &str = "org.freedesktop.NetworkManager.AccessPoint";
const NM_DEVICE: &str = "org.freedesktop.NetworkManager.Device";
const NM_WIRELESS: &str = "org.freedesktop.NetworkManager.Device.Wireless";
const NM_SETTINGS: &str = "org.freedesktop.NetworkManager.Settings";
const NM_SETTINGS_PATH: &str = "/org/freedesktop/NetworkManager/Settings";
const NM_CONNECTION: &str = "org.freedesktop.NetworkManager.Settings.Connection";
/// `NM_DEVICE_TYPE_WIFI`
const DEVICE_TYPE_WIFI: u32 = 2;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NetworkStatus {
    Wifi {
        ssid: String,
        strength: u8,
    },
    Wired {
        name: String,
    },
    /// VPN, modem, bridge… anything that is neither Wi-Fi nor Ethernet.
    Other {
        name: String,
    },
    Disconnected,
    /// NetworkManager is not running / not reachable.
    Unknown,
}

impl NetworkStatus {
    /// Short label for the panel.
    pub fn label(&self) -> String {
        match self {
            NetworkStatus::Wifi { ssid, .. } => ssid.clone(),
            NetworkStatus::Wired { name } | NetworkStatus::Other { name } => name.clone(),
            NetworkStatus::Disconnected => "Offline".into(),
            NetworkStatus::Unknown => "Network".into(),
        }
    }
}

/// Query the primary connection.
pub async fn status() -> NetworkStatus {
    match query().await {
        Ok(s) => s,
        Err(err) => {
            log::debug!("NetworkManager unavailable: {err}");
            NetworkStatus::Unknown
        }
    }
}

async fn query() -> zbus::Result<NetworkStatus> {
    let primary: OwnedObjectPath =
        property(NM, static_path(NM_PATH), NM, "PrimaryConnection").await?;
    if primary.as_str() == "/" {
        return Ok(NetworkStatus::Disconnected);
    }
    let kind: String = property(NM, primary.clone().into_inner(), NM_ACTIVE, "Type").await?;
    let name: String = property(NM, primary.clone().into_inner(), NM_ACTIVE, "Id").await?;
    Ok(match kind.as_str() {
        "802-11-wireless" => {
            let ap: OwnedObjectPath =
                property(NM, primary.into_inner(), NM_ACTIVE, "SpecificObject").await?;
            let strength = if ap.as_str() == "/" {
                0
            } else {
                property::<u8>(NM, ap.into_inner(), NM_AP, "Strength")
                    .await
                    .unwrap_or(0)
            };
            NetworkStatus::Wifi {
                ssid: name,
                strength,
            }
        }
        "802-3-ethernet" => NetworkStatus::Wired { name },
        _ => NetworkStatus::Other { name },
    })
}

// ---------------------------------------------------------------------------
// Wi-Fi
// ---------------------------------------------------------------------------

/// A visible Wi-Fi network (strongest access point per SSID).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccessPoint {
    pub ssid: String,
    pub strength: u8,
    /// WEP/WPA/WPA2/WPA3 protected.
    pub secured: bool,
    /// Currently connected.
    pub active: bool,
    /// A saved connection profile exists (no password needed).
    pub known: bool,
    /// NetworkManager object path of the access point.
    pub path: String,
    /// Object path of the wireless device that sees it.
    pub device: String,
}

/// Is the Wi-Fi radio enabled? `None` without NetworkManager.
pub async fn wifi_enabled() -> Option<bool> {
    property(NM, static_path(NM_PATH), NM, "WirelessEnabled")
        .await
        .ok()
}

/// Is there any Wi-Fi hardware at all?
pub async fn has_wifi_device() -> bool {
    !wifi_devices().await.is_empty()
}

/// Turn the Wi-Fi radio on or off.
pub async fn set_wifi_enabled(enabled: bool) -> Result<(), String> {
    set_property(NM, static_path(NM_PATH), NM, "WirelessEnabled", enabled).await
}

async fn wifi_devices() -> Vec<OwnedObjectPath> {
    let Ok(conn) = system_bus().await else {
        return Vec::new();
    };
    let Ok(nm) = proxy(conn, NM, static_path(NM_PATH), NM).await else {
        return Vec::new();
    };
    let devices: Vec<OwnedObjectPath> = match nm.call("GetDevices", &()).await {
        Ok(d) => d,
        Err(_) => return Vec::new(),
    };
    let mut wifi = Vec::new();
    for dev in devices {
        let kind: u32 = property(NM, dev.as_ref(), NM_DEVICE, "DeviceType")
            .await
            .unwrap_or(0);
        if kind == DEVICE_TYPE_WIFI {
            wifi.push(dev);
        }
    }
    wifi
}

/// Ask every wireless device to rescan (results arrive a few seconds later).
pub async fn request_scan() {
    let Ok(conn) = system_bus().await else {
        return;
    };
    for dev in wifi_devices().await {
        if let Ok(p) = proxy(conn, NM, dev.as_ref(), NM_WIRELESS).await {
            let options: HashMap<&str, Value<'_>> = HashMap::new();
            if let Err(err) = p.call_method("RequestScan", &(options,)).await {
                log::debug!("Wi-Fi scan request failed: {err}");
            }
        }
    }
}

/// Visible networks, connected first, then by signal strength.
pub async fn access_points() -> Vec<AccessPoint> {
    let known = saved_wifi_ssids().await;
    let mut by_ssid: HashMap<String, AccessPoint> = HashMap::new();
    let Ok(conn) = system_bus().await else {
        return Vec::new();
    };
    for dev in wifi_devices().await {
        let Ok(p) = proxy(conn, NM, dev.as_ref(), NM_WIRELESS).await else {
            continue;
        };
        let active: OwnedObjectPath = p
            .get_property("ActiveAccessPoint")
            .await
            .unwrap_or_else(|_| OwnedObjectPath::from(static_path("/")));
        let aps: Vec<OwnedObjectPath> = p.call("GetAllAccessPoints", &()).await.unwrap_or_default();
        for ap in aps {
            let Some(mut info) = access_point(ap.as_ref(), dev.as_str()).await else {
                continue;
            };
            info.active = ap == active;
            info.known = known.contains(&info.ssid);
            match by_ssid.get(&info.ssid) {
                Some(prev) if prev.active || (prev.strength >= info.strength && !info.active) => {}
                _ => {
                    by_ssid.insert(info.ssid.clone(), info);
                }
            }
        }
    }
    let mut list: Vec<AccessPoint> = by_ssid.into_values().collect();
    sort_access_points(&mut list);
    list
}

fn sort_access_points(list: &mut [AccessPoint]) {
    list.sort_by(|a, b| {
        b.active
            .cmp(&a.active)
            .then(b.strength.cmp(&a.strength))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
}

async fn access_point(path: ObjectPath<'_>, device: &str) -> Option<AccessPoint> {
    let conn = system_bus().await.ok()?;
    let p = proxy(conn, NM, path.clone(), NM_AP).await.ok()?;
    let ssid: Vec<u8> = p.get_property("Ssid").await.ok()?;
    let ssid = String::from_utf8_lossy(&ssid).trim().to_string();
    if ssid.is_empty() {
        return None; // hidden network
    }
    let strength: u8 = p.get_property("Strength").await.unwrap_or(0);
    let flags: u32 = p.get_property("Flags").await.unwrap_or(0);
    let wpa: u32 = p.get_property("WpaFlags").await.unwrap_or(0);
    let rsn: u32 = p.get_property("RsnFlags").await.unwrap_or(0);
    Some(AccessPoint {
        ssid,
        strength,
        // NM_802_11_AP_FLAGS_PRIVACY = 0x1
        secured: flags & 0x1 != 0 || wpa != 0 || rsn != 0,
        active: false,
        known: false,
        path: path.to_string(),
        device: device.to_string(),
    })
}

type ConnectionSettings = HashMap<String, HashMap<String, OwnedValue>>;

/// Saved Wi-Fi profiles: SSID → connection object path.
async fn saved_wifi_profiles() -> HashMap<String, OwnedObjectPath> {
    let mut out = HashMap::new();
    let Ok(conn) = system_bus().await else {
        return out;
    };
    let Ok(settings) = proxy(conn, NM, static_path(NM_SETTINGS_PATH), NM_SETTINGS).await else {
        return out;
    };
    let profiles: Vec<OwnedObjectPath> = settings
        .call("ListConnections", &())
        .await
        .unwrap_or_default();
    for profile in profiles {
        let Ok(p) = proxy(conn, NM, profile.as_ref(), NM_CONNECTION).await else {
            continue;
        };
        let Ok(cfg) = p.call::<_, _, ConnectionSettings>("GetSettings", &()).await else {
            continue;
        };
        if let Some(ssid) = wifi_ssid_of(&cfg) {
            out.insert(ssid, profile);
        }
    }
    out
}

async fn saved_wifi_ssids() -> HashSet<String> {
    saved_wifi_profiles().await.into_keys().collect()
}

/// The SSID of a Wi-Fi connection profile, if it is one.
fn wifi_ssid_of(cfg: &ConnectionSettings) -> Option<String> {
    let kind = cfg.get("connection")?.get("type")?;
    if !matches!(&**kind, Value::Str(s) if s.as_str() == "802-11-wireless") {
        return None;
    }
    match &**cfg.get("802-11-wireless")?.get("ssid")? {
        Value::Array(bytes) => {
            let raw: Vec<u8> = bytes
                .iter()
                .filter_map(|b| match b {
                    Value::U8(b) => Some(*b),
                    _ => None,
                })
                .collect();
            Some(String::from_utf8_lossy(&raw).trim().to_string())
        }
        _ => None,
    }
}

/// Connect to `ap`. Known networks reuse their saved profile; new secured
/// networks need `password` (WPA-PSK); open networks need nothing.
pub async fn connect(ap: &AccessPoint, password: Option<&str>) -> Result<(), String> {
    let conn = system_bus().await.map_err(|e| e.to_string())?;
    let nm = proxy(conn, NM, static_path(NM_PATH), NM)
        .await
        .map_err(|e| e.to_string())?;
    let device = ObjectPath::try_from(ap.device.as_str()).map_err(|e| e.to_string())?;
    let specific = ObjectPath::try_from(ap.path.as_str()).map_err(|e| e.to_string())?;

    if let Some(profile) = saved_wifi_profiles().await.remove(&ap.ssid) {
        return nm
            .call_method("ActivateConnection", &(profile, device, specific))
            .await
            .map(|_| ())
            .map_err(|e| e.to_string());
    }

    let mut settings: HashMap<&str, HashMap<&str, Value<'_>>> = HashMap::new();
    if ap.secured {
        let psk = password
            .filter(|p| !p.is_empty())
            .ok_or_else(|| "a password is required".to_string())?;
        let mut security: HashMap<&str, Value<'_>> = HashMap::new();
        security.insert("key-mgmt", Value::from("wpa-psk"));
        security.insert("psk", Value::from(psk));
        settings.insert("802-11-wireless-security", security);
    }
    nm.call_method("AddAndActivateConnection", &(settings, device, specific))
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ap(ssid: &str, strength: u8, active: bool) -> AccessPoint {
        AccessPoint {
            ssid: ssid.into(),
            strength,
            secured: true,
            active,
            known: false,
            path: "/".into(),
            device: "/".into(),
        }
    }

    #[test]
    fn active_network_sorts_first() {
        let mut list = vec![ap("b", 90, false), ap("a", 40, true), ap("c", 70, false)];
        sort_access_points(&mut list);
        let order: Vec<&str> = list.iter().map(|a| a.ssid.as_str()).collect();
        assert_eq!(order, ["a", "b", "c"]);
    }

    #[test]
    fn reads_ssid_from_profile() {
        let mut connection = HashMap::new();
        connection.insert(
            "type".to_string(),
            OwnedValue::try_from(Value::from("802-11-wireless")).unwrap(),
        );
        let mut wifi = HashMap::new();
        wifi.insert(
            "ssid".to_string(),
            OwnedValue::try_from(Value::from(b"Home".to_vec())).unwrap(),
        );
        let mut cfg: ConnectionSettings = HashMap::new();
        cfg.insert("connection".into(), connection);
        cfg.insert("802-11-wireless".into(), wifi);
        assert_eq!(wifi_ssid_of(&cfg), Some("Home".into()));
    }
}
