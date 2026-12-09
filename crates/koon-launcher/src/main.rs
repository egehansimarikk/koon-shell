//! koon-launcher: keyboard-driven launcher on the overlay layer.
//!
//! A full-screen, dimmed overlay with a centred glass card:
//!
//! * **Search** with fuzzy matching over `Name`, `GenericName`, `Keywords`
//!   and `Comment`, ranked by launch frecency (most used apps first when
//!   the query is empty; history in `~/.local/state/koon-shell`).
//! * **Category tabs** (All, Frequent, Internet, Development, Multimedia,
//!   System); `Tab` / `Shift+Tab` cycle them.
//! * **Calculator**: typing an expression (`128 * 4`, `15% of 240`) shows
//!   a live result card; Enter copies it with `wl-copy`.
//! * **Commands**: `> htop` runs a command directly or in the terminal.
//! * **System actions**: Lock, Log Out, Suspend, Restart, Shut Down.
//!
//! ↑/↓, Ctrl+N/Ctrl+P and PageUp/PageDown move the selection, Enter
//! activates, Esc or a click on the dimmed backdrop closes (animated).
//! Running `koon-launcher` while it is open closes it, so one keybinding
//! toggles it.
//!
//! `koon-launcher --daemon` stays resident with no surface (started by the
//! labwc autostart). Parsed `.desktop` entries and resolved icons stay in
//! memory, so each toggle only opens the layer surface; the entries are
//! re-read (off the UI thread) only when the application directories
//! change. A toggle arrives as `koon-launcher` (IPC socket `launcher`) or
//! as `SIGUSR1`. Without `--daemon` the process quits after the first close.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, row, scrollable, stack, text, text_input,
};
use iced::window::Id;
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Tween, fade, spring};
use koon_core::config::Config;
use koon_core::dbus::session::{self, SessionAction};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::history::{self, History};
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::theme::{self, palette};
use koon_core::widgets::{SEMIBOLD, truncate};
use koon_core::{calc, ipc};

const IPC_NAME: &str = "launcher";
/// Set by `--daemon`: stay resident after the launcher closes.
static DAEMON: AtomicBool = AtomicBool::new(false);
const ROW_HEIGHT: f32 = 56.0;
const ROW_SPACING: f32 = 4.0;
const ICON_SIZE: u16 = 32;

/// UI strings.
mod strings {
    pub const PLACEHOLDER: &str = "Search apps, calculate, or type > to run a command…";
    pub const NO_RESULTS: &str = "No results";
    pub const COMMAND_HINT: &str = "Type a command after >, e.g. > htop";
    pub const MODE_APPS: &str = "Apps";
    pub const MODE_CALC: &str = "Calculator";
    pub const MODE_RUN: &str = "Run";
    pub const CALC_SUBTITLE: &str = "Press Enter to copy the result";
    pub const RUN: &str = "Run";
    pub const RUN_SUBTITLE: &str = "Run the command directly";
    pub const RUN_TERMINAL: &str = "Run in terminal";
    pub const RUN_TERMINAL_SUBTITLE: &str = "Open the terminal and keep the output";
    pub const BADGE_COMMAND: &str = "Command";
    pub const BADGE_APP: &str = "Application";
    pub const NAVIGATE: &str = "Navigate";
    pub const OPEN: &str = "Open";
    pub const CATEGORY: &str = "Category";
    pub const CLOSE: &str = "Close";
    pub const RESULTS: &str = "results";

    pub const TAB_ALL: &str = "All";
    pub const TAB_FREQUENT: &str = "Frequent";
    pub const TAB_INTERNET: &str = "Internet";
    pub const TAB_DEVELOPMENT: &str = "Development";
    pub const TAB_MULTIMEDIA: &str = "Multimedia";
    pub const TAB_SYSTEM: &str = "System";

    pub const LOCK: &str = "Lock Screen";
    pub const LOGOUT: &str = "Log Out";
    pub const SUSPEND: &str = "Suspend";
    pub const REBOOT: &str = "Restart";
    pub const POWEROFF: &str = "Shut Down";
    pub const LOCK_SUBTITLE: &str = "Lock the session (koon-lock)";
    pub const LOGOUT_SUBTITLE: &str = "End the Kōon session";
    pub const SUSPEND_SUBTITLE: &str = "Sleep, keeping the session in memory";
    pub const REBOOT_SUBTITLE: &str = "Restart the computer";
    pub const POWEROFF_SUBTITLE: &str = "Turn the computer off";
}

fn search_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-launcher-search")
}

fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-launcher-list")
}

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();

    let daemon_mode = std::env::args().skip(1).any(|a| a == "--daemon");
    DAEMON.store(daemon_mode, Ordering::Relaxed);

    // Toggle: if an instance is running, ask it to open or close and exit.
    // (`--daemon` with a running instance is a no-op.)
    if ipc::send(IPC_NAME, if daemon_mode { "ping" } else { "toggle" }).is_ok() {
        return Ok(());
    }
    if daemon_mode {
        spawn_signal_thread();
    }

    let result = daemon(
        Launcher::new,
        "koon-launcher",
        Launcher::update,
        Launcher::view,
    )
    .theme(|_: &Launcher, _| theme::theme())
    .style(theme::transparent_surface)
    .subscription(Launcher::subscription)
    .settings(Settings {
        layer_settings: LayerShellSettings {
            // No surface until the first toggle.
            start_mode: StartMode::Background,
            ..Default::default()
        },
        antialiasing: true,
        ..Default::default()
    })
    .run();
    ipc::cleanup(IPC_NAME);
    result
}

/// `SIGUSR1` toggles the launcher: the signal is blocked in every thread
/// (this runs before any other thread exists) and one thread waits for it
/// and forwards it to the IPC socket, so no code runs in a signal handler.
fn spawn_signal_thread() {
    // SAFETY: plain libc calls on a locally owned, initialised sigset.
    let set = unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGUSR1);
        if libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut()) != 0 {
            log::warn!("cannot block SIGUSR1; signal toggle disabled");
            return;
        }
        set
    };
    let spawned = std::thread::Builder::new()
        .name("koon-launcher-signal".into())
        .spawn(move || {
            loop {
                let mut sig = 0;
                // SAFETY: `set` is valid and `sig` outlives the call.
                if unsafe { libc::sigwait(&set, &mut sig) } == 0 && sig == libc::SIGUSR1 {
                    let _ = ipc::send(IPC_NAME, "toggle");
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("cannot start signal thread: {err}");
    }
}

fn surface_settings() -> NewLayerShellSettings {
    NewLayerShellSettings {
        // Full screen: the dimmed backdrop closes the launcher on click.
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        layer: Layer::Overlay,
        exclusive_zone: Some(-1),
        size: Some((0, 0)),
        keyboard_interactivity: KeyboardInteractivity::Exclusive,
        namespace: Some("koon-launcher".into()),
        ..Default::default()
    }
}

// ---------------------------------------------------------------------------
// Model
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Tab {
    All,
    Frequent,
    Internet,
    Development,
    Multimedia,
    System,
}

impl Tab {
    const ALL: [Tab; 6] = [
        Tab::All,
        Tab::Frequent,
        Tab::Internet,
        Tab::Development,
        Tab::Multimedia,
        Tab::System,
    ];

    fn label(self) -> &'static str {
        match self {
            Tab::All => strings::TAB_ALL,
            Tab::Frequent => strings::TAB_FREQUENT,
            Tab::Internet => strings::TAB_INTERNET,
            Tab::Development => strings::TAB_DEVELOPMENT,
            Tab::Multimedia => strings::TAB_MULTIMEDIA,
            Tab::System => strings::TAB_SYSTEM,
        }
    }

    /// freedesktop categories that put an app under this tab.
    fn categories(self) -> &'static [&'static str] {
        match self {
            Tab::All | Tab::Frequent => &[],
            Tab::Internet => &[
                "Network",
                "WebBrowser",
                "Email",
                "Chat",
                "InstantMessaging",
                "FileTransfer",
                "P2P",
                "RemoteAccess",
                "News",
            ],
            Tab::Development => &[
                "Development",
                "IDE",
                "Debugger",
                "RevisionControl",
                "Building",
                "TextEditor",
                "WebDevelopment",
            ],
            Tab::Multimedia => &[
                "AudioVideo",
                "Audio",
                "Video",
                "Graphics",
                "Player",
                "Recorder",
                "Photography",
                "2DGraphics",
                "3DGraphics",
                "Music",
            ],
            Tab::System => &[
                "System",
                "Settings",
                "Monitor",
                "TerminalEmulator",
                "FileManager",
                "PackageManager",
                "HardwareSettings",
                "Security",
                "DesktopSettings",
            ],
        }
    }

    fn index(self) -> usize {
        Tab::ALL.iter().position(|t| *t == self).unwrap_or(0)
    }
}

