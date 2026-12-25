//! koon-polkit-agent: the Kōon administrator prompt.
//!
//! Registers with polkit as the session's authentication agent, so every
//! privileged action (updates, `pkexec`, services, disks…) asks through one
//! Kōon dialog. Runs as an iced_layershell daemon: no surface exists until
//! polkit asks.
//!
//! The dialog is modal: a dimmed overlay that takes the keyboard, with a
//! centred 420 px card that says what is about to happen (the kind of task,
//! polkit's message, the command or unit, the program that asked), who
//! authorises it, and a password field with a show/hide eye. Enter submits,
//! Esc cancels. A wrong password shakes the card and explains itself; PAM
//! messages and extra prompts (one-time codes, fingerprint hints) are shown
//! as they come. Requests that arrive meanwhile wait their turn.
//!
//! The password goes to polkit's own helper ([`helper`]) and nowhere else.
//!
//! `--demo` shows a sample request without polkit (the password is `koon`);
//! `--process PID` serves a single process, like `pkttyagent --process`.

mod agent;
mod helper;
mod request;

use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use futures::StreamExt;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, rich_text, row, span, text};
use iced::window::Id;
use iced::{Alignment, Element, Event, Font, Length, Subscription, Task, event};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Entrance, Shake, Tween};
use koon_core::config::Config;
use koon_core::icons;
use koon_core::keyboard as kb;
use koon_core::pam::Secret;
use koon_core::theme::{self, metrics, palette};
use koon_core::users::{self, UserAccount};
use koon_core::widgets::{self, PasswordLook, SEMIBOLD, truncate};

use agent::{AgentEvent, Subject};
use helper::HelperEvent;
use request::{Category, Outcome, Reply, Request, elide_middle};

/// Width of the dialog card.
const CARD_PADDING: f32 = 20.0;
/// Spinner speed in turns per second.
const SPIN_SPEED: f32 = 1.1;
/// Commands longer than this lose their middle.
const TARGET_CHARS: usize = 132;

/// UI strings.
mod strings {
    use super::Category;

    pub const PASSWORD: &str = "Password";
    pub const CHECKING: &str = "Checking…";
    pub const WRONG: &str = "Incorrect password, please try again";
    pub const UNAVAILABLE: &str = "The authentication service is not available";
    pub const CAPS_LOCK: &str = "Caps Lock is on";
    pub const CANCEL: &str = "Cancel";
    pub const AUTHENTICATE: &str = "Authenticate";
    pub const TARGET: &str = "Target";
    pub const COMMAND: &str = "Command";
    pub const REQUESTED_BY: &str = "Requested by";
    pub const ACTION: &str = "Action";
    pub const CHANGE: &str = "Change";
    pub const ADMINISTRATOR: &str = "Administrator";

    pub fn title(category: Category) -> &'static str {
        match category {
            Category::Updates => "Install or update software",
            Category::Command => "Run a command as administrator",
            Category::Services => "Manage system services",
            Category::Network => "Change network settings",
            Category::Storage => "Manage disks",
            Category::Power => "Change the power state",
            Category::Accounts => "Manage user accounts",
            Category::Admin => "Administrator access",
        }
    }
}

fn input_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-polkit-password")
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mode {
    Agent(Subject),
    Demo,
}

static MODE: OnceLock<Mode> = OnceLock::new();
/// Why the agent stopped, if it had to.
static FAILURE: OnceLock<String> = OnceLock::new();

fn parse_args(args: impl Iterator<Item = String>) -> Result<Mode, String> {
    let mut mode = Mode::Agent(Subject::Session);
    let mut args = args;
    while let Some(arg) = args.next() {
        mode = match arg.as_str() {
            "--demo" => Mode::Demo,
            "--process" => {
                let pid = args.next().and_then(|v| v.parse().ok());
                Mode::Agent(Subject::Process(pid.ok_or("--process needs a PID")?))
            }
            other => return Err(format!("unknown option: {other}")),
        };
    }
    Ok(mode)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    let mode = parse_args(std::env::args().skip(1))?;
    let _ = MODE.set(mode);
    // The password must never reach the clipboard.
    iced_layershell::disable_clipboard();

    daemon(App::new, "koon-polkit-agent", App::update, App::view)
        .theme(|_: &App, _| theme::theme())
        .style(theme::transparent_surface)
        .subscription(App::subscription)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                start_mode: StartMode::Background,
                ..Default::default()
            },
            default_text_size: 13.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()?;
    match FAILURE.get() {
        Some(err) => Err(format!("no polkit authentication agent: {err}").into()),
        None => Ok(()),
    }
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Agent(AgentEvent),
    /// From the helper conversation with this number.
    Helper(u64, HelperEvent),
    Frame(Instant),
    Password(String),
    Submit,
    Cancel,
    ToggleReveal,
    /// Authenticate as the next account in the list.
    NextAccount,
    Typed(Option<String>, bool),
    CapsLock,
    Caps(Option<bool>),
    WindowClosed(Id),
    ReloadConfig,
    WallAccent(u32),
    Light(bool),
}

