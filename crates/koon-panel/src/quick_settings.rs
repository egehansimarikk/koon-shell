//! Quick Settings: the control centre that drops down from the panel's
//! system area (top-right, `Overlay` layer).
//!
//! Main view: user header, a 2×2 grid of toggles (Wi-Fi, Bluetooth, Do Not
//! Disturb, power profile), volume with output-device picker, brightness
//! (hidden without a backlight), the now-playing card (hidden without a
//! player), and a footer with battery and the power menu. Wi-Fi and
//! Bluetooth have detail views for picking networks and devices.
//!
//! The surface sizes itself to its content: every row has a fixed height
//! and [`QuickSettings::height`] adds them up the same way the view lays
//! them out.

use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, row, scrollable, text, text_input, toggler};
use iced::{Alignment, Element, Length, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use koon_core::audio::{self, Sink, Volume};
use koon_core::brightness;
use koon_core::dbus::battery::Battery;
use koon_core::dbus::bluetooth::{self, BluetoothState};
use koon_core::dbus::mpris::{self, MediaInfo};
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::{self, PowerProfile, PowerProfiles};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{
    self, MEDIA_CARD_HEIGHT, SEMIBOLD, SLIDER_ROW_HEIGHT, TILE_HEIGHT, truncate,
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
    pub const PASSWORD: &str = "Password";
    pub const CONNECT: &str = "Connect";
    pub const CONNECTING: &str = "Connecting…";
    pub const RESCAN: &str = "Scan again";
    pub const OUTPUT: &str = "Output";
}

const PAD: f32 = 16.0;
const GAP: f32 = 12.0;
const HEADER_H: f32 = 40.0;
const TILE_GAP: f32 = 8.0;
const SECTION_PAD: f32 = 10.0;
const INNER_GAP: f32 = 6.0;
const SINK_ROW_H: f32 = 32.0;
const FOOTER_H: f32 = 34.0;
const POWER_ROW_H: f32 = 32.0;
const POWER_PAD: f32 = 6.0;
const POWER_GAP: f32 = 2.0;
const DETAIL_HEADER_H: f32 = 32.0;
const LIST_ROW_H: f32 = 40.0;
const LIST_GAP: f32 = 2.0;
const LIST_MAX_ROWS: usize = 6;
const PASSWORD_ROW_H: f32 = 40.0;
const ERROR_ROW_H: f32 = 18.0;
const DETAIL_FOOTER_H: f32 = 30.0;
/// Minimum delay between live slider applications (spawning `wpctl`).
const LIVE_APPLY_INTERVAL: Duration = Duration::from_millis(60);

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
    volume: Option<Volume>,
    brightness: Option<u8>,
    media: Option<MediaInfo>,
    center: Option<CenterState>,
}

pub async fn fetch() -> Snapshot {
    let (wifi_enabled, has_wifi, bluetooth, profiles, sinks, volume, brightness, media, center) = futures::join!(
        network::wifi_enabled(),
        network::has_wifi_device(),
        bluetooth::state(),
        power_profiles::state(),
        audio::sinks(),
        audio::get(),
        brightness::get(),
        mpris::current(),
        notify_center::state(),
    );
    Snapshot {
        wifi_enabled,
        has_wifi,
        bluetooth,
        profiles,
        sinks,
        volume,
        brightness,
        media,
        center,
    }
}

#[derive(Debug, Default)]
pub struct QuickSettings {
    view: View,
    data: Snapshot,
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
}

impl QuickSettings {
    fn needs_password(&self) -> bool {
        self.selected.is_some()
    }

