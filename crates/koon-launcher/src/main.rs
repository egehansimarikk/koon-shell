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
//! ↑/↓, Ctrl+N/Ctrl+P and PageUp/PageDown move the selection (the
//! highlight glides to it), Enter activates. The card slides in at full
//! opacity; Esc or a click on the dimmed backdrop closes it
//! instantly, together with its surface.
//! Running `koon-launcher` while it is open closes it, so one keybinding
//! toggles it.
//!
//! `koon-launcher --daemon` stays resident with no surface (started by the
//! `[autostart]` of `wayfire.ini`). Parsed `.desktop` entries and resolved icons stay in
//! memory, so each toggle only opens the layer surface; the entries are
//! re-read (off the UI thread) only when the application directories
//! change. A toggle arrives as `koon-launcher` (IPC socket `launcher`) or
//! as `SIGUSR1`. Without `--daemon` the process quits after the first close.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, responsive, row, scrollable, stack, text,
    text_input,
};
use iced::window::Id;
use iced::{Alignment, Element, Event, Length, Point, Subscription, Task, event, mouse};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Entrance, Tween, spring};
use koon_core::config::Config;
use koon_core::dbus::session::{self, SessionAction};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::history::{self, History};
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::widgets::{self, MEDIUM, SEMIBOLD, truncate};
use koon_core::{calc, ipc};

const IPC_NAME: &str = "launcher";
/// Set by `--daemon`: stay resident after the launcher closes.
static DAEMON: AtomicBool = AtomicBool::new(false);
const PAD: f32 = metrics::SPACE_4;
const GAP: f32 = metrics::SPACE_3;
const SEARCH_H: f32 = 44.0;
const TAB_H: f32 = metrics::TARGET_PANEL;
const ROW_HEIGHT: f32 = 48.0;
const ROW_SPACING: f32 = metrics::SPACE_1;
const FOOTER_H: f32 = 20.0;
const ICON_SIZE: u16 = 32;
/// Icons drawn by us (actions, commands) in the same slot.
const GLYPH: f32 = 20.0;
/// Top edge of the card, as a fraction of the screen height.
const TOP: f32 = 0.28;

/// Height left for the results in a card of `height`.
fn list_height(height: f32) -> f32 {
    (height - PAD * 2.0 - SEARCH_H - TAB_H - FOOTER_H - GAP * 3.0).max(ROW_HEIGHT)
}