/// What PAM is waiting for.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Prompt {
    text: String,
    echo: bool,
}

impl Prompt {
    /// Anything but the plain password prompt is worth showing.
    fn placeholder(&self) -> &str {
        let text = self.text.trim_end_matches([':', ' ']);
        if text.is_empty() || (!self.echo && is_password_prompt(text)) {
            strings::PASSWORD
        } else {
            text
        }
    }
}

fn is_password_prompt(text: &str) -> bool {
    let lower = text.to_lowercase();
    ["password", "parola", "passwort", "mot de passe"]
        .iter()
        .any(|word| lower.contains(word))
}

/// A running helper conversation; dropping it ends the helper.
struct Conversation {
    answers: UnboundedSender<Secret>,
    _task: iced::task::Handle,
    /// An answer was sent, so a failure means "wrong password".
    answered: bool,
}

/// The request on screen.
struct Dialog {
    request: Request,
    account: usize,
    conversation: Option<Conversation>,
    prompt: Option<Prompt>,
    /// Submitted before PAM asked for it.
    pending: Option<Secret>,
    password: String,
    revealed: bool,
    checking: bool,
    error: Option<String>,
    info: Option<String>,
    /// PAM's own explanation of the failure that is about to follow.
    pam_error: Option<String>,
}

impl Dialog {
    fn new(request: Request) -> Self {
        Dialog {
            request,
            account: 0,
            conversation: None,
            prompt: None,
            pending: None,
            password: String::new(),
            revealed: false,
            checking: false,
            error: None,
            info: None,
            pam_error: None,
        }
    }

    fn account(&self) -> &UserAccount {
        &self.request.accounts[self.account]
    }

    fn placeholder(&self) -> &str {
        if self.checking {
            strings::CHECKING
        } else {
            self.prompt
                .as_ref()
                .map_or(strings::PASSWORD, Prompt::placeholder)
        }
    }

    /// One-time codes are typed in the clear.
    fn echo(&self) -> bool {
        self.prompt.as_ref().is_some_and(|p| p.echo)
    }

    /// Forget everything typed or learnt for the previous conversation.
    fn reset(&mut self) {
        self.conversation = None;
        self.prompt = None;
        self.pending = None;
        self.checking = false;
        self.info = None;
        self.pam_error = None;
    }
}

