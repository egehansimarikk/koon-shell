//! Quick Settings: the control centre that drops down from the panel's
//! system area (top-right, `Overlay` layer).
//!
//! Main view: user header, a 2×2 grid of toggles (Wi-Fi, Bluetooth, Do Not
//! Disturb, power profile), volume with output-device picker, brightness
//! (hidden without a backlight), the now-playing card (hidden without a
//! player), and a footer with battery and the power menu. Wi-Fi and
//! Bluetooth have detail views for picking networks and devices.
//!
//! The Bluetooth view scans for devices while it is open (BlueZ
//! `StartDiscovery`, stopped after [`SCAN_WINDOW`], on Back and when the
//! card closes; the header's Scan button starts a new round). It lists
//! "My Devices" (paired: click to connect / disconnect, battery level,
//! a ⋮ button to forget) above "Available Devices" (discovered ones with a
//! real name: click to pair, trust and connect; the device then moves up).
//!
//! The surface sizes itself to its content: every row has a fixed height
//! and [`QuickSettings::height`] adds them up the same way the view lays
//! them out.
//!
//! Motion (all [`koon_core::anim`]): the card slides in at full opacity
//! ([`anim::Entrance`]: a fading popover over moving content reads as
//! ghosting) and closes instantly, its surface and catcher going in the same
//! update as the close; its height springs to every new content height
//! (the surface grows at once and shrinks only after the card has settled,
//! so it is never resized per frame); the output list and the power menu
//! unfold with [`anim::reveal`]; switching to the Wi-Fi / Bluetooth views
//! cross-fades with a short slide; tiles cross-fade their on/off colours and
//! dip when pressed; sliders glide to new levels.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use iced::widget::{
    Space, button, column, container, mouse_area, row, scrollable, text, text_input, toggler,
};
use iced::{Alignment, Element, Length, Padding, Task, mouse};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use koon_core::anim::{self, Easing, Entrance, Tween, spring};
use koon_core::audio::{self, Sink, Volume};
use koon_core::brightness;
use koon_core::dbus::apps::Perf;
use koon_core::dbus::battery::Battery;
use koon_core::dbus::bluetooth::{self, BluetoothDevice, BluetoothState};
use koon_core::dbus::mpris::{self, MediaInfo};
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::{self, PowerProfile, PowerProfiles};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{
    self, MEDIA_CARD_HEIGHT, SEMIBOLD, SLIDER_ROW_HEIGHT, SliderLook, TILE_HEIGHT, TileLook,
    TilePart, truncate,
};

use crate::{Message, Panel, battery_look};

/// UI strings.
mod strings {
    pub const WIFI: &str = "Wi-Fi";
    pub const BLUETOOTH: &str = "Bluetooth";
    pub const DND: &str = "Do Not Disturb";
    pub const POWER_MODE: &str = "Power Mode";
    pub const ON: &str = "On";
    pub const OFF: &str = "Off";
    pub const UNAVAILABLE: &str = "Unavailable";
    pub const NOT_CONNECTED: &str = "Not connected";
    pub const NO_NETWORKS: &str = "No networks found";
    pub const NO_DEVICES: &str = "No paired devices";
    pub const MY_DEVICES: &str = "My Devices";
    pub const AVAILABLE_DEVICES: &str = "Available Devices";
    pub const SEARCHING: &str = "Searching…";
    pub const NO_NEW_DEVICES: &str = "No new devices found";
    pub const BLUETOOTH_OFF: &str = "Bluetooth is off";
    pub const CONNECTED: &str = "Connected";
    pub const PAIRED: &str = "Paired";
    pub const PAIRING: &str = "Pairing…";
    pub const DISCONNECTING: &str = "Disconnecting…";
    pub const FORGETTING: &str = "Forgetting…";
    pub const FORGET: &str = "Forget";
    pub const TAP_TO_PAIR: &str = "Click to pair";
    pub const PASSWORD: &str = "Password";
    pub const CONNECT: &str = "Connect";
    pub const CONNECTING: &str = "Connecting…";
    pub const RESCAN: &str = "Scan again";
    pub const OUTPUT: &str = "Output";
    pub const ADVANCED_AUDIO: &str = "Advanced audio settings";
    pub const EQ_ON: &str = "EQ on";
    pub const GPU: &str = "Graphics";
    pub const GPU_UNKNOWN: &str = "Unknown";
    pub const RESTART_NEEDED: &str = "Log out or reboot to apply";
    pub const CHARGING: &str = "Charging";
    pub const FAILED: &str = "Connection failed";
}

const PAD: f32 = metrics::SPACE_4;
const GAP: f32 = metrics::SPACE_3;
const HEADER_H: f32 = 40.0;
const TILE_GAP: f32 = metrics::SPACE_2;
const SECTION_PAD: f32 = metrics::SPACE_2;
const INNER_GAP: f32 = metrics::SPACE_1;
/// One-line rows: outputs, power actions, links to apps.
const ROW_H: f32 = 32.0;
const FOOTER_H: f32 = metrics::TARGET;
const POWER_PAD: f32 = metrics::SPACE_1;
const DETAIL_HEADER_H: f32 = metrics::TARGET;
/// Two-line rows: networks and devices.
const LIST_ROW_H: f32 = 44.0;
const LIST_GAP: f32 = 2.0;
const LIST_MAX_ROWS: usize = 6;
const PASSWORD_ROW_H: f32 = metrics::TARGET;
const ERROR_ROW_H: f32 = 16.0;
const DETAIL_FOOTER_H: f32 = ROW_H;
/// Inset of the text in a row.
const ROW_PAD: f32 = metrics::SPACE_3;
const ICON: f32 = 16.0;
/// Icons that annotate a row (lock, check mark, chevron).
const ICON_SM: f32 = 14.0;
const AVATAR: f32 = 36.0;
/// Minimum delay between live slider applications (spawning `wpctl`).
const LIVE_APPLY_INTERVAL: Duration = Duration::from_millis(60);
/// Horizontal slide of a view switch (Main ↔ Wi-Fi / Bluetooth).
const VIEW_SHIFT: f32 = metrics::SPACE_4;
/// Heading above each Bluetooth device group.
const BT_LABEL_H: f32 = 16.0;
/// Space between "My Devices" and "Available Devices".
const BT_GROUP_GAP: f32 = metrics::SPACE_3;
/// Tallest the Bluetooth device list gets before it scrolls.
const BT_LIST_MAX: f32 = 340.0;
/// How long one Bluetooth scan runs (discovery drains the battery).
pub const SCAN_WINDOW: Duration = Duration::from_secs(30);
/// Scan button spinner speed in turns per second.
const SCAN_SPIN: f32 = 0.9;

/// A Bluetooth operation running on a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtOp {
    Pairing,
    Connecting,
    Disconnecting,
    Forgetting,
}

impl BtOp {
    fn label(self) -> &'static str {
        match self {
            BtOp::Pairing => strings::PAIRING,
            BtOp::Connecting => strings::CONNECTING,
            BtOp::Disconnecting => strings::DISCONNECTING,
            BtOp::Forgetting => strings::FORGETTING,
        }
    }
}

/// The four quick toggles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tile {
    Wifi,
    Bluetooth,
    Dnd,
    Profile,
}

impl Tile {
    const ALL: [Tile; 4] = [Tile::Wifi, Tile::Bluetooth, Tile::Dnd, Tile::Profile];
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SliderKind {
    Volume,
    Brightness,
}

/// Things in Quick Settings that light up under the pointer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Hot {
    Tile(Tile, TilePart),
}

/// Every tween of the Quick Settings card (it opens with a short opaque
/// slide and closes instantly).
#[derive(Debug)]
struct QsAnim {
    /// Opening slide out of the panel (no fade).
    enter: Entrance,
    /// Card height in pixels, springing to [`QuickSettings::height`].
    card: Tween,
    /// Unfolding of the output-device list and of the power menu (0..1).
    sinks: Tween,
    power: Tween,
    /// Fade-in of the current view after a switch, and the slide direction
    /// (+1 into a detail view, -1 back).
    view: Tween,
    view_dir: f32,
    /// On/off colour of each tile, indexed like [`Tile::ALL`].
    tiles: [Tween; 4],
    /// Drawn slider positions (0..100).
    volume: Tween,
    brightness: Tween,
    hover: HashMap<Hot, Tween>,
}

impl Default for QsAnim {
    fn default() -> Self {
        let state = || Tween::new(0.0, anim::QUICK, Easing::Smooth);
        Self {
            enter: Entrance::new(),
            card: Tween::spring(0.0, spring::SMOOTH),
            sinks: Tween::spring(0.0, spring::SMOOTH),
            power: Tween::spring(0.0, spring::SMOOTH),
            view: Tween::new(1.0, anim::FAST, Easing::Smooth),
            view_dir: 1.0,
            tiles: [state(), state(), state(), state()],
            volume: Tween::spring(0.0, spring::FOLLOW),
            brightness: Tween::spring(0.0, spring::FOLLOW),
            hover: HashMap::new(),
        }
    }
}

