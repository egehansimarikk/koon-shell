//! koon-lock: the Kōon lock screen.
//!
//! Locks the session with the Wayland `ext-session-lock-v1` protocol
//! (`iced_sessionlock`): the compositor hides every window, routes all input
//! to us and keeps the screen locked even if this process dies. One lock
//! surface is shown per output.
//!
//! Layout: the wallpaper (or the Kōon gradient) under a dark veil; a large
//! clock and the date at the top; glass status capsules (battery, keyboard layout,
//! network) in the top-right corner; a centred glass card with the ringed
//! avatar, the user's name and the password field (show/hide eye, spinner
//! while PAM checks, Caps Lock warning; the same field as in
//! `koon-polkit-agent`); the now-playing card and a small
//! power bar (Suspend / Restart / Power Off, each asking for a second
//! click) at the bottom.
//!
//! The password is verified through Linux-PAM (`koon_core::pam`, service
//! `[lock].pam_service`, default `koon-lock`) on a blocking thread. A wrong
//! password paints the field red, shakes the login card briefly and shows
//! PAM's message; the right one unlocks. The card rises and scales in when
//! the lock appears and the password field's focus ring fades in.
//! Clock, battery, network and media are followed as events; nothing polls
//! while the screen is locked.
//! Running `koon-lock` while already locked does nothing.
//!
//! PAM may wait for something else than the password (a finger on the reader,
//! a server that is down). Its messages are shown as they come, and after
//! [`SLOW`] Escape gives the check up, so the password can be tried again.
//!
//! The lock screen itself runs in a child process (`--locker`) that is
//! replaced if it crashes ([`supervise`]).

use std::f32::consts::TAU;
use std::fs::File;
use std::io::{self, Write};
use std::os::fd::AsFd;
use std::os::unix::fs::MetadataExt;
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{column, container, row};
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_sessionlock::to_session_message;
use koon_core::anim::{self, Easing, Shake, Tween, spring};
use koon_core::clock::{self, Precision};
use koon_core::config::{self, Config, LockConfig};
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::mpris::{self, MediaCommand, MediaInfo};
use koon_core::dbus::network::{self, NetworkStatus};
use koon_core::dbus::session::{self, SessionAction};
use koon_core::icons::symbolic;
use koon_core::keyboard as kb;
use koon_core::pam::{self, Progress, Secret};
use koon_core::theme::{self, metrics, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{self, PasswordLook};
use sessionlockev::LockChange;

mod readiness;
mod supervise;

/// How long a power button waits for its confirming second click.
const CONFIRM_WINDOW: Duration = Duration::from_secs(4);
/// A password check that takes this long can be given up with Escape. Must be
/// longer than PAM's delay after a wrong password (2 to 3 s), which Escape
/// would skip otherwise.
const SLOW: Duration = Duration::from_secs(5);
const ALERT_TIME: Duration = Duration::from_millis(500);
/// Spinner speed in turns per second.
const SPIN_SPEED: f32 = 1.1;
/// UI strings.
mod strings {
    pub const PASSWORD: &str = "Password";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CHECKING: &str = "Checking…";
    pub const WRONG: &str = "Incorrect password";
    pub const SLOW: &str = "Still checking. Press Esc to try again";
    pub const NO_PAM: &str = "PAM is unavailable; cannot verify the password";
    pub const UNKNOWN_USER: &str = "Unknown user";
    pub const CONFIRM_SUSPEND: &str = "Click again to sleep";
    pub const CONFIRM_REBOOT: &str = "Click again to restart";
    pub const CONFIRM_POWER_OFF: &str = "Click again to power off";
}

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-lock-password")
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    let mut args = std::env::args().skip(1);
    let option = args.next().unwrap_or_default();
    match option.as_str() {
        "--locker" => return show(),
        "--check" => {
            let (service, user) = args.next().zip(args.next()).ok_or("no user given")?;
            return check_password(&service, &user);
        }
        _ => {}
    }
    let own = compositor();
    let running = || own.is_some() && compositor() == own;
    let result = match option.as_str() {
        "--wait-locked" => readiness::wait_locked(),
        _ => supervise::run(locker, running, std::thread::sleep),
    };
    result.map_err(|err| {
        if option != "--quiet" && running() {
            alert(&err.to_string());
        }
        format!("koon-lock: {err}").into()
    })
}

/// Say on screen that it isn't locked. Whoever waits for this process
/// (swayidle, before a suspend) isn't kept waiting for long.
fn alert(why: &str) {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build();
    if let Ok(runtime) = runtime {
        let alert = session::alert_not_locked(why);
        let _ = runtime.block_on(async { tokio::time::timeout(ALERT_TIME, alert).await });
    }
}

