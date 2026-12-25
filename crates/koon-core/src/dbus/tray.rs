//! System tray: the StatusNotifierItem (SNI) protocol on the session bus.
//!
//! [`stream`] makes the calling process the tray *host*:
//!
//! 1. It serves `org.kde.StatusNotifierWatcher` at [`WATCHER_PATH`] and
//!    tries to own [`WATCHER_NAME`]. Background apps (Steam, Discord,
//!    Tailscale, VPN clients, anything using libappindicator / KStatusNotifierItem)
//!    call `RegisterStatusNotifierItem` on it.
//! 2. If another watcher already owns the name (e.g. a second panel), it
//!    registers as a host with that watcher instead and mirrors its list;
//!    when that watcher goes away it takes over.
//! 3. Each registered item's `org.kde.StatusNotifierItem` properties (icon,
//!    title, status, menu) are read with one `GetAll`; item signals
//!    (`NewIcon`, `NewStatus`, …) trigger a re-read of that item, and items
//!    disappear when their owner leaves the bus.
//!
//! Every change yields a fresh [`TrayEvent::Items`] snapshot. Watcher
//! method calls reach the host loop through a `tokio::sync::mpsc` channel.
//!
//! Interaction: [`activate`] (left click), [`secondary_activate`] (middle
//! click), [`context_menu`] (app-drawn menu) and the `com.canonical.dbusmenu`
//! helpers [`menu`] / [`menu_clicked`] for menus the shell draws itself.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::stream::{self, BoxStream};
use futures::{SinkExt, Stream, StreamExt};
use tokio::sync::mpsc;
use zbus::fdo::{DBusProxy, RequestNameFlags, RequestNameReply};
use zbus::message::Header;
use zbus::object_server::SignalEmitter;
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{MatchRule, MessageStream};

use super::{drain, proxy, session_bus, static_path};
use crate::icons::{self, IconHandle};

/// Well-known name of the watcher service.
pub const WATCHER_NAME: &str = "org.kde.StatusNotifierWatcher";
/// Object path of the watcher.
pub const WATCHER_PATH: &str = "/StatusNotifierWatcher";
const WATCHER_IFACE: &str = "org.kde.StatusNotifierWatcher";
const ITEM_IFACE: &str = "org.kde.StatusNotifierItem";
const MENU_IFACE: &str = "com.canonical.dbusmenu";
const PROPERTIES_IFACE: &str = "org.freedesktop.DBus.Properties";
/// Path used when an app registers with a bus name only.
const DEFAULT_ITEM_PATH: &str = "/StatusNotifierItem";
/// Upper bound for any call into an app: a hung app must not stall the tray.
const CALL_TIMEOUT: Duration = Duration::from_secs(2);
/// Pixel size icons are resolved at (the panel draws them at 16–18 px; this
/// leaves headroom for HiDPI).
const ICON_PX: u16 = 32;

/// `Status` property of an item.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ItemStatus {
    /// Nothing to report; hosts may hide the item.
    Passive,
    #[default]
    Active,
    /// Wants the user's attention (shows the attention icon if it has one).
    NeedsAttention,
}

impl ItemStatus {
    fn parse(s: &str) -> Self {
        match s {
            "Passive" => ItemStatus::Passive,
            "NeedsAttention" => ItemStatus::NeedsAttention,
            _ => ItemStatus::Active,
        }
    }
}

/// One tray icon, ready to render.
#[derive(Debug, Clone)]
pub struct TrayItem {
    /// Stable identity: bus name + object path.
    pub key: String,
    /// Bus name the item lives on (unique or well-known).
    pub bus: String,
    /// Object path of the `org.kde.StatusNotifierItem` object.
    pub path: String,
    /// Application id (`Id`), e.g. `steam`.
    pub id: String,
    /// Human-readable name (`Title`, falling back to the tooltip / id).
    pub title: String,
    pub status: ItemStatus,
    pub icon: IconHandle,
    /// Object path of the item's `com.canonical.dbusmenu` menu, if any.
    pub menu: Option<String>,
    /// The item only has a menu: a left click should open it too.
    pub item_is_menu: bool,
}

