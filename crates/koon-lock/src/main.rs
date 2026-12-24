//! koon-lock: the Kōon lock screen.
//!
//! Locks the session with the Wayland `ext-session-lock-v1` protocol
//! (`iced_sessionlock`): the compositor hides every window, routes all input
//! to us and keeps the screen locked even if this process dies. One lock
//! surface is shown per output.
//!
//! Layout: the wallpaper (or the Kōon gradient) under a dark veil with a
//! softly breathing sky/indigo light behind the centre; a large clock and
//! the date at the top; glass status capsules (battery, keyboard layout,
//! network) in the top-right corner; a centred glass card with the ringed
//! avatar, the user's name and the password field (show/hide eye, spinner
//! while PAM checks, Caps Lock warning); the now-playing card and a small
//! power bar (Suspend / Restart / Power Off, each asking for a second
//! click) at the bottom.
//!
//! The password is verified through Linux-PAM (`koon_core::pam`, service
//! `[lock].pam_service`, default `koon-lock`) on a blocking thread. A wrong
//! password paints the field red, shakes the login card briefly and shows
//! PAM's message; the right one unlocks. The card rises and scales in when
//! the lock appears and the password field's focus ring fades in.
//! Running `koon-lock` while already locked does nothing.

use std::f32::consts::TAU;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, column, container, row, stack, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_sessionlock::to_session_message;
use koon_core::anim::{self, Easing, Shake, Tween, spring};
use koon_core::config::{self, Config, LockConfig};
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::mpris::{self, MediaCommand, MediaInfo};
use koon_core::dbus::network::{self, NetworkStatus};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::symbolic;
use koon_core::keyboard as kb;
use koon_core::pam::{self, Secret};
use koon_core::theme::{self, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{self, PasswordLook, truncate};

mod readiness;

/// How long a power button waits for its confirming second click.
const CONFIRM_WINDOW: Duration = Duration::from_secs(4);
/// One breath of the ambient light (swell and fade).
const BREATH_PERIOD: f32 = 7.0;
/// The breathing light is redrawn at this rate, not every frame: it moves
/// slowly enough, and a locked screen should stay cheap.
const BREATH_STEP: Duration = Duration::from_millis(100);
/// Spinner speed in turns per second.
const SPIN_SPEED: f32 = 1.1;
/// Width of the login card.
const CARD_WIDTH: f32 = widgets::PASSWORD_WIDTH + 48.0 + 64.0;

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Checking…";
    pub const WRONG: &str = "Incorrect password";
    pub const NO_PAM: &str = "PAM is unavailable; cannot verify the password";
    pub const UNKNOWN_USER: &str = "Unknown user";
    pub const CONFIRM_SUSPEND: &str = "Click again to sleep";
    pub const CONFIRM_REBOOT: &str = "Click again to restart";
    pub const CONFIRM_POWER_OFF: &str = "Click again to power off";
    pub const OFFLINE: &str = "Offline";
    pub const WIRED: &str = "Wired";
}

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-lock-password")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    if std::env::args_os().nth(1).as_deref() == Some("--wait-locked".as_ref()) {
        return readiness::wait_locked()
            .map_err(|err| format!("koon-lock: lock confirmation failed: {err}").into());
    }
    let _instance = match readiness::Instance::acquire() {
        Ok(None) => return Ok(()),
        Ok(instance) => instance,
        Err(err) => {
            // Manual locking must still work if readiness IPC is unavailable.
            log::warn!("lock IPC unavailable: {err}");
            None
        }
    };
    iced_sessionlock::disable_clipboard();

    iced_sessionlock::application(Lock::new, Lock::update, Lock::view)
        .theme(|_: &Lock| theme::theme())
        .style(|_: &Lock, _| iced::theme::Style {
            background_color: palette::BASE,
            text_color: palette::TEXT,
        })
        .subscription(Lock::subscription)
        .settings(iced_sessionlock::Settings {
            default_text_size: 14.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()?;
    Ok(())
}

#[to_session_message]
#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Tick,
    Frame(Instant),
    Breath(Instant),
    Password(String),
    Submit,
    AuthResult(Result<(), String>),
    Typed(Option<String>, bool),
    Escape,
    ToggleReveal,
    Battery(Option<Battery>),
    Network(NetworkStatus),
    Media(Option<MediaInfo>),
    MediaCommand(MediaCommand),
    /// Click on a power button: the first arms it, the second (within
    /// [`CONFIRM_WINDOW`]) performs the action.
    Power(SessionAction),
    Done(Result<(), String>),
}