    /// Surface height for the current content.
    pub fn height(&self) -> u32 {
        let rows: Vec<f32> = match self.view {
            View::Main => {
                let mut rows = vec![HEADER_H, TILE_HEIGHT * 2.0 + TILE_GAP];
                if self.data.volume.is_some() {
                    let mut audio = SECTION_PAD * 2.0 + SLIDER_ROW_HEIGHT;
                    if !self.data.sinks.is_empty() {
                        audio += INNER_GAP + SINK_ROW_H;
                        if self.sinks_open {
                            audio += self.data.sinks.len() as f32 * (INNER_GAP + SINK_ROW_H);
                        }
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
                    rows.push(POWER_PAD * 2.0 + n * POWER_ROW_H + (n - 1.0) * POWER_GAP);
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
            View::Bluetooth => vec![
                DETAIL_HEADER_H,
                list_height(self.data.bluetooth.devices.len()),
            ],
        };
        let content: f32 = rows.iter().sum::<f32>() + GAP * (rows.len() as f32 - 1.0);
        (content + PAD * 2.0).ceil() as u32
    }
}

fn list_height(items: usize) -> f32 {
    let n = items.clamp(1, LIST_MAX_ROWS) as f32;
    n * LIST_ROW_H + (n - 1.0) * LIST_GAP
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
        self.qs.sinks_open = false;
        self.qs.power_open = false;
        if self.qs.user.is_none() {
            self.qs.user = users::current_user();
        }
        if let Some(status) = &self.status {
            self.qs.data.volume = status.volume;
            self.qs.data.center = status.center;
        }
        self.qs_height = self.qs.height();

        // A transparent full-screen surface behind the popover closes it on
        // outside clicks. Exclusive zone 0 keeps it clear of the panel and
        // dock, which stay usable.
        let catcher = iced::window::Id::unique();
        self.catcher = Some(catcher);
        let qs = iced::window::Id::unique();
        self.qs_surface = Some(qs);
        Task::batch([
            Task::done(Message::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((0, 0)),
                    layer: Layer::Top,
                    anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
                    exclusive_zone: None,
                    keyboard_interactivity: KeyboardInteractivity::None,
                    namespace: Some("koon-panel-catcher".into()),
                    ..Default::default()
                },
                id: catcher,
            }),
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

    pub(crate) fn close_quick_settings(&mut self) -> Task<Message> {
        self.qs.selected = None;
        self.qs.password.clear();
        self.qs.wifi_error = None;
        let mut tasks = Vec::new();
        if let Some(id) = self.qs_surface.take() {
            tasks.push(Task::done(Message::RemoveWindow(id)));
        }
        if let Some(id) = self.catcher.take() {
            tasks.push(Task::done(Message::RemoveWindow(id)));
        }
        Task::batch(tasks)
    }

    /// Resize the popover if its content height changed.
    fn resize_quick_settings(&mut self) -> Task<Message> {
        let Some(id) = self.qs_surface else {
            return Task::none();
        };
        let height = self.qs.height();
        if height == self.qs_height {
            return Task::none();
        }
        self.qs_height = height;
        Task::done(Message::SizeChange {
            id,
            size: (metrics::POPOVER_WIDTH, height),
        })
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
        let task = match message {
            Message::ToggleQuickSettings => return self.toggle_quick_settings(),
            Message::CloseQuickSettings => return self.close_quick_settings(),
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
                self.qs.data = *snapshot;
                if let Some(status) = &mut self.status {
                    status.volume = self.qs.data.volume;
                    status.center = self.qs.data.center;
                }
                Task::none()
            }
            Message::QsBack => {
                self.qs.view = View::Main;
                self.qs.selected = None;
                self.qs.password.clear();
                self.qs.wifi_error = None;
                Task::none()
            }
            Message::VolumeDrag(v) => {
                self.qs.volume_drag = Some(v);
                if self.live_apply_due() {
                    Task::perform(audio::set_volume(v), |_| Message::Refresh)
                } else {
                    Task::none()
                }
            }
            Message::VolumeRelease => match self.qs.volume_drag.take() {
                Some(v) => {
                    if let Some(vol) = &mut self.qs.data.volume {
                        vol.percent = v;
                    }
                    Task::perform(audio::set_volume(v), |_| Message::Refresh)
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
                        Message::Tick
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
                self.qs.view = View::Wifi;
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
                Task::batch([Task::done(Message::QsRefresh), Task::done(Message::Refresh)])
            }
            Message::BluetoothToggle => match self.qs.data.bluetooth.adapter.clone() {
                Some(adapter) => {
                    let powered = !self.qs.data.bluetooth.powered;
                    self.qs.data.bluetooth.powered = powered;
                    Task::perform(
                        async move { bluetooth::set_powered(&adapter, powered).await },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::BluetoothOpen => {
                self.qs.view = View::Bluetooth;
                Task::perform(bluetooth::state(), Message::BluetoothState)
            }
            Message::BluetoothState(state) => {
                self.qs.data.bluetooth = state;
                Task::none()
            }
            Message::BluetoothDevice(path, connected) => Task::perform(
                async move {
                    if connected {
                        bluetooth::disconnect(&path).await
                    } else {
                        bluetooth::connect(&path).await
                    }
                },
                Message::Done,
            ),
            Message::DndToggle => match self.qs.data.center {
                Some(mut center) => {
                    center.dnd = !center.dnd;
                    self.qs.data.center = Some(center);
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
        };
        Task::batch([task, self.resize_quick_settings()])
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    pub(crate) fn quick_settings_view(&self) -> Element<'_, Message> {
        let content = match self.qs.view {
            View::Main => self.qs_main(),
            View::Wifi => self.qs_wifi(),
            View::Bluetooth => self.qs_bluetooth(),
        };
        widgets::glass_card(content)
            .padding(PAD)
            .width(Length::Fill)
            .height(Length::Fill)
            .clip(true)
            .into()
    }

    fn qs_main(&self) -> Element<'_, Message> {
        let d = &self.qs.data;
        let mut col = column![self.qs_header(), self.qs_tiles()].spacing(GAP);

        if let Some(vol) = d.volume {
            let level = self.qs.volume_drag.unwrap_or(vol.percent.min(100));
            let icon = if vol.muted {
                symbolic::VOLUME_MUTED
            } else {
                symbolic::VOLUME
            };
            let mut audio = column![widgets::slider_row(
                icon,
                level,
                vol.muted,
                Some(Message::ToggleMute),
                Message::VolumeDrag,
                Message::VolumeRelease,
            )]
            .spacing(INNER_GAP);
            if !d.sinks.is_empty() {
                audio = audio.push(self.sink_picker());
            }
            col = col.push(
                widgets::section(audio)
                    .padding(SECTION_PAD)
                    .width(Length::Fill),
            );
        }

        if let Some(level) = d.brightness {
            let level = self.qs.brightness_drag.unwrap_or(level);
            col = col.push(
                widgets::section(widgets::slider_row(
                    symbolic::SUN,
                    level,
                    false,
                    None,
                    Message::BrightnessDrag,
                    Message::BrightnessRelease,
                ))
                .padding(SECTION_PAD)
                .width(Length::Fill),
            );
        }

        if let Some(media) = &d.media {
            col = col.push(widgets::media_card(media, Message::Media));
        }

        col = col.push(self.qs_footer());
        if self.qs.power_open {
            col = col.push(self.power_menu());
        }
        col.into()
    }

    fn qs_header(&self) -> Element<'_, Message> {
        let (name, avatar) = match &self.qs.user {
            Some(u) => (
                u.real_name.clone(),
                widgets::avatar(u.avatar.as_deref(), u.initial(), 36.0),
            ),
            None => (String::new(), widgets::avatar(None, '?', 36.0)),
        };
        let date = self
            .now
            .format_localized("%A, %e %B", self.locale)
            .to_string();
        row![
            avatar,
            column![
                text(truncate(&name, 30)).size(14).font(SEMIBOLD),
                text(date).size(12).color(palette::TEXT_MUTED),
            ]
            .spacing(1),
        ]
        .spacing(10)
        .height(Length::Fixed(HEADER_H))
        .align_y(Alignment::Center)
        .into()
    }

    fn qs_tiles(&self) -> Element<'_, Message> {
        let d = &self.qs.data;

        let wifi_on = d.wifi_enabled.unwrap_or(false);
        let wifi_status = if !d.has_wifi {
            strings::UNAVAILABLE.to_string()
        } else if !wifi_on {
            strings::OFF.to_string()
        } else {
            match self.status.as_ref().map(|s| &s.network) {
                Some(NetworkStatus::Wifi { ssid, .. }) => ssid.clone(),
                _ => strings::NOT_CONNECTED.to_string(),
            }
        };
        let wifi = widgets::toggle_tile(
            symbolic::WIFI,
            strings::WIFI,
            wifi_status,
            d.has_wifi && wifi_on,
            d.has_wifi.then_some(Message::WifiToggle),
            (d.has_wifi && wifi_on).then_some(Message::WifiOpen),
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
            bt.powered,
            bt.adapter.is_some().then_some(Message::BluetoothToggle),
            bt.powered.then_some(Message::BluetoothOpen),
        );

        let (dnd_on, dnd_status) = match d.center {
            Some(c) if c.dnd => (true, strings::ON),
            Some(_) => (false, strings::OFF),
            None => (false, strings::UNAVAILABLE),
        };
        let dnd = widgets::toggle_tile(
            symbolic::MOON,
            strings::DND,
            dnd_status.to_string(),
            dnd_on,
            d.center.is_some().then_some(Message::DndToggle),
            None,
        );

        let (profile_icon, profile_status, profile_active) = match &d.profiles {
            Some(p) => (
                if p.active == PowerProfile::PowerSaver {
                    symbolic::LEAF
                } else {
                    symbolic::GAUGE
                },
                p.active.label().to_string(),
                p.active != PowerProfile::Balanced,
            ),
            None => (symbolic::GAUGE, strings::UNAVAILABLE.to_string(), false),
        };
        let profile = widgets::toggle_tile(
            profile_icon,
            strings::POWER_MODE,
            profile_status,
            profile_active,
            d.profiles.is_some().then_some(Message::ProfileCycle),
            None,
        );

        column![
            row![wifi, bluetooth].spacing(TILE_GAP),
            row![dnd, profile].spacing(TILE_GAP),
        ]
        .spacing(TILE_GAP)
        .into()
    }

    fn sink_picker(&self) -> Element<'_, Message> {
        let sinks = &self.qs.data.sinks;
        let current = sinks
            .iter()
            .find(|s| s.default)
            .or(sinks.first())
            .map(|s| s.name.clone())
            .unwrap_or_default();
        let chevron = if self.qs.sinks_open {
            symbolic::CHEVRON_DOWN
        } else {
            symbolic::CHEVRON_RIGHT
        };
        let header = button(
            row![
                icons::symbolic(symbolic::HEADPHONES, 14.0, palette::TEXT_MUTED),
                text(strings::OUTPUT).size(12).color(palette::TEXT_MUTED),
                text(truncate(&current, 30))
                    .size(12)
                    .wrapping(text::Wrapping::None)
                    .width(Length::Fill),
                icons::symbolic(chevron, 12.0, palette::TEXT_MUTED),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(SINK_ROW_H))
        .padding([4, 8])
        .style(theme::ghost_button)
        .on_press(Message::ToggleSinks);

        let mut col = column![header].spacing(INNER_GAP);
        if self.qs.sinks_open {
            for sink in sinks {
                let mark: Element<'_, Message> = if sink.default {
                    icons::symbolic(symbolic::CHECK, 14.0, palette::ACCENT)
                } else {
                    Space::new().width(Length::Fixed(14.0)).into()
                };
                col = col.push(
                    button(
                        row![
                            mark,
                            text(truncate(&sink.name, 40))
                                .size(12)
                                .wrapping(text::Wrapping::None)
                        ]
                        .spacing(8)
                        .align_y(Alignment::Center),
                    )
                    .width(Length::Fill)
                    .height(Length::Fixed(SINK_ROW_H))
                    .padding([4, 8])
                    .style(theme::list_row(sink.default))
                    .on_press(Message::SelectSink(sink.key.clone())),
                );
            }
        }
        col.into()
    }

    fn qs_footer(&self) -> Element<'_, Message> {
        let battery: Element<'_, Message> = match self.status.as_ref().and_then(|s| s.battery) {
            Some(bat @ Battery { percent, charging }) => {
                let (icon, color) = battery_look(bat);
                let label = if charging {
                    format!("{percent}% · Charging")
                } else {
                    format!("{percent}%")
                };
                widgets::status_pill(icon, label, color)
            }
            None => Space::new().into(),
        };
        let lock = button(icons::symbolic(symbolic::LOCK, 15.0, palette::TEXT))
            .padding(8)
            .style(theme::round_button)
            .on_press(Message::Session(SessionAction::Lock));
        let power = button(icons::symbolic(
            symbolic::POWER,
            15.0,
            if self.qs.power_open {
                palette::ACCENT
            } else {
                palette::TEXT
            },
        ))
        .padding(8)
        .style(theme::round_button)
        .on_press(Message::TogglePowerMenu);
        row![battery, Space::new().width(Length::Fill), lock, power]
            .spacing(8)
            .height(Length::Fixed(FOOTER_H))
            .align_y(Alignment::Center)
            .into()
    }

    fn power_menu(&self) -> Element<'_, Message> {
        let mut col = column![].spacing(POWER_GAP);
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
                button(
                    row![
                        icons::symbolic(icon, 14.0, color),
                        text(action.label()).size(13)
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fixed(POWER_ROW_H))
                .padding([4, 10])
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
    ) -> Element<'a, Message> {
        row![
            button(icons::symbolic(symbolic::CHEVRON_LEFT, 14.0, palette::TEXT))
                .padding(8)
                .style(theme::round_button)
                .on_press(Message::QsBack),
            text(title).size(15).font(SEMIBOLD),
            Space::new().width(Length::Fill),
            toggler(on)
                .on_toggle(move |_| on_toggle.clone())
                .size(18)
                .style(theme::toggler),
        ]
        .spacing(10)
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
            return container(text(empty).size(12).color(palette::TEXT_DIM))
                .center_x(Length::Fill)
                .center_y(Length::Fixed(height))
                .into();
        }
        scrollable(column(rows).spacing(LIST_GAP))
            .height(Length::Fixed(height))
            .style(theme::thin_scrollable)
            .into()
    }