impl TrayItem {
    /// Whether the panel should show the item at all.
    pub fn visible(&self) -> bool {
        self.status != ItemStatus::Passive
    }
}

#[derive(Debug, Clone)]
pub enum TrayEvent {
    /// The current items, in registration order.
    Items(Arc<Vec<TrayItem>>),
    /// The tray could not start (no session bus…).
    Unavailable(String),
}

// ---------------------------------------------------------------------------
// Service strings
// ---------------------------------------------------------------------------

/// Split what an app passed to `RegisterStatusNotifierItem` into bus name
/// and object path. Three forms exist in the wild:
///
/// * a bus name (`org.kde.StatusNotifierItem-1234-1`, `:1.42`) → default path;
/// * an object path (libappindicator / Ayatana) → the caller's bus name;
/// * `bus/path` (how watchers list items in `RegisteredStatusNotifierItems`).
pub fn parse_service(service: &str, sender: &str) -> (String, String) {
    if service.starts_with('/') {
        (sender.to_string(), service.to_string())
    } else if let Some((bus, path)) = service.split_once('/') {
        (bus.to_string(), format!("/{path}"))
    } else {
        (service.to_string(), DEFAULT_ITEM_PATH.to_string())
    }
}

fn item_key(bus: &str, path: &str) -> String {
    format!("{bus}{path}")
}

// ---------------------------------------------------------------------------
// org.kde.StatusNotifierWatcher
// ---------------------------------------------------------------------------

/// Registered items as `(bus, path)`, in registration order.
type Registry = Arc<Mutex<Vec<(String, String)>>>;

#[derive(PartialEq)]
enum Trigger {
    /// The list of registered items may have changed.
    List,
    /// An item owned by this unique name emitted a signal.
    ItemChanged(String),
    /// A bus name lost its owner.
    NameGone(String),
}

struct Watcher {
    registry: Registry,
    tx: mpsc::UnboundedSender<Trigger>,
}

#[zbus::interface(name = "org.kde.StatusNotifierWatcher")]
impl Watcher {
    async fn register_status_notifier_item(
        &self,
        service: &str,
        #[zbus(header)] header: Header<'_>,
        #[zbus(signal_emitter)] emitter: SignalEmitter<'_>,
    ) {
        let sender = header.sender().map(|s| s.to_string()).unwrap_or_default();
        let (bus, path) = parse_service(service, &sender);
        if bus.is_empty() {
            return;
        }
        let key = item_key(&bus, &path);
        let added = match self.registry.lock() {
            Ok(mut reg) if !reg.iter().any(|(b, p)| *b == bus && *p == path) => {
                reg.push((bus, path));
                true
            }
            _ => false,
        };
        if added {
            log::debug!("tray: registered {key}");
            let _ = Self::status_notifier_item_registered(&emitter, &key).await;
            let _ = self.tx.send(Trigger::List);
        }
    }

    /// We are the host; other hosts are accepted but not tracked.
    fn register_status_notifier_host(&self, _service: &str) {}

    #[zbus(property)]
    fn registered_status_notifier_items(&self) -> Vec<String> {
        self.registry
            .lock()
            .map(|reg| reg.iter().map(|(b, p)| item_key(b, p)).collect())
            .unwrap_or_default()
    }

    #[zbus(property)]
    fn is_status_notifier_host_registered(&self) -> bool {
        true
    }

    #[zbus(property)]
    fn protocol_version(&self) -> i32 {
        0
    }

    #[zbus(signal)]
    async fn status_notifier_item_registered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_item_unregistered(
        emitter: &SignalEmitter<'_>,
        service: &str,
    ) -> zbus::Result<()>;

    #[zbus(signal)]
    async fn status_notifier_host_registered(emitter: &SignalEmitter<'_>) -> zbus::Result<()>;
}

// ---------------------------------------------------------------------------
// Host loop
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// We own `org.kde.StatusNotifierWatcher`.
    Watcher,
    /// Another process does; we mirror its list.
    Host,
}

enum Exit {
    /// The subscription was dropped.
    Closed,
    /// Host mode: the external watcher left; try to become the watcher.
    WatcherGone,
}

