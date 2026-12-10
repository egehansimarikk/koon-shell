//! koon-greeter: the Kōon login screen for greetd.
//!
//! greetd runs it inside a minimal Wayfire (`wayfire -c
//! /etc/greetd/wayfire-greeter.ini`, whose `[autostart]` starts it; see
//! `assets/greeter/greetd.toml`). It draws one full-screen `Overlay` layer
//! surface with the same visual language as `koon-lock`: big clock and
//! date, user picker with avatars, password field with Caps Lock warning,
//! keyboard-layout indicator, session picker (`/usr/share/wayland-sessions`,
//! Kōon Desktop preselected) and network/battery/power controls.
//!
//! The login card scales/rises in on start, the password field's focus ring
//! fades in, and a failed login shakes the card briefly.
//!
//! On success it asks greetd to start the session and ends Wayfire
//! (`$KOON_WAYFIRE_PID`) so greetd can launch it. Without `$GREETD_SOCK` (e.g. `cargo run -p koon-greeter`
//! in a desktop session) it runs in demo mode: the UI works, logging in
//! reports an error, and Escape quits.

mod greetd;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Shake, Tween, spring};
use koon_core::config::{self, Config, GreeterConfig};
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::network::{self, NetworkStatus};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::keyboard as kb;
use koon_core::sessions::{self, Session};
use koon_core::theme::{self, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{self, PasswordLook, SEMIBOLD, truncate};

/// Spinner speed in turns per second (greetd busy).
const SPIN_SPEED: f32 = 1.1;

use greetd::Step;

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const USERNAME: &str = "User name";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Logging in…";
    pub const SESSION: &str = "Session";
    pub const NO_SESSIONS: &str = "No Wayland sessions installed";
}

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-greeter-input")
}

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    application(
        Greeter::new,
        || "koon-greeter".to_string(),
        Greeter::update,
        Greeter::view,
    )
    .theme(|_: &Greeter| theme::theme())
    .style(|_: &Greeter, _| iced::theme::Style {
        background_color: palette::BASE,
        text_color: palette::TEXT,
    })
    .subscription(Greeter::subscription)
    .settings(Settings {
        layer_settings: LayerShellSettings {
            anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
            layer: Layer::Overlay,
            exclusive_zone: -1,
            size: Some((0, 0)),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            start_mode: StartMode::Active,
            ..Default::default()
        },
        default_text_size: 14.into(),
        antialiasing: true,
        ..Default::default()
    })
    .run()
}

type SharedClient = Arc<Mutex<Option<greetd::Client>>>;

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Frame(Instant),
    Status(Option<Battery>, NetworkStatus),
    SelectUser(usize),
    Username(String),
    Input(String),
    Submit,
    Step(Result<Step, String>),
    Started(Result<(), String>),
    Typed(Option<String>, bool),
    Escape,
    ToggleReveal,
    ToggleSessions,
    SelectSession(usize),
    Power(SessionAction),
    Done(Result<(), String>),
}

enum Phase {
    /// Waiting for user + password.
    Idle,
    /// A request to greetd is in flight.
    Busy,
    /// greetd asked an extra question (OTP, new password…).
    Prompt { message: String, secret: bool },
}

struct Greeter {
    config: GreeterConfig,
    locale: Locale,
    now: DateTime<Local>,
    wallpaper: Option<PathBuf>,
    users: Vec<UserAccount>,
    user: usize,
    /// Free-form user name when no accounts could be listed.
    manual_user: String,
    sessions: Vec<Session>,
    session: usize,
    sessions_open: bool,
    input: String,
    phase: Phase,
    error: Option<String>,
    notes: Vec<String>,
    caps: bool,
    layout: String,
    battery: Option<Battery>,
    network: NetworkStatus,
    client: SharedClient,
    /// Not started by greetd: Escape quits (the surface grabs the keyboard).
    demo: bool,
    /// Show the typed password instead of dots.
    revealed: bool,
    /// Spinner angle while greetd is busy (from `started`).
    spin: f32,
    started: Instant,
    open: Tween,
    glow: Tween,
    shake: Shake,
}