/// System actions offered in results, with their search words.
const ACTIONS: [(SessionAction, &str, &str, &str); 5] = [
    (
        SessionAction::Lock,
        strings::LOCK,
        strings::LOCK_SUBTITLE,
        "lock screen koon-lock",
    ),
    (
        SessionAction::Logout,
        strings::LOGOUT,
        strings::LOGOUT_SUBTITLE,
        "log out logout sign out exit session",
    ),
    (
        SessionAction::Suspend,
        strings::SUSPEND,
        strings::SUSPEND_SUBTITLE,
        "suspend sleep",
    ),
    (
        SessionAction::Reboot,
        strings::REBOOT,
        strings::REBOOT_SUBTITLE,
        "restart reboot",
    ),
    (
        SessionAction::PowerOff,
        strings::POWEROFF,
        strings::POWEROFF_SUBTITLE,
        "shut down shutdown power off poweroff",
    ),
];

fn action_info(action: SessionAction) -> (&'static str, &'static str, &'static [u8]) {
    let (_, label, subtitle, _) = ACTIONS
        .iter()
        .find(|(a, ..)| *a == action)
        .copied()
        .unwrap_or(ACTIONS[0]);
    let icon = match action {
        SessionAction::Lock => symbolic::LOCK,
        SessionAction::Logout => symbolic::LOGOUT,
        SessionAction::Suspend => symbolic::SUSPEND,
        SessionAction::Reboot => symbolic::RESTART,
        SessionAction::PowerOff => symbolic::POWER,
    };
    (label, subtitle, icon)
}

fn action_matches(label: &str, words: &str, q: &str) -> bool {
    let label = label.to_lowercase();
    label.contains(q)
        || words.split(' ').any(|w| w.starts_with(q))
        || desktop::fuzzy_score(&label, q).is_some_and(|s| s >= 60)
}

#[derive(Debug, Clone, PartialEq)]
enum Item {
    Calc { expr: String, value: String },
    Command { cmd: String, terminal: bool },
    Action(SessionAction),
    App(usize),
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    /// Application directories changed: freshly parsed entries.
    Entries(u64, Vec<DesktopEntry>),
    /// The launcher's surface was destroyed by the compositor.
    SurfaceClosed(Id),
    /// `org.koon.Shell.ReloadConfig`.
    ReloadConfig,
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Query(String),
    Clear,
    Move(isize),
    Hover(usize),
    Activate,
    Pick(usize),
    SelectTab(Tab),
    CycleTab(isize),
    Scrolled(scrollable::Viewport),
    Frame(Instant),
    Ipc(String),
    Saved,
    Done(Result<(), String>),
    Close,
}

struct Launcher {
    config: Config,
    entries: Vec<DesktopEntry>,
    history: History,
    query: String,
    tab: Tab,
    items: Vec<Item>,
    /// Position within `items`.
    selected: usize,
    icons: HashMap<usize, IconHandle>,
    /// Card open progress (scale 0.94 → 1, rise 14 px, opacity and
    /// backdrop 0 → 1), one spring for all of them.
    open: Tween,
    /// Y offset of the selection highlight inside the list.
    highlight: Tween,
    /// One tween per tab (0 inactive, 1 active).
    tabs: [Tween; 6],
    closing: bool,
    saving: bool,
    /// Scroll offset and visible height of the result list.
    scroll_y: f32,
    list_height: f32,
    /// The visible layer surface, if any (daemon mode keeps none while
    /// hidden).
    surface: Option<Id>,
    /// [`desktop::apps_stamp`] of the loaded `entries`.
    stamp: u64,
    /// Frames left in which to re-focus the search box after opening (the
    /// surface does not exist yet when the open task runs).
    focus_frames: u8,
}