struct Entry {
    bus: String,
    path: String,
    /// Unique name owning `bus` (signals are sent from it).
    owner: String,
    item: Option<TrayItem>,
}

/// Run the tray host and yield item snapshots (use with `Subscription::run`).
pub fn stream() -> impl Stream<Item = TrayEvent> {
    iced::stream::channel(16, async |mut output| {
        loop {
            match run(&mut output).await {
                Ok(Exit::Closed) => return,
                Ok(Exit::WatcherGone) => {
                    log::info!("tray: external StatusNotifierWatcher left; taking over");
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
                Err(err) => {
                    log::warn!("system tray unavailable: {err}");
                    let _ = output.send(TrayEvent::Unavailable(err.to_string())).await;
                    return;
                }
            }
        }
    })
}

async fn run(output: &mut futures::channel::mpsc::Sender<TrayEvent>) -> zbus::Result<Exit> {
    let conn = session_bus().await?;
    let (tx, rx) = mpsc::unbounded_channel();
    let registry = Registry::default();

    // (Re)serve the watcher object; a previous round may have left one.
    let server = conn.object_server();
    let _ = server.remove::<Watcher, _>(WATCHER_PATH).await;
    server
        .at(
            WATCHER_PATH,
            Watcher {
                registry: registry.clone(),
                tx: tx.clone(),
            },
        )
        .await?;

    let mode = match conn
        .request_name_with_flags(WATCHER_NAME, RequestNameFlags::DoNotQueue.into())
        .await
    {
        Ok(RequestNameReply::PrimaryOwner | RequestNameReply::AlreadyOwner) => Mode::Watcher,
        Ok(_) | Err(zbus::Error::NameTaken) => Mode::Host,
        Err(err) => return Err(err),
    };

    let mut triggers: Vec<BoxStream<'static, Trigger>> = Vec::new();
    triggers
        .push(stream::unfold(rx, |mut rx| async move { rx.recv().await.map(|t| (t, rx)) }).boxed());

    match mode {
        Mode::Watcher => {
            log::info!("tray: serving {WATCHER_NAME}");
            let emitter = SignalEmitter::new(conn, WATCHER_PATH)?;
            let _ = Watcher::status_notifier_host_registered(&emitter).await;
        }
        Mode::Host => {
            log::info!("tray: {WATCHER_NAME} is owned elsewhere; running as host only");
            let host = format!("org.kde.StatusNotifierHost-{}", std::process::id());
            let _ = conn.request_name(host.as_str()).await;
            let watcher =
                proxy(conn, WATCHER_NAME, static_path(WATCHER_PATH), WATCHER_IFACE).await?;
            let _ = watcher
                .call_method("RegisterStatusNotifierHost", &(host.as_str(),))
                .await;
            let rule = MatchRule::builder()
                .msg_type(zbus::message::Type::Signal)
                .interface(WATCHER_IFACE)?
                .build();
            triggers.push(
                MessageStream::for_match_rule(rule, conn, Some(32))
                    .await?
                    .map(|_| Trigger::List)
                    .boxed(),
            );
        }
    }

    let item_rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .interface(ITEM_IFACE)?
        .build();
    triggers.push(
        MessageStream::for_match_rule(item_rule, conn, Some(64))
            .await?
            .filter_map(|msg| {
                let sender = msg
                    .ok()
                    .and_then(|m| m.header().sender().map(|s| s.to_string()));
                futures::future::ready(sender.map(Trigger::ItemChanged))
            })
            .boxed(),
    );

    let dbus = DBusProxy::new(conn).await?;
    triggers.push(
        dbus.receive_name_owner_changed()
            .await?
            .filter_map(|signal| {
                let gone = signal
                    .args()
                    .ok()
                    .filter(|a| a.new_owner().is_none())
                    .map(|a| a.name().to_string());
                futures::future::ready(gone.map(Trigger::NameGone))
            })
            .boxed(),
    );

    let mut triggers = drain(stream::select_all(triggers).boxed());
    let mut entries: Vec<Entry> = Vec::new();
    let mut next = Some(Trigger::List);

    loop {
        let Some(trigger) = next.take() else {
            match triggers.next().await {
                Some(t) => next = Some(t),
                None => return Ok(Exit::Closed),
            }
            continue;
        };
        match trigger {
            Trigger::List => {
                let registered = match mode {
                    Mode::Watcher => registry.lock().map(|r| r.clone()).unwrap_or_default(),
                    Mode::Host => external_items(conn).await,
                };
                entries = sync_entries(conn, std::mem::take(&mut entries), registered).await;
            }
            Trigger::ItemChanged(sender) => {
                for entry in entries.iter_mut().filter(|e| e.owner == sender) {
                    if let Some(item) = fetch_item(conn, &entry.bus, &entry.path).await {
                        entry.item = Some(item);
                    }
                }
            }
            Trigger::NameGone(name) => {
                if mode == Mode::Host && name == WATCHER_NAME {
                    return Ok(Exit::WatcherGone);
                }
                let gone = |bus: &str, owner: &str| bus == name || owner == name;
                if mode == Mode::Watcher {
                    let removed: Vec<String> = entries
                        .iter()
                        .filter(|e| gone(&e.bus, &e.owner))
                        .map(|e| item_key(&e.bus, &e.path))
                        .collect();
                    if let Ok(mut reg) = registry.lock() {
                        reg.retain(|(bus, path)| {
                            let owner = entries
                                .iter()
                                .find(|e| e.bus == *bus && e.path == *path)
                                .map(|e| e.owner.as_str())
                                .unwrap_or("");
                            !gone(bus, owner)
                        });
                    }
                    if !removed.is_empty() {
                        let emitter = SignalEmitter::new(conn, WATCHER_PATH)?;
                        for key in &removed {
                            log::debug!("tray: unregistered {key}");
                            let _ = Watcher::status_notifier_item_unregistered(&emitter, key).await;
                        }
                    }
                }
                let before = entries.len();
                entries.retain(|e| !gone(&e.bus, &e.owner));
                if entries.len() == before {
                    continue; // unrelated name: nothing to publish
                }
            }
        }

        let items: Vec<TrayItem> = entries.iter().filter_map(|e| e.item.clone()).collect();
        if output
            .send(TrayEvent::Items(Arc::new(items)))
            .await
            .is_err()
        {
            return Ok(Exit::Closed);
        }
    }
}

/// `RegisteredStatusNotifierItems` of an external watcher.
async fn external_items(conn: &zbus::Connection) -> Vec<(String, String)> {
    let Ok(watcher) = proxy(conn, WATCHER_NAME, static_path(WATCHER_PATH), WATCHER_IFACE).await
    else {
        return Vec::new();
    };
    let list = watcher.get_property::<Vec<String>>("RegisteredStatusNotifierItems");
    let list = tokio::time::timeout(CALL_TIMEOUT, list)
        .await
        .unwrap_or_else(|_| Ok(Vec::new()))
        .unwrap_or_default();
    list.iter().map(|s| parse_service(s, "")).collect()
}

/// Rebuild the entry list for `registered`, keeping already-known items and
/// fetching new ones.
async fn sync_entries(
    conn: &zbus::Connection,
    mut old: Vec<Entry>,
    registered: Vec<(String, String)>,
) -> Vec<Entry> {
    let mut out = Vec::with_capacity(registered.len());
    for (bus, path) in registered {
        if let Some(pos) = old.iter().position(|e| e.bus == bus && e.path == path) {
            out.push(old.swap_remove(pos));
            continue;
        }
        let owner = if bus.starts_with(':') {
            bus.clone()
        } else {
            name_owner(conn, &bus).await.unwrap_or_default()
        };
        let item = fetch_item(conn, &bus, &path).await;
        out.push(Entry {
            bus,
            path,
            owner,
            item,
        });
    }
    out
}

async fn name_owner(conn: &zbus::Connection, bus: &str) -> Option<String> {
    let dbus = DBusProxy::new(conn).await.ok()?;
    let name = zbus::names::BusName::try_from(bus).ok()?;
    let owner = tokio::time::timeout(CALL_TIMEOUT, dbus.get_name_owner(name))
        .await
        .ok()?
        .ok()?;
    Some(owner.to_string())
}

/// Read all properties of one item.
async fn fetch_item(conn: &zbus::Connection, bus: &str, path: &str) -> Option<TrayItem> {
    let object = ObjectPath::try_from(path).ok()?;
    let props = proxy(conn, bus, object, PROPERTIES_IFACE).await.ok()?;
    let reply = tokio::time::timeout(CALL_TIMEOUT, props.call_method("GetAll", &(ITEM_IFACE,)))
        .await
        .ok()?;
    let map: HashMap<String, OwnedValue> = match reply {
        Ok(msg) => msg.body().deserialize().ok()?,
        Err(err) => {
            log::debug!("tray: cannot read {bus}{path}: {err}");
            return None;
        }
    };
    Some(item_from_props(bus, path, &map))
}

fn item_from_props(bus: &str, path: &str, map: &HashMap<String, OwnedValue>) -> TrayItem {
    let get = |key: &str| map.get(key).map(|v| unwrap_variant(v));
    let string = |key: &str| match get(key) {
        Some(Value::Str(s)) => s.to_string(),
        Some(Value::ObjectPath(p)) => p.to_string(),
        _ => String::new(),
    };

    let status = ItemStatus::parse(&string("Status"));
    let theme_path = string("IconThemePath");
    let attention = status == ItemStatus::NeedsAttention;
    let icon = [
        attention.then(|| icon_from_name(&string("AttentionIconName"), &theme_path)),
        attention.then(|| get("AttentionIconPixmap").and_then(icon_from_pixmaps)),
        Some(icon_from_name(&string("IconName"), &theme_path)),
        Some(get("IconPixmap").and_then(icon_from_pixmaps)),
    ]
    .into_iter()
    .flatten()
    .flatten()
    .next()
    .unwrap_or(IconHandle::Fallback);

    let id = string("Id");
    let mut title = string("Title");
    if title.is_empty() {
        // ToolTip is (icon name, icon pixmaps, title, description).
        if let Some(Value::Structure(tip)) = get("ToolTip")
            && let Some(Value::Str(t)) = tip.fields().get(2)
        {
            title = t.to_string();
        }
    }
    if title.is_empty() {
        title = id.clone();
    }

    let menu = Some(string("Menu")).filter(|m| !m.is_empty() && m != "/");
    let item_is_menu = matches!(get("ItemIsMenu"), Some(Value::Bool(true)));

    TrayItem {
        key: item_key(bus, path),
        bus: bus.to_string(),
        path: path.to_string(),
        id,
        title,
        status,
        icon,
        menu,
        item_is_menu,
    }
}

/// Strip any number of `v` wrappers.
fn unwrap_variant<'a>(mut v: &'a Value<'a>) -> &'a Value<'a> {
    while let Value::Value(inner) = v {
        v = inner;
    }
    v
}