impl QsAnim {
    fn all_mut(&mut self) -> impl Iterator<Item = &mut Tween> {
        [
            &mut self.card,
            &mut self.sinks,
            &mut self.power,
            &mut self.view,
            &mut self.volume,
            &mut self.brightness,
        ]
        .into_iter()
        .chain(self.tiles.iter_mut())
        .chain(self.hover.values_mut())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Main,
    Wifi,
    Bluetooth,
}

/// Everything Quick Settings shows, fetched in one go.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    wifi_enabled: Option<bool>,
    has_wifi: bool,
    bluetooth: BluetoothState,
    profiles: Option<PowerProfiles>,
    sinks: Vec<Sink>,
    /// Sample rate of the default output, in Hz.
    sample_rate: Option<u32>,
    volume: Option<Volume>,
    brightness: Option<u8>,
    media: Option<MediaInfo>,
    center: Option<CenterState>,
    /// Whether `koon-audio` / `koon-perf` are installed.
    audio_app: bool,
    perf_app: bool,
}

pub async fn fetch() -> Snapshot {
    let (
        wifi_enabled,
        has_wifi,
        bluetooth,
        profiles,
        sinks,
        sample_rate,
        volume,
        brightness,
        media,
    ) = futures::join!(
        network::wifi_enabled(),
        network::has_wifi_device(),
        bluetooth::state(),
        power_profiles::state(),
        audio::sinks(),
        audio::default_sample_rate(),
        audio::get(),
        brightness::get(),
        mpris::current(),
    );
    Snapshot {
        wifi_enabled,
        has_wifi,
        bluetooth,
        profiles,
        sinks,
        sample_rate,
        volume,
        brightness,
        media,
        // Fed by the panel's live notification-centre stream.
        center: None,
        audio_app: koon_core::launch::find_in_path("koon-audio").is_some(),
        perf_app: koon_core::launch::find_in_path("koon-perf").is_some(),
    }
}

#[derive(Debug, Default)]
pub struct QuickSettings {
    anim: QsAnim,
    view: View,
    data: Snapshot,
    /// Fed by the panel's live koon-apps streams.
    perf: Option<Perf>,
    eq: bool,
    user: Option<UserAccount>,
    sinks_open: bool,
    power_open: bool,
    /// Slider positions while dragging (applied live, throttled).
    volume_drag: Option<u8>,
    brightness_drag: Option<u8>,
    access_points: Vec<AccessPoint>,
    /// SSID waiting for a password.
    selected: Option<String>,
    password: String,
    connecting: bool,
    wifi_error: Option<String>,
    /// Operations in flight, by device path.
    bt_ops: HashMap<String, BtOp>,
    /// Paired device whose Forget action is shown.
    bt_menu: Option<String>,
    bt_error: Option<String>,
    /// While we keep BlueZ discovery running: when it started.
    scan_started: Option<Instant>,
    /// Scan button spinner angle (radians).
    scan_angle: f32,
}

impl QuickSettings {
    /// Take a periodic snapshot. A volume, brightness or output-device
    /// query that fails once (`wpctl` busy, a sysfs read racing a change)
    /// keeps the last known value: otherwise its section would vanish and
    /// come back on the next refresh, and the card would collapse and
    /// re-grow under the pointer.
    fn apply_snapshot(&mut self, mut snapshot: Snapshot) {
        let old = &self.data;
        if snapshot.volume.is_none() {
            snapshot.volume = old.volume;
        }
        if snapshot.brightness.is_none() {
            snapshot.brightness = old.brightness;
        }
        if snapshot.sinks.is_empty() && snapshot.volume.is_some() {
            snapshot.sinks = old.sinks.clone();
        }
        if snapshot.sample_rate.is_none() {
            snapshot.sample_rate = old.sample_rate;
        }
        self.data = snapshot;
    }

    fn needs_password(&self) -> bool {
        self.selected.is_some()
    }

    /// Forget a half-typed password and connection errors.
    fn reset_transient(&mut self) {
        self.selected = None;
        self.password.clear();
        self.wifi_error = None;
        self.bt_menu = None;
        self.bt_error = None;
    }

    /// A Bluetooth scan we started is running.
    fn scanning(&self) -> bool {
        self.scan_started.is_some()
    }

    /// On/off state of each tile, indexed like [`Tile::ALL`].
    fn tile_states(&self) -> [bool; 4] {
        let d = &self.data;
        [
            d.has_wifi && d.wifi_enabled.unwrap_or(false),
            d.bluetooth.powered,
            d.center.is_some_and(|c| c.dnd),
            d.profiles
                .as_ref()
                .is_some_and(|p| p.active != PowerProfile::Balanced),
        ]
    }

    pub(crate) fn perf(&self) -> Option<&Perf> {
        self.perf.as_ref()
    }

    pub(crate) fn set_perf(&mut self, perf: Option<Perf>) {
        self.perf = perf;
    }

    /// The koon-audio equalizer is active.
    pub(crate) fn eq(&self) -> bool {
        self.eq
    }

    pub(crate) fn set_eq(&mut self, eq: bool) {
        self.eq = eq;
    }

    /// The graphics row shows while koon-perf runs and can be opened.
    fn gpu_row_shown(&self) -> bool {
        self.perf.is_some() && self.data.perf_app
    }

    pub(crate) fn volume_drag_idle(&self) -> bool {
        self.volume_drag.is_none()
    }

    pub(crate) fn set_volume(&mut self, volume: Option<Volume>) {
        if volume.is_some() {
            self.data.volume = volume;
        }
    }

    /// Follow a brightness key.
    pub(crate) fn set_brightness(&mut self, level: u8) {
        if self.data.brightness.is_some() && self.brightness_drag.is_none() {
            self.data.brightness = Some(level);
        }
    }

    fn volume_level(&self) -> Option<u8> {
        let vol = self.data.volume?;
        Some(self.volume_drag.unwrap_or(vol.percent).min(100))
    }

    fn brightness_level(&self) -> Option<u8> {
        let level = self.data.brightness?;
        Some(self.brightness_drag.unwrap_or(level).min(100))
    }

    /// Point every tween at the current state (no-ops when unchanged).
    fn set_targets(&mut self) {
        let tiles = self.tile_states();
        let (sinks, power) = (self.sinks_open, self.power_open);
        let (volume, brightness) = (self.volume_level(), self.brightness_level());
        let height = self.height() as f32;
        let a = &mut self.anim;
        for (tween, on) in a.tiles.iter_mut().zip(tiles) {
            tween.set(if on { 1.0 } else { 0.0 });
        }
        a.sinks.set(if sinks { 1.0 } else { 0.0 });
        a.power.set(if power { 1.0 } else { 0.0 });
        if let Some(v) = volume {
            a.volume.set(f32::from(v));
        }
        if let Some(b) = brightness {
            a.brightness.set(f32::from(b));
        }
        a.card.set(height);
    }

    /// Jump every tween to the current state (opening shows the card as it
    /// is, without replaying old transitions).
    fn snap_anims(&mut self) {
        self.set_targets();
        self.anim.hover.clear();
        for t in self.anim.all_mut() {
            let target = t.target();
            t.snap(target);
        }
    }

    pub fn is_animating(&self) -> bool {
        let a = &self.anim;
        a.enter.is_animating()
            || a.card.is_animating()
            || a.sinks.is_animating()
            || a.power.is_animating()
            || a.view.is_animating()
            || a.volume.is_animating()
            || a.brightness.is_animating()
            || a.tiles.iter().any(Tween::is_animating)
            || a.hover.values().any(Tween::is_animating)
            || (self.scanning() && self.view == View::Bluetooth)
    }

    pub fn tick(&mut self, now: Instant) {
        self.anim.enter.tick(now);
        for t in self.anim.all_mut() {
            t.tick(now);
        }
        if let Some(start) = self.scan_started {
            let t = now.saturating_duration_since(start).as_secs_f32();
            self.scan_angle = (t * SCAN_SPIN).fract() * std::f32::consts::TAU;
        }
    }

    /// Show `view`, cross-fading from the previous one.
    fn switch_view(&mut self, view: View) {
        if self.view == view {
            return;
        }
        self.anim.view_dir = if view == View::Main { -1.0 } else { 1.0 };
        self.anim.view.restart(0.0, 1.0);
        // Leave/enter events of the old view's widgets never arrive.
        self.anim.hover.clear();
        self.view = view;
    }

    fn hover(&self, hot: Hot) -> f32 {
        self.anim.hover.get(&hot).map_or(0.0, Tween::value)
    }

