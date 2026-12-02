//! koon-panel: the thin status bar anchored to the top edge.
//!
//! Left: Kōon logo (opens the launcher) and the focused window's title.
//! Centre: date and clock.
//! Right: volume, network, battery and the session/power menu.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Local, Locale};
use iced::widget::{Space, button, container, mouse_area, row, svg, text};
use iced::{Alignment, Element, Length, Subscription, Task, mouse};
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::audio::{self, Volume};
use koon_core::config::Config;
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::network::{self, NetworkStatus};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelEvent};

const TEXT_SIZE: f32 = 13.0;
const ICON_SIZE: f32 = 16.0;
const TITLE_MAX_CHARS: usize = 72;

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    application(
        Panel::new,
        || "koon-panel".to_string(),
        Panel::update,
        Panel::view,
    )
    .theme(|_: &Panel| theme::theme())
    .style(theme::transparent_surface)
    .subscription(Panel::subscription)
    .settings(Settings {
        layer_settings: LayerShellSettings {
            anchor: Anchor::Top | Anchor::Left | Anchor::Right,
            layer: Layer::Top,
            exclusive_zone: metrics::PANEL_HEIGHT as i32,
            size: Some((0, metrics::PANEL_HEIGHT)),
            keyboard_interactivity: KeyboardInteractivity::None,
            start_mode: start_mode_from_args(),
            ..Default::default()
        },
        default_text_size: TEXT_SIZE.into(),
        antialiasing: true,
        ..Default::default()
    })
    .run()
}

/// `koon-panel --output DP-1` pins the panel to one monitor.
fn start_mode_from_args() -> StartMode {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--output"
            && let Some(name) = args.next()
        {
            return StartMode::TargetScreen(name);
        }
    }
    StartMode::Active
}

#[derive(Debug, Clone)]
struct Status {
    volume: Option<Volume>,
    network: NetworkStatus,
    battery: Option<Battery>,
}

async fn fetch_status() -> Status {
    Status {
        volume: audio::get().await,
        network: network::status().await,
        battery: battery::status().await,
    }
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Refresh,
    Status(Status),
    Toplevel(ToplevelEvent),
    OpenLauncher,
    ToggleMenu,
    Session(SessionAction),
    SessionDone(Result<(), String>),
    VolumeScroll(mouse::ScrollDelta),
    ToggleMute,
}

struct Panel {
    config: Config,
    locale: Locale,
    now: DateTime<Local>,
    windows: Arc<Vec<Toplevel>>,
    status: Option<Status>,
    menu_open: bool,
}

/// Map `$LC_TIME` / `$LANG` (e.g. `tr_TR.UTF-8`) to a chrono locale.
fn system_locale() -> Locale {
    ["LC_ALL", "LC_TIME", "LANG"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .and_then(|v| {
            let base = v.split(['.', '@']).next().unwrap_or_default().to_string();
            Locale::try_from(base.as_str()).ok()
        })
        .unwrap_or(Locale::en_US)
}

impl Panel {
    fn new() -> (Self, Task<Message>) {
        let panel = Panel {
            config: Config::load(),
            locale: system_locale(),
            now: Local::now(),
            windows: Arc::default(),
            status: None,
            menu_open: false,
        };
        (panel, Task::done(Message::Refresh))
    }

    fn subscription(&self) -> Subscription<Message> {
        let interval = Duration::from_secs(self.config.panel.status_interval_secs.max(1));
        Subscription::batch([
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            iced::time::every(interval).map(|_| Message::Refresh),
            Subscription::run(toplevel::stream).map(Message::Toplevel),
        ])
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
            Message::ToggleMenu => {
                self.menu_open = !self.menu_open;
                Task::none()
            }
            Message::Session(action) => {
                self.menu_open = false;
                let lock = self.config.lock_command.clone();
                Task::perform(
                    async move { session::perform(action, &lock).await },
                    Message::SessionDone,
                )
            }
            Message::SessionDone(result) => {
                if let Err(err) = result {
                    log::error!("session action failed: {err}");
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
                let step: i8 = if y > 0.0 { 5 } else { -5 };
                Task::perform(audio::change(step), |_| Message::Refresh)
            }
            Message::ToggleMute => Task::perform(audio::toggle_mute(), |_| Message::Refresh),
            // Layer-shell control messages generated by `to_layer_message`
            // are consumed by the runtime before reaching `update`.
            _ => Task::none(),
        }
    }

    fn view(&self) -> Element<'_, Message> {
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
            text(time).font(iced::Font {
                weight: iced::font::Weight::Semibold,
                ..iced::Font::DEFAULT
            }),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let right: Element<'_, Message> = if self.menu_open {
            self.session_menu()
        } else {
            self.status_area()
        };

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

    fn status_area(&self) -> Element<'_, Message> {
        let mut items = row![].spacing(2).align_y(Alignment::Center);

        if let Some(status) = &self.status {
            if let Some(vol) = status.volume {
                let (icon, color) = if vol.muted {
                    (symbolic::VOLUME_MUTED, palette::TEXT_DIM)
                } else {
                    (symbolic::VOLUME, palette::TEXT)
                };
                let content = row![
                    icons::symbolic(icon, ICON_SIZE, color),
                    text(format!("{}%", vol.percent)).color(color)
                ]
                .spacing(5)
                .align_y(Alignment::Center);
                let volume = button(content)
                    .padding([4, 8])
                    .style(theme::ghost_button)
                    .on_press(Message::ToggleMute);
                items = items.push(mouse_area(volume).on_scroll(Message::VolumeScroll));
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
                container(
                    row![
                        icons::symbolic(icon, ICON_SIZE, color),
                        text(label).color(palette::TEXT_MUTED)
                    ]
                    .spacing(5)
                    .align_y(Alignment::Center),
                )
                .padding([4, 8]),
            );

            if let Some(bat) = status.battery {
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
                items = items.push(
                    container(
                        row![
                            icons::symbolic(icon, ICON_SIZE, color),
                            text(format!("{}%", bat.percent)).color(color)
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                    )
                    .padding([4, 8]),
                );
            }
        }

        items = items.push(
            button(icons::symbolic(symbolic::POWER, ICON_SIZE, palette::TEXT))
                .padding([4, 8])
                .style(theme::ghost_button)
                .on_press(Message::ToggleMenu),
        );
        items.into()
    }

    fn session_menu(&self) -> Element<'_, Message> {
        let mut items = row![].spacing(2).align_y(Alignment::Center);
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
            let content = row![icons::symbolic(icon, 14.0, color), text(action.label())]
                .spacing(5)
                .align_y(Alignment::Center);
            items = items.push(
                button(content)
                    .padding([4, 8])
                    .style(if destructive {
                        theme::danger_button
                    } else {
                        theme::ghost_button
                    })
                    .on_press(Message::Session(action)),
            );
        }
        items = items.push(Space::new().width(Length::Fixed(4.0)));
        items = items.push(
            button(icons::symbolic(symbolic::CLOSE, 14.0, palette::TEXT_MUTED))
                .padding([4, 8])
                .style(theme::ghost_button)
                .on_press(Message::ToggleMenu),
        );
        items.into()
    }
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