/// Distance of a card of `height` from the top of a screen of `screen`:
/// [`TOP`], less where it wouldn't fit.
fn card_top(screen: f32, height: f32) -> f32 {
    (screen * TOP).min(screen - height - PAD).max(0.0)
}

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
    pub const RESULT: &str = "result";
    pub const RESULTS: &str = "results";
    pub const KEY_ARROWS: &str = "↑↓";
    pub const KEY_ENTER: &str = "Enter";
    pub const KEY_TAB: &str = "Tab";
    pub const KEY_ESC: &str = "Esc";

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
    /// Application directories changed: freshly parsed entries and their
    /// icons.
    Entries(u64, Vec<DesktopEntry>, HashMap<usize, IconHandle>),
    /// Icons of the entries loaded at start.
    Icons(HashMap<usize, IconHandle>),
    /// The launcher's surface was destroyed by the compositor.
    SurfaceClosed(Id),
    /// `org.koon.Shell.ReloadConfig`.
    ReloadConfig,
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Query(String),
    Clear,
    Move(isize),
    Hover(usize),
    /// The pointer is at this position.
    Pointer(Point),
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
    /// Opening slide of the card (never translucent).
    enter: Entrance,
    /// Y offset of the selection highlight inside the list.
    highlight: Tween,
    /// One tween per tab (0 inactive, 1 active).
    tabs: [Tween; 6],
    /// History write in flight (a one-shot launcher waits for it).
    saving: bool,
    /// Scroll offset and visible height of the result list.
    scroll_y: f32,
    list_height: f32,
    /// The visible layer surface, if any (daemon mode keeps none while
    /// hidden).
    surface: Option<Id>,
    /// [`desktop::apps_stamp`] of the loaded `entries`.
    stamp: u64,
    /// [`Launcher::stamp`] at start.
    first_stamp: u64,
    /// Where the pointer was last seen, and the row under it.
    pointer: Option<Point>,
    hovered: Option<usize>,
    /// The pointer moved since the launcher opened or a key was used. Rows
    /// that merely appear or scroll under a resting pointer aren't selected.
    pointing: bool,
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
        let list_height = list_height(config.launcher.height as f32);
        let stamp = desktop::apps_stamp();
        let mut launcher = Launcher {
            entries: desktop::load_all(),
            history: History::load(),
            config,
            query: String::new(),
            tab: Tab::All,
            items: Vec::new(),
            selected: 0,
            icons: HashMap::new(),
            enter: Entrance::new(),
            highlight: Tween::spring(0.0, spring::SNAPPY),
            tabs,
            saving: false,
            scroll_y: 0.0,
            list_height,
            surface: None,
            stamp,
            first_stamp: stamp,
            pointer: None,
            hovered: None,
            pointing: false,
            focus_frames: 0,
        };
        launcher.rebuild();
        // A daemon waits hidden and looks up every icon meanwhile, so
        // typing never waits for the icon theme; a one-shot launcher opens
        // straight away.
        let open = if DAEMON.load(Ordering::Relaxed) {
            let entries = launcher.entries.clone();
            Task::perform(
                async move {
                    tokio::task::spawn_blocking(move || load_icons(&entries))
                        .await
                        .unwrap_or_default()
                },
                Message::Icons,
            )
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
        self.query.clear();
        self.tab = Tab::All;
        for (i, t) in self.tabs.iter_mut().enumerate() {
            t.snap(if i == 0 { 1.0 } else { 0.0 });
        }
        self.scroll_y = 0.0;
        self.pointer = None;
        self.hovered = None;
        self.pointing = false;
        self.enter.start();
        self.focus_frames = 3;
        self.rebuild();
        self.highlight.snap(0.0);

        let known = self.stamp;
        let refresh = Task::perform(
            async move {
                tokio::task::spawn_blocking(move || {
                    let stamp = desktop::apps_stamp();
                    (stamp != known).then(|| {
                        let entries = desktop::load_all();
                        let icons = load_icons(&entries);
                        (stamp, entries, icons)
                    })
                })
                .await
                .ok()
                .flatten()
            },
            |loaded| match loaded {
                Some((stamp, entries, icons)) => Message::Entries(stamp, entries, icons),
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
        self.enter.is_animating()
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
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                Some(Message::Pointer(position))
            }
            _ => None,
        });
        Subscription::batch([
            keys,
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run_with(IPC_NAME, ipc::listen).map(Message::Ipc),
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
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
        self.pointing = false;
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

    /// Select the row under the pointer, if the pointer is in use.
    fn follow_pointer(&mut self) {
        if let Some(pos) = self.hovered
            && self.pointing
            && pos < self.items.len()
            && pos != self.selected
        {
            self.selected = pos;
            self.highlight.set(Self::row_y(pos));
        }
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
        // Hidden: ignore input that was queued for the old surface.
        if self.surface.is_none()
            && matches!(
                message,
                Message::Query(_)
                    | Message::Clear
                    | Message::Move(_)
                    | Message::Hover(_)
                    | Message::Pointer(_)
                    | Message::Activate
                    | Message::Pick(_)
                    | Message::SelectTab(_)
                    | Message::CycleTab(_)
                    | Message::Close
            )
        {
            return Task::none();
        }
        match message {
            Message::Entries(stamp, entries, icons) => {
                self.stamp = stamp;
                self.entries = entries;
                // Indices changed: resolved icons are keyed by them.
                self.icons = icons;
                self.rebuild();
                Task::none()
            }
            Message::Icons(icons) => {
                // Not if the entries were reloaded in the meantime.
                if self.stamp == self.first_stamp {
                    self.icons = icons;
                }
                Task::none()
            }
            Message::ReloadConfig => {
                self.config = Config::load();
                self.list_height = list_height(self.config.launcher.height as f32);
                theme::apply(&self.config.appearance);
                Task::none()
            }
            Message::Light(on) => {
                anim::set_light(on);
                Task::none()
            }
            Message::SurfaceClosed(id) => {
                if self.surface == Some(id) {
                    self.surface = None;
                }
                self.maybe_exit()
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
                self.pointing = false;
                let last = self.items.len() as isize - 1;
                let pos = (self.selected as isize + delta).clamp(0, last) as usize;
                self.select(pos)
            }
            Message::Hover(pos) => {
                self.hovered = Some(pos);
                self.follow_pointer();
                Task::none()
            }
            Message::Pointer(position) => {
                let moved = self
                    .pointer
                    .replace(position)
                    .is_some_and(|p| p != position);
                if moved && !self.pointing {
                    self.pointing = true;
                    self.follow_pointer();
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
                self.enter.tick(now);
                self.highlight.tick(now);
                for t in &mut self.tabs {
                    t.tick(now);
                }
                if self.focus_frames > 0 {
                    self.focus_frames -= 1;
                    iced::widget::operation::focus(search_id())
                } else {
                    Task::none()
                }
            }
            Message::Ipc(line) => match line.as_str() {
                "toggle" if self.surface.is_none() => self.show(),
                "toggle" | "close" if self.surface.is_some() => self.close(),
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
            Message::Close => self.close(),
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
        tasks.push(self.close());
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

    /// Hide at once: the layer surface (full-screen, exclusive keyboard)
    /// is destroyed in this update, never after an animation, so nothing
    /// invisible is left on the overlay layer to swallow pointer or
    /// keyboard input meant for the panel or the windows below.
    fn close(&mut self) -> Task<Message> {
        let remove = match self.surface.take() {
            Some(id) => Task::done(Message::RemoveWindow(id)),
            None => Task::none(),
        };
        Task::batch([remove, self.maybe_exit()])
    }

    /// A one-shot launcher quits once it is hidden and the history is
    /// saved; a daemon keeps entries and icons for the next toggle.
    fn maybe_exit(&mut self) -> Task<Message> {
        if self.surface.is_some() || self.saving || DAEMON.load(Ordering::Relaxed) {
            return Task::none();
        }
        ipc::cleanup(IPC_NAME);
        iced::exit()
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Message> {
        if self.surface != Some(id) {
            return Space::new().into();
        }
        let backdrop = mouse_area(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fill)
                .style(theme::dim_backdrop(1.0)),
        )
        .on_press(Message::Close);
        stack![backdrop, responsive(|screen| self.card(screen.height))].into()
    }

    /// The card, placed on a screen of `screen` px height.
    fn card(&self, screen: f32) -> Element<'_, Message> {
        let width = self.config.launcher.width as f32;
        let height = self.config.launcher.height as f32;
        let card = container(
            column![
                self.search_bar(),
                self.tab_bar(),
                self.result_list(),
                self.status_bar()
            ]
            .spacing(GAP)
            .padding(PAD),
        )
        .width(Length::Fixed(width))
        .height(Length::Fixed(height))
        .style(theme::shell_card);
        // Opening: a short slide and scale at full opacity (a translucent
        // first or last frame of a full-screen overlay reads as ghosting).
        // Closing has no animation: the card vanishes with its surface.
        container(self.enter.view(opaque(card), (0.5, 0.0), -8.0))
            .center_x(Length::Fill)
            .padding(iced::padding::top(card_top(screen, height)))
            .into()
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

    fn search_bar(&self) -> Element<'_, Message> {
        let input = text_input(strings::PLACEHOLDER, &self.query)
            .id(search_id())
            .on_input(Message::Query)
            .padding(0)
            .size(metrics::FONT_LG)
            .style(theme::bare_input);

        let badge = container(
            text(self.mode_label())
                .size(metrics::FONT_XS)
                .font(SEMIBOLD)
                .color(palette::accent()),
        )
        .padding([3.0, metrics::SPACE_2])
        .style(theme::badge);

        let mut bar = row![
            icons::symbolic(symbolic::SEARCH, 18.0, palette::accent()),
            input,
            badge
        ]
        .spacing(metrics::SPACE_3)
        .align_y(Alignment::Center);
        if !self.query.is_empty() {
            bar = bar.push(
                button(
                    container(icons::symbolic(
                        symbolic::CLOSE,
                        12.0,
                        palette::TEXT_SECONDARY,
                    ))
                    .center(Length::Fill),
                )
                .width(Length::Fixed(metrics::TARGET_PANEL))
                .height(Length::Fixed(metrics::TARGET_PANEL))
                .padding(0)
                .style(theme::round_button)
                .on_press(Message::Clear),
            );
        }

        // The field always has keyboard focus here, so its edge is always
        // in the accent.
        container(bar)
            .center_y(Length::Fixed(SEARCH_H))
            .padding([0.0, metrics::SPACE_3])
            .style(theme::field_frame(1.0, false))
            .into()
    }

    fn tab_bar(&self) -> Element<'_, Message> {
        let mut tabs = row![].spacing(metrics::SPACE_1).align_y(Alignment::Center);
        for tab in Tab::ALL {
            let t = self.tabs[tab.index()].value();
            tabs = tabs.push(
                button(
                    container(text(tab.label()).size(metrics::FONT_SM).font(MEDIUM).color(
                        anim::lerp_color(palette::TEXT_SECONDARY, palette::accent(), t),
                    ))
                    .center_y(Length::Fill),
                )
                .height(Length::Fixed(TAB_H))
                .padding([0.0, metrics::SPACE_3])
                .style(theme::tab_pill(t))
                .on_press(Message::SelectTab(tab)),
            );
        }
        tabs.into()
    }

    fn result_list(&self) -> Element<'_, Message> {
        if self.items.is_empty() {
            let hint = if self.query.trim().starts_with('>') {
                strings::COMMAND_HINT
            } else {
                strings::NO_RESULTS
            };
            return container(text(hint).size(metrics::FONT_MD).color(palette::TEXT_MUTED))
                .center(Length::Fill)
                .into();
        }

        let mut rows = column![].spacing(ROW_SPACING);
        for (pos, item) in self.items.iter().enumerate() {
            rows = rows.push(self.result_row(pos, item));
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

        // The scrollbar gets the gap beside the rows.
        scrollable(container(list).padding(iced::padding::right(metrics::SPACE_2)))
            .direction(widgets::thin_scrollbar())
            .id(list_id())
            .height(Length::Fill)
            .on_scroll(Message::Scrolled)
            .style(theme::thin_scrollable)
            .into()
    }

    fn result_row<'a>(&'a self, pos: usize, item: &'a Item) -> Element<'a, Message> {
        let selected = pos == self.selected;
        let icon_box =
            |el: Element<'a, Message>| container(el).center(Length::Fixed(f32::from(ICON_SIZE)));
        let (icon, title, subtitle, badge): (Element<'a, Message>, String, String, &str) =
            match item {
                Item::App(idx) => {
                    let entry = &self.entries[*idx];
                    let icon = self
                        .icons
                        .get(idx)
                        .map(|h| h.view(f32::from(ICON_SIZE)))
                        .unwrap_or_else(|| {
                            icons::symbolic(
                                symbolic::APP_FALLBACK,
                                f32::from(ICON_SIZE),
                                palette::TEXT_SECONDARY,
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
                            .size(metrics::FONT_XL)
                            .font(SEMIBOLD)
                            .color(palette::accent()),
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
                            GLYPH,
                            palette::accent(),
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
                        icons::symbolic(icon, GLYPH, color),
                        label.to_string(),
                        sub.to_string(),
                        strings::TAB_SYSTEM,
                    )
                }
            };

        let mut labels = column![
            text(truncate(&title, 60))
                .size(metrics::FONT_MD)
                .font(MEDIUM)
                .color(palette::TEXT)
                .wrapping(text::Wrapping::None)
        ]
        .spacing(1)
        .width(Length::Fill)
        .clip(true);
        // Without a comment the name is centred on its own.
        if !subtitle.is_empty() {
            labels = labels.push(
                text(truncate(&subtitle, 80))
                    .size(metrics::FONT_SM)
                    .color(palette::TEXT_SECONDARY)
                    .wrapping(text::Wrapping::None),
            );
        }

        let trailing: Element<'a, Message> = if selected {
            kbd(strings::KEY_ENTER)
        } else {
            text(badge)
                .size(metrics::FONT_XS)
                .color(palette::TEXT_MUTED)
                .into()
        };

        let row = button(
            container(
                row![icon_box(icon), labels, trailing]
                    .spacing(metrics::SPACE_3)
                    .align_y(Alignment::Center),
            )
            .center_y(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(ROW_HEIGHT))
        .padding([0.0, metrics::SPACE_3])
        .style(theme::result_row)
        .on_press(Message::Pick(pos));

        mouse_area(row).on_enter(Message::Hover(pos)).into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let hint = |key: &'static str, label: &'static str| {
            row![
                kbd(key),
                text(label)
                    .size(metrics::FONT_XS)
                    .color(palette::TEXT_MUTED)
            ]
            .spacing(metrics::SPACE_1)
            .align_y(Alignment::Center)
        };
        let unit = if self.items.len() == 1 {
            strings::RESULT
        } else {
            strings::RESULTS
        };
        let count = text(format!("{} {unit}", self.items.len()))
            .size(metrics::FONT_XS)
            .color(palette::TEXT_MUTED);
        container(
            row![
                hint(strings::KEY_ARROWS, strings::NAVIGATE),
                hint(strings::KEY_ENTER, strings::OPEN),
                hint(strings::KEY_TAB, strings::CATEGORY),
                hint(strings::KEY_ESC, strings::CLOSE),
                Space::new().width(Length::Fill),
                count,
            ]
            .spacing(metrics::SPACE_4)
            .align_y(Alignment::Center),
        )
        .center_y(Length::Fixed(FOOTER_H))
        .into()
    }
}

fn load_icons(entries: &[DesktopEntry]) -> HashMap<usize, IconHandle> {
    let icon = |e: &DesktopEntry| IconHandle::from_icon_name(e.icon.as_deref(), ICON_SIZE);
    entries.iter().map(icon).enumerate().collect()
}

/// A keyboard-key chip.
fn kbd(label: &str) -> Element<'_, Message> {
    container(
        text(label)
            .size(metrics::FONT_XS)
            .font(MEDIUM)
            .color(palette::TEXT_SECONDARY),
    )
    .padding([1.0, metrics::SPACE_2])
    .style(theme::kbd)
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
    fn card_sits_at_28_percent_and_stays_on_screen() {
        assert_eq!(card_top(1080.0, 480.0), 1080.0 * TOP);
        // Small screens: keep a margin below, then give up the top.
        assert_eq!(card_top(600.0, 480.0), 600.0 - 480.0 - PAD);
        assert_eq!(card_top(480.0, 480.0), 0.0);
    }

    #[test]
    fn six_rows_fit_the_default_card() {
        let rows = 6.0 * ROW_HEIGHT + 5.0 * ROW_SPACING;
        assert!(list_height(480.0) >= rows);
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