impl Greeter {
    fn new() -> (Self, Task<Message>) {
        let full = Config::load();
        theme::apply(&full.appearance);
        let config = full.greeter;
        let users = users::login_users();
        let sessions = sessions::wayland_sessions();
        let remembered = state::load();

        let user = remembered
            .user
            .as_deref()
            .and_then(|name| users.iter().position(|u| u.name == name))
            .unwrap_or(0);
        let session = remembered
            .session
            .as_deref()
            .and_then(|id| sessions.iter().position(|s| s.id == id))
            .or_else(|| sessions.iter().position(|s| s.id == config.default_session))
            .unwrap_or(0);

        let greeter = Greeter {
            wallpaper: config::wallpaper_path(&config.wallpaper),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            users,
            user,
            manual_user: String::new(),
            sessions,
            session,
            sessions_open: false,
            input: String::new(),
            phase: Phase::Idle,
            error: None,
            notes: Vec::new(),
            caps: kb::caps_lock_led().unwrap_or(false),
            layout: kb::layout_label(),
            battery: None,
            network: NetworkStatus::Unknown,
            client: Arc::new(Mutex::new(None)),
            demo: std::env::var_os("GREETD_SOCK").is_none(),
            open: {
                let mut t = Tween::spring(0.0, spring::SMOOTH);
                t.set(1.0);
                t
            },
            glow: {
                let mut t = Tween::new(0.0, Duration::from_millis(420), Easing::Smooth);
                t.set(1.0);
                t
            },
            revealed: false,
            spin: 0.0,
            started: Instant::now(),
            shake: Shake::new(),
            config,
        };
        if greeter.demo {
            log::warn!("GREETD_SOCK not set: demo mode, press Escape to quit");
        }
        let boot = Task::batch([
            iced::widget::operation::focus(input_id()),
            Task::perform(fetch_status(), |(b, n)| Message::Status(b, n)),
        ]);
        (greeter, boot)
    }