struct Lock {
    config: LockConfig,
    locale: Locale,
    now: DateTime<Local>,
    started: Instant,
    user: Option<UserAccount>,
    service: String,
    wallpaper: Option<PathBuf>,
    password: String,
    revealed: bool,
    checking: bool,
    error: Option<String>,
    caps: bool,
    battery: Option<Battery>,
    network: NetworkStatus,
    media: Option<MediaInfo>,
    /// Power button waiting for its confirming click, and since when.
    armed: Option<(SessionAction, Instant)>,
    /// Red tint of the armed power button (0..1).
    arm: Tween,
    /// Ambient light, 0..1 (a slow sine).
    breath: f32,
    /// Spinner angle while PAM is checking.
    spin: f32,
    spin_start: Instant,
    /// Login card entrance (scale 0.96 → 1, rise).
    open: Tween,
    /// Focus ring of the password field.
    glow: Tween,
    shake: Shake,
}

impl Lock {
    fn new() -> (Self, Task<Message>) {
        let full = Config::load();
        theme::apply(&full.appearance);
        koon_core::accent::init();
        let config = full.lock;
        let now = Instant::now();
        let lock = Lock {
            service: pam::resolve_service(&config.pam_service),
            wallpaper: config::wallpaper_path(&config.wallpaper),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            started: now,
            user: users::current_user(),
            password: String::new(),
            revealed: false,
            checking: false,
            error: (!pam::available()).then(|| strings::NO_PAM.to_string()),
            caps: kb::caps_lock_led().unwrap_or(false),
            battery: None,
            network: NetworkStatus::Unknown,
            media: None,
            armed: None,
            arm: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            breath: 0.0,
            spin: 0.0,
            spin_start: now,
            open: entrance(),
            glow: glow_in(),
            shake: Shake::new(),
            config,
        };
        let boot = Task::batch([
            iced::widget::operation::focus(input_id()),
            Task::perform(battery::status(), Message::Battery),
            Task::perform(network::status(), Message::Network),
            Task::perform(mpris::current(), Message::Media),
        ]);
        (lock, boot)
    }

