//! koon-panel: the thin status bar anchored to the top edge, plus the
//! surfaces it opens.
//!
//! Left: Kōon logo (opens the launcher) and the focused window's title.
//! Centre: date and clock.
//! Right: system tray icons (StatusNotifierItem, see [`tray`]), the
//! notification bell, then the system area (volume, network, battery).
//! Clicking the system area opens **Quick Settings**; scrolling over it
//! changes the volume.
//!
//! The panel runs as an iced_layershell daemon so it can own several
//! layer surfaces: the bar itself, the Quick Settings popover or a tray
//! menu (with a shared transparent click-catcher behind it) and the
//! volume/brightness OSD.
//!
//! `koon-panel --ctl <command>` forwards a command to the running panel
//! (media keys in labwc's `rc.xml` use it); see [`ctl`].

mod ctl;
mod osd;
mod quick_settings;
mod tray;

use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, container, mouse_area, row, svg, text};
use iced::window::Id;
use iced::{Alignment, Element, Event, Length, Subscription, Task, event, mouse};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::audio::{self, Volume};
use koon_core::config::Config;
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::bluetooth::BluetoothState;
use koon_core::dbus::mpris::MediaCommand;
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::session::SessionAction;
use koon_core::dbus::tray::{MenuEntry, TrayEvent, TrayItem};
use koon_core::icons::{self, symbolic};
use koon_core::ipc;
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelEvent};
use koon_core::widgets::{SEMIBOLD, truncate};

use ctl::Command;
use osd::OsdKind;
use quick_settings::{QuickSettings, Snapshot};

const TEXT_SIZE: f32 = 13.0;
const ICON_SIZE: f32 = 16.0;
const TITLE_MAX_CHARS: usize = 72;
pub(crate) const IPC_NAME: &str = "panel";

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--ctl") {
        let code = ctl::run(args.get(pos + 1).map(String::as_str));
        std::process::exit(code);
    }

    daemon(Panel::new, "koon-panel", Panel::update, Panel::view)
        .theme(|_: &Panel, _| theme::theme())
        .style(theme::transparent_surface)
        .subscription(Panel::subscription)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                anchor: Anchor::Top | Anchor::Left | Anchor::Right,
                layer: Layer::Top,
                exclusive_zone: metrics::PANEL_HEIGHT as i32,
                size: Some((0, metrics::PANEL_HEIGHT)),
                keyboard_interactivity: KeyboardInteractivity::None,
                start_mode: start_mode_from_args(&args),
                ..Default::default()
            },
            default_text_size: TEXT_SIZE.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()
}

/// `koon-panel --output DP-1` pins the panel to one monitor.
fn start_mode_from_args(args: &[String]) -> StartMode {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--output"
            && let Some(name) = args.next()
        {
            return StartMode::TargetScreen(name.clone());
        }
    }
    StartMode::Active
}

#[derive(Debug, Clone)]
struct Status {
    volume: Option<Volume>,
    network: NetworkStatus,
    battery: Option<Battery>,
    center: Option<CenterState>,
}

async fn fetch_status() -> Status {
    let (volume, network, battery, center) = futures::join!(
        audio::get(),
        network::status(),
        battery::status(),
        notify_center::state()
    );
    Status {
        volume,
        network,
        battery,
        center,
    }
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Refresh,
    Status(Status),
    Toplevel(ToplevelEvent),
    OpenLauncher,
    VolumeScroll(mouse::ScrollDelta),
    Bell,
    Ipc(String),
    /// Result of a key command: show the OSD with the new level.
    Osd(OsdKind, Option<u8>, bool),
    OsdTimeout(u64),

    // System tray
    Tray(TrayEvent),
    /// Left click on a tray icon (by item key).
    TrayActivate(String),
    TrayActivated(String, Result<(), String>),
    /// Middle click.
    TraySecondary(String),
    /// Right click: fetch and show the item's menu.
    TrayMenuOpen(String),
    TrayMenuLoaded(String, Result<Vec<MenuEntry>, String>),
    TrayMenuClick(i32),
    /// Click on the catcher: close Quick Settings and any tray menu.
    ClosePopovers,

    // Quick Settings
    ToggleQuickSettings,
    CloseQuickSettings,
    QsRefresh,
    QsSnapshot(Box<Snapshot>),
    QsBack,
    VolumeDrag(u8),
    VolumeRelease,
    ToggleMute,
    ToggleSinks,
    SelectSink(String),
    BrightnessDrag(u8),
    BrightnessRelease,
    WifiToggle,
    WifiOpen,
    WifiList(Vec<AccessPoint>),
    WifiPick(String),
    WifiPassword(String),
    WifiConnect,
    WifiResult(Result<(), String>),
    BluetoothToggle,
    BluetoothOpen,
    BluetoothState(BluetoothState),
    BluetoothDevice(String, bool),
    DndToggle,
    ProfileCycle,
    Media(MediaCommand),
    TogglePowerMenu,
    Session(SessionAction),

    Escape(Id),
    WindowClosed(Id),
    /// Fire-and-forget system call finished; log failures and refresh.
    Done(Result<(), String>),
}