    fn set_hover(&mut self, hot: Hot, inside: bool) {
        self.anim
            .hover
            .entry(hot)
            .or_insert_with(|| Tween::new(0.0, anim::QUICK, Easing::Smooth))
            .set(if inside { 1.0 } else { 0.0 });
    }

    /// Surface height for the current content.
    pub fn height(&self) -> u32 {
        let rows: Vec<f32> = match self.view {
            View::Main => {
                let mut rows = vec![HEADER_H, TILE_HEIGHT * 2.0 + TILE_GAP];
                if self.gpu_row_shown() {
                    rows.push(ROW_H);
                }
                if self.data.volume.is_some() {
                    let mut audio = SECTION_PAD * 2.0 + SLIDER_ROW_HEIGHT;
                    if !self.data.sinks.is_empty() {
                        audio += INNER_GAP + ROW_H;
                        if self.sinks_open {
                            audio += self.data.sinks.len() as f32 * (INNER_GAP + ROW_H);
                        }
                    }
                    if self.data.audio_app {
                        audio += INNER_GAP + ROW_H;
                    }
                    rows.push(audio);
                }
                if self.data.brightness.is_some() {
                    rows.push(SECTION_PAD * 2.0 + SLIDER_ROW_HEIGHT);
                }
                if self.data.media.is_some() {
                    rows.push(MEDIA_CARD_HEIGHT);
                }
                rows.push(FOOTER_H);
                if self.power_open {
                    let n = SessionAction::ALL.len() as f32;
                    rows.push(POWER_PAD * 2.0 + n * ROW_H);
                }
                rows
            }
            View::Wifi => {
                let mut rows = vec![DETAIL_HEADER_H, list_height(self.access_points.len())];
                if self.needs_password() {
                    rows.push(PASSWORD_ROW_H);
                }
                if self.wifi_error.is_some() {
                    rows.push(ERROR_ROW_H);
                }
                rows.push(DETAIL_FOOTER_H);
                rows
            }
            View::Bluetooth => {
                let mut rows = vec![DETAIL_HEADER_H, self.bt_list_height()];
                if self.bt_error.is_some() {
                    rows.push(ERROR_ROW_H);
                }
                rows
            }
        };
        let content: f32 = rows.iter().sum::<f32>() + GAP * (rows.len() as f32 - 1.0);
        (content + PAD * 2.0).ceil() as u32
    }
}

fn list_height(items: usize) -> f32 {
    rows_height(items.clamp(1, LIST_MAX_ROWS))
}

/// `n` list rows (at least one: the empty-state line) and their gaps.
fn rows_height(n: usize) -> f32 {
    let n = n.max(1) as f32;
    n * LIST_ROW_H + (n - 1.0) * LIST_GAP
}

impl QuickSettings {
    /// Both Bluetooth groups as laid out (heading, gap, rows), unclipped.
    fn bt_content_height(&self) -> f32 {
        let bt = &self.data.bluetooth;
        let group = |n: usize| BT_LABEL_H + LIST_GAP + rows_height(n);
        group(bt.devices.len()) + BT_GROUP_GAP + group(bt.available.len())
    }

    /// The scrollable device list: its content, up to [`BT_LIST_MAX`].
    fn bt_list_height(&self) -> f32 {
        self.bt_content_height().min(BT_LIST_MAX)
    }
}

/// Symbolic icon for BlueZ's `Icon` hint.
fn device_icon(icon: &str) -> &'static [u8] {
    match icon {
        "audio-headset" => symbolic::HEADSET,
        i if i.starts_with("audio") => symbolic::HEADPHONES,
        i if i.starts_with("input-mouse") || i.starts_with("input-tablet") => symbolic::MOUSE,
        i if i.starts_with("input-keyboard") => symbolic::KEYBOARD,
        i if i.starts_with("input-gaming") => symbolic::GAMEPAD,
        i if i.starts_with("phone") => symbolic::PHONE,
        _ => symbolic::BLUETOOTH,
    }
}

/// The content of a button with a fixed height, centred in it.
fn centered<'a>(content: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(content).center_y(Length::Fill).into()
}

/// A round icon button of the header or footer.
fn round_button<'a>(
    icon: &'static [u8],
    color: iced::Color,
    on_press: Message,
) -> Element<'a, Message> {
    button(container(icons::symbolic(icon, ICON, color)).center(Length::Fill))
        .width(Length::Fixed(metrics::TARGET))
        .height(Length::Fixed(metrics::TARGET))
        .padding(0)
        .style(theme::round_button)
        .on_press(on_press)
        .into()
}

/// A full-width row that starts `program`; `line` gets a chevron.
fn launch_row<'a>(
    line: iced::widget::Row<'a, Message>,
    program: &'static str,
) -> Element<'a, Message> {
    let chevron = icons::symbolic(symbolic::CHEVRON_RIGHT, ICON_SM, palette::TEXT_SECONDARY);
    button(centered(line.push(chevron)))
        .width(Length::Fill)
        .height(Length::Fixed(ROW_H))
        .padding([0.0, ROW_PAD])
        .style(theme::ghost_button)
        .on_press(Message::Launch(program))
        .into()
}

/// GPU mode from koon-perf. `org.koon.Perf` has no setters, so switching
/// happens in the app the row opens.
fn gpu_row(perf: &Perf) -> Element<'_, Message> {
    let mode = perf.gpu.as_deref().unwrap_or(strings::GPU_UNKNOWN);
    let (note, color) = if perf.action_required {
        (strings::RESTART_NEEDED, palette::WARNING)
    } else {
        ("", palette::TEXT_SECONDARY)
    };
    let line = row![
        icons::symbolic(symbolic::DISPLAY, ICON_SM, color),
        text(strings::GPU)
            .size(metrics::FONT_SM)
            .style(theme::text_color(palette::TEXT_SECONDARY)),
        text(mode).size(metrics::FONT_SM),
        text(note)
            .size(metrics::FONT_XS)
            .style(theme::text_color(color))
            .width(Length::Fill)
            .align_x(Alignment::End),
    ]
    .spacing(metrics::SPACE_2)
    .align_y(Alignment::Center);
    launch_row(line, "koon-perf")
}

impl QuickSettings {
    /// Live notification-centre state (Do Not Disturb tile).
    pub(crate) fn set_center(&mut self, center: Option<CenterState>) {
        self.data.center = center;
    }
}

impl Panel {
    pub(crate) fn toggle_quick_settings(&mut self) -> Task<Message> {
        if self.qs_surface.is_some() {
            self.close_quick_settings()
        } else {
            self.open_quick_settings()
        }
    }