fn icon_from_name(name: &str, theme_path: &str) -> Option<IconHandle> {
    resolve_icon_name(name, theme_path).map(IconHandle::from_path)
}

/// `IconName` may be an absolute file, a name in the app's private
/// `IconThemePath`, or a name in the user's icon theme.
fn resolve_icon_name(name: &str, theme_path: &str) -> Option<PathBuf> {
    if name.is_empty() {
        return None;
    }
    let as_path = Path::new(name);
    if as_path.is_absolute() {
        return as_path.is_file().then(|| as_path.to_path_buf());
    }
    if !theme_path.is_empty()
        && let Some(found) = icons::lookup_in_dir(Path::new(theme_path), name, ICON_PX)
    {
        return Some(found);
    }
    icons::lookup_status(name, ICON_PX)
}

/// Pick the best `a(iiay)` pixmap and turn it into an icon.
fn icon_from_pixmaps(value: &Value<'_>) -> Option<IconHandle> {
    let pixmaps = parse_pixmaps(value);
    let (w, h, argb) = best_pixmap(&pixmaps, ICON_PX as i32)?;
    Some(IconHandle::from_rgba(
        w as u32,
        h as u32,
        argb_to_rgba(argb),
    ))
}

/// Decode `a(iiay)`; malformed entries are skipped.
fn parse_pixmaps(value: &Value<'_>) -> Vec<(i32, i32, Vec<u8>)> {
    let Value::Array(list) = unwrap_variant(value) else {
        return Vec::new();
    };
    list.iter()
        .filter_map(|entry| {
            let Value::Structure(st) = unwrap_variant(entry) else {
                return None;
            };
            let [Value::I32(w), Value::I32(h), Value::Array(bytes)] = st.fields() else {
                return None;
            };
            let data: Vec<u8> = bytes
                .iter()
                .filter_map(|b| match b {
                    Value::U8(b) => Some(*b),
                    _ => None,
                })
                .collect();
            let valid = *w > 0 && *h > 0 && data.len() == (*w as usize) * (*h as usize) * 4;
            valid.then_some((*w, *h, data))
        })
        .collect()
}

