//! Bluetooth via BlueZ (`org.bluez` on the system bus): adapter power and
//! paired devices.

use std::collections::HashMap;

use zbus::zvariant::{ObjectPath, OwnedObjectPath, OwnedValue, Value};

use super::{proxy, set_property, static_path, system_bus};

const BLUEZ: &str = "org.bluez";
const ADAPTER: &str = "org.bluez.Adapter1";
const DEVICE: &str = "org.bluez.Device1";
const OBJECT_MANAGER: &str = "org.freedesktop.DBus.ObjectManager";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BluetoothDevice {
    /// BlueZ object path, e.g. `/org/bluez/hci0/dev_AA_BB_…`.
    pub path: String,
    pub name: String,
    /// freedesktop icon name hint (`audio-headphones`, `input-mouse`, …).
    pub icon: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BluetoothState {
    /// Object path of the first adapter; `None` without Bluetooth hardware
    /// or without BlueZ.
    pub adapter: Option<String>,
    pub powered: bool,
    /// Paired devices, connected first.
    pub devices: Vec<BluetoothDevice>,
}

type Interfaces = HashMap<String, HashMap<String, OwnedValue>>;
type ManagedObjects = HashMap<OwnedObjectPath, Interfaces>;

/// Current adapter and paired devices.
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

fn state_from_objects(objects: &ManagedObjects) -> BluetoothState {
    let bool_prop = |props: &HashMap<String, OwnedValue>, key: &str| {
        matches!(props.get(key).map(|v| &**v), Some(Value::Bool(true)))
    };
    let str_prop =
        |props: &HashMap<String, OwnedValue>, key: &str| match props.get(key).map(|v| &**v) {
            Some(Value::Str(s)) => Some(s.to_string()),
            _ => None,
        };

    let mut adapters: Vec<(&OwnedObjectPath, bool)> = objects
        .iter()
        .filter_map(|(path, ifaces)| {
            ifaces
                .get(ADAPTER)
                .map(|props| (path, bool_prop(props, "Powered")))
        })
        .collect();
    adapters.sort_by(|a, b| a.0.as_str().cmp(b.0.as_str()));
    let Some((adapter, powered)) = adapters.first().copied() else {
        return BluetoothState::default();
    };

    let mut devices: Vec<BluetoothDevice> = objects
        .iter()
        .filter(|(path, _)| path.as_str().starts_with(adapter.as_str()))
        .filter_map(|(path, ifaces)| {
            let props = ifaces.get(DEVICE)?;
            if !bool_prop(props, "Paired") {
                return None;
            }
            Some(BluetoothDevice {
                path: path.to_string(),
                name: str_prop(props, "Alias")
                    .or_else(|| str_prop(props, "Name"))
                    .or_else(|| str_prop(props, "Address"))
                    .unwrap_or_default(),
                icon: str_prop(props, "Icon").unwrap_or_default(),
                connected: bool_prop(props, "Connected"),
            })
        })
        .collect();
    devices.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });

    BluetoothState {
        adapter: Some(adapter.to_string()),
        powered,
        devices,
    }
}

/// Power the adapter on or off.
pub async fn set_powered(adapter: &str, powered: bool) -> Result<(), String> {
    let path = ObjectPath::try_from(adapter).map_err(|e| e.to_string())?;
    set_property(BLUEZ, path, ADAPTER, "Powered", powered).await
}

async fn device_call(device: &str, method: &str) -> Result<(), String> {
    let conn = system_bus().await.map_err(|e| e.to_string())?;
    let path = ObjectPath::try_from(device).map_err(|e| e.to_string())?;
    proxy(conn, BLUEZ, path, DEVICE)
        .await
        .map_err(|e| e.to_string())?
        .call_method(method, &())
        .await
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Connect a paired device.
pub async fn connect(device: &str) -> Result<(), String> {
    device_call(device, "Connect").await
}

/// Disconnect a device.
pub async fn disconnect(device: &str) -> Result<(), String> {
    device_call(device, "Disconnect").await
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

        let state = state_from_objects(&objects);
        assert_eq!(state.adapter.as_deref(), Some("/org/bluez/hci0"));
        assert!(state.powered);
        let names: Vec<&str> = state.devices.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["Mouse", "Buds"]);
    }
}