struct App {
    dialog: Option<Dialog>,
    queue: VecDeque<Request>,
    surface: Option<Id>,
    /// Number of the newest helper conversation; events of older ones are
    /// ignored.
    attempt: u64,
    caps: bool,
    enter: Entrance,
    glow: Tween,
    shake: Shake,
    spin: f32,
    spin_start: Instant,
    /// Frames left in which to focus the field (the surface doesn't exist
    /// yet when the opening task runs).
    focus_frames: u8,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        theme::apply(&Config::load().appearance);
        koon_core::accent::init();
        let app = App {
            dialog: None,
            queue: VecDeque::new(),
            surface: None,
            attempt: 0,
            caps: false,
            enter: Entrance::new(),
            glow: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            shake: Shake::new(),
            spin: 0.0,
            spin_start: Instant::now(),
            focus_frames: 0,
        };
        let task = match MODE.get() {
            Some(Mode::Demo) => match demo_request() {
                Some(request) => Task::done(Message::Agent(AgentEvent::Begin(Box::new(request)))),
                None => iced::exit(),
            },
            _ => Task::none(),
        };
        (app, task)
    }

    fn checking(&self) -> bool {
        self.dialog.as_ref().is_some_and(|d| d.checking)
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
            iced::window::close_events().map(Message::WindowClosed),
        ];
        if let Some(Mode::Agent(subject)) = MODE.get() {
            subs.push(
                Subscription::run_with(subject.clone(), |s| agent::stream(s.clone()))
                    .map(Message::Agent),
            );
        }
        if self.dialog.is_some() {
            subs.push(anim::frames(
                self.enter.is_animating()
                    || self.glow.is_animating()
                    || self.shake.is_animating()
                    || self.focus_frames > 0
                    || self.checking(),
                Message::Frame,
            ));
            subs.push(event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Cancel),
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
            }));
        }
        Subscription::batch(subs)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Agent(AgentEvent::Begin(request)) => {
                self.queue.push_back(*request);
                if self.dialog.is_some() {
                    Task::none()
                } else {
                    self.next()
                }
            }
            Message::Agent(AgentEvent::Cancel(cookie)) => {
                self.queue.retain(|r| r.cookie != cookie);
                match &self.dialog {
                    Some(d) if d.request.cookie == cookie => self.finish(Outcome::Cancelled),
                    _ => Task::none(),
                }
            }
            Message::Agent(AgentEvent::AlreadyServed) => {
                log::warn!(
                    "another polkit agent already serves this session; leaving it to that one"
                );
                iced::exit()
            }
            Message::Agent(AgentEvent::Failed(err)) => {
                // The session script starts a new agent.
                let _ = FAILURE.set(err);
                iced::exit()
            }
            Message::Helper(attempt, event) if attempt == self.attempt => self.on_helper(event),
            Message::Helper(..) => Task::none(),
            Message::Frame(now) => {
                self.enter.tick(now);
                self.glow.tick(now);
                self.shake.tick(now);
                if self.checking() {
                    let t = now.saturating_duration_since(self.spin_start).as_secs_f32();
                    self.spin = (t * SPIN_SPEED).fract() * TAU;
                }
                if self.focus_frames > 0 {
                    self.focus_frames -= 1;
                    return iced::widget::operation::focus(input_id());
                }
                Task::none()
            }
            Message::Password(value) => {
                if let Some(d) = &mut self.dialog {
                    d.password = value;
                    d.error = None;
                }
                Task::none()
            }
            Message::Submit => self.submit(),
            Message::Cancel => self.finish(Outcome::Cancelled),
            Message::ToggleReveal => {
                if let Some(d) = &mut self.dialog {
                    d.revealed = !d.revealed;
                }
                iced::widget::operation::focus(input_id())
            }
            Message::NextAccount => {
                let Some(d) = &mut self.dialog else {
                    return Task::none();
                };
                if d.checking || d.request.accounts.len() < 2 {
                    return Task::none();
                }
                d.account = (d.account + 1) % d.request.accounts.len();
                d.error = None;
                d.password.clear();
                Task::batch([
                    self.start_conversation(),
                    iced::widget::operation::focus(input_id()),
                ])
            }
            Message::Typed(text, shift) => {
                if let Some(caps) = text.as_deref().and_then(|t| kb::caps_from_typed(t, shift)) {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::CapsLock => read_caps(kb::CAPS_LED_DELAY),
            Message::Caps(caps) => {
                if let Some(caps) = caps {
                    self.caps = caps;
                }
                Task::none()
            }
            Message::WindowClosed(id) => {
                if self.surface == Some(id) {
                    // Taken away by the compositor (the output is gone).
                    self.surface = None;
                    return self.finish(Outcome::Cancelled);
                }
                Task::none()
            }
            Message::ReloadConfig => {
                theme::apply(&Config::load().appearance);
                Task::none()
            }
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Light(on) => {
                anim::set_light(on);
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Show the next queued request, or close the surface when none is left.
    fn next(&mut self) -> Task<Message> {
        self.dialog = self.queue.pop_front().map(Dialog::new);
        if self.dialog.is_none() {
            return match self.surface.take() {
                Some(id) => Task::done(Message::RemoveWindow(id)),
                None => Task::none(),
            };
        }
        self.focus_frames = 3;
        let open = if self.surface.is_none() {
            self.enter.start();
            self.glow.snap(0.0);
            self.glow.set(1.0);
            let id = Id::unique();
            self.surface = Some(id);
            Task::done(Message::NewLayerShell {
                settings: surface_settings(),
                id,
            })
        } else {
            Task::none()
        };
        Task::batch([open, self.start_conversation(), read_caps(Duration::ZERO)])
    }

    /// Answer polkit and move on.
    fn finish(&mut self, outcome: Outcome) -> Task<Message> {
        if let Some(d) = self.dialog.take() {
            log::info!("{}: {outcome:?}", d.request.action_id);
            d.request.reply.send(outcome);
        }
        let next = self.next();
        if self.dialog.is_none() && MODE.get() == Some(&Mode::Demo) {
            return iced::exit();
        }
        next
    }

    /// Open a fresh helper conversation for the selected account, replacing
    /// the running one.
    fn start_conversation(&mut self) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        self.attempt += 1;
        let attempt = self.attempt;
        d.reset();
        let (answers, rx) = unbounded();
        let (user, cookie) = (d.account().name.clone(), d.request.cookie.clone());
        let events = if MODE.get() == Some(&Mode::Demo) {
            demo_helper(rx).boxed()
        } else {
            helper::run(user, cookie, rx).boxed()
        };
        let (task, handle) =
            Task::run(events, move |event| Message::Helper(attempt, event)).abortable();
        d.conversation = Some(Conversation {
            answers,
            _task: handle.abort_on_drop(),
            answered: false,
        });
        task
    }

    fn submit(&mut self) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        if d.checking || d.password.is_empty() {
            return Task::none();
        }
        let secret = Secret::new(&std::mem::take(&mut d.password));
        // The helper stopped (not reachable earlier): try again.
        let restart = if d.conversation.is_none() {
            self.start_conversation()
        } else {
            Task::none()
        };
        self.spin = 0.0;
        self.spin_start = Instant::now();
        if let Some(d) = &mut self.dialog {
            d.checking = true;
            d.error = None;
            if d.prompt.take().is_some() {
                d.answer(secret);
            } else {
                d.pending = Some(secret);
            }
        }
        restart
    }

    fn on_helper(&mut self, event: HelperEvent) -> Task<Message> {
        let Some(d) = &mut self.dialog else {
            return Task::none();
        };
        match event {
            HelperEvent::Prompt { text, echo } => {
                match d.pending.take() {
                    // Typed ahead: only a hidden prompt can want the password.
                    Some(secret) if !echo => d.answer(secret),
                    _ => {
                        d.prompt = Some(Prompt { text, echo });
                        d.checking = false;
                        return iced::widget::operation::focus(input_id());
                    }
                }
                Task::none()
            }
            HelperEvent::Info(text) => {
                d.info = Some(text);
                Task::none()
            }
            HelperEvent::Error(text) => {
                d.pam_error = Some(text);
                Task::none()
            }
            HelperEvent::Finished(true) => self.finish(Outcome::Authorized),
            HelperEvent::Finished(false) => {
                let answered = d.conversation.as_ref().is_some_and(|c| c.answered);
                let reason = d.pam_error.take();
                if !answered {
                    // It gave up before asking: retrying at once would loop.
                    d.reset();
                    d.error = Some(reason.unwrap_or_else(|| strings::UNAVAILABLE.into()));
                    return Task::none();
                }
                d.error = Some(reason.unwrap_or_else(|| strings::WRONG.into()));
                self.shake.trigger();
                Task::batch([
                    self.start_conversation(),
                    iced::widget::operation::focus(input_id()),
                ])
            }
            HelperEvent::Unavailable(err) => {
                log::error!("{err}");
                d.reset();
                d.error = Some(strings::UNAVAILABLE.into());
                Task::none()
            }
        }
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn view(&self, _id: Id) -> Element<'_, Message> {
        let Some(d) = &self.dialog else {
            return Space::new().into();
        };
        let card = anim::transform(self.card(d)).translate(self.shake.offset(), 0.0);
        container(self.enter.view(card, (0.5, 0.5), 12.0))
            .center(Length::Fill)
            .style(theme::dim_backdrop(1.0))
            .into()
    }

    fn card<'a>(&'a self, d: &'a Dialog) -> Element<'a, Message> {
        let category = Category::of(&d.request.action_id);
        let header = row![
            container(icons::symbolic(category.icon(), 22.0, palette::accent()))
                .center(Length::Fixed(44.0))
                .style(theme::icon_tile),
            column![
                text(strings::title(category)).size(15).font(SEMIBOLD),
                message_text(&d.request.message),
            ]
            .spacing(4)
            .width(Length::Fill),
        ]
        .spacing(12);

        let field = widgets::password_entry(
            input_id(),
            d.placeholder(),
            &d.password,
            PasswordLook {
                error: d.error.is_some(),
                busy: d.checking,
                focus: self.glow.value(),
                revealed: d.revealed || d.echo(),
                spin: self.spin,
            },
            Message::Password,
            Message::Submit,
            (!d.echo()).then_some(Message::ToggleReveal),
        )
        .width(Length::Fill);

        let buttons = row![
            widgets::dialog_button(strings::CANCEL, false, None, Some(Message::Cancel)),
            widgets::dialog_button(
                if d.checking {
                    strings::CHECKING
                } else {
                    strings::AUTHENTICATE
                },
                true,
                d.checking.then_some(self.spin),
                (!d.checking && !d.password.is_empty()).then_some(Message::Submit),
            ),
        ]
        .spacing(8);

        container(
            column![
                header,
                summary(&d.request, category),
                account_row(d),
                column![
                    field,
                    widgets::auth_status(
                        d.error.as_deref(),
                        (self.caps && !d.echo()).then_some(strings::CAPS_LOCK),
                        d.info.as_deref(),
                    )
                ]
                .spacing(4),
                buttons,
            ]
            .spacing(16),
        )
        .width(Length::Fixed(metrics::DIALOG_WIDTH))
        .padding(CARD_PADDING)
        .style(theme::dialog_card)
        .into()
    }
}

