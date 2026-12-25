//! Bluetooth via BlueZ (`org.bluez` on the system bus): adapter power,
//! discovery, paired and discovered devices, pairing, connecting and
//! forgetting devices.
//!
//! Discovery is per D-Bus client in BlueZ: it runs while some client asks
//! for it, so callers must pair every [`start_discovery`] with a
//! [`stop_discovery`] (the panel stops it when the Bluetooth view closes).

use std::collections::HashMap;

use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{patient_system_bus, proxy, set_property, static_path, system_bus};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const BATTERY: &str = "org.bluez.Battery1";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    /// BlueZ object path, e.g. `/org/bluez/hci0/dev_AA_BB_…`.
    pub path: String,
    pub name: String,
    /// freedesktop icon name hint (`audio-headphones`, `input-mouse`, …).
    pub icon: String,
    pub paired: bool,
    pub connected: bool,
    /// Battery level from `org.bluez.Battery1`, if the device reports one.
    pub battery: Option<u8>,
    /// Signal strength of a discovered device (dBm), if known.
    pub rssi: Option<i16>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BluetoothState {
    /// Object path of the first adapter; `None` without Bluetooth hardware
    /// or without BlueZ.
    pub adapter: Option<String>,
    pub powered: bool,
    /// The adapter is scanning for devices.
    pub discovering: bool,
    /// Paired devices, connected first.
    pub devices: Vec<BluetoothDevice>,
    /// Discovered, not yet paired devices with a real name (anonymous
    /// beacons that only have an address are left out), strongest first.
    pub available: Vec<BluetoothDevice>,
}

type Interfaces = HashMap<String, HashMap<String, OwnedValue>>;
type ManagedObjects = HashMap<OwnedObjectPath, Interfaces>;

/// Current adapter, paired and discovered devices.
pub async fn state() -> BluetoothState {
    match managed_objects().await {
        Ok(objects) => state_from_objects(&objects),
        Err(err) => {
            log::debug!("BlueZ unavailable: {err}");
            BluetoothState::default()
        }
    }
}

async fn managed_objects() -> zbus::Result<ManagedObjects> {
    let conn = system_bus().await?;
    proxy(conn, BLUEZ, static_path("/"), OBJECT_MANAGER)
        .await?
        .call("GetManagedObjects", &())
        .await
}

fn bool_prop(props: &HashMap<String, OwnedValue>, key: &str) -> bool {
    matches!(props.get(key).map(|v| &**v), Some(Value::Bool(true)))
}