/// The lock screen itself.
fn show() -> Result<(), Box<dyn std::error::Error>> {
    if let Err(err) = report_lock_state() {
        log::warn!("cannot report the lock state: {err}");
    }
    let _instance = match readiness::Instance::enter() {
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
            default_text_size: metrics::FONT_MD.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()?;
    Ok(())
}

/// Check a password for a lock screen ([`pam::check`]).
fn check_password(service: &str, user: &str) -> Result<(), Box<dyn std::error::Error>> {
    let input = File::from(io::stdin().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdin(File::open("/dev/null")?)?;
    pam::serve(service, user, input, take_stdout()?)?;
    Ok(())
}

/// This program, started with `option`.
fn this_program(option: &str) -> Command {
    // The file may have been replaced by an update since we started.
    let program = std::env::current_exe()
        .ok()
        .filter(|path| path.exists())
        .unwrap_or_else(|| "/proc/self/exe".into());
    let mut command = Command::new(program);
    command.arg(option);
    command
}

/// The child that shows the lock screen.
fn locker() -> Command {
    let mut command = this_program("--locker");
    command.stdin(Stdio::null());
    command
}

/// The running compositor, told apart by its Wayland socket: the next session
/// can have another one of the same name.
fn compositor() -> Option<(u64, i64, i64)> {
    let display = std::env::var_os("WAYLAND_DISPLAY").unwrap_or_else(|| "wayland-0".into());
    let runtime = std::env::var_os("XDG_RUNTIME_DIR").unwrap_or_default();
    // An absolute WAYLAND_DISPLAY replaces the directory.
    let path = PathBuf::from(runtime).join(display);
    UnixStream::connect(&path).ok()?;
    let socket = path.metadata().ok()?;
    Some((socket.ino(), socket.ctime(), socket.ctime_nsec()))
}

/// Standard output for ourselves: what PAM modules print there, or programs
/// started from here, doesn't reach whoever reads it, nor keep it open.
fn take_stdout() -> io::Result<File> {
    let pipe = File::from(io::stdout().as_fd().try_clone_to_owned()?);
    rustix::stdio::dup2_stdout(File::options().write(true).open("/dev/null")?)?;
    Ok(pipe)
}

/// Tell the supervisor on standard output what becomes of the session lock.
fn report_lock_state() -> io::Result<()> {
    static REPORT: OnceLock<File> = OnceLock::new();
    let _ = REPORT.set(take_stdout()?);
    sessionlockev::on_change(|change| {
        let state = match change {
            LockChange::Requested => supervise::REQUESTED,
            LockChange::Refused => supervise::REFUSED,
            LockChange::Locked => supervise::LOCKED,
            LockChange::Unlocked => supervise::UNLOCKED,
        };
        if let Some(mut pipe) = REPORT.get()
            && let Err(err) = pipe.write_all(&[state])
        {
            log::warn!("cannot report the lock state: {err}");
        }
    });
    Ok(())
}

#[to_session_message]
#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Clock(DateTime<Local>),
    Frame(Instant),
    Password(String),
    Submit,
    /// From the password check with this number.
    Auth(u64, Progress),
    /// That check has been running for [`SLOW`].
    Slow(u64),
    Typed(Option<String>, bool),
    /// The Caps Lock key was pressed.
    CapsLock,
    Caps(Option<bool>),
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// [`CONFIRM_WINDOW`] of a power button may be over.
    Disarm,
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

struct Check {
    /// Running for longer than [`SLOW`].
    slow: bool,
    /// Dropping it ends the check.
    _task: iced::task::Handle,
}

struct Lock {
    config: LockConfig,
    locale: Locale,
    now: DateTime<Local>,
    user: Option<UserAccount>,
    service: String,
    wallpaper: Option<PathBuf>,
    password: String,
    revealed: bool,
    /// The running password check.
    check: Option<Check>,
    /// Number of the newest check; what older ones report is ignored.
    attempt: u64,
    /// What PAM says while it is checking.
    info: Option<String>,
    error: Option<String>,
    caps: bool,
    layout: String,
    battery: Option<Battery>,
    network: NetworkStatus,
    media: Option<MediaInfo>,
    /// Power button waiting for its confirming click, and since when.
    armed: Option<(SessionAction, Instant)>,
    /// Red tint of the armed power button (0..1).
    arm: Tween,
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
            user: users::current_user(),
            password: String::new(),
            revealed: false,
            check: None,
            attempt: 0,
            info: None,
            error: (!pam::available()).then(|| strings::NO_PAM.to_string()),
            caps: false,
            layout: kb::layout_label(),
            battery: None,
            network: NetworkStatus::Unknown,
            media: None,
            armed: None,
            arm: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            spin: 0.0,
            spin_start: now,
            open: entrance(),
            glow: glow_in(),
            shake: Shake::new(),
            config,
        };
        let boot = Task::batch([
            iced::widget::operation::focus(input_id()),
            Task::perform(kb::caps_lock(Duration::ZERO), Message::Caps),
        ]);
        (lock, boot)
    }

    fn subscription(&self) -> Subscription<Message> {
        let animating = self.open.is_animating()
            || self.glow.is_animating()
            || self.shake.is_animating()
            || self.arm.is_animating()
            || self.checking();
        Subscription::batch([
            anim::frames(animating, Message::Frame),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
            Subscription::run_with(Precision::of(&self.config.clock_format), |p| {
                clock::stream(*p)
            })
            .map(Message::Clock),
            Subscription::run(battery::stream).map(Message::Battery),
            Subscription::run(network::stream).map(Message::Network),
            Subscription::run(mpris::stream).map(Message::Media),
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

    fn checking(&self) -> bool {
        self.check.is_some()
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
            Message::Light(on) => {
                anim::set_light(on);
                Task::none()
            }
            Message::Disarm => {
                if self
                    .armed
                    .is_some_and(|(_, since)| since.elapsed() >= CONFIRM_WINDOW)
                {
                    self.disarm();
                }
                Task::none()
            }
            Message::Frame(now) => {
                self.open.tick(now);
                self.glow.tick(now);
                self.shake.tick(now);
                self.arm.tick(now);
                if self.checking() {
                    let t = now.saturating_duration_since(self.spin_start).as_secs_f32();
                    self.spin = (t * SPIN_SPEED).fract() * TAU;
                }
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
                if self.check.as_ref().is_none_or(|check| check.slow) {
                    self.check = None;
                    self.info = None;
                    self.password.clear();
                }
                iced::widget::operation::focus(input_id())
            }
            Message::ToggleReveal => {
                self.revealed = !self.revealed;
                iced::widget::operation::focus(input_id())
            }
            Message::Submit => {
                if self.checking() || self.password.is_empty() {
                    return Task::none();
                }
                let Some(user) = self.user.as_ref().map(|u| u.name.clone()) else {
                    self.error = Some(strings::UNKNOWN_USER.into());
                    return Task::none();
                };
                self.spin_start = Instant::now();
                self.spin = 0.0;
                self.error = None;
                self.disarm();
                let secret = Secret::new(&std::mem::take(&mut self.password));
                let mut helper = this_program("--check");
                helper.args([&self.service, &user]);
                self.attempt += 1;
                let attempt = self.attempt;
                let (check, task) = Task::run(pam::check(helper.into(), secret), move |progress| {
                    Message::Auth(attempt, progress)
                })
                .abortable();
                self.check = Some(Check {
                    slow: false,
                    _task: task.abort_on_drop(),
                });
                Task::batch([
                    check,
                    Task::future(async move {
                        tokio::time::sleep(SLOW).await;
                        Message::Slow(attempt)
                    }),
                ])
            }
            Message::Slow(attempt) | Message::Auth(attempt, _)
                if attempt != self.attempt || self.check.is_none() =>
            {
                Task::none()
            }
            Message::Slow(_) => {
                if let Some(check) = &mut self.check {
                    check.slow = true;
                }
                self.info = Some(strings::SLOW.into());
                Task::none()
            }
            Message::Auth(_, Progress::Message(text)) => {
                self.info = Some(text);
                Task::none()
            }
            Message::Auth(_, Progress::Done(result)) => {
                self.check = None;
                self.info = None;
                match result.map_err(|e| e.0) {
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
                    Task::batch([
                        Task::perform(tokio::time::sleep(CONFIRM_WINDOW), |()| Message::Disarm),
                        iced::widget::operation::focus(input_id()),
                    ])
                }
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::none()
            }
            Message::UnLock => Task::none(),
        }
    }

    fn view(&self, _id: iced::window::Id) -> Element<'_, Message> {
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

        let mut bottom = column![]
            .spacing(metrics::SPACE_4)
            .align_x(Alignment::Center);
        if let Some(info) = &self.media {
            bottom = bottom.push(
                container(widgets::media_card(info, Message::MediaCommand))
                    .width(Length::Fixed(metrics::DIALOG_WIDTH)),
            );
        }
        bottom = bottom.push(self.power_bar());

        widgets::session_screen(
            self.wallpaper.as_deref(),
            clock,
            card.into(),
            bottom.into(),
            widgets::system_pills(self.battery, self.layout.clone(), &self.network).into(),
        )
    }

    fn login_card(&self) -> Element<'_, Message> {
        let field = widgets::password_field(
            input_id(),
            if self.checking() {
                strings::CHECKING
            } else {
                strings::PASSWORD
            },
            &self.password,
            PasswordLook {
                error: self.error.is_some(),
                busy: self.checking(),
                focus: self.glow.value(),
                revealed: self.revealed,
                spin: self.spin,
            },
            Message::Password,
            Message::Submit,
            Some(Message::ToggleReveal),
        );

        let status = widgets::auth_status(
            self.error.as_deref(),
            self.caps.then_some(strings::CAPS_LOCK),
            self.info.as_deref(),
        );
        widgets::login_card(self.user.as_ref(), None, field, status)
    }

    fn power_bar(&self) -> Element<'_, Message> {
        let mut bar = row![].spacing(metrics::SPACE_3).align_y(Alignment::Center);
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

/// Entrance of the login card: a critically damped spring (~200 ms).
fn entrance() -> Tween {
    let mut t = Tween::spring(0.0, spring::SMOOTH);
    t.set(1.0);
    t
}

/// Focus ring fading in with the card.
fn glow_in() -> Tween {
    let mut t = Tween::new(0.0, anim::SLOW, Easing::Smooth);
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

    fn done(attempt: u64, result: Result<(), &str>) -> Message {
        let result = result.map_err(|e| pam::AuthError(e.into()));
        Message::Auth(attempt, Progress::Done(result))
    }

    /// A lock screen checking a password. The tasks are never run.
    fn checking() -> Lock {
        let mut lock = Lock::new().0;
        lock.user.get_or_insert_with(|| UserAccount {
            name: "someone".into(),
            real_name: "Someone".into(),
            uid: 1000,
            home: PathBuf::new(),
            avatar: None,
        });
        lock.password = "secret".into();
        let _ = lock.update(Message::Submit);
        assert!(lock.checking());
        lock
    }

    #[test]
    fn the_right_password_unlocks() {
        let mut lock = checking();
        let attempt = lock.attempt;
        assert_eq!(lock.update(done(attempt, Ok(()))).units(), 1);
        assert!(!lock.checking());
    }

    #[test]
    fn an_abandoned_check_never_unlocks() {
        let mut lock = checking();
        let old = lock.attempt;
        let _ = lock.update(Message::Slow(old));
        let _ = lock.update(Message::Escape);
        assert!(!lock.checking(), "Escape gives up a slow check");
        assert_eq!(lock.update(done(old, Ok(()))).units(), 0);

        // Nor does it disturb the next one.
        lock.password = "secret".into();
        let _ = lock.update(Message::Submit);
        let _ = lock.update(done(old, Err("no finger")));
        assert!(lock.checking());
        assert_eq!(lock.error, None);
    }

    /// Otherwise Escape would skip PAM's delay after a wrong password.
    #[test]
    fn a_check_cannot_be_given_up_early() {
        let mut lock = checking();
        let _ = lock.update(Message::Escape);
        assert!(lock.checking());
        // The timer of an earlier attempt doesn't count.
        let _ = lock.update(Message::Slow(lock.attempt - 1));
        let _ = lock.update(Message::Escape);
        assert!(lock.checking());
    }

    #[test]
    fn says_what_a_check_waits_for() {
        let mut lock = checking();
        let attempt = lock.attempt;
        let text = "Place your finger on the reader";
        let _ = lock.update(Message::Auth(attempt, Progress::Message(text.into())));
        assert_eq!(lock.info.as_deref(), Some(text));
        let _ = lock.update(Message::Slow(attempt));
        assert_eq!(lock.info.as_deref(), Some(strings::SLOW));
        let _ = lock.update(done(attempt, Err("Authentication failure")));
        assert_eq!(lock.info, None);
        assert_eq!(lock.error.as_deref(), Some(strings::WRONG));
    }

    #[test]
    fn maps_pam_failure_to_friendly_text() {
        assert_eq!(friendly_error("Authentication failure"), strings::WRONG);
        assert_eq!(
            friendly_error("Account locked due to 3 failed logins"),
            "Account locked due to 3 failed logins"
        );
    }
}