    fn qs_wifi(&self) -> Element<'_, Message> {
        let header = self.detail_header(
            strings::WIFI,
            self.qs.data.wifi_enabled.unwrap_or(false),
            Message::WifiToggle,
        );

        let rows: Vec<Element<'_, Message>> = self
            .qs
            .access_points
            .iter()
            .map(|ap| {
                let color = if ap.active {
                    palette::ACCENT
                } else {
                    palette::TEXT
                };
                let mut line = row![
                    icons::symbolic(symbolic::WIFI, 15.0, color),
                    column![
                        text(truncate(&ap.ssid, 30))
                            .size(13)
                            .wrapping(text::Wrapping::None),
                        text(format!("{}%", ap.strength))
                            .size(11)
                            .color(palette::TEXT_DIM),
                    ]
                    .width(Length::Fill),
                ]
                .spacing(10)
                .align_y(Alignment::Center);
                if ap.secured {
                    line = line.push(icons::symbolic(symbolic::LOCK, 12.0, palette::TEXT_DIM));
                }
                if ap.active {
                    line = line.push(icons::symbolic(symbolic::CHECK, 14.0, palette::ACCENT));
                }
                let selected = self.qs.selected.as_deref() == Some(ap.ssid.as_str());
                button(line)
                    .width(Length::Fill)
                    .height(Length::Fixed(LIST_ROW_H))
                    .padding([4, 10])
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
                .padding([8, 10])
                .size(13)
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
                    button(text(label).size(13))
                        .padding([8, 12])
                        .style(theme::accent_button)
                        .on_press_maybe(
                            (!self.qs.connecting && !self.qs.password.is_empty())
                                .then_some(Message::WifiConnect)
                        ),
                ]
                .spacing(8)
                .height(Length::Fixed(PASSWORD_ROW_H))
                .align_y(Alignment::Center),
            );
        }
        if let Some(err) = &self.qs.wifi_error {
            col = col.push(
                text(truncate(err, 56))
                    .size(12)
                    .color(palette::DANGER)
                    .height(Length::Fixed(ERROR_ROW_H)),
            );
        }
        col = col.push(
            row![
                Space::new().width(Length::Fill),
                button(
                    row![
                        icons::symbolic(symbolic::RESTART, 13.0, palette::TEXT_MUTED),
                        text(strings::RESCAN).size(12)
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center)
                )
                .padding([5, 10])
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
        let header = self.detail_header(strings::BLUETOOTH, bt.powered, Message::BluetoothToggle);
        let rows: Vec<Element<'_, Message>> = bt
            .devices
            .iter()
            .map(|dev| {
                let icon = if dev.icon.starts_with("audio") {
                    symbolic::HEADPHONES
                } else if dev.icon.starts_with("input-keyboard") {
                    symbolic::KEYBOARD
                } else {
                    symbolic::BLUETOOTH
                };
                let color = if dev.connected {
                    palette::ACCENT
                } else {
                    palette::TEXT
                };
                let status = if dev.connected { "Connected" } else { "Paired" };
                button(
                    row![
                        icons::symbolic(icon, 15.0, color),
                        column![
                            text(truncate(&dev.name, 30))
                                .size(13)
                                .wrapping(text::Wrapping::None),
                            text(status).size(11).color(palette::TEXT_DIM),
                        ]
                        .width(Length::Fill),
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(Length::Fixed(LIST_ROW_H))
                .padding([4, 10])
                .style(theme::list_row(dev.connected))
                .on_press_maybe(
                    bt.powered
                        .then(|| Message::BluetoothDevice(dev.path.clone(), dev.connected)),
                )
                .into()
            })
            .collect();
        column![header, self.list_container(rows, strings::NO_DEVICES)]
            .spacing(GAP)
            .into()
    }
}

/// D-Bus errors are long; keep the human part.
fn short_error(err: &str) -> String {
    let msg = err.rsplit(": ").next().unwrap_or(err).trim();
    if msg.is_empty() {
        "Connection failed".to_string()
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
    fn shortens_dbus_errors() {
        assert_eq!(
            short_error("org.freedesktop.NetworkManager.Device: Secrets were required"),
            "Secrets were required"
        );
    }
}