fn str_prop(props: &HashMap<String, OwnedValue>, key: &str) -> Option<String> {
    match props.get(key).map(|v| &**v) {
        Some(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    }
}

/// `AA:BB:CC:DD:EE:FF` or `AA-BB-CC-DD-EE-FF` (BlueZ's default alias of a
/// device without a name).
fn looks_like_address(s: &str) -> bool {
    let parts: Vec<&str> = s.split([':', '-']).collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A human name for a device: its alias or name, unless that is only the
/// address.
fn display_name(props: &HashMap<String, OwnedValue>) -> Option<String> {
    [str_prop(props, "Alias"), str_prop(props, "Name")]
        .into_iter()
        .flatten()
        .map(|n| n.trim().to_string())
        .find(|n| !n.is_empty() && !looks_like_address(n))
}

fn state_from_objects(objects: &ManagedObjects) -> BluetoothState {
    let mut adapters: Vec<(&OwnedObjectPath, &HashMap<String, OwnedValue>)> = objects
        .iter()
        .filter_map(|(path, ifaces)| ifaces.get(ADAPTER).map(|props| (path, props)))
        .collect();
    adapters.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    let Some((adapter, adapter_props)) = adapters.first().copied() else {
        return BluetoothState::default();
    };
    // Children of this adapter only (`/org/bluez/hci0/…`, not `hci01`).
    let prefix = format!("{}/", adapter.as_str());

    let mut devices = Vec::new();
    let mut available = Vec::new();
    for (path, ifaces) in objects {
        if !path.as_str().starts_with(&prefix) {
            continue;
        }
        let Some(props) = ifaces.get(DEVICE) else {
            continue;
        };
        let paired = bool_prop(props, "Paired");
        let name = match display_name(props) {
            Some(name) => name,
            // A paired device keeps a row even without a name.
            None if paired => str_prop(props, "Address").unwrap_or_default(),
            None => continue,
        };
        let battery = ifaces
            .get(BATTERY)
            .and_then(|b| match b.get("Percentage").map(|v| &**v) {
                Some(Value::U8(p)) => Some((*p).min(100)),
                _ => None,
            });
        let rssi = match props.get("RSSI").map(|v| &**v) {
            Some(Value::I16(r)) => Some(*r),
            _ => None,
        };
        let device = BluetoothDevice {
            path: path.to_string(),
            name,
            icon: str_prop(props, "Icon").unwrap_or_default(),
            paired,
            connected: bool_prop(props, "Connected"),
            battery,
            rssi,
        };
        if paired {
            devices.push(device);
        } else {
            available.push(device);
        }
    }
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    available.sort_by(|a, b| {
        b.rssi
            .unwrap_or(i16::MIN)
            .cmp(&a.rssi.unwrap_or(i16::MIN))
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    BluetoothState {
        adapter: Some(adapter.to_string()),
        powered: bool_prop(adapter_props, "Powered"),
        discovering: bool_prop(adapter_props, "Discovering"),
        devices,
        available,
    }
}

/// Power the adapter on or off.
pub async fn set_powered(adapter: &str, powered: bool) -> Result<(), String> {
    let path = ObjectPath::try_from(adapter).map_err(|e| e.to_string())?;
    set_property(BLUEZ, path, ADAPTER, "Powered", powered).await
}

async fn call<B>(path: &str, interface: &str, method: &str, body: &B) -> Result<(), String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let conn = patient_system_bus().await.map_err(|e| e.to_string())?;
    let path = ObjectPath::try_from(path).map_err(|e| e.to_string())?;
    proxy(conn, BLUEZ, path, interface)
        .await
        .map_err(|e| e.to_string())?
        .call_method(method, body)
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Start scanning for devices. Already scanning is not an error.
pub async fn start_discovery(adapter: &str) -> Result<(), String> {
    match call(adapter, ADAPTER, "StartDiscovery", &()).await {
        Err(e) if e.contains("InProgress") => Ok(()),
        other => other,
    }
}

/// Stop the scan this process started. Not scanning is not an error.
pub async fn stop_discovery(adapter: &str) -> Result<(), String> {
    match call(adapter, ADAPTER, "StopDiscovery", &()).await {
        Err(e) if e.contains("NotReady") || e.contains("Failed") || e.contains("NotAuthorized") => {
            Ok(())
        }
        other => other,
    }
}

/// Connect a paired device.
pub async fn connect(device: &str) -> Result<(), String> {
    call(device, DEVICE, "Connect", &()).await
}

/// Disconnect a device.
pub async fn disconnect(device: &str) -> Result<(), String> {
    call(device, DEVICE, "Disconnect", &()).await
}

/// Pair a discovered device. Already paired is not an error.
pub async fn pair(device: &str) -> Result<(), String> {
    match call(device, DEVICE, "Pair", &()).await {
        Err(e) if e.contains("AlreadyExists") => Ok(()),
        other => other,
    }
}

/// Trust a freshly paired device (so it may reconnect by itself) and
/// connect it.
pub async fn trust_and_connect(device: &str) -> Result<(), String> {
    let path = ObjectPath::try_from(device).map_err(|e| e.to_string())?;
    if let Err(err) = set_property(BLUEZ, path, DEVICE, "Trusted", true).await {
        // Not fatal: the device still connects, it just won't auto-reconnect.
        log::warn!("could not trust {device}: {err}");
    }
    connect(device).await
}

/// Forget a device: unpair it and remove it from the adapter.
pub async fn remove_device(adapter: &str, device: &str) -> Result<(), String> {
    let device = ObjectPath::try_from(device).map_err(|e| e.to_string())?;
    call(adapter, ADAPTER, "RemoveDevice", &(device,)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn props(pairs: &[(&str, Value<'static>)]) -> HashMap<String, OwnedValue> {
        pairs
            .iter()
            .map(|(k, v)| (k.to_string(), OwnedValue::try_from(v.clone()).unwrap()))
            .collect()
    }

    fn path(p: &str) -> OwnedObjectPath {
        OwnedObjectPath::try_from(p.to_string()).unwrap()
    }

    #[test]
    fn collects_paired_devices_of_first_adapter() {
        let mut objects: ManagedObjects = HashMap::new();
        objects.insert(
            path("/org/bluez/hci0"),
            HashMap::from([(
                ADAPTER.to_string(),
                props(&[("Powered", Value::Bool(true))]),
            )]),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_1"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("Buds")),
                    ("Paired", Value::Bool(true)),
                    ("Connected", Value::Bool(false)),
                ]),
            )]),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_2"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("Mouse")),
                    ("Paired", Value::Bool(true)),
                    ("Connected", Value::Bool(true)),
                ]),
            )]),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_3"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("Stranger")),
                    ("Paired", Value::Bool(false)),
                ]),
            )]),
        );

        objects.insert(
            path("/org/bluez/hci0/dev_4"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("12-34-56-78-9A-BC")),
                    ("Address", Value::from("12:34:56:78:9A:BC")),
                    ("Paired", Value::Bool(false)),
                ]),
            )]),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_5"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("Speaker")),
                    ("Paired", Value::Bool(false)),
                    ("RSSI", Value::I16(-40)),
                ]),
            )]),
        );
        // Devices of a second adapter whose path shares the prefix.
        objects.insert(
            path("/org/bluez/hci01/dev_6"),
            HashMap::from([(
                DEVICE.to_string(),
                props(&[
                    ("Alias", Value::from("Elsewhere")),
                    ("Paired", Value::Bool(true)),
                ]),
            )]),
        );

        let state = state_from_objects(&objects);
        assert_eq!(state.adapter.as_deref(), Some("/org/bluez/hci0"));
        assert!(state.powered);
        let names: Vec<&str> = state.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Mouse", "Buds"]);
        let found: Vec<&str> = state.available.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(found, ["Speaker", "Stranger"]);
    }

    #[test]
    fn reads_battery_level() {
        let mut objects: ManagedObjects = HashMap::new();
        objects.insert(
            path("/org/bluez/hci0"),
            HashMap::from([(ADAPTER.to_string(), props(&[]))]),
        );
        objects.insert(
            path("/org/bluez/hci0/dev_1"),
            HashMap::from([
                (
                    DEVICE.to_string(),
                    props(&[
                        ("Alias", Value::from("Buds")),
                        ("Paired", Value::Bool(true)),
                        ("Connected", Value::Bool(true)),
                    ]),
                ),
                (BATTERY.to_string(), props(&[("Percentage", Value::U8(73))])),
            ]),
        );
        let state = state_from_objects(&objects);
        assert_eq!(state.devices[0].battery, Some(73));
    }

    #[test]
    fn recognises_bare_addresses() {
        assert!(looks_like_address("AA:BB:CC:DD:EE:FF"));
        assert!(looks_like_address("aa-bb-cc-dd-ee-ff"));
        assert!(!looks_like_address("JBL Flip 5"));
        assert!(!looks_like_address("AA:BB:CC"));
    }
}