    fn open_quick_settings(&mut self) -> Task<Message> {
        self.qs.view = View::Main;
        self.qs.anim.view.snap(1.0);
        self.qs.sinks_open = false;
        self.qs.power_open = false;
        self.qs.reset_transient();
        if self.qs.user.is_none() {
            self.qs.user = users::current_user();
        }
        self.qs.data.volume = self.status.volume;
        self.qs.data.center = self.center;
        self.qs.snap_anims();
        let height = self.qs.height();

        // Only one popover at a time; with Quick Settings not yet open,
        // closing the tray menu also drops the old catcher.
        let close_tray = self.close_tray_menu();
        let catcher = iced::window::Id::unique();
        self.catcher = Some(catcher);
        let catcher_task = Task::done(Message::NewLayerShell {
            settings: crate::catcher_settings(),
            id: catcher,
        });
        self.qs_height = height;
        self.qs.anim.enter.start();
        let qs = iced::window::Id::unique();
        self.qs_surface = Some(qs);
        Task::batch([
            close_tray,
            catcher_task,
            Task::done(Message::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((metrics::POPOVER_WIDTH, self.qs_height)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Right,
                    exclusive_zone: None,
                    margin: Some((metrics::POPOVER_MARGIN, metrics::POPOVER_MARGIN, 0, 0)),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    namespace: Some("koon-quick-settings".into()),
                    ..Default::default()
                },
                id: qs,
            }),
            Task::done(Message::QsRefresh),
        ])
    }

    /// Close at once: the surface and the catcher are removed in this
    /// update, not at the end of an animation driven by frame callbacks, so
    /// no invisible surface outlives the popover and keeps eating input.
    pub(crate) fn close_quick_settings(&mut self) -> Task<Message> {
        let Some(id) = self.qs_surface.take() else {
            return Task::none();
        };
        self.qs.reset_transient();
        let mut tasks = vec![self.stop_bluetooth_scan(), self.remove_surface(id)];
        // A tray menu can't be open with Quick Settings, but keep the
        // shared catcher if it is.
        if self.tray_surface.is_none()
            && let Some(catcher) = self.catcher.take()
        {
            tasks.push(self.remove_surface(catcher));
        }
        Task::batch(tasks)
    }

    /// Advance the card's tweens.
    pub(crate) fn quick_settings_frame(&mut self, now: Instant) -> Task<Message> {
        self.qs.tick(now);
        if self
            .qs
            .scan_started
            .is_some_and(|start| now.saturating_duration_since(start) >= SCAN_WINDOW)
        {
            return self.stop_bluetooth_scan();
        }
        Task::none()
    }

    /// Retarget the tweens after any change and size the surface: it grows
    /// at once (the card springs open inside it) and shrinks only after the
    /// card has settled, so it is never resized every frame.
    pub(crate) fn sync_quick_settings(&mut self) -> Task<Message> {
        let Some(id) = self.qs_surface else {
            return Task::none();
        };
        self.qs.set_targets();
        let height = self.qs.height();
        let grow = height > self.qs_height;
        let shrink = height < self.qs_height && !self.qs.anim.card.is_animating();
        if !(grow || shrink) {
            return Task::none();
        }
        self.qs_height = height;
        Task::done(Message::SizeChange {
            id,
            size: (metrics::POPOVER_WIDTH, height),
        })
    }

    /// Opacity of the card's content (the view cross-fade), for images
    /// that can't follow their group.
    fn qs_opacity(&self) -> f32 {
        self.qs.anim.view.value().clamp(0.0, 1.0)
    }

    /// Start (or restart) a [`SCAN_WINDOW`] of Bluetooth discovery.
    fn start_bluetooth_scan(&mut self) -> Task<Message> {
        let bt = &self.qs.data.bluetooth;
        let Some(adapter) = bt.adapter.clone().filter(|_| bt.powered) else {
            return Task::none();
        };
        self.qs.scan_started = Some(Instant::now());
        Task::perform(
            async move { bluetooth::start_discovery(&adapter).await },
            Message::BluetoothScanStarted,
        )
    }

    /// Stop the discovery we started, if any.
    pub(crate) fn stop_bluetooth_scan(&mut self) -> Task<Message> {
        if self.qs.scan_started.take().is_none() {
            return Task::none();
        }
        match self.qs.data.bluetooth.adapter.clone() {
            Some(adapter) => Task::perform(
                async move { bluetooth::stop_discovery(&adapter).await },
                Message::Done,
            ),
            None => Task::none(),
        }
    }

    fn live_apply_due(&mut self) -> bool {
        if self.last_live_apply.elapsed() >= LIVE_APPLY_INTERVAL {
            self.last_live_apply = Instant::now();
            true
        } else {
            false
        }
    }

    pub(crate) fn update_quick_settings(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::ToggleQuickSettings => self.toggle_quick_settings(),
            Message::CloseQuickSettings => self.close_quick_settings(),
            Message::QsRefresh => {
                if self.qs_surface.is_none() {
                    return Task::none();
                }
                let mut tasks = vec![Task::perform(fetch(), |s| Message::QsSnapshot(Box::new(s)))];
                match self.qs.view {
                    View::Wifi if !self.qs.connecting => {
                        tasks.push(Task::perform(network::access_points(), Message::WifiList));
                    }
                    _ => {}
                }
                Task::batch(tasks)
            }
            Message::QsSnapshot(snapshot) => {
                self.qs.apply_snapshot(*snapshot);
                self.qs.data.center = self.center;
                self.status.volume = self.qs.data.volume;
                Task::none()
            }
            Message::QsBack => {
                self.qs.switch_view(View::Main);
                self.qs.reset_transient();
                self.stop_bluetooth_scan()
            }
            Message::QsHover(hot, inside) => {
                self.qs.set_hover(hot, inside);
                Task::none()
            }
            Message::QsScroll(kind, delta) => self.scroll_slider(kind, delta),
            Message::VolumeDrag(v) => {
                self.qs.volume_drag = Some(v);
                if self.live_apply_due() {
                    Task::perform(audio::set_volume(v), |()| Message::Finished)
                } else {
                    Task::none()
                }
            }
            Message::VolumeRelease => match self.qs.volume_drag.take() {
                Some(v) => {
                    if let Some(vol) = &mut self.qs.data.volume {
                        vol.percent = v;
                    }
                    Task::perform(audio::set_volume(v), |()| Message::Finished)
                }
                None => Task::none(),
            },
            Message::ToggleMute => Task::perform(audio::toggle_mute(), |_| Message::Done(Ok(()))),
            Message::ToggleSinks => {
                self.qs.sinks_open = !self.qs.sinks_open;
                Task::none()
            }
            Message::SelectSink(key) => {
                self.qs.sinks_open = false;
                Task::perform(
                    async move { audio::set_default_sink(&key).await },
                    Message::Done,
                )
            }
            Message::BrightnessDrag(v) => {
                self.qs.brightness_drag = Some(v);
                if self.live_apply_due() {
                    Task::perform(brightness::set(v), |r| {
                        if let Err(e) = r {
                            log::warn!("brightness: {e}");
                        }
                        Message::Finished
                    })
                } else {
                    Task::none()
                }
            }
            Message::BrightnessRelease => match self.qs.brightness_drag.take() {
                Some(v) => {
                    self.qs.data.brightness = Some(v.max(1));
                    Task::perform(brightness::set(v), Message::Done)
                }
                None => Task::none(),
            },
            Message::WifiToggle => {
                let enabled = !self.qs.data.wifi_enabled.unwrap_or(false);
                self.qs.data.wifi_enabled = Some(enabled);
                Task::perform(network::set_wifi_enabled(enabled), Message::Done)
            }
            Message::WifiOpen => {
                self.qs.switch_view(View::Wifi);
                self.qs.wifi_error = None;
                Task::batch([
                    Task::perform(network::request_scan(), |_| Message::QsRefresh),
                    Task::perform(network::access_points(), Message::WifiList),
                ])
            }
            Message::WifiList(list) => {
                self.qs.access_points = list;
                Task::none()
            }
            Message::WifiPick(ssid) => {
                let Some(ap) = self
                    .qs
                    .access_points
                    .iter()
                    .find(|a| a.ssid == ssid)
                    .cloned()
                else {
                    return Task::none();
                };
                if ap.active {
                    return Task::none();
                }
                self.qs.wifi_error = None;
                if ap.secured && !ap.known {
                    self.qs.selected = Some(ssid);
                    self.qs.password.clear();
                    Task::none()
                } else {
                    self.qs.selected = None;
                    self.qs.connecting = true;
                    Task::perform(
                        async move { network::connect(&ap, None).await },
                        Message::WifiResult,
                    )
                }
            }
            Message::WifiPassword(p) => {
                self.qs.password = p;
                Task::none()
            }
            Message::WifiConnect => {
                let Some(ap) = self
                    .qs
                    .selected
                    .as_ref()
                    .and_then(|s| self.qs.access_points.iter().find(|a| &a.ssid == s))
                    .cloned()
                else {
                    return Task::none();
                };
                let password = std::mem::take(&mut self.qs.password);
                self.qs.connecting = true;
                Task::perform(
                    async move { network::connect(&ap, Some(&password)).await },
                    Message::WifiResult,
                )
            }
            Message::WifiResult(result) => {
                self.qs.connecting = false;
                match result {
                    Ok(()) => {
                        self.qs.selected = None;
                        self.qs.wifi_error = None;
                    }
                    Err(err) => {
                        log::warn!("Wi-Fi connection failed: {err}");
                        self.qs.wifi_error = Some(short_error(&err));
                    }
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothToggle => match self.qs.data.bluetooth.adapter.clone() {
                Some(adapter) => {
                    let powered = !self.qs.data.bluetooth.powered;
                    self.qs.data.bluetooth.powered = powered;
                    self.qs.bt_error = None;
                    // Powering off ends discovery in BlueZ by itself.
                    self.qs.scan_started = None;
                    let scan = powered && self.qs.view == View::Bluetooth;
                    if scan {
                        self.qs.scan_started = Some(Instant::now());
                    }
                    Task::perform(
                        async move {
                            bluetooth::set_powered(&adapter, powered).await?;
                            if scan {
                                bluetooth::start_discovery(&adapter).await?;
                            }
                            Ok(())
                        },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::BluetoothOpen => {
                self.qs.switch_view(View::Bluetooth);
                self.qs.bt_error = None;
                self.qs.bt_menu = None;
                Task::batch([
                    self.start_bluetooth_scan(),
                    Task::perform(bluetooth::state(), Message::BluetoothState),
                ])
            }
            Message::BluetoothState(state) => {
                self.qs.data.bluetooth = state;
                Task::none()
            }
            Message::BluetoothScan => {
                self.qs.bt_error = None;
                self.start_bluetooth_scan()
            }
            Message::BluetoothScanStarted(result) => {
                if let Err(err) = result {
                    log::warn!("Bluetooth discovery: {err}");
                    self.qs.scan_started = None;
                    self.qs.bt_error = Some(short_error(&err));
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothDevice(path, connected) => {
                if self.qs.bt_ops.contains_key(&path) {
                    return Task::none();
                }
                self.qs.bt_error = None;
                self.qs.bt_menu = None;
                let op = if connected {
                    BtOp::Disconnecting
                } else {
                    BtOp::Connecting
                };
                self.qs.bt_ops.insert(path.clone(), op);
                Task::perform(
                    async move {
                        let result = if connected {
                            bluetooth::disconnect(&path).await
                        } else {
                            bluetooth::connect(&path).await
                        };
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothOpResult(path, result),
                )
            }
            Message::BluetoothPair(path) => {
                if self.qs.bt_ops.contains_key(&path) {
                    return Task::none();
                }
                self.qs.bt_error = None;
                self.qs.bt_ops.insert(path.clone(), BtOp::Pairing);
                Task::perform(
                    async move {
                        let result = bluetooth::pair(&path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothPaired(path, result),
                )
            }
            Message::BluetoothPaired(path, result) => match result {
                Ok(()) => {
                    // Move it up to My Devices right away; the next
                    // snapshot confirms it.
                    let bt = &mut self.qs.data.bluetooth;
                    if let Some(i) = bt.available.iter().position(|d| d.path == path) {
                        let mut dev = bt.available.remove(i);
                        dev.paired = true;
                        bt.devices.push(dev);
                    }
                    self.qs.bt_ops.insert(path.clone(), BtOp::Connecting);
                    Task::perform(
                        async move {
                            let result = bluetooth::trust_and_connect(&path).await;
                            (path, result)
                        },
                        |(path, result)| Message::BluetoothOpResult(path, result),
                    )
                }
                Err(err) => Task::done(Message::BluetoothOpResult(path, Err(err))),
            },
            Message::BluetoothOpResult(path, result) => {
                self.qs.bt_ops.remove(&path);
                if let Err(err) = result {
                    log::warn!("Bluetooth {path}: {err}");
                    self.qs.bt_error = Some(short_error(&err));
                }
                Task::done(Message::QsRefresh)
            }
            Message::BluetoothMenu(path) => {
                self.qs.bt_menu = path;
                Task::none()
            }
            Message::BluetoothForget(path) => {
                let Some(adapter) = self.qs.data.bluetooth.adapter.clone() else {
                    return Task::none();
                };
                self.qs.bt_menu = None;
                self.qs.bt_error = None;
                self.qs.bt_ops.insert(path.clone(), BtOp::Forgetting);
                Task::perform(
                    async move {
                        let result = bluetooth::remove_device(&adapter, &path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BluetoothOpResult(path, result),
                )
            }
            Message::OpenSettings => {
                // koon-settings is single-instance: a second start raises
                // the open window instead.
                if let Err(err) = koon_core::launch::spawn_shell("koon-settings", None) {
                    log::error!("cannot start koon-settings: {err}");
                }
                self.close_quick_settings()
            }
            Message::DndToggle => match self.qs.data.center {
                Some(mut center) => {
                    // Optimistic; `DoNotDisturbChanged` confirms it.
                    center.dnd = !center.dnd;
                    self.qs.data.center = Some(center);
                    self.center = Some(center);
                    Task::perform(notify_center::set_dnd(center.dnd), Message::Done)
                }
                None => Task::none(),
            },
            Message::ProfileCycle => match &self.qs.data.profiles {
                Some(p) => {
                    let next = p.active.next(&p.available);
                    if let Some(p) = &mut self.qs.data.profiles {
                        p.active = next;
                    }
                    Task::perform(power_profiles::set(next), Message::Done)
                }
                None => Task::none(),
            },
            Message::Media(cmd) => match &self.qs.data.media {
                Some(info) => {
                    let player = info.player.clone();
                    Task::perform(
                        async move { mpris::command(&player, cmd).await },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::TogglePowerMenu => {
                self.qs.power_open = !self.qs.power_open;
                Task::none()
            }
            Message::Session(action) => {
                let lock = self.config.lock_command.clone();
                Task::batch([
                    self.close_quick_settings(),
                    Task::perform(
                        async move { session::perform(action, &lock).await },
                        Message::Done,
                    ),
                ])
            }
            _ => Task::none(),
        }
    }

    /// Mouse wheel over a Quick Settings slider: one OSD step per notch.
    fn scroll_slider(&mut self, kind: SliderKind, delta: mouse::ScrollDelta) -> Task<Message> {
        let y = match delta {
            mouse::ScrollDelta::Lines { y, .. } | mouse::ScrollDelta::Pixels { y, .. } => y,
        };
        if y == 0.0 {
            return Task::none();
        }
        let step = i16::from(self.config.osd.step.clamp(1, 50));
        let step = if y > 0.0 { step } else { -step };
        let nudge = |level: u8, min: i16| (i16::from(level) + step).clamp(min, 100) as u8;
        match kind {
            SliderKind::Volume => {
                let Some(level) = self.qs.volume_level() else {
                    return Task::none();
                };
                let v = nudge(level, 0);
                if let Some(vol) = &mut self.qs.data.volume {
                    vol.percent = v;
                }
                if let Some(vol) = &mut self.status.volume {
                    vol.percent = v;
                }
                Task::perform(audio::set_volume(v), |()| Message::Finished)
            }
            SliderKind::Brightness => {
                let Some(level) = self.qs.brightness_level() else {
                    return Task::none();
                };
                let v = nudge(level, 1);
                self.qs.data.brightness = Some(v);
                Task::perform(brightness::set(v), Message::Done)
            }
        }
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    pub(crate) fn quick_settings_view(&self) -> Element<'_, Message> {
        let a = &self.qs.anim;
        let content = match self.qs.view {
            View::Main => self.qs_main(),
            View::Wifi => self.qs_wifi(),
            View::Bluetooth => self.qs_bluetooth(),
        };
        // A view switch fades the new view in with a short slide.
        let shown = a.view.value().clamp(0.0, 1.0);
        let content = anim::transform(anim::opacity(content, shown))
            .translate(a.view_dir * (1.0 - shown) * VIEW_SHIFT, 0.0);
        // The content keeps its final layout; the card's height springs
        // and reveals (or hides) its bottom part.
        let card_h = a.card.value().max(PAD * 2.0);
        let card = widgets::popover_card(anim::clip_height(content, card_h - PAD * 2.0))
            .padding(PAD)
            .width(Length::Fill)
            .height(Length::Fixed(card_h))
            .clip(true);
        // Slides down out of the panel, scaling from its top-right corner;
        // drawn at full opacity throughout (no ghosting).
        a.enter.view(card, (1.0, 0.0), -8.0)
    }

    fn slider_look(&self, kind: SliderKind, percent: u8, dimmed: bool) -> SliderLook {
        let value = match kind {
            SliderKind::Volume => &self.qs.anim.volume,
            SliderKind::Brightness => &self.qs.anim.brightness,
        };
        SliderLook {
            value: value.value(),
            percent,
            dimmed,
        }
    }

    fn qs_main(&self) -> Element<'_, Message> {
        let d = &self.qs.data;
        let mut col = column![self.qs_header(), self.qs_tiles()].spacing(GAP);
        if self.qs.gpu_row_shown()
            && let Some(perf) = &self.qs.perf
        {
            col = col.push(gpu_row(perf));
        }

        if let (Some(vol), Some(level)) = (d.volume, self.qs.volume_level()) {
            let icon = if vol.muted {
                symbolic::VOLUME_MUTED
            } else {
                symbolic::VOLUME
            };
            let mut audio = column![widgets::slider_row(
                icon,
                self.slider_look(SliderKind::Volume, level, vol.muted),
                Some(Message::ToggleMute),
                Message::VolumeDrag,
                Message::VolumeRelease,
            )]
            .spacing(INNER_GAP);
            if !d.sinks.is_empty() {
                audio = audio.push(self.sink_picker());
            }
            if d.audio_app {
                audio = audio.push(self.advanced_audio_row());
            }
            col = col.push(
                mouse_area(
                    widgets::section(audio)
                        .padding(SECTION_PAD)
                        .width(Length::Fill),
                )
                .on_scroll(|delta| Message::QsScroll(SliderKind::Volume, delta)),
            );
        }

        if let Some(level) = self.qs.brightness_level() {
            col = col.push(
                mouse_area(
                    widgets::section(widgets::slider_row(
                        symbolic::SUN,
                        self.slider_look(SliderKind::Brightness, level, false),
                        None,
                        Message::BrightnessDrag,
                        Message::BrightnessRelease,
                    ))
                    .padding(SECTION_PAD)
                    .width(Length::Fill),
                )
                .on_scroll(|delta| Message::QsScroll(SliderKind::Brightness, delta)),
            );
        }

        if let Some(media) = &d.media {
            col = col.push(widgets::media_card_faded(
                media,
                Message::Media,
                self.qs_opacity(),
            ));
        }

        // The power menu unfolds under the footer; the gap above it is part
        // of what unfolds, so a folded menu takes no space at all.
        let power = anim::reveal(
            container(self.power_menu()).padding(Padding {
                top: GAP,
                ..Padding::ZERO
            }),
            self.qs.anim.power.value(),
        );
        col.push(column![self.qs_footer(), power]).into()
    }

    fn qs_header(&self) -> Element<'_, Message> {
        let opacity = self.qs_opacity();
        let (name, avatar) = match &self.qs.user {
            Some(u) => (
                u.real_name.clone(),
                widgets::avatar_faded(u.avatar.as_deref(), u.initial(), AVATAR, opacity),
            ),
            None => (String::new(), widgets::avatar(None, '?', AVATAR)),
        };
        let date = self
            .now
            .format_localized("%A, %e %B", self.locale)
            .to_string();
        let settings = round_button(symbolic::GEAR, palette::TEXT, Message::OpenSettings);
        row![
            avatar,
            column![
                text(truncate(&name, 26))
                    .size(metrics::FONT_LG)
                    .font(SEMIBOLD),
                text(date)
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::TEXT_SECONDARY)),
            ]
            .spacing(1),
            Space::new().width(Length::Fill),
            settings,
        ]
        .spacing(metrics::SPACE_3)
        .height(Length::Fixed(HEADER_H))
        .align_y(Alignment::Center)
        .into()
    }

    fn tile_look(&self, tile: Tile) -> TileLook {
        let i = Tile::ALL.iter().position(|t| *t == tile).unwrap_or(0);
        TileLook {
            active: self.qs.anim.tiles[i].value(),
            hover: self.qs.hover(Hot::Tile(tile, TilePart::Main)),
            more_hover: self.qs.hover(Hot::Tile(tile, TilePart::More)),
        }
    }

    fn qs_tiles(&self) -> Element<'_, Message> {
        let d = &self.qs.data;
        let hover =
            |tile: Tile| move |part, inside| Message::QsHover(Hot::Tile(tile, part), inside);

        let wifi_on = d.wifi_enabled.unwrap_or(false);
        let wifi_status = if !d.has_wifi {
            strings::UNAVAILABLE.to_string()
        } else if !wifi_on {
            strings::OFF.to_string()
        } else {
            match &self.status.network {
                Some(NetworkStatus::Wifi { ssid, .. }) => ssid.clone(),
                _ => strings::NOT_CONNECTED.to_string(),
            }
        };
        let wifi = widgets::toggle_tile(
            symbolic::WIFI,
            strings::WIFI,
            wifi_status,
            self.tile_look(Tile::Wifi),
            d.has_wifi.then_some(Message::WifiToggle),
            (d.has_wifi && wifi_on).then_some(Message::WifiOpen),
            hover(Tile::Wifi),
        );

        let bt = &d.bluetooth;
        let bt_status = match (&bt.adapter, bt.powered) {
            (None, _) => strings::UNAVAILABLE.to_string(),
            (Some(_), false) => strings::OFF.to_string(),
            (Some(_), true) => bt
                .devices
                .iter()
                .find(|d| d.connected)
                .map(|d| d.name.clone())
                .unwrap_or_else(|| strings::ON.to_string()),
        };
        let bluetooth = widgets::toggle_tile(
            symbolic::BLUETOOTH,
            strings::BLUETOOTH,
            bt_status,
            self.tile_look(Tile::Bluetooth),
            bt.adapter.is_some().then_some(Message::BluetoothToggle),
            bt.powered.then_some(Message::BluetoothOpen),
            hover(Tile::Bluetooth),
        );

        let dnd_status = match d.center {
            Some(c) if c.dnd => strings::ON,
            Some(_) => strings::OFF,
            None => strings::UNAVAILABLE,
        };
        let dnd = widgets::toggle_tile(
            symbolic::MOON,
            strings::DND,
            dnd_status.to_string(),
            self.tile_look(Tile::Dnd),
            d.center.is_some().then_some(Message::DndToggle),
            None,
            hover(Tile::Dnd),
        );

        let (profile_icon, profile_status) = match &d.profiles {
            Some(p) => (
                if p.active == PowerProfile::PowerSaver {
                    symbolic::LEAF
                } else {
                    symbolic::GAUGE
                },
                p.active.label().to_string(),
            ),
            None => (symbolic::GAUGE, strings::UNAVAILABLE.to_string()),
        };
        let profile = widgets::toggle_tile(
            profile_icon,
            strings::POWER_MODE,
            profile_status,
            self.tile_look(Tile::Profile),
            d.profiles.is_some().then_some(Message::ProfileCycle),
            None,
            hover(Tile::Profile),
        );

        column![
            row![wifi, bluetooth].spacing(TILE_GAP),
            row![dnd, profile].spacing(TILE_GAP),
        ]
        .spacing(TILE_GAP)
        .into()
    }

    /// Opens koon-audio (equalizer, per-app volume).
    fn advanced_audio_row(&self) -> Element<'_, Message> {
        let mut line = row![
            icons::symbolic(symbolic::SETTINGS, ICON_SM, palette::TEXT_SECONDARY),
            text(strings::ADVANCED_AUDIO)
                .size(metrics::FONT_SM)
                .width(Length::Fill),
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center);
        if self.qs.eq {
            line = line.push(
                text(strings::EQ_ON)
                    .size(metrics::FONT_XS)
                    .style(theme::text_color(palette::accent())),
            );
        }
        launch_row(line, "koon-audio")
    }

    fn sink_picker(&self) -> Element<'_, Message> {
        let sinks = &self.qs.data.sinks;
        let current = sinks
            .iter()
            .find(|s| s.default)
            .or(sinks.first())
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let rate_label: Element<'_, Message> = match self.qs.data.sample_rate {
            Some(hz) => text(audio::format_rate(hz))
                .size(metrics::FONT_XS)
                .style(theme::text_color(palette::accent()))
                .into(),
            None => Space::new().into(),
        };
        let chevron = if self.qs.sinks_open {
            symbolic::CHEVRON_DOWN
        } else {
            symbolic::CHEVRON_RIGHT
        };
        let header = button(centered(
            row![
                icons::symbolic(symbolic::HEADPHONES, ICON_SM, palette::TEXT_SECONDARY),
                text(strings::OUTPUT)
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::TEXT_SECONDARY)),
                text(truncate(&current, 26))
                    .size(metrics::FONT_SM)
                    .wrapping(text::Wrapping::None)
                    .width(Length::Fill),
                rate_label,
                icons::symbolic(chevron, ICON_SM, palette::TEXT_SECONDARY),
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center),
        ))
        .width(Length::Fill)
        .height(Length::Fixed(ROW_H))
        .padding([0.0, ROW_PAD])
        .style(theme::ghost_button)
        .on_press(Message::ToggleSinks);

        // The list unfolds below the header. The gap above it is part of
        // what unfolds, so a folded list takes no space (it stays in the
        // tree, keeping the widget state stable).
        let mut list = column![].spacing(INNER_GAP).padding(Padding {
            top: INNER_GAP,
            ..Padding::ZERO
        });
        for sink in sinks {
            let mark: Element<'_, Message> = if sink.default {
                icons::symbolic(symbolic::CHECK, ICON_SM, palette::accent())
            } else {
                Space::new().width(Length::Fixed(ICON_SM)).into()
            };
            list = list.push(
                button(centered(
                    row![
                        mark,
                        text(truncate(&sink.name, 40))
                            .size(metrics::FONT_SM)
                            .wrapping(text::Wrapping::None)
                    ]
                    .spacing(metrics::SPACE_2)
                    .align_y(Alignment::Center),
                ))
                .width(Length::Fill)
                .height(Length::Fixed(ROW_H))
                .padding([0.0, ROW_PAD])
                .style(theme::list_row(sink.default))
                .on_press(Message::SelectSink(sink.key.clone())),
            );
        }
        column![header, anim::reveal(list, self.qs.anim.sinks.value())].into()
    }

    fn qs_footer(&self) -> Element<'_, Message> {
        let battery: Element<'_, Message> = match self.status.battery {
            Some(bat @ Battery { percent, charging }) => {
                let (icon, color) = battery_look(bat);
                let label = if charging {
                    format!("{percent}% · {}", strings::CHARGING)
                } else {
                    format!("{percent}%")
                };
                widgets::status_pill(icon, label, color)
            }
            None => Space::new().into(),
        };
        let lock = round_button(
            symbolic::LOCK,
            palette::TEXT,
            Message::Session(SessionAction::Lock),
        );
        let power = round_button(
            symbolic::POWER,
            if self.qs.power_open {
                palette::accent()
            } else {
                palette::TEXT
            },
            Message::TogglePowerMenu,
        );
        row![battery, Space::new().width(Length::Fill), lock, power]
            .spacing(metrics::SPACE_2)
            .height(Length::Fixed(FOOTER_H))
            .align_y(Alignment::Center)
            .into()
    }

    fn power_menu(&self) -> Element<'_, Message> {
        let mut col = column![];
        for action in SessionAction::ALL {
            let icon = match action {
                SessionAction::Lock => symbolic::LOCK,
                SessionAction::Suspend => symbolic::SUSPEND,
                SessionAction::Logout => symbolic::LOGOUT,
                SessionAction::Reboot => symbolic::RESTART,
                SessionAction::PowerOff => symbolic::POWER,
            };
            let destructive = matches!(action, SessionAction::Reboot | SessionAction::PowerOff);
            let color = if destructive {
                palette::DANGER
            } else {
                palette::TEXT
            };
            col = col.push(
                button(centered(
                    row![
                        icons::symbolic(icon, ICON_SM, color),
                        text(action.label()).size(metrics::FONT_MD)
                    ]
                    .spacing(metrics::SPACE_3)
                    .align_y(Alignment::Center),
                ))
                .width(Length::Fill)
                .height(Length::Fixed(ROW_H))
                .padding([0.0, ROW_PAD])
                .style(if destructive {
                    theme::danger_button
                } else {
                    theme::ghost_button
                })
                .on_press(Message::Session(action)),
            );
        }
        widgets::section(col)
            .padding(POWER_PAD)
            .width(Length::Fill)
            .into()
    }

    fn detail_header<'a>(
        &self,
        title: &'a str,
        on: bool,
        on_toggle: Message,
        extra: Option<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        let mut header = row![
            round_button(symbolic::CHEVRON_LEFT, palette::TEXT, Message::QsBack),
            text(title).size(metrics::FONT_LG).font(SEMIBOLD),
            Space::new().width(Length::Fill),
        ];
        if let Some(extra) = extra {
            header = header.push(extra);
        }
        header
            .push(
                toggler(on)
                    .on_toggle(move |_| on_toggle.clone())
                    .size(20)
                    .style(theme::toggler),
            )
            .spacing(metrics::SPACE_3)
            .height(Length::Fixed(DETAIL_HEADER_H))
            .align_y(Alignment::Center)
            .into()
    }

    fn list_container<'a>(
        &self,
        rows: Vec<Element<'a, Message>>,
        empty: &'a str,
    ) -> Element<'a, Message> {
        let height = list_height(rows.len());
        if rows.is_empty() {
            return container(
                text(empty)
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::TEXT_MUTED)),
            )
            .center_x(Length::Fill)
            .center_y(Length::Fixed(height))
            .into();
        }
        scrollable(column(rows).spacing(LIST_GAP))
            .height(Length::Fixed(height))
            .direction(widgets::thin_scrollbar())
            .style(theme::thin_scrollable)
            .into()
    }

    fn qs_wifi(&self) -> Element<'_, Message> {
        let header = self.detail_header(
            strings::WIFI,
            self.qs.data.wifi_enabled.unwrap_or(false),
            Message::WifiToggle,
            None,
        );

        let rows: Vec<Element<'_, Message>> = self
            .qs
            .access_points
            .iter()
            .map(|ap| {
                let color = if ap.active {
                    palette::accent()
                } else {
                    palette::TEXT
                };
                let mut line = row![
                    icons::symbolic(symbolic::wifi(ap.strength), ICON, color),
                    column![
                        text(truncate(&ap.ssid, 30))
                            .size(metrics::FONT_MD)
                            .wrapping(text::Wrapping::None),
                        text(format!("{}%", ap.strength))
                            .size(metrics::FONT_XS)
                            .style(theme::text_color(palette::TEXT_MUTED)),
                    ]
                    .width(Length::Fill),
                ]
                .spacing(metrics::SPACE_3)
                .align_y(Alignment::Center);
                if ap.secured {
                    line = line.push(icons::symbolic(
                        symbolic::LOCK,
                        ICON_SM,
                        palette::TEXT_MUTED,
                    ));
                }
                if ap.active {
                    line = line.push(icons::symbolic(symbolic::CHECK, ICON_SM, palette::accent()));
                }
                let selected = self.qs.selected.as_deref() == Some(ap.ssid.as_str());
                button(centered(line))
                    .width(Length::Fill)
                    .height(Length::Fixed(LIST_ROW_H))
                    .padding([0.0, ROW_PAD])
                    .style(theme::list_row(ap.active || selected))
                    .on_press_maybe(
                        (!self.qs.connecting).then(|| Message::WifiPick(ap.ssid.clone())),
                    )
                    .into()
            })
            .collect();

        let mut col = column![header, self.list_container(rows, strings::NO_NETWORKS)].spacing(GAP);

        if self.qs.needs_password() {
            let mut input = text_input(strings::PASSWORD, &self.qs.password)
                .secure(true)
                .on_input(Message::WifiPassword)
                .padding([10.0, ROW_PAD])
                .size(metrics::FONT_MD)
                .style(theme::password_input(self.qs.wifi_error.is_some()));
            if !self.qs.connecting {
                input = input.on_submit(Message::WifiConnect);
            }
            let label = if self.qs.connecting {
                strings::CONNECTING
            } else {
                strings::CONNECT
            };
            col = col.push(
                row![
                    input,
                    button(container(text(label).size(metrics::FONT_MD)).center_y(Length::Fill))
                        .height(Length::Fill)
                        .padding([0.0, metrics::SPACE_4])
                        .style(theme::accent_button)
                        .on_press_maybe(
                            (!self.qs.connecting && !self.qs.password.is_empty())
                                .then_some(Message::WifiConnect)
                        ),
                ]
                .spacing(metrics::SPACE_2)
                .height(Length::Fixed(PASSWORD_ROW_H))
                .align_y(Alignment::Center),
            );
        }
        if let Some(err) = &self.qs.wifi_error {
            col = col.push(
                text(truncate(err, 56))
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::DANGER))
                    .height(Length::Fixed(ERROR_ROW_H)),
            );
        }
        col = col.push(
            row![
                Space::new().width(Length::Fill),
                button(centered(
                    row![
                        icons::symbolic(symbolic::RESTART, ICON_SM, palette::TEXT_SECONDARY),
                        text(strings::RESCAN).size(metrics::FONT_SM)
                    ]
                    .spacing(metrics::SPACE_2)
                    .align_y(Alignment::Center)
                ))
                .height(Length::Fill)
                .padding([0.0, ROW_PAD])
                .style(theme::ghost_button)
                .on_press(Message::WifiOpen),
            ]
            .height(Length::Fixed(DETAIL_FOOTER_H))
            .align_y(Alignment::Center),
        );
        col.into()
    }

    fn qs_bluetooth(&self) -> Element<'_, Message> {
        let bt = &self.qs.data.bluetooth;
        let scanning = self.qs.scanning();
        let scan = button(
            container(icons::symbolic_rotated(
                symbolic::RESTART,
                ICON,
                if scanning {
                    palette::accent()
                } else {
                    palette::TEXT
                },
                if scanning { self.qs.scan_angle } else { 0.0 },
            ))
            .center(Length::Fill),
        )
        .width(Length::Fixed(metrics::TARGET))
        .height(Length::Fixed(metrics::TARGET))
        .padding(0)
        .style(theme::round_button)
        .on_press_maybe(bt.powered.then_some(Message::BluetoothScan));
        let header = self.detail_header(
            strings::BLUETOOTH,
            bt.powered,
            Message::BluetoothToggle,
            Some(scan.into()),
        );

        let paired: Vec<Element<'_, Message>> = bt
            .devices
            .iter()
            .map(|dev| self.paired_row(dev, bt.powered))
            .collect();
        let available: Vec<Element<'_, Message>> = bt
            .available
            .iter()
            .map(|dev| self.available_row(dev, bt.powered))
            .collect();
        let available_empty = if !bt.powered {
            strings::BLUETOOTH_OFF
        } else if scanning || bt.discovering {
            strings::SEARCHING
        } else {
            strings::NO_NEW_DEVICES
        };

        let group = |label: &'static str, rows: Vec<Element<'static, Message>>, empty| {
            let heading = text(label)
                .size(metrics::FONT_XS)
                .font(SEMIBOLD)
                .style(theme::text_color(palette::TEXT_SECONDARY))
                .height(Length::Fixed(BT_LABEL_H));
            let body: Element<'_, Message> = if rows.is_empty() {
                container(
                    text(empty)
                        .size(metrics::FONT_SM)
                        .style(theme::text_color(palette::TEXT_MUTED)),
                )
                .center_x(Length::Fill)
                .center_y(Length::Fixed(LIST_ROW_H))
                .into()
            } else {
                column(rows).spacing(LIST_GAP).into()
            };
            column![heading, body].spacing(LIST_GAP)
        };
        let lists = column![
            group(strings::MY_DEVICES, paired, strings::NO_DEVICES),
            group(strings::AVAILABLE_DEVICES, available, available_empty),
        ]
        .spacing(BT_GROUP_GAP);
        let list = scrollable(lists)
            .height(Length::Fixed(self.qs.bt_list_height()))
            .direction(widgets::thin_scrollbar())
            .style(theme::thin_scrollable);

        let mut col = column![header, list].spacing(GAP);
        if let Some(err) = &self.qs.bt_error {
            col = col.push(
                text(truncate(err, 56))
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::DANGER))
                    .height(Length::Fixed(ERROR_ROW_H)),
            );
        }
        col.into()
    }

    /// Icon and two-line label of a device row.
    fn device_label(
        dev: &BluetoothDevice,
        status: String,
        accent: bool,
    ) -> iced::widget::Row<'static, Message> {
        let color = if accent {
            palette::accent()
        } else {
            palette::TEXT
        };
        row![
            icons::symbolic(device_icon(&dev.icon), ICON, color),
            column![
                text(truncate(&dev.name, 28))
                    .size(metrics::FONT_MD)
                    .wrapping(text::Wrapping::None),
                text(status)
                    .size(metrics::FONT_XS)
                    .style(theme::text_color(palette::TEXT_MUTED)),
            ]
            .width(Length::Fill),
        ]
        .spacing(metrics::SPACE_3)
        .align_y(Alignment::Center)
    }

    /// A paired device: click to connect / disconnect; ⋮ shows Forget.
    fn paired_row(&self, dev: &BluetoothDevice, powered: bool) -> Element<'static, Message> {
        let op = self.qs.bt_ops.get(&dev.path).copied();
        let status = match op {
            Some(op) => op.label(),
            None if dev.connected => strings::CONNECTED,
            None => strings::PAIRED,
        };
        let mut line = Self::device_label(dev, status.to_string(), dev.connected);
        if let Some(level) = dev.battery.filter(|_| dev.connected) {
            let color = if level <= 15 {
                palette::DANGER
            } else {
                palette::TEXT_SECONDARY
            };
            line = line.push(
                row![
                    icons::symbolic(symbolic::BATTERY, ICON_SM, color),
                    text(format!("{level}%"))
                        .size(metrics::FONT_XS)
                        .style(theme::text_color(color)),
                ]
                .spacing(metrics::SPACE_1)
                .align_y(Alignment::Center),
            );
        }
        let main = button(centered(line))
            .width(Length::Fill)
            .height(Length::Fixed(LIST_ROW_H))
            .padding([0.0, ROW_PAD])
            .style(theme::list_row(dev.connected))
            .on_press_maybe(
                (powered && op.is_none())
                    .then(|| Message::BluetoothDevice(dev.path.clone(), dev.connected)),
            );

        let side: Element<'static, Message> = if self.qs.bt_menu.as_deref() == Some(&dev.path) {
            row![
                button(centered(
                    row![
                        icons::symbolic(symbolic::TRASH, ICON_SM, palette::DANGER),
                        text(strings::FORGET).size(metrics::FONT_SM),
                    ]
                    .spacing(metrics::SPACE_2)
                    .align_y(Alignment::Center)
                ))
                .height(Length::Fixed(LIST_ROW_H))
                .padding([0.0, ROW_PAD])
                .style(theme::danger_button)
                .on_press_maybe(
                    op.is_none()
                        .then(|| Message::BluetoothForget(dev.path.clone()))
                ),
                button(
                    container(icons::symbolic(
                        symbolic::CLOSE,
                        ICON_SM,
                        palette::TEXT_SECONDARY
                    ))
                    .center(Length::Fixed(LIST_ROW_H)),
                )
                .width(Length::Fixed(28.0))
                .padding(0)
                .style(theme::ghost_button)
                .on_press(Message::BluetoothMenu(None)),
            ]
            .spacing(LIST_GAP)
            .into()
        } else {
            button(
                container(icons::symbolic(
                    symbolic::MORE,
                    ICON_SM,
                    palette::TEXT_SECONDARY,
                ))
                .center(Length::Fixed(LIST_ROW_H)),
            )
            .width(Length::Fixed(28.0))
            .padding(0)
            .style(theme::ghost_button)
            .on_press_maybe(
                op.is_none()
                    .then(|| Message::BluetoothMenu(Some(dev.path.clone()))),
            )
            .into()
        };
        row![main, side]
            .spacing(LIST_GAP)
            .align_y(Alignment::Center)
            .into()
    }

    /// A discovered device: click to pair, trust and connect it.
    fn available_row(&self, dev: &BluetoothDevice, powered: bool) -> Element<'static, Message> {
        let op = self.qs.bt_ops.get(&dev.path).copied();
        let status = op.map_or(strings::TAP_TO_PAIR, BtOp::label);
        button(centered(Self::device_label(
            dev,
            status.to_string(),
            op.is_some(),
        )))
        .width(Length::Fill)
        .height(Length::Fixed(LIST_ROW_H))
        .padding([0.0, ROW_PAD])
        .style(theme::list_row(op.is_some()))
        .on_press_maybe((powered && op.is_none()).then(|| Message::BluetoothPair(dev.path.clone())))
        .into()
    }
}

