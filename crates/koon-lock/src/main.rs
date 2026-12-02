//! koon-lock: the Kōon lock screen.
//!
//! Locks the session with the Wayland `ext-session-lock-v1` protocol
//! (`iced_sessionlock`): the compositor hides every window, routes all input
//! to us and keeps the screen locked even if this process dies. One lock
//! surface is shown per output.
//!
//! The password is verified through Linux-PAM (`koon_core::pam`, service
//! `[lock].pam_service`, default `koon-lock`) on a blocking thread. A wrong
//! password paints the field red and shows PAM's message; the right one
//! unlocks. Running `koon-lock` while already locked does nothing.

use std::path::PathBuf;
use std::time::Duration;

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, row, text};
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_sessionlock::to_session_message;
use koon_core::config::{self, Config, LockConfig};
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::mpris::{self, MediaCommand, MediaInfo};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::{self, symbolic};
use koon_core::pam::{self, Secret};
use koon_core::theme::{self, palette};
use koon_core::users::{self, UserAccount};
use koon_core::{ipc, keyboard as kb, widgets};

const IPC_NAME: &str = "lock";

/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Checking…";
    pub const WRONG: &str = "Incorrect password";
    pub const NO_PAM: &str = "PAM is unavailable; cannot verify the password";
}

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-lock-password")
}

fn main() -> Result<(), iced_sessionlock::Error> {
    koon_core::init_logging();
    iced_sessionlock::disable_clipboard();

    // Single instance: if a lock is already up, there is nothing to do.
    if ipc::send(IPC_NAME, "ping").is_ok() {
        log::info!("session is already locked");
        return Ok(());
    }
    if let Err(err) = ipc::serve(IPC_NAME, |_| {}) {
        log::warn!("lock IPC unavailable: {err}");
    }

    let result = iced_sessionlock::application(Lock::new, Lock::update, Lock::view)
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
        .run();
    ipc::cleanup(IPC_NAME);
    result
}

#[to_session_message]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Password(String),
    Submit,
    AuthResult(Result<(), String>),
    Typed(Option<String>, bool),
    ClearPassword,
    Battery(Option<Battery>),
    Media(Option<MediaInfo>),
    MediaCommand(MediaCommand),
    Power(SessionAction),
    Done(Result<(), String>),
}

struct Lock {
    config: LockConfig,
    locale: Locale,
    now: DateTime<Local>,
    user: Option<UserAccount>,
    service: String,
    wallpaper: Option<PathBuf>,
    password: String,
    checking: bool,
    error: Option<String>,
    caps: bool,
    battery: Option<Battery>,
    media: Option<MediaInfo>,
}

impl Lock {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load().lock;
        let lock = Lock {
            service: pam::resolve_service(&config.pam_service),
            wallpaper: config::wallpaper_path(&config.wallpaper),
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            user: users::current_user(),
            password: String::new(),
            checking: false,
            error: (!pam::available()).then(|| strings::NO_PAM.to_string()),
            caps: kb::caps_lock_led().unwrap_or(false),
            battery: None,
            media: None,
            config,
        };
        let boot = Task::batch([
            iced::widget::operation::focus(input_id()),
            Task::perform(battery::status(), Message::Battery),
            Task::perform(mpris::current(), Message::Media),
        ]);
        (lock, boot)
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::ClearPassword),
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

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tick => {
                self.now = Local::now();
                if let Some(caps) = kb::caps_lock_led() {
                    self.caps = caps;
                }
                // Battery every 10 s, media every 2 s.
                let secs = self.now.timestamp();
                let mut tasks = Vec::new();
                if secs % 10 == 0 {
                    tasks.push(Task::perform(battery::status(), Message::Battery));
                }
                if secs % 2 == 0 {
                    tasks.push(Task::perform(mpris::current(), Message::Media));
                }
                Task::batch(tasks)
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
            Message::ClearPassword => {
                if !self.checking {
                    self.password.clear();
                }
                iced::widget::operation::focus(input_id())
            }
            Message::Submit => {
                if self.checking || self.password.is_empty() {
                    return Task::none();
                }
                let Some(user) = self.user.as_ref().map(|u| u.name.clone()) else {
                    self.error = Some("Unknown user".into());
                    return Task::none();
                };
                self.checking = true;
                self.error = None;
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
                        iced::widget::operation::focus(input_id())
                    }
                }
            }
            Message::Battery(b) => {
                self.battery = b;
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
            Message::Power(action) => Task::perform(
                // Lock/Logout are never offered here; `lock_command` is unused.
                async move { session::perform(action, "").await },
                Message::Done,
            ),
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
        let top = row![Space::new().width(Length::Fill), self.status_bar()]
            .padding(20)
            .align_y(Alignment::Center);

        let center = container(self.login_box()).center(Length::Fill);

        let bottom: Element<'_, Message> = match &self.media {
            Some(info) => container(
                container(widgets::media_card(info, Message::MediaCommand))
                    .width(Length::Fixed(420.0)),
            )
            .center_x(Length::Fill)
            .padding(iced::padding::bottom(40))
            .into(),
            None => Space::new().height(Length::Fixed(40.0)).into(),
        };

        widgets::backdrop(
            self.wallpaper.as_deref(),
            column![top, center, bottom].height(Length::Fill),
        )
    }

    fn login_box(&self) -> Element<'_, Message> {
        let clock = widgets::clock_header(
            &self.now,
            self.locale,
            &self.config.clock_format,
            &self.config.date_format,
            96.0,
        );

        let (name, avatar) = match &self.user {
            Some(u) => (
                u.real_name.clone(),
                widgets::avatar(u.avatar.as_deref(), u.initial(), 88.0),
            ),
            None => (String::new(), widgets::avatar(None, '?', 88.0)),
        };

        let field = widgets::password_field(
            input_id(),
            if self.checking {
                strings::CHECKING
            } else {
                strings::PASSWORD
            },
            &self.password,
            self.error.is_some(),
            self.checking,
            Message::Password,
            Message::Submit,
        );

        let mut col = column![
            clock,
            Space::new().height(Length::Fixed(28.0)),
            avatar,
            text(name).size(18).font(widgets::SEMIBOLD),
            Space::new().height(Length::Fixed(6.0)),
            field,
        ]
        .spacing(8)
        .align_x(Alignment::Center);

        // Fixed-height status line so the layout doesn't jump.
        let status: Element<'_, Message> = match (&self.error, self.caps) {
            (Some(err), _) => text(err.clone()).size(13).color(palette::DANGER).into(),
            (None, true) => widgets::caps_lock_warning(strings::CAPS_LOCK),
            (None, false) => Space::new().into(),
        };
        col = col.push(
            container(status)
                .height(Length::Fixed(28.0))
                .center_y(Length::Fixed(28.0)),
        );
        if self.error.is_some() && self.caps {
            col = col.push(widgets::caps_lock_warning(strings::CAPS_LOCK));
        }
        col.into()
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
                _ => palette::TEXT,
            };
            items = items.push(widgets::status_pill(
                icon,
                format!("{}%", bat.percent),
                color,
            ));
        }
        items = items.push(widgets::status_pill(
            symbolic::KEYBOARD,
            kb::layout_label(),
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
}