/// The smallest pixmap at least `target` wide, else the largest one.
fn best_pixmap(pixmaps: &[(i32, i32, Vec<u8>)], target: i32) -> Option<(i32, i32, &[u8])> {
    let big_enough = pixmaps.iter().filter(|p| p.0 >= target).min_by_key(|p| p.0);
    let chosen = big_enough.or_else(|| pixmaps.iter().max_by_key(|p| p.0))?;
    Some((chosen.0, chosen.1, chosen.2.as_slice()))
}

/// SNI pixmaps are ARGB32 in network byte order; iced wants RGBA8.
fn argb_to_rgba(argb: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(argb.len());
    for [a, r, g, b] in argb.as_chunks::<4>().0 {
        out.extend_from_slice(&[*r, *g, *b, *a]);
    }
    out
}

// ---------------------------------------------------------------------------
// Item actions
// ---------------------------------------------------------------------------

async fn item_call<B>(bus: &str, path: &str, method: &str, body: B) -> Result<(), String>
where
    B: serde::Serialize + zbus::zvariant::DynamicType,
{
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(path).map_err(|e| e.to_string())?;
    let p = proxy(conn, bus, object, ITEM_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    tokio::time::timeout(CALL_TIMEOUT, p.call_method(method, &body))
        .await
        .map_err(|_| format!("{method}: no reply from {bus}"))?
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Primary action (left click). Fails for menu-only items, which don't
/// implement `Activate`; open their menu instead.
pub async fn activate(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "Activate", (0i32, 0i32)).await
}

/// Secondary action (middle click).
pub async fn secondary_activate(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "SecondaryActivate", (0i32, 0i32)).await
}