impl Dialog {
    fn answer(&mut self, secret: Secret) {
        if let Some(c) = &mut self.conversation {
            c.answered = true;
            let _ = c.answers.unbounded_send(secret);
        }
    }
}

/// polkit's message with the program it quotes in monospace, without the
/// quotes themselves.
fn message_text(message: &str) -> Element<'_, Message> {
    let spans = quoted_parts(message)
        .into_iter()
        .map(|(part, quoted)| {
            let part = span::<(), _>(part);
            if quoted {
                part.font(Font::MONOSPACE).color(palette::TEXT)
            } else {
                part
            }
        })
        .collect::<Vec<_>>();
    rich_text(spans)
        .size(13)
        .style(theme::text_color(palette::TEXT_SECONDARY))
        .into()
}

/// Split `message` at the quotes polkit puts around programs (`` `prog' ``
/// or `` `prog` ``) into parts and whether each was quoted. A backtick that
/// is never closed stays as it is.
fn quoted_parts(message: &str) -> Vec<(&str, bool)> {
    let mut parts = Vec::new();
    let mut rest = message;
    while let Some((before, after)) = rest.split_once('`')
        && let Some((quoted, tail)) = after.split_once(['\'', '`'])
    {
        parts.push((before, false));
        parts.push((quoted, true));
        rest = tail;
    }
    parts.push((rest, false));
    parts.retain(|(part, _)| !part.is_empty());
    parts
}