/// D-Bus errors are long; keep the human part.
fn short_error(err: &str) -> String {
    let msg = err.rsplit(": ").next().unwrap_or(err).trim();
    if msg.is_empty() {
        strings::FAILED.to_string()
    } else {
        msg.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn height_grows_with_optional_sections() {
        let mut qs = QuickSettings::default();
        let base = qs.height();
        qs.data.media = Some(MediaInfo {
            player: "p".into(),
            identity: "P".into(),
            title: String::new(),
            artist: String::new(),
            album: String::new(),
            art: None,
            status: mpris::PlaybackStatus::Playing,
            can_go_previous: true,
            can_go_next: true,
        });
        assert_eq!(qs.height(), base + (MEDIA_CARD_HEIGHT + GAP) as u32);
        qs.power_open = true;
        assert!(qs.height() > base + (MEDIA_CARD_HEIGHT + GAP) as u32);
    }

    #[test]
    fn bluetooth_height_follows_both_device_groups() {
        let mut qs = QuickSettings {
            view: View::Bluetooth,
            ..QuickSettings::default()
        };
        let empty = qs.height();
        let dev = |n: &str| BluetoothDevice {
            path: format!("/org/bluez/hci0/{n}"),
            name: n.into(),
            icon: String::new(),
            paired: false,
            connected: false,
            battery: None,
            rssi: None,
        };
        // One device per group still takes the empty-state row's place.
        qs.data.bluetooth.available.push(dev("a"));
        assert_eq!(qs.height(), empty);
        qs.data.bluetooth.available.push(dev("b"));
        assert_eq!(qs.height(), empty + (LIST_ROW_H + LIST_GAP) as u32);
        // The list stops growing and scrolls.
        for i in 0..20 {
            qs.data.bluetooth.available.push(dev(&i.to_string()));
        }
        assert!(qs.bt_list_height() <= BT_LIST_MAX);
        qs.bt_error = Some("Failed".into());
        assert_eq!(
            qs.height(),
            (PAD * 2.0 + DETAIL_HEADER_H + GAP + BT_LIST_MAX + GAP + ERROR_ROW_H).ceil() as u32
        );
    }

    #[test]
    fn failed_queries_keep_the_last_known_sections() {
        let mut qs = QuickSettings::default();
        let mut first = Snapshot {
            volume: Some(Volume {
                percent: 40,
                muted: false,
            }),
            brightness: Some(70),
            ..Snapshot::default()
        };
        first.sinks.push(Sink {
            key: "42".into(),
            name: "Speakers".into(),
            default: true,
        });
        qs.apply_snapshot(first);
        let height = qs.height();
        // One refresh where wpctl and the backlight read fail.
        qs.apply_snapshot(Snapshot::default());
        assert_eq!(qs.data.volume.map(|v| v.percent), Some(40));
        assert_eq!(qs.data.brightness, Some(70));
        assert_eq!(qs.data.sinks.len(), 1);
        assert_eq!(qs.height(), height);
    }

    #[test]
    fn maps_bluez_icons() {
        assert_eq!(device_icon("audio-headset"), symbolic::HEADSET);
        assert_eq!(device_icon("audio-headphones"), symbolic::HEADPHONES);
        assert_eq!(device_icon("input-mouse"), symbolic::MOUSE);
        assert_eq!(device_icon("input-gaming"), symbolic::GAMEPAD);
        assert_eq!(device_icon("phone"), symbolic::PHONE);
        assert_eq!(device_icon(""), symbolic::BLUETOOTH);
    }

    #[test]
    fn shortens_dbus_errors() {
        assert_eq!(
            short_error("org.freedesktop.NetworkManager.Device: Secrets were required"),
            "Secrets were required"
        );
    }
}