/// Ask the app to show its own context menu (items without a dbusmenu).
pub async fn context_menu(bus: String, path: String) -> Result<(), String> {
    item_call(&bus, &path, "ContextMenu", (0i32, 0i32)).await
}

// ---------------------------------------------------------------------------
// com.canonical.dbusmenu
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MenuKind {
    Item,
    Separator,
    /// Heading of a submenu; its children follow with `depth + 1`.
    Submenu,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Toggle {
    None,
    Check(bool),
    Radio(bool),
}

/// One row of a flattened dbusmenu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    pub id: i32,
    /// Label with `_` mnemonics removed.
    pub label: String,
    pub enabled: bool,
    pub kind: MenuKind,
    pub toggle: Toggle,
    /// Nesting level (0 = top level).
    pub depth: u8,
}

/// Fetch the item's menu, flattened (submenus become indented groups).
pub async fn menu(bus: String, menu_path: String) -> Result<Vec<MenuEntry>, String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(menu_path.as_str()).map_err(|e| e.to_string())?;
    let p = proxy(conn, &bus, object, MENU_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    // Electron and Qt apps fill menus lazily; the result doesn't matter.
    let _ = tokio::time::timeout(CALL_TIMEOUT, p.call_method("AboutToShow", &(0i32,))).await;
    let reply = tokio::time::timeout(
        CALL_TIMEOUT,
        p.call_method("GetLayout", &(0i32, -1i32, Vec::<String>::new())),
    )
    .await
    .map_err(|_| format!("GetLayout: no reply from {bus}"))?
    .map_err(|e| e.to_string())?;
    type Layout = (u32, (i32, HashMap<String, OwnedValue>, Vec<OwnedValue>));
    let (_revision, (_id, _props, children)): Layout =
        reply.body().deserialize().map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for child in &children {
        flatten_menu(child, 0, &mut out);
    }
    Ok(tidy_separators(out))
}