/// What exactly is being authorised: command or target, requester, action.
fn summary<'a>(request: &'a Request, category: Category) -> Element<'a, Message> {
    let line = |label: &'static str, value: String, font: Font| {
        row![
            text(label)
                .size(12)
                .width(Length::Fixed(88.0))
                .style(theme::text_color(palette::TEXT_MUTED)),
            text(value)
                .size(12)
                .font(font)
                .width(Length::Fill)
                .wrapping(text::Wrapping::WordOrGlyph)
                .style(theme::text_color(palette::TEXT_SECONDARY)),
        ]
        .spacing(8)
    };
    let mut rows = column![].spacing(8);
    if let Some(target) = &request.target {
        let label = if category == Category::Command {
            strings::COMMAND
        } else {
            strings::TARGET
        };
        rows = rows.push(line(
            label,
            elide_middle(target, TARGET_CHARS),
            Font::MONOSPACE,
        ));
    }
    if let Some(requester) = &request.requester {
        rows = rows.push(line(
            strings::REQUESTED_BY,
            requester.clone(),
            Font::DEFAULT,
        ));
    }
    rows = rows.push(line(
        strings::ACTION,
        elide_middle(&request.action_id, 64),
        Font::DEFAULT,
    ));
    container(rows)
        .padding(12)
        .width(Length::Fill)
        .style(theme::section)
        .into()
}