    fn subscription(&self) -> Subscription<Message> {
        let animating = self.open.is_animating()
            || self.glow.is_animating()
            || self.shake.is_animating()
            || self.arm.is_animating()
            || self.checking;
        Subscription::batch([
            anim::frames(animating, Message::Frame),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            iced::time::every(BREATH_STEP).map(Message::Breath),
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

    fn disarm(&mut self) {
        self.armed = None;
        self.arm.set(0.0);
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Tick => {
                self.now = Local::now();
                if let Some(caps) = kb::caps_lock_led() {
                    self.caps = caps;
                }
                if self
                    .armed
                    .is_some_and(|(_, since)| since.elapsed() > CONFIRM_WINDOW)
                {
                    self.disarm();
                }
                // Battery and network every 10 s, media every 2 s.
                let secs = self.now.timestamp();
                let mut tasks = Vec::new();
                if secs % 10 == 0 {
                    tasks.push(Task::perform(battery::status(), Message::Battery));
                    tasks.push(Task::perform(network::status(), Message::Network));
                }
                if secs % 2 == 0 {
                    tasks.push(Task::perform(mpris::current(), Message::Media));
                }
                Task::batch(tasks)
            }
            Message::Frame(now) => {
                self.open.tick(now);
                self.glow.tick(now);
                self.shake.tick(now);
                self.arm.tick(now);
                if self.checking {
                    let t = now.saturating_duration_since(self.spin_start).as_secs_f32();
                    self.spin = (t * SPIN_SPEED).fract() * TAU;
                }
                Task::none()
            }
            Message::Breath(now) => {
                let t = now.saturating_duration_since(self.started).as_secs_f32();
                self.breath = breath(t);
                Task::none()
            }
            Message::Password(p) => {
                self.password = p;
                if self.error.as_deref() != Some(strings::NO_PAM) {
                    self.error = None;
                }
                Task::none()
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = text.as_deref().and_then(|t| kb::caps_from_typed(t, shift)) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::Escape => {
                self.disarm();
                if !self.checking {
                    self.password.clear();
                }
                iced::widget::operation::focus(input_id())
            }
            Message::ToggleReveal => {
                self.revealed = !self.revealed;
                iced::widget::operation::focus(input_id())
            }
            Message::Submit => {
                if self.checking || self.password.is_empty() {
                    return Task::none();
                }
                let Some(user) = self.user.as_ref().map(|u| u.name.clone()) else {
                    self.error = Some(strings::UNKNOWN_USER.into());
                    return Task::none();
                };
                self.checking = true;
                self.spin_start = Instant::now();
                self.spin = 0.0;
                self.error = None;
                self.disarm();
                let secret = Secret::new(&std::mem::take(&mut self.password));
                let service = self.service.clone();
                Task::perform(pam::authenticate_async(service, user, secret), |r| {
                    Message::AuthResult(r.map_err(|e| e.0))
                })
            }
            Message::AuthResult(result) => {
                self.checking = false;
                match result {
                    Ok(()) => {
                        log::info!("unlocked");
                        Task::done(Message::UnLock)
                    }
                    Err(err) => {
                        log::info!("authentication failed: {err}");
                        self.error = Some(friendly_error(&err));
                        self.shake.trigger();
                        iced::widget::operation::focus(input_id())
                    }
                }
            }
            Message::Battery(b) => {
                self.battery = b;
                Task::none()
            }
            Message::Network(n) => {
                self.network = n;
                Task::none()
            }
            Message::Media(m) => {
                self.media = m;
                Task::none()
            }
            Message::MediaCommand(cmd) => match &self.media {
                Some(info) => {
                    let player = info.player.clone();
                    Task::perform(
                        async move { mpris::command(&player, cmd).await },
                        Message::Done,
                    )
                }
                None => Task::none(),
            },
            Message::Power(action) => {
                let confirmed = self
                    .armed
                    .is_some_and(|(a, since)| a == action && since.elapsed() <= CONFIRM_WINDOW);
                if confirmed {
                    self.disarm();
                    Task::batch([
                        Task::perform(
                            // Lock/Logout are never offered here; `lock_command` is unused.
                            async move { session::perform(action, "").await },
                            Message::Done,
                        ),
                        iced::widget::operation::focus(input_id()),
                    ])
                } else {
                    if self.armed.is_some_and(|(a, _)| a != action) {
                        // Another button was armed: move the tint at once.
                        self.arm.snap(0.0);
                    }
                    self.armed = Some((action, Instant::now()));
                    self.arm.set(1.0);
                    iced::widget::operation::focus(input_id())
                }
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::perform(mpris::current(), Message::Media)
            }
            Message::UnLock => Task::none(),
        }
    }

    fn view(&self, _id: iced::window::Id) -> Element<'_, Message> {
        let clock = container(widgets::display_clock(
            &self.now,
            self.locale,
            &self.config.clock_format,
            &self.config.date_format,
            80.0,
        ))
        .center_x(Length::Fill)
        .padding(iced::padding::top(56));

        let o = self.open.value();
        let card = anim::transform(self.login_card())
            .scale(anim::lerp(0.96, 1.0, o))
            .translate(self.shake.offset(), anim::lerp(18.0, 0.0, o));
        let center = container(card).center(Length::Fill);

        let mut bottom = column![].spacing(18).align_x(Alignment::Center);
        if let Some(info) = &self.media {
            bottom = bottom.push(
                container(widgets::media_card(info, Message::MediaCommand))
                    .width(Length::Fixed(420.0)),
            );
        }
        bottom = bottom.push(self.power_bar());
        let bottom = container(bottom)
            .center_x(Length::Fill)
            .padding(iced::padding::bottom(32));

        let status = container(self.status_bar())
            .width(Length::Fill)
            .align_right(Length::Fill)
            .padding(20);

        widgets::ambient_backdrop(
            self.wallpaper.as_deref(),
            self.breath,
            stack![column![clock, center, bottom].height(Length::Fill), status],
        )
    }

    fn login_card(&self) -> Element<'_, Message> {
        let (name, avatar) = match &self.user {
            Some(u) => (
                u.real_name.clone(),
                widgets::avatar_ringed(u.avatar.as_deref(), u.initial(), 88.0),
            ),
            None => (String::new(), widgets::avatar_ringed(None, '?', 88.0)),
        };

        let field = widgets::password_field(
            input_id(),
            if self.checking {
                strings::CHECKING
            } else {
                strings::PASSWORD
            },
            &self.password,
            PasswordLook {
                error: self.error.is_some(),
                busy: self.checking,
                glow: self.glow.value(),
                revealed: self.revealed,
                spin: self.spin,
            },
            Message::Password,
            Message::Submit,
            Some(Message::ToggleReveal),
        );

        let mut col = column![
            avatar,
            Space::new().height(Length::Fixed(4.0)),
            text(truncate(&name, 32)).size(19).font(widgets::SEMIBOLD),
            Space::new().height(Length::Fixed(10.0)),
            field,
        ]
        .spacing(6)
        .align_x(Alignment::Center);

        // Fixed-height status line so the card doesn't jump.
        let status: Element<'_, Message> = match (&self.error, self.caps) {
            (Some(err), _) => text(err.clone())
                .size(13)
                .style(theme::text_color(palette::DANGER))
                .into(),
            (None, true) => widgets::caps_lock_warning(strings::CAPS_LOCK),
            (None, false) => Space::new().into(),
        };
        col = col.push(
            container(status)
                .height(Length::Fixed(30.0))
                .center_y(Length::Fixed(30.0)),
        );
        if self.error.is_some() && self.caps {
            col = col.push(widgets::caps_lock_warning(strings::CAPS_LOCK));
        }
        container(col)
            .width(Length::Fixed(CARD_WIDTH))
            .padding(iced::Padding {
                top: 30.0,
                right: 32.0,
                bottom: 18.0,
                left: 32.0,
            })
            .style(theme::login_card)
            .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let mut items = row![].spacing(8).align_y(Alignment::Center);
        if let Some(bat) = self.battery {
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
            items = items.push(widgets::glass_pill(
                icon,
                format!("{}%", bat.percent),
                color,
            ));
        }
        items = items.push(widgets::glass_pill(
            symbolic::KEYBOARD,
            kb::layout_label(),
            palette::TEXT,
        ));
        if let Some((icon, label, color)) = network_look(&self.network) {
            items = items.push(widgets::glass_pill(icon, label, color));
        }
        items.into()
    }