    fn subscription(&self) -> Subscription<Message> {
        let animating = self.open.is_animating()
            || self.glow.is_animating()
            || self.shake.is_animating()
            || self.busy();
        Subscription::batch([
            anim::frames(animating, Message::Frame),
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape),
                Event::Keyboard(keyboard::Event::KeyPressed {
                    text, modifiers, ..
                }) => Some(Message::Typed(
                    text.map(|t| t.to_string()),
                    modifiers.shift(),
                )),
                _ => None,
            }),
        ])
    }

    fn username(&self) -> Option<String> {
        match self.users.get(self.user) {
            Some(u) => Some(u.name.clone()),
            None => Some(self.manual_user.trim().to_string()).filter(|s| !s.is_empty()),
        }
    }

    fn busy(&self) -> bool {
        matches!(self.phase, Phase::Busy)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.now = Local::now();
                if let Some(caps) = kb::caps_lock_led() {
                    self.caps = caps;
                }
                if self.now.timestamp() % 10 == 0 {
                    return Task::perform(fetch_status(), |(b, n)| Message::Status(b, n));
                }
                Task::none()
            }
            Message::Frame(now) => {
                self.open.tick(now);
                self.glow.tick(now);
                self.shake.tick(now);
                if self.busy() {
                    let t = now.saturating_duration_since(self.started).as_secs_f32();
                    self.spin = (t * SPIN_SPEED).fract() * std::f32::consts::TAU;
                }
                Task::none()
            }
            Message::ToggleReveal => {
                self.revealed = !self.revealed;
                iced::widget::operation::focus(input_id())
            }
            Message::Status(battery, network) => {
                self.battery = battery;
                self.network = network;
                Task::none()
            }
            Message::SelectUser(i) => {
                if !self.busy() && i < self.users.len() {
                    self.user = i;
                    self.reset();
                }
                iced::widget::operation::focus(input_id())
            }
            Message::Username(name) => {
                self.manual_user = name;
                Task::none()
            }
            Message::Input(value) => {
                self.input = value;
                self.error = None;
                Task::none()
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = text.as_deref().and_then(|t| kb::caps_from_typed(t, shift)) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Escape => {
                if self.demo {
                    return iced::exit();
                }
                if self.sessions_open {
                    self.sessions_open = false;
                } else if !self.busy() {
                    self.reset();
                }
                Task::none()
            }
            Message::Submit => self.submit(),
            Message::Step(result) => match result {
                Ok(Step::Authenticated { notes }) => {
                    self.notes = notes;
                    self.start_session()
                }
                Ok(Step::Prompt {
                    message,
                    secret,
                    notes,
                }) => {
                    self.notes = notes;
                    self.phase = Phase::Prompt { message, secret };
                    iced::widget::operation::focus(input_id())
                }
                Err(err) => {
                    log::info!("login failed: {err}");
                    self.phase = Phase::Idle;
                    self.error = Some(err);
                    self.shake.trigger();
                    iced::widget::operation::focus(input_id())
                }
            },
            Message::Started(result) => match result {
                Ok(()) => {
                    if let Some(name) = self.username() {
                        state::save(
                            &name,
                            self.sessions.get(self.session).map(|s| s.id.as_str()),
                        );
                    }
                    log::info!("session starting; exiting greeter");
                    // We run inside the greeter's Wayfire: end it so greetd
                    // can start the session on this VT (a no-op in demo
                    // mode, where KOON_WAYFIRE_PID is not set).
                    if let Err(err) = koon_core::wayfire::terminate_compositor() {
                        log::warn!("cannot end the greeter compositor: {err}");
                    }
                    iced::exit()
                }
                Err(err) => {
                    self.phase = Phase::Idle;
                    self.error = Some(err);
                    Task::none()
                }
            },
            Message::ToggleSessions => {
                self.sessions_open = !self.sessions_open;
                Task::none()
            }
            Message::SelectSession(i) => {
                if i < self.sessions.len() {
                    self.session = i;
                }
                self.sessions_open = false;
                iced::widget::operation::focus(input_id())
            }
            Message::Power(action) => Task::perform(
                async move { session::perform(action, "").await },
                Message::Done,
            ),
            Message::Done(result) => {
                if let Err(err) = result {
                    self.error = Some(err);
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Back to a fresh password prompt (cancels a half-done conversation).
    fn reset(&mut self) {
        self.input.clear();
        self.error = None;
        self.notes.clear();
        if matches!(self.phase, Phase::Prompt { .. }) {
            let client = self.client.clone();
            std::thread::spawn(move || {
                if let Ok(mut guard) = client.lock()
                    && let Some(c) = guard.as_mut()
                {
                    c.cancel();
                }
            });
        }
        self.phase = Phase::Idle;
    }

    fn submit(&mut self) -> Task<Message> {
        if self.busy() || self.input.is_empty() {
            return Task::none();
        }
        let Some(user) = self.username() else {
            self.error = Some("Enter a user name".into());
            return Task::none();
        };
        let answer = std::mem::take(&mut self.input);
        let first = matches!(self.phase, Phase::Idle);
        self.phase = Phase::Busy;
        self.error = None;
        let client = self.client.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = client.lock().map_err(|_| "greetd client poisoned")?;
                    if guard.is_none() {
                        *guard = Some(greetd::Client::connect()?);
                    }
                    let c = guard.as_mut().ok_or("greetd unavailable")?;
                    let result = if first {
                        c.begin(&user, answer)
                    } else {
                        c.respond(answer)
                    };
                    if result.is_err() {
                        // Drop the connection on I/O errors; reconnect next time.
                        if result.as_ref().is_err_and(|e| e.starts_with("greetd:")) {
                            *guard = None;
                        }
                    }
                    result
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            Message::Step,
        )
    }

    fn start_session(&mut self) -> Task<Message> {
        let Some(session) = self.sessions.get(self.session).cloned() else {
            self.phase = Phase::Idle;
            self.error = Some(strings::NO_SESSIONS.into());
            return Task::none();
        };
        let (cmd, env) = greetd::session_command(&session);
        log::info!("starting session {} ({})", session.id, session.exec);
        let client = self.client.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let mut guard = client.lock().map_err(|_| "greetd client poisoned")?;
                    guard
                        .as_mut()
                        .ok_or_else(|| "greetd unavailable".to_string())?
                        .start(cmd, env)
                })
                .await
                .unwrap_or_else(|e| Err(e.to_string()))
            },
            Message::Started,
        )
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn view(&self) -> Element<'_, Message> {
        let top = row![Space::new().width(Length::Fill), self.status_bar()]
            .padding(20)
            .align_y(Alignment::Center);
        let o = self.open.value();
        let card = anim::transform(self.login_box())
            .scale(anim::lerp(0.96, 1.0, o))
            .translate(self.shake.offset(), anim::lerp(18.0, 0.0, o));
        let center = container(card).center(Length::Fill);
        let bottom = container(self.session_picker())
            .center_x(Length::Fill)
            .padding(iced::padding::bottom(36));
        // Same ambient light as the lock screen, held still (no redraws).
        widgets::ambient_backdrop(
            self.wallpaper.as_deref(),
            0.5,
            column![top, center, bottom].height(Length::Fill),
        )
    }

    fn login_box(&self) -> Element<'_, Message> {
        let clock = widgets::clock_header(
            &self.now,
            self.locale,
            &self.config.clock_format,
            &self.config.date_format,
            88.0,
        );

        let mut col = column![clock, Space::new().height(Length::Fixed(24.0))]
            .spacing(8)
            .align_x(Alignment::Center);

        match self.users.get(self.user) {
            Some(u) => {
                col = col.push(widgets::avatar(u.avatar.as_deref(), u.initial(), 88.0));
                col = col.push(text(u.real_name.clone()).size(18).font(SEMIBOLD));
                if self.users.len() > 1 {
                    col = col.push(self.user_strip());
                }
            }
            None => {
                col = col.push(widgets::avatar(None, '?', 88.0));
                col = col.push(
                    text_input(strings::USERNAME, &self.manual_user)
                        .on_input(Message::Username)
                        .padding([10, 14])
                        .size(15)
                        .width(Length::Fixed(widgets::PASSWORD_WIDTH))
                        .style(theme::password_input(false)),
                );
            }
        }

        col = col.push(Space::new().height(Length::Fixed(4.0)));

        let (placeholder, secret): (String, bool) = match &self.phase {
            Phase::Prompt { message, secret } => (truncate(message, 40), *secret),
            Phase::Busy | Phase::Idle => (strings::PASSWORD.into(), true),
        };
        if secret {
            // The prompt question itself is shown on the status line below.
            col = col.push(widgets::password_field(
                input_id(),
                match &self.phase {
                    Phase::Busy => strings::CHECKING,
                    _ => strings::PASSWORD,
                },
                &self.input,
                PasswordLook {
                    error: self.error.is_some(),
                    busy: self.busy(),
                    glow: self.glow.value(),
                    revealed: self.revealed,
                    spin: self.spin,
                },
                Message::Input,
                Message::Submit,
                Some(Message::ToggleReveal),
            ));
        } else {
            col = col.push(
                text_input(&placeholder, &self.input)
                    .id(input_id())
                    .on_input(Message::Input)
                    .on_submit(Message::Submit)
                    .padding([12, 16])
                    .size(15)
                    .width(Length::Fixed(widgets::PASSWORD_WIDTH + 48.0))
                    .style(theme::password_input(self.error.is_some())),
            );
        }

        // Status line: error > prompt question > PAM notes > Caps Lock.
        let line: Element<'_, Message> = if let Some(err) = &self.error {
            text(truncate(err, 80))
                .size(13)
                .color(palette::DANGER)
                .into()
        } else if let Phase::Prompt { message, .. } = &self.phase {
            text(truncate(message, 80))
                .size(13)
                .color(palette::TEXT_MUTED)
                .into()
        } else if let Some(note) = self.notes.last() {
            text(truncate(note, 80))
                .size(13)
                .color(palette::TEXT_MUTED)
                .into()
        } else if self.caps {
            widgets::caps_lock_warning(strings::CAPS_LOCK)
        } else {
            Space::new().into()
        };
        col = col.push(
            container(line)
                .height(Length::Fixed(28.0))
                .center_y(Length::Fixed(28.0)),
        );
        if self.caps && (self.error.is_some() || !matches!(self.phase, Phase::Idle)) {
            col = col.push(widgets::caps_lock_warning(strings::CAPS_LOCK));
        }
        col.into()
    }

    /// Small avatars to switch between accounts.
    fn user_strip(&self) -> Element<'_, Message> {
        let mut strip = row![].spacing(10).align_y(Alignment::Center);
        for (i, u) in self.users.iter().enumerate().take(8) {
            strip = strip.push(
                button(
                    column![
                        widgets::avatar(u.avatar.as_deref(), u.initial(), 32.0),
                        text(truncate(&u.name, 10))
                            .size(11)
                            .color(if i == self.user {
                                palette::TEXT
                            } else {
                                palette::TEXT_DIM
                            }),
                    ]
                    .spacing(4)
                    .align_x(Alignment::Center),
                )
                .padding([6, 8])
                .style(theme::list_row(i == self.user))
                .on_press(Message::SelectUser(i)),
            );
        }
        strip.into()
    }

    fn session_picker(&self) -> Element<'_, Message> {
        let Some(current) = self.sessions.get(self.session) else {
            return text(strings::NO_SESSIONS).color(palette::WARNING).into();
        };
        let chevron = if self.sessions_open {
            symbolic::CHEVRON_DOWN
        } else {
            symbolic::CHEVRON_RIGHT
        };
        let header = button(
            row![
                icons::symbolic(symbolic::SETTINGS, 14.0, palette::TEXT_MUTED),
                text(strings::SESSION).size(12).color(palette::TEXT_MUTED),
                text(current.name.clone()).size(13),
                icons::symbolic(chevron, 12.0, palette::TEXT_MUTED),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 14])
        .style(theme::round_button)
        .on_press(Message::ToggleSessions);

        if !self.sessions_open {
            return header.into();
        }
        let mut list = column![].spacing(2);
        for (i, s) in self.sessions.iter().enumerate() {
            let mark: Element<'_, Message> = if i == self.session {
                icons::symbolic(symbolic::CHECK, 14.0, palette::accent())
            } else {
                Space::new().width(Length::Fixed(14.0)).into()
            };
            list = list.push(
                button(
                    row![
                        mark,
                        column![
                            text(s.name.clone()).size(13),
                            text(truncate(s.comment.as_deref().unwrap_or(&s.exec), 48))
                                .size(11)
                                .color(palette::TEXT_DIM),
                        ]
                    ]
                    .spacing(10)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([6, 10])
                .style(theme::list_row(i == self.session))
                .on_press(Message::SelectSession(i)),
            );
        }
        let card = widgets::glass_card(
            scrollable(list)
                .height(Length::Shrink)
                .style(theme::thin_scrollable),
        )
        .padding(8)
        .width(Length::Fixed(360.0))
        .max_height(320);
        column![card, header]
            .spacing(10)
            .align_x(Alignment::Center)
            .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let mut items = row![].spacing(8).align_y(Alignment::Center);
        let (net_icon, net_color) = match &self.network {
            NetworkStatus::Wifi { .. } => (symbolic::WIFI, palette::TEXT),
            NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
                (symbolic::ETHERNET, palette::TEXT)
            }
            NetworkStatus::Disconnected => (symbolic::OFFLINE, palette::WARNING),
            NetworkStatus::Unknown => (symbolic::OFFLINE, palette::TEXT_DIM),
        };
        items = items.push(widgets::status_pill(
            net_icon,
            truncate(&self.network.label(), 20),
            net_color,
        ));
        if let Some(bat) = self.battery {
            let icon = if bat.charging {
                symbolic::BATTERY_CHARGING
            } else {
                symbolic::BATTERY
            };
            items = items.push(widgets::status_pill(
                icon,
                format!("{}%", bat.percent),
                palette::TEXT,
            ));
        }
        items = items.push(widgets::status_pill(
            symbolic::KEYBOARD,
            self.layout.clone(),
            palette::TEXT,
        ));
        for (action, icon) in [
            (SessionAction::Suspend, symbolic::SUSPEND),
            (SessionAction::Reboot, symbolic::RESTART),
            (SessionAction::PowerOff, symbolic::POWER),
        ] {
            items = items.push(
                button(icons::symbolic(icon, 15.0, palette::TEXT))
                    .padding(8)
                    .style(theme::round_button)
                    .on_press(Message::Power(action)),
            );
        }
        items.into()
    }
}