/// Who authenticates; with several administrators a button switches.
fn account_row(d: &Dialog) -> Element<'_, Message> {
    let account = d.account();
    let subtitle = if account.uid == 0 {
        strings::ADMINISTRATOR
    } else {
        &account.name
    };
    let mut content = row![
        widgets::avatar(account.avatar.as_deref(), account.initial(), 36.0),
        column![
            text(truncate(&account.real_name, 32))
                .size(13)
                .font(SEMIBOLD),
            text(subtitle)
                .size(12)
                .style(theme::text_color(palette::TEXT_MUTED)),
        ]
        .spacing(2)
        .width(Length::Fill),
    ]
    .spacing(12)
    .align_y(Alignment::Center);
    if d.request.accounts.len() > 1 {
        content = content.push(
            button(container(text(strings::CHANGE).size(12)).center_y(Length::Fill))
                .height(Length::Fixed(widgets::DIALOG_BUTTON_HEIGHT))
                .padding([0, 12])
                .style(theme::ghost_button)
                .on_press_maybe((!d.checking).then_some(Message::NextAccount)),
        );
    }
    content.into()
}

fn surface_settings() -> NewLayerShellSettings {
    NewLayerShellSettings {
        // Full screen, so the dialog is modal.
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Overlay,
        exclusive_zone: Some(-1),
        size: Some((0, 0)),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        namespace: Some("koon-polkit-agent".into()),
        ..Default::default()
    }
}

fn read_caps(delay: Duration) -> Task<Message> {
    Task::perform(kb::caps_lock(delay), Message::Caps)
}

// ---------------------------------------------------------------------------
// Demo mode
// ---------------------------------------------------------------------------

fn demo_request() -> Option<Request> {
    let mut accounts = vec![users::current_user()?];
    accounts.extend(users::by_uid(0));
    let (reply, _) = Reply::new();
    Some(Request {
        cookie: "demo".into(),
        action_id: "org.freedesktop.policykit.exec".into(),
        message: "Authentication is needed to run `/usr/bin/bootc' as the super user".into(),
        target: Some("/usr/bin/bootc upgrade --apply".into()),
        requester: Some("koon-settings".into()),
        accounts,
        reply,
    })
}