impl Launcher {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load();
        theme::apply(&config.appearance);
        koon_core::accent::init();
        let mut tabs = [Tween::ease_out(0.0); 6];
        tabs[0].snap(1.0);
        let mut open = Tween::spring(0.0, spring::SMOOTH);
        open.set(1.0);
        let list_height = config.launcher.height as f32 - 190.0;
        let mut launcher = Launcher {
            entries: desktop::load_all(),
            history: History::load(),
            config,
            query: String::new(),
            tab: Tab::All,
            items: Vec::new(),
            selected: 0,
            icons: HashMap::new(),
            open,
            highlight: Tween::spring(0.0, spring::SNAPPY),
            tabs,
            closing: false,
            saving: false,
            scroll_y: 0.0,
            list_height,
            surface: None,
            stamp: desktop::apps_stamp(),
            focus_frames: 0,
        };
        launcher.rebuild();
        // A daemon waits hidden; a one-shot launcher opens straight away.
        let open = if DAEMON.load(Ordering::Relaxed) {
            Task::none()
        } else {
            launcher.show()
        };
        (launcher, open)
    }

    /// Open the surface and reset the transient state. The parsed entries
    /// and icon handles are kept; a background check reloads the entries
    /// only if the application directories changed.
    fn show(&mut self) -> Task<Message> {
        let id = Id::unique();
        self.surface = Some(id);
        self.closing = false;
        self.query.clear();
        self.tab = Tab::All;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            t.snap(if i == 0 { 1.0 } else { 0.0 });
        }
        self.open = Tween::spring(0.0, spring::SMOOTH);
        self.open.set(1.0);
        self.scroll_y = 0.0;
        self.focus_frames = 3;
        self.rebuild();
        self.highlight.snap(0.0);

        let known = self.stamp;
        let refresh = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let stamp = desktop::apps_stamp();
                    (stamp != known).then(|| (stamp, desktop::load_all()))
                })
                .await
                .ok()
                .flatten()
            },
            |loaded| match loaded {
                Some((stamp, entries)) => Message::Entries(stamp, entries),
                None => Message::Done(Ok(())),
            },
        );
        Task::batch([
            Task::done(Message::NewLayerShell {
                settings: surface_settings(),
                id,
            }),
            iced::widget::operation::focus(search_id()),
            refresh,
        ])
    }

    fn animating(&self) -> bool {
        self.open.is_animating()
            || self.highlight.is_animating()
            || self.tabs.iter().any(Tween::is_animating)
    }

    fn subscription(&self) -> Subscription<Message> {
        // Listen regardless of capture status: the focused text input
        // swallows some keys we still want (Escape, arrows).
        let keys = event::listen_with(|event, _status, _window| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                match key.as_ref() {
                    Key::Named(Named::Escape) => Some(Message::Close),
                    Key::Named(Named::Enter) => Some(Message::Activate),
                    Key::Named(Named::ArrowDown) => Some(Message::Move(1)),
                    Key::Named(Named::ArrowUp) => Some(Message::Move(-1)),
                    Key::Named(Named::PageDown) => Some(Message::Move(6)),
                    Key::Named(Named::PageUp) => Some(Message::Move(-6)),
                    Key::Named(Named::Tab) if modifiers.shift() => Some(Message::CycleTab(-1)),
                    Key::Named(Named::Tab) => Some(Message::CycleTab(1)),
                    Key::Character("n") if modifiers.control() => Some(Message::Move(1)),
                    Key::Character("p") if modifiers.control() => Some(Message::Move(-1)),
                    _ => None,
                }
            }
            _ => None,
        });
        Subscription::batch([
            keys,
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run_with(IPC_NAME, ipc::listen).map(Message::Ipc),
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            iced::window::close_events().map(Message::SurfaceClosed),
            anim::frames(self.animating(), Message::Frame),
        ])
    }

    // -----------------------------------------------------------------------
    // Results
    // -----------------------------------------------------------------------

    /// Recompute `items` for the query and tab; resolve icons lazily for
    /// the rows that will actually be shown.
    fn rebuild(&mut self) {
        let raw = self.query.trim();
        let q = raw.to_lowercase();
        let mut items = Vec::new();

        if let Some(cmd) = raw.strip_prefix('>') {
            let cmd = cmd.trim();
            if !cmd.is_empty() {
                items.push(Item::Command {
                    cmd: cmd.to_string(),
                    terminal: false,
                });
                items.push(Item::Command {
                    cmd: cmd.to_string(),
                    terminal: true,
                });
            }
        } else {
            if calc::looks_like_math(raw)
                && let Some(value) = calc::evaluate(raw)
            {
                items.push(Item::Calc {
                    expr: raw.to_string(),
                    value: calc::format(value),
                });
            }

            if matches!(self.tab, Tab::All | Tab::System) {
                for (action, label, _, words) in ACTIONS {
                    let shown = if q.is_empty() {
                        self.tab == Tab::System
                    } else {
                        action_matches(label, words, &q)
                    };
                    if shown {
                        items.push(Item::Action(action));
                    }
                }
            }

            let now = history::now_secs();
            let history = &self.history;
            let entries = &self.entries;
            let ranked =
                desktop::search_ranked(entries, raw, |i| history.score(&entries[i].id, now));
            let tab = self.tab;
            let apps = ranked
                .into_iter()
                .filter(|&i| match tab {
                    Tab::All => true,
                    Tab::Frequent => history.score(&entries[i].id, now) > 0.0,
                    t => entries[i].has_category(t.categories()),
                })
                .take(self.config.launcher.max_results.max(1));
            items.extend(apps.map(Item::App));
        }

        for item in &items {
            if let Item::App(idx) = *item {
                self.icons.entry(idx).or_insert_with(|| {
                    IconHandle::from_icon_name(self.entries[idx].icon.as_deref(), ICON_SIZE)
                });
            }
        }
        self.items = items;
        self.selected = 0;
        self.highlight.set(0.0);
    }

    fn row_y(pos: usize) -> f32 {
        pos as f32 * (ROW_HEIGHT + ROW_SPACING)
    }

    fn select(&mut self, pos: usize) -> Task<Message> {
        self.selected = pos;
        self.highlight.set(Self::row_y(pos));
        self.ensure_visible()
    }

    /// Scroll just enough to keep the selected row in view.
    fn ensure_visible(&mut self) -> Task<Message> {
        let top = Self::row_y(self.selected);
        let bottom = top + ROW_HEIGHT;
        let view = self.list_height.max(ROW_HEIGHT);
        let y = if top < self.scroll_y {
            top
        } else if bottom > self.scroll_y + view {
            bottom - view
        } else {
            return Task::none();
        };
        self.scroll_y = y;
        iced::widget::operation::scroll_to(list_id(), scrollable::AbsoluteOffset { x: 0.0, y })
    }

    fn scroll_top(&mut self) -> Task<Message> {
        self.scroll_y = 0.0;
        iced::widget::operation::scroll_to(list_id(), scrollable::AbsoluteOffset { x: 0.0, y: 0.0 })
    }

    // -----------------------------------------------------------------------
    // Update
    // -----------------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        if self.closing
            && !matches!(
                message,
                Message::Frame(_)
                    | Message::Saved
                    | Message::Ipc(_)
                    | Message::Entries(..)
                    | Message::ReloadConfig
                    | Message::SurfaceClosed(_)
            )
        {
            return Task::none();
        }
        match message {
            Message::Entries(stamp, entries) => {
                self.stamp = stamp;
                self.entries = entries;
                // Indices changed: resolved icons are keyed by them.
                self.icons.clear();
                self.rebuild();
                Task::none()
            }
            Message::ReloadConfig => {
                self.config = Config::load();
                theme::apply(&self.config.appearance);
                Task::none()
            }
            Message::SurfaceClosed(id) => {
                if self.surface == Some(id) {
                    self.surface = None;
                    self.closing = false;
                    if !DAEMON.load(Ordering::Relaxed) {
                        return iced::exit();
                    }
                }
                Task::none()
            }
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Query(query) => {
                self.query = query;
                self.rebuild();
                self.scroll_top()
            }
            Message::Clear => {
                self.query.clear();
                self.rebuild();
                Task::batch([
                    self.scroll_top(),
                    iced::widget::operation::focus(search_id()),
                ])
            }
            Message::Move(delta) => {
                if self.items.is_empty() {
                    return Task::none();
                }
                let last = self.items.len() as isize - 1;
                let pos = (self.selected as isize + delta).clamp(0, last) as usize;
                self.select(pos)
            }
            Message::Hover(pos) => {
                if pos < self.items.len() && pos != self.selected {
                    self.selected = pos;
                    self.highlight.set(Self::row_y(pos));
                }
                Task::none()
            }
            Message::SelectTab(tab) => self.set_tab(tab),
            Message::CycleTab(delta) => {
                let n = Tab::ALL.len() as isize;
                let next = (self.tab.index() as isize + delta).rem_euclid(n) as usize;
                self.set_tab(Tab::ALL[next])
            }
            Message::Scrolled(viewport) => {
                self.scroll_y = viewport.absolute_offset().y;
                self.list_height = viewport.bounds().height;
                Task::none()
            }
            Message::Activate => self.activate(self.selected),
            Message::Pick(pos) => self.activate(pos),
            Message::Frame(now) => {
                self.open.tick(now);
                self.highlight.tick(now);
                for t in &mut self.tabs {
                    t.tick(now);
                }
                let focus = if self.focus_frames > 0 {
                    self.focus_frames -= 1;
                    iced::widget::operation::focus(search_id())
                } else {
                    Task::none()
                };
                Task::batch([focus, self.maybe_exit()])
            }
            Message::Ipc(line) => match line.as_str() {
                "toggle" if self.surface.is_none() => self.show(),
                "toggle" if self.closing => {
                    // Toggled again mid-close: bring the card back.
                    self.closing = false;
                    self.open.respring(spring::SMOOTH);
                    self.open.set(1.0);
                    Task::none()
                }
                "toggle" | "close" if self.surface.is_some() => self.begin_close(),
                "show" if self.surface.is_none() => self.show(),
                _ => Task::none(),
            },
            Message::Saved => {
                self.saving = false;
                self.maybe_exit()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::none()
            }
            Message::Close => self.begin_close(),
            _ => Task::none(),
        }
    }

    fn set_tab(&mut self, tab: Tab) -> Task<Message> {
        if tab == self.tab {
            return Task::none();
        }
        self.tabs[self.tab.index()].set(0.0);
        self.tabs[tab.index()].set(1.0);
        self.tab = tab;
        self.rebuild();
        self.scroll_top()
    }

    fn activate(&mut self, pos: usize) -> Task<Message> {
        let Some(item) = self.items.get(pos).cloned() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        match item {
            Item::App(idx) => {
                let entry = &self.entries[idx];
                if let Err(err) = koon_core::launch::launch_entry(entry, &self.config.terminal) {
                    log::error!("failed to launch {}: {err}", entry.id);
                } else {
                    self.history.record(&entry.id, history::now_secs());
                    tasks.push(self.save_history());
                }
            }
            Item::Calc { value, .. } => {
                if let Err(err) = koon_core::launch::copy_to_clipboard(&value) {
                    log::error!("cannot copy result: {err}");
                }
            }
            Item::Command { cmd, terminal } => {
                if let Err(err) =
                    koon_core::launch::run_command(&cmd, terminal, &self.config.terminal)
                {
                    log::error!("cannot run `{cmd}`: {err}");
                }
            }
            Item::Action(action) => {
                let lock = self.config.lock_command.clone();
                tasks.push(Task::perform(
                    async move { session::perform(action, &lock).await },
                    Message::Done,
                ));
            }
        }
        tasks.push(self.begin_close());
        Task::batch(tasks)
    }

    fn save_history(&mut self) -> Task<Message> {
        self.saving = true;
        let history = self.history.clone();
        Task::perform(
            async move {
                let result = tokio::task::spawn_blocking(move || history.save()).await;
                if let Ok(Err(err)) = result {
                    log::warn!("cannot save launcher history: {err}");
                }
            },
            |()| Message::Saved,
        )
    }

    /// Play the closing animation; [`Launcher::maybe_exit`] quits after it.
    fn begin_close(&mut self) -> Task<Message> {
        if !self.closing {
            self.closing = true;
            self.open.respring(spring::EXIT);
            self.open.set(0.0);
        }
        self.maybe_exit()
    }

    fn maybe_exit(&mut self) -> Task<Message> {
        // Finish as soon as the card is invisible, not when the spring's
        // tail has settled to the last thousandth.
        let gone = !self.open.is_animating() || self.open.value() <= 0.01;
        if !(self.closing && gone && !self.saving) {
            return Task::none();
        }
        if !DAEMON.load(Ordering::Relaxed) {
            ipc::cleanup(IPC_NAME);
            return iced::exit();
        }
        // Daemon: drop the surface, keep entries and icons for next time.
        self.closing = false;
        match self.surface.take() {
            Some(id) => Task::done(Message::RemoveWindow(id)),
            None => Task::none(),
        }
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Message> {
        if self.surface != Some(id) {
            return Space::new().into();
        }
        let o = self.open.value();
        let width = self.config.launcher.width as f32;
        let height = self.config.launcher.height as f32;

        let card = container(
            column![
                self.search_bar(o),
                self.tab_bar(o),
                self.result_list(o),
                self.status_bar(o)
            ]
            .spacing(12)
            .padding(16),
        )
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .style(theme::glass_card_faded(o));

        let card = anim::transform(opaque(card))
            .scale(anim::lerp(0.94, 1.0, o))
            .translate(0.0, anim::lerp(14.0, 0.0, o));

        let backdrop = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::dim_backdrop(o)),
        )
        .on_press(Message::Close);

        stack![backdrop, container(card).center(Length::Fill)].into()
    }

    fn mode_label(&self) -> &'static str {
        let q = self.query.trim();
        if q.starts_with('>') {
            strings::MODE_RUN
        } else if matches!(self.items.first(), Some(Item::Calc { .. })) {
            strings::MODE_CALC
        } else if self.tab == Tab::All {
            strings::MODE_APPS
        } else {
            self.tab.label()
        }
    }

    fn search_bar(&self, o: f32) -> Element<'_, Message> {
        let input = text_input(strings::PLACEHOLDER, &self.query)
            .id(search_id())
            .on_input(Message::Query)
            .padding([10, 4])
            .size(18)
            .style(move |t, s| {
                let mut style = theme::launcher_search(t, s);
                style.value = fade(style.value, o);
                style.placeholder = fade(style.placeholder, o);
                style
            });

        let badge = container(
            text(self.mode_label())
                .size(11)
                .font(SEMIBOLD)
                .color(fade(palette::accent(), o)),
        )
        .padding([3, 10])
        .style(theme::badge);

        let mut bar = row![
            icons::symbolic(symbolic::SEARCH, 20.0, fade(palette::accent(), o)),
            input,
            badge
        ]
        .spacing(10)
        .align_y(Alignment::Center);
        if !self.query.is_empty() {
            bar = bar.push(
                button(icons::symbolic(
                    symbolic::CLOSE,
                    12.0,
                    fade(palette::TEXT_MUTED, o),
                ))
                .padding(7)
                .style(theme::round_button)
                .on_press(Message::Clear),
            );
        }

        // The field always has keyboard focus here, so the glow follows the
        // opening animation.
        container(bar)
            .padding([2, 12])
            .style(theme::focus_glow(o, false))
            .into()
    }

    fn tab_bar(&self, o: f32) -> Element<'_, Message> {
        let mut tabs = row![].spacing(6).align_y(Alignment::Center);
        for tab in Tab::ALL {
            let t = self.tabs[tab.index()].value();
            tabs = tabs.push(
                button(text(tab.label()).size(12).font(SEMIBOLD).color(fade(
                    anim::lerp_color(palette::TEXT_MUTED, palette::accent(), t),
                    o,
                )))
                .padding([5, 12])
                .style(theme::tab_pill(t))
                .on_press(Message::SelectTab(tab)),
            );
        }
        tabs.into()
    }

    fn result_list(&self, o: f32) -> Element<'_, Message> {
        if self.items.is_empty() {
            let hint = if self.query.trim().starts_with('>') {
                strings::COMMAND_HINT
            } else {
                strings::NO_RESULTS
            };
            return container(text(hint).color(fade(palette::TEXT_DIM, o)))
                .center(Length::Fill)
                .into();
        }

        let mut rows = column![].spacing(ROW_SPACING);
        for (pos, item) in self.items.iter().enumerate() {
            rows = rows.push(self.result_row(pos, item, o));
        }

        let n = self.items.len() as f32;
        let total = n * ROW_HEIGHT + (n - 1.0).max(0.0) * ROW_SPACING;
        let highlight = column![
            Space::new().height(Length::Fixed(self.highlight.value().max(0.0))),
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fixed(ROW_HEIGHT))
                .style(theme::selection_highlight),
        ];
        let list = stack![
            Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(total)),
            highlight,
            rows,
        ];

        scrollable(container(list).padding(iced::padding::right(6)))
            .id(list_id())
            .height(Length::Fill)
            .on_scroll(Message::Scrolled)
            .style(theme::thin_scrollable)
            .into()
    }

    fn result_row<'a>(&'a self, pos: usize, item: &'a Item, o: f32) -> Element<'a, Message> {
        let selected = pos == self.selected;
        let icon_box = |el: Element<'a, Message>| {
            container(el).center(Length::Fixed(f32::from(ICON_SIZE) + 4.0))
        };
        let (icon, title, subtitle, badge): (Element<'a, Message>, String, String, &str) =
            match item {
                Item::App(idx) => {
                    let entry = &self.entries[*idx];
                    let icon = self
                        .icons
                        .get(idx)
                        .map(|h| h.view_faded(f32::from(ICON_SIZE), o))
                        .unwrap_or_else(|| {
                            icons::symbolic(
                                symbolic::APP_FALLBACK,
                                f32::from(ICON_SIZE),
                                fade(palette::TEXT_MUTED, o),
                            )
                        });
                    let subtitle = entry
                        .comment
                        .as_deref()
                        .or(entry.generic_name.as_deref())
                        .unwrap_or("");
                    let badge = Tab::ALL[2..]
                        .iter()
                        .find(|t| entry.has_category(t.categories()))
                        .map_or(strings::BADGE_APP, |t| t.label());
                    (icon, entry.name.clone(), subtitle.to_string(), badge)
                }
                Item::Calc { expr, value } => (
                    container(
                        text("=")
                            .size(22)
                            .font(SEMIBOLD)
                            .color(fade(palette::accent(), o)),
                    )
                    .center(Length::Fixed(f32::from(ICON_SIZE)))
                    .into(),
                    value.clone(),
                    format!("{expr} · {}", strings::CALC_SUBTITLE),
                    strings::MODE_CALC,
                ),
                Item::Command { cmd, terminal } => {
                    let (label, sub) = if *terminal {
                        (strings::RUN_TERMINAL, strings::RUN_TERMINAL_SUBTITLE)
                    } else {
                        (strings::RUN, strings::RUN_SUBTITLE)
                    };
                    (
                        icons::symbolic(
                            if *terminal {
                                symbolic::KEYBOARD
                            } else {
                                symbolic::ARROW_RIGHT
                            },
                            22.0,
                            fade(palette::accent(), o),
                        ),
                        format!("{label}: {cmd}"),
                        sub.to_string(),
                        strings::BADGE_COMMAND,
                    )
                }
                Item::Action(action) => {
                    let (label, sub, icon) = action_info(*action);
                    let color = if matches!(action, SessionAction::PowerOff | SessionAction::Reboot)
                    {
                        palette::DANGER
                    } else {
                        palette::TEXT
                    };
                    (
                        icons::symbolic(icon, 22.0, fade(color, o)),
                        label.to_string(),
                        sub.to_string(),
                        strings::TAB_SYSTEM,
                    )
                }
            };

        let labels = column![
            text(truncate(&title, 60))
                .size(15)
                .font(SEMIBOLD)
                .color(fade(palette::TEXT, o))
                .wrapping(text::Wrapping::None),
            text(truncate(&subtitle, 80))
                .size(12)
                .color(fade(palette::TEXT_MUTED, o))
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fill);

        let trailing: Element<'a, Message> = if selected {
            kbd("Enter", o)
        } else {
            container(text(badge).size(11).color(fade(palette::TEXT_DIM, o)))
                .padding([3, 9])
                .style(theme::pill)
                .into()
        };

        let row = button(
            row![icon_box(icon), labels, trailing]
                .spacing(12)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([6, 12])
        .style(theme::result_row)
        .on_press(Message::Pick(pos));

        mouse_area(row).on_enter(Message::Hover(pos)).into()
    }

    fn status_bar(&self, o: f32) -> Element<'_, Message> {
        let hint = |keys: &[&'static str], label: &'static str| {
            let mut r = row![].spacing(4).align_y(Alignment::Center);
            for k in keys {
                r = r.push(kbd(k, o));
            }
            r.push(text(label).size(11).color(fade(palette::TEXT_DIM, o)))
        };
        let count = text(format!("{} {}", self.items.len(), strings::RESULTS))
            .size(11)
            .color(fade(palette::TEXT_DIM, o));
        container(
            row![
                hint(&["↑↓"], strings::NAVIGATE),
                hint(&["Enter"], strings::OPEN),
                hint(&["Tab"], strings::CATEGORY),
                hint(&["Esc"], strings::CLOSE),
                Space::new().width(Length::Fill),
                count,
            ]
            .spacing(14)
            .align_y(Alignment::Center),
        )
        .padding(iced::padding::top(8))
        .into()
    }
}

/// A keyboard-key chip.
fn kbd<'a>(label: &'a str, o: f32) -> Element<'a, Message> {
    container(
        text(label)
            .size(10)
            .font(SEMIBOLD)
            .color(fade(palette::TEXT_MUTED, o)),
    )
    .padding([1, 6])
    .style(move |t| {
        let mut style = theme::kbd(t);
        style.background = style.background.map(|b| match b {
            iced::Background::Color(c) => iced::Background::Color(fade(c, o)),
            other => other,
        });
        style.border.color = fade(style.border.color, o);
        style
    })
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn system_actions_match_words_and_fuzzy() {
        let (_, label, _, words) = ACTIONS[4];
        assert!(action_matches(label, words, "shut"));
        assert!(action_matches(label, words, "power"));
        assert!(!action_matches(label, words, "firefox"));
        let (_, label, _, words) = ACTIONS[0];
        assert!(action_matches(label, words, "lock"));
    }

    #[test]
    fn tabs_cycle_in_order() {
        for (i, tab) in Tab::ALL.iter().enumerate() {
            assert_eq!(tab.index(), i);
        }
        assert!(Tab::Internet.categories().contains(&"WebBrowser"));
        assert!(Tab::All.categories().is_empty());
    }
}