async fn fetch_status() -> (Option<Battery>, NetworkStatus) {
    futures::join!(battery::status(), network::status())
}

/// Last user and session, remembered between logins (best effort: the
/// greeter account may have no writable home).
mod state {
    use std::path::PathBuf;

    #[derive(Default)]
    pub struct Remembered {
        pub user: Option<String>,
        pub session: Option<String>,
    }

    fn path() -> Option<PathBuf> {
        let base = std::env::var_os("XDG_CACHE_HOME")
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
        Some(base.join("koon-greeter/state"))
    }

    pub fn load() -> Remembered {
        let content = path()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .unwrap_or_default();
        parse(&content)
    }

    pub fn parse(content: &str) -> Remembered {
        let mut r = Remembered::default();
        for line in content.lines() {
            match line.split_once('=') {
                Some(("user", v)) if !v.is_empty() => r.user = Some(v.to_string()),
                Some(("session", v)) if !v.is_empty() => r.session = Some(v.to_string()),
                _ => {}
            }
        }
        r
    }

    pub fn save(user: &str, session: Option<&str>) {
        let Some(path) = path() else {
            return;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let content = format!("user={user}\nsession={}\n", session.unwrap_or(""));
        if let Err(err) = std::fs::write(&path, content) {
            log::debug!("cannot remember last login in {}: {err}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_remembered_state() {
        let r = state::parse("user=egehan\nsession=koon-shell\n");
        assert_eq!(r.user.as_deref(), Some("egehan"));
        assert_eq!(r.session.as_deref(), Some("koon-shell"));
        assert!(state::parse("user=\n").user.is_none());
    }
}