    fn power_bar(&self) -> Element<'_, Message> {
        let mut bar = row![].spacing(12).align_y(Alignment::Center);
        for (action, icon, confirm) in [
            (
                SessionAction::Suspend,
                symbolic::SUSPEND,
                strings::CONFIRM_SUSPEND,
            ),
            (
                SessionAction::Reboot,
                symbolic::RESTART,
                strings::CONFIRM_REBOOT,
            ),
            (
                SessionAction::PowerOff,
                symbolic::POWER,
                strings::CONFIRM_POWER_OFF,
            ),
        ] {
            let armed = self.armed.is_some_and(|(a, _)| a == action);
            bar = bar.push(widgets::glass_action(
                icon,
                armed.then_some(confirm),
                if armed { self.arm.value() } else { 0.0 },
                Message::Power(action),
            ));
        }
        bar.into()
    }
}

/// Icon, label and colour of the network capsule (`None`: no
/// NetworkManager, nothing to say).
fn network_look(status: &NetworkStatus) -> Option<(&'static [u8], String, iced::Color)> {
    match status {
        NetworkStatus::Wifi { ssid, .. } => {
            Some((symbolic::WIFI, truncate(ssid, 18), palette::TEXT))
        }
        NetworkStatus::Wired { .. } => {
            Some((symbolic::ETHERNET, strings::WIRED.into(), palette::TEXT))
        }
        NetworkStatus::Other { name } => {
            Some((symbolic::ETHERNET, truncate(name, 18), palette::TEXT))
        }
        NetworkStatus::Disconnected => Some((
            symbolic::OFFLINE,
            strings::OFFLINE.into(),
            palette::TEXT_MUTED,
        )),
        NetworkStatus::Unknown => None,
    }
}

/// Ambient light level at `t` seconds: a slow sine between 0 and 1.
fn breath(t: f32) -> f32 {
    0.5 - 0.5 * (t / BREATH_PERIOD * TAU).cos()
}

/// Entrance of the login card: a critically damped spring (~310 ms).
fn entrance() -> Tween {
    let mut t = Tween::spring(0.0, spring::SMOOTH);
    t.set(1.0);
    t
}

/// Focus ring fading in slightly after the card.
fn glow_in() -> Tween {
    let mut t = Tween::new(0.0, Duration::from_millis(420), Easing::Smooth);
    t.set(1.0);
    t
}

/// PAM's generic strings are cryptic ("Authentication failure").
fn friendly_error(err: &str) -> String {
    let lower = err.to_lowercase();
    if lower.contains("authentication failure") || lower.contains("auth_err") {
        strings::WRONG.to_string()
    } else {
        err.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_pam_failure_to_friendly_text() {
        assert_eq!(friendly_error("Authentication failure"), strings::WRONG);
        assert_eq!(
            friendly_error("Account locked due to 3 failed logins"),
            "Account locked due to 3 failed logins"
        );
    }

    #[test]
    fn breath_stays_in_range_and_loops() {
        for i in 0..100 {
            let b = breath(i as f32 * 0.37);
            assert!((0.0..=1.0).contains(&b));
        }
        assert!(breath(0.0).abs() < 1e-6);
        assert!((breath(BREATH_PERIOD / 2.0) - 1.0).abs() < 1e-5);
    }

    #[test]
    fn network_capsule_is_hidden_without_networkmanager() {
        assert!(network_look(&NetworkStatus::Unknown).is_none());
        assert!(network_look(&NetworkStatus::Disconnected).is_some());
    }
}