/// Stands in for polkit's helper: accepts `koon`.
fn demo_helper(mut answers: UnboundedReceiver<Secret>) -> impl futures::Stream<Item = HelperEvent> {
    iced::stream::channel(4, async move |mut output| {
        use futures::SinkExt;
        let prompt = HelperEvent::Prompt {
            text: "Password: ".into(),
            echo: false,
        };
        let _ = output.send(prompt).await;
        if let Some(answer) = answers.next().await {
            tokio::time::sleep(Duration::from_millis(900)).await;
            let ok = answer.expose() == b"koon";
            let _ = output.send(HelperEvent::Finished(ok)).await;
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_arguments() {
        let parse = |args: &[&str]| parse_args(args.iter().map(|s| s.to_string()));
        assert_eq!(parse(&[]), Ok(Mode::Agent(Subject::Session)));
        assert_eq!(parse(&["--demo"]), Ok(Mode::Demo));
        assert_eq!(
            parse(&["--process", "42"]),
            Ok(Mode::Agent(Subject::Process(42)))
        );
        assert!(parse(&["--process"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }

    #[test]
    fn quoted_programs_lose_their_quotes() {
        assert_eq!(
            quoted_parts("run `/usr/bin/bootc' as root"),
            [
                ("run ", false),
                ("/usr/bin/bootc", true),
                (" as root", false)
            ]
        );
        assert_eq!(quoted_parts("`a` `b'").len(), 3);
        // Nothing else is touched.
        assert_eq!(quoted_parts("don't `run"), [("don't `run", false)]);
        assert_eq!(quoted_parts(""), []);
    }

    #[test]
    fn only_unusual_prompts_replace_the_placeholder() {
        let p = |text: &str, echo| Prompt {
            text: text.into(),
            echo,
        };
        assert_eq!(p("Password: ", false).placeholder(), strings::PASSWORD);
        assert_eq!(p("Parola:", false).placeholder(), strings::PASSWORD);
        assert_eq!(p("", false).placeholder(), strings::PASSWORD);
        assert_eq!(
            p("Verification code: ", true).placeholder(),
            "Verification code"
        );
    }

    fn request(cookie: &str) -> (Request, tokio::sync::oneshot::Receiver<Outcome>) {
        let (reply, rx) = Reply::new();
        let request = Request {
            cookie: cookie.into(),
            action_id: "org.example.test".into(),
            message: "Test".into(),
            target: None,
            requester: None,
            accounts: vec![users::by_uid(0).expect("root exists")],
            reply,
        };
        (request, rx)
    }

    fn begin(app: &mut App, cookie: &str) -> tokio::sync::oneshot::Receiver<Outcome> {
        let (request, rx) = request(cookie);
        let _ = app.update(Message::Agent(AgentEvent::Begin(Box::new(request))));
        rx
    }

    fn type_and_submit(app: &mut App, password: &str) {
        let _ = app.update(Message::Password(password.into()));
        let _ = app.update(Message::Submit);
    }

    fn event(app: &mut App, event: HelperEvent) {
        let attempt = app.attempt;
        let _ = app.update(Message::Helper(attempt, event));
    }

    fn password_prompt() -> HelperEvent {
        HelperEvent::Prompt {
            text: "Password: ".into(),
            echo: false,
        }
    }

    #[test]
    fn requests_queue_and_cancel_individually() {
        let (mut app, _) = App::new();
        let mut first = begin(&mut app, "a");
        let mut second = begin(&mut app, "b");
        let mut third = begin(&mut app, "c");
        assert!(app.surface.is_some());
        // polkit withdraws a waiting one: the visible one stays.
        let _ = app.update(Message::Agent(AgentEvent::Cancel("b".into())));
        assert!(second.try_recv().is_err());
        assert_eq!(app.dialog.as_ref().unwrap().request.cookie, "a");
        let _ = app.update(Message::Cancel);
        assert_eq!(first.try_recv(), Ok(Outcome::Cancelled));
        assert_eq!(app.dialog.as_ref().unwrap().request.cookie, "c");
        event(&mut app, HelperEvent::Finished(true));
        assert_eq!(third.try_recv(), Ok(Outcome::Authorized));
        assert!(app.dialog.is_none() && app.surface.is_none());
    }

    #[test]
    fn a_wrong_password_starts_a_new_conversation() {
        let (mut app, _) = App::new();
        let mut rx = begin(&mut app, "a");
        event(&mut app, password_prompt());
        type_and_submit(&mut app, "nope");
        assert!(app.checking());
        let old = app.attempt;
        event(&mut app, HelperEvent::Finished(false));
        assert_eq!(app.attempt, old + 1);
        let d = app.dialog.as_ref().unwrap();
        assert_eq!(d.error.as_deref(), Some(strings::WRONG));
        assert!(!d.checking && d.password.is_empty());
        // A late event of the old conversation must not authorise anything.
        let _ = app.update(Message::Helper(old, HelperEvent::Finished(true)));
        assert!(app.dialog.is_some());
        assert!(rx.try_recv().is_err());
    }

    #[test]
    fn a_helper_that_never_asks_does_not_loop() {
        let (mut app, _) = App::new();
        let _rx = begin(&mut app, "a");
        let attempt = app.attempt;
        event(&mut app, HelperEvent::Error("Account locked".into()));
        event(&mut app, HelperEvent::Finished(false));
        assert_eq!(app.attempt, attempt);
        let d = app.dialog.as_ref().unwrap();
        assert_eq!(d.error.as_deref(), Some("Account locked"));
        assert!(d.conversation.is_none());
        // Submitting again retries.
        type_and_submit(&mut app, "pw");
        assert_eq!(app.attempt, attempt + 1);
        assert!(app.dialog.as_ref().unwrap().pending.is_some());
    }

    #[test]
    fn typing_ahead_never_answers_a_visible_prompt() {
        let (mut app, _) = App::new();
        let _rx = begin(&mut app, "a");
        type_and_submit(&mut app, "secret");
        assert!(app.dialog.as_ref().unwrap().pending.is_some());
        event(
            &mut app,
            HelperEvent::Prompt {
                text: "Code: ".into(),
                echo: true,
            },
        );
        let d = app.dialog.as_ref().unwrap();
        assert!(d.pending.is_none() && !d.checking && d.echo());
    }
}