struct Panel {
    config: Config,
    locale: Locale,
    now: DateTime<Local>,
    windows: Arc<Vec<Toplevel>>,
    status: Option<Status>,
    qs: QuickSettings,
    qs_surface: Option<Id>,
    qs_height: u32,
    catcher: Option<Id>,
    tray_items: Arc<Vec<TrayItem>>,
    tray_menu: Option<tray::TrayMenu>,
    tray_surface: Option<Id>,
    osd_surface: Option<Id>,
    osd: Option<(OsdKind, u8, bool)>,
    osd_generation: u64,
    last_live_apply: Instant,
}

impl Panel {
    fn new() -> (Self, Task<Message>) {
        let panel = Panel {
            config: Config::load(),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            windows: Arc::default(),
            status: None,
            qs: QuickSettings::default(),
            qs_surface: None,
            qs_height: 0,
            catcher: None,
            tray_items: Arc::default(),
            tray_menu: None,
            tray_surface: None,
            osd_surface: None,
            osd: None,
            osd_generation: 0,
            last_live_apply: Instant::now(),
        };
        (panel, Task::done(Message::Refresh))
    }

    fn subscription(&self) -> Subscription<Message> {
        let interval = Duration::from_secs(self.config.panel.status_interval_secs.max(1));
        let mut subs = vec![
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            iced::time::every(interval).map(|_| Message::Refresh),
            Subscription::run(toplevel::stream).map(Message::Toplevel),
            Subscription::run(koon_core::dbus::tray::stream).map(Message::Tray),
            Subscription::run_with(IPC_NAME, ipc::listen).map(Message::Ipc),
            iced::window::close_events().map(Message::WindowClosed),
            event::listen_with(|event, _status, id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape(id)),
                _ => None,
            }),
        ];
        if self.qs_surface.is_some() {
            subs.push(iced::time::every(Duration::from_secs(2)).map(|_| Message::QsRefresh));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.now = Local::now();
                Task::none()
            }
            Message::Refresh => Task::perform(fetch_status(), Message::Status),
            Message::Status(status) => {
                self.status = Some(status);
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("active window title disabled: {reason}");
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Ready(_)) => Task::none(),
            Message::OpenLauncher => {
                if let Err(err) = koon_core::launch::spawn_shell("koon-launcher", None) {
                    log::error!("cannot start koon-launcher: {err}");
                }
                Task::none()
            }
            Message::VolumeScroll(delta) => {
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y,
                };
                if y == 0.0 {
                    return Task::none();
                }
                let cmd = if y > 0.0 {
                    Command::VolumeUp
                } else {
                    Command::VolumeDown
                };
                self.run_command(cmd)
            }
            Message::Bell => Task::perform(notify_center::toggle_drawer(), Message::Done),
            Message::Ipc(line) => match Command::parse(&line) {
                Some(cmd) => self.run_command(cmd),
                None => {
                    log::warn!("unknown panel command: {line}");
                    Task::none()
                }
            },
            Message::Osd(kind, level, muted) => {
                let refresh = Task::done(Message::Refresh);
                let Some(level) = level else {
                    return refresh;
                };
                Task::batch([self.show_osd(kind, level, muted), refresh])
            }
            Message::OsdTimeout(generation) => {
                if generation != self.osd_generation {
                    return Task::none();
                }
                self.osd = None;
                match self.osd_surface.take() {
                    Some(id) => Task::done(Message::RemoveWindow(id)),
                    None => Task::none(),
                }
            }
            Message::Escape(id) if Some(id) == self.qs_surface => self.close_quick_settings(),
            Message::Escape(id) if Some(id) == self.tray_surface => self.close_tray_menu(),
            Message::Escape(_) => Task::none(),
            Message::WindowClosed(id) => {
                if Some(id) == self.qs_surface {
                    self.qs_surface = None;
                }
                if Some(id) == self.catcher {
                    self.catcher = None;
                }
                if Some(id) == self.osd_surface {
                    self.osd_surface = None;
                }
                if Some(id) == self.tray_surface {
                    self.tray_surface = None;
                    self.tray_menu = None;
                }
                Task::none()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::batch([Task::done(Message::Refresh), Task::done(Message::QsRefresh)])
            }
            Message::ClosePopovers => {
                // Quick Settings first: it keeps the catcher while a tray
                // menu is open, and closing the menu then removes it.
                let qs = self.close_quick_settings();
                Task::batch([qs, self.close_tray_menu()])
            }
            message @ (Message::Tray(_)
            | Message::TrayActivate(_)
            | Message::TrayActivated(..)
            | Message::TraySecondary(_)
            | Message::TrayMenuOpen(_)
            | Message::TrayMenuLoaded(..)
            | Message::TrayMenuClick(_)) => self.update_tray(message),
            message => self.update_quick_settings(message),
        }
    }

    /// Execute a media-key style command and show the OSD for it.
    fn run_command(&mut self, cmd: Command) -> Task<Message> {
        let step = self.config.osd.step.clamp(1, 50) as i8;
        match cmd {
            Command::QuickSettings => self.toggle_quick_settings(),
            Command::Notifications => Task::done(Message::Bell),
            cmd => Task::perform(ctl::execute(cmd, step), |(kind, level, muted)| {
                Message::Osd(kind, level, muted)
            }),
        }
    }

    // -----------------------------------------------------------------------
    // Bar
    // -----------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Message> {
        if Some(id) == self.qs_surface {
            self.quick_settings_view()
        } else if Some(id) == self.tray_surface {
            self.tray_menu_view()
        } else if Some(id) == self.catcher {
            mouse_area(
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::click_catcher),
            )
            .on_press(Message::ClosePopovers)
            .into()
        } else if Some(id) == self.osd_surface {
            self.osd_view()
        } else {
            self.bar_view()
        }
    }

    fn bar_view(&self) -> Element<'_, Message> {
        let left = row![self.logo(), self.window_title()]
            .spacing(6)
            .align_y(Alignment::Center);

        let date = self
            .now
            .format_localized(&self.config.panel.date_format, self.locale)
            .to_string();
        let time = self.now.format(&self.config.panel.clock_format).to_string();
        let center = row![
            text(date).color(palette::TEXT_MUTED),
            text(time).font(SEMIBOLD),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let mut right = row![].spacing(2).align_y(Alignment::Center);
        if let Some(tray) = self.tray_strip() {
            right = right.push(tray);
        }
        if let Some(bell) = self.bell() {
            right = right.push(bell);
        }
        right = right.push(self.status_area());

        let bar = row![
            container(left).width(Length::Fill).align_left(Length::Fill),
            center,
            container(right)
                .width(Length::Fill)
                .align_right(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .padding([0, 8])
        .height(Length::Fill);

        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::panel_bar)
            .into()
    }

    fn logo(&self) -> Element<'_, Message> {
        let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(18.0));
        button(logo)
            .padding([4, 8])
            .style(theme::ghost_button)
            .on_press(Message::OpenLauncher)
            .into()
    }

    fn window_title(&self) -> Element<'_, Message> {
        let active = self.windows.iter().find(|w| w.activated);
        let label = match active {
            Some(w) if !w.title.is_empty() => truncate(&w.title, TITLE_MAX_CHARS),
            Some(w) => w.app_id.clone(),
            None => "Desktop".to_string(),
        };
        let color = if active.is_some() {
            palette::TEXT
        } else {
            palette::TEXT_DIM
        };
        text(label)
            .color(color)
            .wrapping(iced::widget::text::Wrapping::None)
            .into()
    }

    /// Bell for the notification drawer; hidden unless koon-notify runs.
    fn bell(&self) -> Option<Element<'_, Message>> {
        let center = self.status.as_ref()?.center?;
        let (icon, color) = if center.dnd {
            (symbolic::MOON, palette::TEXT_MUTED)
        } else if center.count > 0 {
            (symbolic::BELL, palette::ACCENT)
        } else {
            (symbolic::BELL, palette::TEXT)
        };
        let mut content = row![icons::symbolic(icon, ICON_SIZE, color)]
            .spacing(4)
            .align_y(Alignment::Center);
        if center.count > 0 {
            content = content.push(text(center.count.to_string()).size(11).color(color));
        }
        Some(
            button(content)
                .padding([4, 8])
                .style(theme::ghost_button)
                .on_press(Message::Bell)
                .into(),
        )
    }

    /// Volume, network and battery; one button that opens Quick Settings.
    fn status_area(&self) -> Element<'_, Message> {
        let mut items = row![].spacing(10).align_y(Alignment::Center);

        if let Some(status) = &self.status {
            if let Some(vol) = status.volume {
                let (icon, color) = if vol.muted {
                    (symbolic::VOLUME_MUTED, palette::TEXT_DIM)
                } else {
                    (symbolic::VOLUME, palette::TEXT)
                };
                items = items.push(
                    row![
                        icons::symbolic(icon, ICON_SIZE, color),
                        text(format!("{}%", vol.percent)).color(color)
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                );
            }

            let (icon, color) = match &status.network {
                NetworkStatus::Wifi { .. } => (symbolic::WIFI, palette::TEXT),
                NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
                    (symbolic::ETHERNET, palette::TEXT)
                }
                NetworkStatus::Disconnected => (symbolic::OFFLINE, palette::WARNING),
                NetworkStatus::Unknown => (symbolic::OFFLINE, palette::TEXT_DIM),
            };
            let mut label = status.network.label();
            if let NetworkStatus::Wifi { strength, .. } = status.network {
                label = format!("{} · {strength}%", truncate(&label, 18));
            }
            items = items.push(
                row![
                    icons::symbolic(icon, ICON_SIZE, color),
                    text(label).color(palette::TEXT_MUTED)
                ]
                .spacing(5)
                .align_y(Alignment::Center),
            );

            if let Some(bat) = status.battery {
                let (icon, color) = battery_look(bat);
                items = items.push(
                    row![
                        icons::symbolic(icon, ICON_SIZE, color),
                        text(format!("{}%", bat.percent)).color(color)
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                );
            }
        }

        items = items.push(icons::symbolic(symbolic::POWER, ICON_SIZE, palette::TEXT));

        let active = self.qs_surface.is_some();
        let area = button(items)
            .padding([4, 10])
            .style(move |t, s| {
                let mut style = theme::ghost_button(t, s);
                if active {
                    style.background = Some(iced::Background::Color(palette::SURFACE_ACTIVE));
                }
                style
            })
            .on_press(Message::ToggleQuickSettings);
        mouse_area(area).on_scroll(Message::VolumeScroll).into()
    }
}

/// The transparent full-screen surface behind a popover (Quick Settings or a
/// tray menu) that closes it on outside clicks. Exclusive zone 0 keeps it
/// clear of the panel and dock, which stay usable.
pub(crate) fn catcher_settings() -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((0, 0)),
        layer: Layer::Top,
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        exclusive_zone: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        namespace: Some("koon-panel-catcher".into()),
        ..Default::default()
    }
}

/// Icon and colour for a battery level.
pub(crate) fn battery_look(bat: Battery) -> (&'static [u8], iced::Color) {
    let icon = if bat.charging {
        symbolic::BATTERY_CHARGING
    } else {
        symbolic::BATTERY
    };
    let color = match bat.percent {
        _ if bat.charging => palette::SUCCESS,
        0..=15 => palette::DANGER,
        16..=30 => palette::WARNING,
        _ => palette::TEXT,
    };
    (icon, color)
}
