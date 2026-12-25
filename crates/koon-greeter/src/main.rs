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
use koon_core::clock::{self, Precision};
use koon_core::config::{self, Config, GreeterConfig};
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::network::{self, NetworkStatus};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::keyboard as kb;
use koon_core::sessions::{self, Session};
use koon_core::theme::{self, metrics, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{self, PasswordLook, truncate};

/// Width of the open session list.
const SESSIONS_WIDTH: f32 = 360.0;
/// Spinner speed in turns per second (greetd busy).
const SPIN_SPEED: f32 = 1.1;

use greetd::Step;

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const ANSWER: &str = "Answer";
    pub const USERNAME: &str = "User name";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Logging in…";
    pub const SESSION: &str = "Session";
    pub const NO_USERNAME: &str = "Enter a user name";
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
        default_text_size: metrics::FONT_MD.into(),
        antialiasing: true,
        ..Default::default()
    })
    .run()
}

type SharedClient = Arc<Mutex<Option<greetd::Client>>>;

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Clock(DateTime<Local>),
    Frame(Instant),
    Battery(Option<Battery>),
    Network(NetworkStatus),
    SelectUser(usize),
    Username(String),
    Input(String),
    Submit,
    Step(Result<Step, String>),
    Started(Result<(), String>),
    Typed(Option<String>, bool),
    /// The Caps Lock key was pressed.
    CapsLock,
    Caps(Option<bool>),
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
            caps: false,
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
                let mut t = Tween::new(0.0, anim::SLOW, Easing::Smooth);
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
            Task::perform(kb::caps_lock(Duration::ZERO), Message::Caps),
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
            Subscription::run_with(Precision::of(&self.config.clock_format), |p| {
                clock::stream(*p)
            })
            .map(Message::Clock),
            Subscription::run(battery::stream).map(Message::Battery),
            Subscription::run(network::stream).map(Message::Network),
            event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape),
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::CapsLock),
                    ..
                }) => Some(Message::CapsLock),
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
            Message::Clock(now) => {
                self.now = now;
                Task::none()
            }
            Message::CapsLock => Task::perform(kb::caps_lock(kb::CAPS_LED_DELAY), Message::Caps),
            Message::Caps(caps) => {
                if let Some(caps) = caps {
                    self.caps = caps;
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
            Message::Battery(battery) => {
                self.battery = battery;
                Task::none()
            }
            Message::Network(network) => {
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
                    && let Err(err) = c.cancel()
                {
                    log::warn!("cannot cancel the login: {err}");
                    // Reconnect next time.
                    *guard = None;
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
            self.error = Some(strings::NO_USERNAME.into());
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
        let clock = widgets::display_clock(
            &self.now,
            self.locale,
            &self.config.clock_format,
            &self.config.date_format,
            metrics::FONT_DISPLAY,
        );
        let o = self.open.value();
        let card = anim::transform(self.login_card())
            .scale(anim::lerp(0.96, 1.0, o))
            .translate(self.shake.offset(), anim::lerp(metrics::SPACE_4, 0.0, o));
        widgets::session_screen(
            self.wallpaper.as_deref(),
            clock,
            card.into(),
            self.session_picker(),
            self.status_bar(),
        )
    }

    fn login_card(&self) -> Element<'_, Message> {
        let user = self.users.get(self.user);
        let extra = match user {
            Some(_) => (self.users.len() > 1).then(|| self.user_strip()),
            None => Some(
                text_input(strings::USERNAME, &self.manual_user)
                    .on_input(Message::Username)
                    .padding([10.0, metrics::SPACE_3])
                    .size(metrics::FONT_LG)
                    .width(Length::Fill)
                    .style(theme::password_input(false))
                    .into(),
            ),
        };
        // An extra question of PAM (a one-time code, a new password) is
        // shown on the status line below the field.
        let (question, secret) = match &self.phase {
            Phase::Prompt { message, secret } => (Some(message.as_str()), *secret),
            Phase::Busy | Phase::Idle => (None, true),
        };
        let field = widgets::password_field(
            input_id(),
            match &self.phase {
                Phase::Busy => strings::CHECKING,
                Phase::Prompt { secret: false, .. } => strings::ANSWER,
                _ => strings::PASSWORD,
            },
            &self.input,
            PasswordLook {
                error: self.error.is_some(),
                busy: self.busy(),
                focus: self.glow.value(),
                revealed: self.revealed || !secret,
                spin: self.spin,
            },
            Message::Input,
            Message::Submit,
            secret.then_some(Message::ToggleReveal),
        );
        // Caps Lock doesn't hide a question that waits for an answer.
        let status = widgets::auth_status(
            self.error.as_deref(),
            (self.caps && secret && question.is_none()).then_some(strings::CAPS_LOCK),
            question.or(self.notes.last().map(String::as_str)),
        );
        widgets::login_card(user, extra, field, status)
    }

    /// Small avatars to switch between accounts.
    fn user_strip(&self) -> Element<'_, Message> {
        let mut strip = row![].spacing(metrics::SPACE_2).align_y(Alignment::Center);
        for (i, u) in self.users.iter().enumerate().take(8) {
            strip = strip.push(
                button(
                    column![
                        widgets::avatar(u.avatar.as_deref(), u.initial(), 32.0),
                        text(truncate(&u.name, 10)).size(metrics::FONT_XS).color(
                            if i == self.user {
                                palette::TEXT
                            } else {
                                palette::TEXT_MUTED
                            }
                        ),
                    ]
                    .spacing(metrics::SPACE_1)
                    .align_x(Alignment::Center),
                )
                .padding(metrics::SPACE_2)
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
            container(
                row![
                    icons::symbolic(symbolic::SETTINGS, 16.0, palette::TEXT_SECONDARY),
                    text(strings::SESSION)
                        .size(metrics::FONT_SM)
                        .color(palette::TEXT_SECONDARY),
                    text(current.name.clone()).size(metrics::FONT_MD),
                    icons::symbolic(chevron, 14.0, palette::TEXT_SECONDARY),
                ]
                .spacing(metrics::SPACE_2)
                .align_y(Alignment::Center),
            )
            .center_y(Length::Fill),
        )
        .height(Length::Fixed(metrics::TARGET))
        .padding([0.0, metrics::SPACE_4])
        .style(theme::glass_button(0.0))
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
                            text(s.name.clone()).size(metrics::FONT_MD),
                            text(truncate(s.comment.as_deref().unwrap_or(&s.exec), 48))
                                .size(metrics::FONT_XS)
                                .color(palette::TEXT_MUTED),
                        ]
                    ]
                    .spacing(metrics::SPACE_3)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .padding([metrics::SPACE_1, metrics::SPACE_3])
                .style(theme::list_row(i == self.session))
                .on_press(Message::SelectSession(i)),
            );
        }
        let card = widgets::popover_card(
            scrollable(list)
                .direction(widgets::thin_scrollbar())
                .height(Length::Shrink)
                .style(theme::thin_scrollable),
        )
        .padding(metrics::SPACE_1)
        .width(Length::Fixed(SESSIONS_WIDTH))
        .max_height(320);
        column![card, header]
            .spacing(metrics::SPACE_2)
            .align_x(Alignment::Center)
            .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let mut items = widgets::system_pills(self.battery, self.layout.clone(), &self.network);
        for (action, icon) in [
            (SessionAction::Suspend, symbolic::SUSPEND),
            (SessionAction::Reboot, symbolic::RESTART),
            (SessionAction::PowerOff, symbolic::POWER),
        ] {
            items = items.push(
                button(container(icons::symbolic(icon, 16.0, palette::TEXT)).center(Length::Fill))
                    .width(Length::Fixed(metrics::TARGET))
                    .height(Length::Fixed(metrics::TARGET))
                    .padding(0)
                    .style(theme::glass_button(0.0))
                    .on_press(Message::Power(action)),
            );
        }
        items.into()
    }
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