/// Tell the app that entry `id` was clicked.
pub async fn menu_clicked(bus: String, menu_path: String, id: i32) -> Result<(), String> {
    let conn = session_bus().await.map_err(|e| e.to_string())?;
    let object = ObjectPath::try_from(menu_path.as_str()).map_err(|e| e.to_string())?;
    let p = proxy(conn, &bus, object, MENU_IFACE)
        .await
        .map_err(|e| e.to_string())?;
    let body = (id, "clicked", Value::from(0i32), 0u32);
    tokio::time::timeout(CALL_TIMEOUT, p.call_method("Event", &body))
        .await
        .map_err(|_| format!("Event: no reply from {bus}"))?
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// Append the `(ia{sv}av)` node `value` (and its children) to `out`.
fn flatten_menu(value: &Value<'_>, depth: u8, out: &mut Vec<MenuEntry>) {
    let Value::Structure(node) = unwrap_variant(value) else {
        return;
    };
    let [Value::I32(id), Value::Dict(props), Value::Array(children)] = node.fields() else {
        return;
    };
    let prop = |key: &str| {
        props.iter().find_map(|(k, v)| match k {
            Value::Str(k) if k.as_str() == key => Some(unwrap_variant(v)),
            _ => None,
        })
    };
    let string = |key: &str| match prop(key) {
        Some(Value::Str(s)) => s.to_string(),
        _ => String::new(),
    };
    let flag = |key: &str| match prop(key) {
        Some(Value::Bool(b)) => *b,
        _ => true,
    };
    if !flag("visible") {
        return;
    }
    let state = matches!(prop("toggle-state"), Some(Value::I32(1)));
    let toggle = match string("toggle-type").as_str() {
        "checkmark" => Toggle::Check(state),
        "radio" => Toggle::Radio(state),
        _ => Toggle::None,
    };
    let submenu = string("children-display") == "submenu" || !children.is_empty();
    let kind = if string("type") == "separator" {
        MenuKind::Separator
    } else if submenu {
        MenuKind::Submenu
    } else {
        MenuKind::Item
    };
    out.push(MenuEntry {
        id: *id,
        label: strip_mnemonic(&string("label")),
        enabled: flag("enabled"),
        kind,
        toggle,
        depth,
    });
    if kind == MenuKind::Submenu {
        for child in children.iter() {
            flatten_menu(child, depth.saturating_add(1), out);
        }
    }
}

/// Drop leading, trailing and repeated separators.
fn tidy_separators(entries: Vec<MenuEntry>) -> Vec<MenuEntry> {
    let mut out: Vec<MenuEntry> = Vec::with_capacity(entries.len());
    for e in entries {
        let sep = e.kind == MenuKind::Separator;
        if sep && out.last().is_none_or(|l| l.kind == MenuKind::Separator) {
            continue;
        }
        out.push(e);
    }
    while out.last().is_some_and(|l| l.kind == MenuKind::Separator) {
        out.pop();
    }
    out
}

/// `_Open` → `Open`, `Save __As` → `Save _As`.
fn strip_mnemonic(label: &str) -> String {
    let mut out = String::with_capacity(label.len());
    let mut chars = label.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '_' {
            if chars.peek() == Some(&'_') {
                out.push('_');
                chars.next();
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use zbus::zvariant::{Array, Dict, Signature, StructureBuilder};

    #[test]
    fn parses_service_strings() {
        assert_eq!(
            parse_service("org.kde.StatusNotifierItem-12-1", ":1.5"),
            (
                "org.kde.StatusNotifierItem-12-1".into(),
                "/StatusNotifierItem".into()
            )
        );
        assert_eq!(
            parse_service("/org/ayatana/NotificationItem/steam", ":1.9"),
            (":1.9".into(), "/org/ayatana/NotificationItem/steam".into())
        );
        assert_eq!(
            parse_service(":1.9/org/ayatana/NotificationItem/x", ""),
            (":1.9".into(), "/org/ayatana/NotificationItem/x".into())
        );
    }

    #[test]
    fn converts_argb_to_rgba() {
        assert_eq!(
            argb_to_rgba(&[0xff, 1, 2, 3, 0x80, 4, 5, 6]),
            vec![1, 2, 3, 0xff, 4, 5, 6, 0x80]
        );
    }

    #[test]
    fn picks_pixmap_size() {
        let px = |w: i32| (w, w, vec![0u8; (w * w * 4) as usize]);
        let set = vec![px(16), px(64), px(48)];
        assert_eq!(best_pixmap(&set, 32).map(|p| p.0), Some(48));
        assert_eq!(best_pixmap(&[px(16), px(22)], 32).map(|p| p.0), Some(22));
        assert!(best_pixmap(&[], 32).is_none());
    }

    #[test]
    fn decodes_pixmap_values_and_skips_bad_ones() {
        let good = (2i32, 1i32, vec![0u8; 8]);
        let bad = (2i32, 2i32, vec![0u8; 3]);
        let value = Value::new(vec![good.clone(), bad]);
        assert_eq!(parse_pixmaps(&value), vec![good]);
    }

    #[test]
    fn strips_mnemonics() {
        assert_eq!(strip_mnemonic("_Quit"), "Quit");
        assert_eq!(strip_mnemonic("Save __As"), "Save _As");
    }

    fn node(
        id: i32,
        props: &[(&str, Value<'static>)],
        children: Vec<Value<'static>>,
    ) -> Value<'static> {
        let mut dict = Dict::new(&Signature::Str, &Signature::Variant);
        for (k, v) in props {
            dict.append(
                Value::from(k.to_string()),
                Value::Value(Box::new(v.clone())),
            )
            .unwrap();
        }
        let mut array = Array::new(&Signature::Variant);
        for c in children {
            array.append(Value::Value(Box::new(c))).unwrap();
        }
        Value::Structure(
            StructureBuilder::new()
                .add_field(id)
                .append_field(Value::Dict(dict))
                .append_field(Value::Array(array))
                .build()
                .unwrap(),
        )
    }

    #[test]
    fn flattens_menu_layout() {
        let sep = || node(9, &[("type", Value::from("separator"))], vec![]);
        let layout = vec![
            sep(),
            node(1, &[("label", Value::from("_Show"))], vec![]),
            node(
                2,
                &[
                    ("label", Value::from("Mode")),
                    ("children-display", Value::from("submenu")),
                ],
                vec![node(
                    3,
                    &[
                        ("label", Value::from("Fast")),
                        ("toggle-type", Value::from("radio")),
                        ("toggle-state", Value::from(1i32)),
                    ],
                    vec![],
                )],
            ),
            node(
                4,
                &[
                    ("label", Value::from("Hidden")),
                    ("visible", Value::from(false)),
                ],
                vec![],
            ),
            sep(),
            sep(),
            node(
                5,
                &[
                    ("label", Value::from("Quit")),
                    ("enabled", Value::from(false)),
                ],
                vec![],
            ),
            sep(),
        ];
        let mut out = Vec::new();
        for n in &layout {
            flatten_menu(n, 0, &mut out);
        }
        let out = tidy_separators(out);
        let summary: Vec<(i32, MenuKind, u8)> =
            out.iter().map(|e| (e.id, e.kind, e.depth)).collect();
        assert_eq!(
            summary,
            vec![
                (1, MenuKind::Item, 0),
                (2, MenuKind::Submenu, 0),
                (3, MenuKind::Item, 1),
                (9, MenuKind::Separator, 0),
                (5, MenuKind::Item, 0),
            ]
        );
        assert_eq!(out[0].label, "Show");
        assert_eq!(out[2].toggle, Toggle::Radio(true));
        assert!(!out[4].enabled);
    }
}
