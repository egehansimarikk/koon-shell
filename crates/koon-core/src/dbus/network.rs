//! Network status from NetworkManager (`org.freedesktop.NetworkManager`).

use zbus::zvariant::OwnedObjectPath;

use super::{property, static_path};

const NM: &str = "org.freedesktop.NetworkManager";
const NM_PATH: &str = "/org/freedesktop/NetworkManager";
const NM_ACTIVE: &str = "org.freedesktop.NetworkManager.Connection.Active";
const NM_AP: &str = "org.freedesktop.NetworkManager.AccessPoint";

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
