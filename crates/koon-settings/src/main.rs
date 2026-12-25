//! koon-settings: the Kōon settings app.
//!
//! A regular xdg window (app id `koon-settings`) with a sidebar of eleven
//! pages (`--page <id>`):
//!
//! * `network`: Wi-Fi, adapter addresses (NetworkManager) and Bluetooth
//!   (BlueZ), over the D-Bus services `nmcli` and `bluetoothctl` talk to.
//! * `display`: per-monitor mode and scale (`wlr-randr`, saved in
//!   `wayfire.ini`)
//!   and the night light (`wlsunset`).
//! * `sound`: output and input device, volume, mute (`wpctl`) and the
//!   PipeWire buffer size.
//! * `power`: power profile (TuneD or power-profiles-daemon), brightness and
//!   the screen-off timeout (Wayfire's `[idle]`).
//! * `input`: keyboard layout, mouse and touchpad (Wayfire's `[input]`).
//! * `appearance`: performance mode, wallpaper, light / dark apps, accent,
//!   blur, glass opacity, animations and the language.
//! * `panel`: clock, top-bar modules, Do Not Disturb (live, over
//!   `org.koon.Notify`), popup duration and corner.
//! * `dock`: icon size, wave magnification, intelli-hide and pinned apps.
//! * `startup`: apps started by the session's `autostart` script.
//! * `shortcuts`: the bindings of `wayfire.ini`.
//! * `about`: versions, hardware, Secure Boot key enrolment, project links.
//!
//! Shell settings are written to `~/.config/koon/shell.toml` with
//! [`config::save_patch`] (comments survive), then
//! `org.koon.Shell.ReloadConfig` is broadcast so the running panel, dock
//! and notification centre apply them without a new login. Dock pins go to
//! the dock's own pins file. Every system call is async; nothing blocks
//! `update()`. A page loads its data when it is opened ([`App::enter`]), so
//! the window starts fast on slow machines.
//!
//! Single instance: a second `koon-settings` asks the open window (IPC
//! socket `settings`) to come to the front (on the page it was given) and
//! exits.

mod pages;
mod strings;
mod system;

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::image as img;
use iced::{Element, Size, Subscription, Task, window};
use koon_core::anim::{self, Tween, spring};
use koon_core::config::{self, Accent, Config, ConfigEdit, Motion, NotifyPosition};
use koon_core::dbus::bluetooth::{self, BluetoothState};
use koon_core::dbus::network::{self, AccessPoint, Link, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::display::{self, Output};
use koon_core::icons::{IconHandle, symbolic};
use koon_core::keybinds::{self, Keybind};
use koon_core::night_light::{self, NightLight};
use koon_core::setup::{self, Input, Libinput};
use koon_core::sysinfo::{self, SystemInfo};
use koon_core::theme;
use koon_core::{autostart, dock_pins, ipc, launch, perf};

use system::{Level, Power, Sound, SystemMessage};

const IPC_NAME: &str = "settings";
const APP_ID: &str = "koon-settings";
const WIDTH: f32 = 980.0;
const HEIGHT: f32 = 680.0;
const SECURE_BOOT_COMMAND: &str = "ujust enroll-secure-boot-key";
const GITHUB_URL: &str = "https://github.com/egehansimarikk/koon-shell";
const KOFI_URL: &str = "https://ko-fi.com/egehansimarikk";
const KREOSUS_URL: &str = "https://kreosus.com/egehansimarikk";
/// Bluetooth discovery runs this long per "Search for devices".
const SCAN_WINDOW: Duration = Duration::from_secs(30);
/// Refresh of the Network, Sound and Power pages while they are shown.
const REFRESH: Duration = Duration::from_secs(3);
/// Wi-Fi scan results arrive a few seconds after the request.
const WIFI_SCAN: Duration = Duration::from_secs(4);
/// Pin-list icon size.
const PIN_ICON: u16 = 28;
/// Popup duration slider range (seconds).
const TOAST_SECS: (f32, f32) = (3.0, 10.0);
/// Dock icon size slider range (px).
const ICON_SIZES: (f32, f32) = (36.0, 64.0);

fn main() -> iced::Result {
    // The wallpaper previews decode full-size images.
    perf::release_big_buffers();
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    let page = args
        .iter()
        .position(|a| a == "--page")
        .and_then(|i| args.get(i + 1))
        .and_then(|id| Page::from_id(id));

    // Single instance: raise the open window (on the asked page) instead.
    let request = match page {
        Some(page) => format!("page:{}", page.id()),
        None => "focus".into(),
    };
    if ipc::send(IPC_NAME, &request).is_ok() {
        log::info!("koon-settings is already open");
        return Ok(());
    }

    strings::init();
    let config = Config::load();
    // Multisampling is wasted work on the GPUs the performance mode is for.
    let antialiasing = !config.appearance.performance_mode;
    let result = iced::application(
        move || App::new(page.unwrap_or(Page::Network), config.clone()),
        App::update,
        App::view,
    )
    .title(|_: &App| strings::WINDOW_TITLE.get().to_string())
    .theme(|_: &App| theme::theme())
    .style(theme::window_surface)
    .subscription(App::subscription)
    .exit_on_close_request(false)
    .window(window::Settings {
        size: Size::new(WIDTH, HEIGHT),
        min_size: Some(Size::new(820.0, 560.0)),
        position: window::Position::Centered,
        platform_specific: window::settings::PlatformSpecific {
            application_id: APP_ID.into(),
            ..Default::default()
        },
        ..Default::default()
    })
    .antialiasing(antialiasing)
    .run();
    ipc::cleanup(IPC_NAME);
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Page {
    Network,
    Display,
    Sound,
    Power,
    Input,
    Appearance,
    Panel,
    Dock,
    Startup,
    Shortcuts,
    About,
}

impl Page {
    pub const ALL: [Page; 11] = [
        Page::Network,
        Page::Display,
        Page::Sound,
        Page::Power,
        Page::Input,
        Page::Appearance,
        Page::Panel,
        Page::Dock,
        Page::Startup,
        Page::Shortcuts,
        Page::About,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Page::Network => strings::PAGE_NETWORK,
            Page::Display => strings::PAGE_DISPLAY,
            Page::Sound => strings::PAGE_SOUND,
            Page::Power => strings::PAGE_POWER,
            Page::Input => strings::PAGE_INPUT,
            Page::Appearance => strings::PAGE_APPEARANCE,
            Page::Panel => strings::PAGE_PANEL,
            Page::Dock => strings::PAGE_DOCK,
            Page::Startup => strings::PAGE_STARTUP,
            Page::Shortcuts => strings::PAGE_SHORTCUTS,
            Page::About => strings::PAGE_ABOUT,
        }
        .get()
    }

    /// Command-line / IPC id.
    pub fn id(self) -> &'static str {
        match self {
            Page::Network => "network",
            Page::Display => "display",
            Page::Sound => "sound",
            Page::Power => "power",
            Page::Input => "input",
            Page::Appearance => "appearance",
            Page::Panel => "panel",
            Page::Dock => "dock",
            Page::Startup => "startup",
            Page::Shortcuts => "shortcuts",
            Page::About => "about",
        }
    }

    pub fn from_id(id: &str) -> Option<Page> {
        Page::ALL.into_iter().find(|p| p.id() == id.trim())
    }

    pub fn icon(self) -> &'static [u8] {
        match self {
            Page::Network => symbolic::WIFI,
            Page::Display => symbolic::DISPLAY,
            Page::Sound => symbolic::VOLUME,
            Page::Power => symbolic::POWER,
            Page::Input => symbolic::MOUSE,
            Page::Appearance => symbolic::PALETTE,
            Page::Panel => symbolic::BELL,
            Page::Dock => symbolic::APPS,
            Page::Startup => symbolic::PLAY,
            Page::Shortcuts => symbolic::KEYBOARD,
            Page::About => symbolic::INFO,
        }
    }
}

/// Top-bar module switches (`[panel].show_*`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Module {
    Workspaces,
    Tray,
    Battery,
    Network,
    Volume,
}

impl Module {
    pub const ALL: [Module; 5] = [
        Module::Workspaces,
        Module::Tray,
        Module::Battery,
        Module::Network,
        Module::Volume,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Module::Workspaces => strings::MODULE_WORKSPACES,
            Module::Tray => strings::MODULE_TRAY,
            Module::Battery => strings::MODULE_BATTERY,
            Module::Network => strings::MODULE_NETWORK,
            Module::Volume => strings::MODULE_VOLUME,
        }
        .get()
    }

    fn key(self) -> &'static str {
        match self {
            Module::Workspaces => "show_workspaces",
            Module::Tray => "show_tray",
            Module::Battery => "show_battery_percent",
            Module::Network => "show_network",
            Module::Volume => "show_volume",
        }
    }

    pub fn get(self, panel: &config::PanelConfig) -> bool {
        match self {
            Module::Workspaces => panel.show_workspaces,
            Module::Tray => panel.show_tray,
            Module::Battery => panel.show_battery_percent,
            Module::Network => panel.show_network,
            Module::Volume => panel.show_volume,
        }
    }

    fn set(self, panel: &mut config::PanelConfig, on: bool) {
        match self {
            Module::Workspaces => panel.show_workspaces = on,
            Module::Tray => panel.show_tray = on,
            Module::Battery => panel.show_battery_percent = on,
            Module::Network => panel.show_network = on,
            Module::Volume => panel.show_volume = on,
        }
    }
}

/// Keyboard layouts offered (`XKB_DEFAULT_LAYOUT`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Turkish,
    Us,
}

impl Layout {
    fn xkb(self) -> &'static str {
        match self {
            Layout::Turkish => "tr",
            Layout::Us => "us",
        }
    }

    fn from_xkb(value: &str) -> Option<Self> {
        match value.split(',').next()?.trim() {
            "tr" => Some(Layout::Turkish),
            "us" => Some(Layout::Us),
            _ => None,
        }
    }
}

/// `strftime` clock format for the two switches.
pub fn clock_format(h24: bool, seconds: bool) -> &'static str {
    match (h24, seconds) {
        (true, false) => "%H:%M",
        (true, true) => "%H:%M:%S",
        (false, false) => "%I:%M %p",
        (false, true) => "%I:%M:%S %p",
    }
}

/// Whether a clock format is 24-hour / shows seconds.
pub fn clock_flags(format: &str) -> (bool, bool) {
    let h12 = format.contains("%I") || format.contains("%l") || format.contains("%r");
    let seconds = format.contains("%S") || format.contains("%T") || format.contains("%r");
    (!h12, seconds)
}

/// A wallpaper candidate and its (lazily decoded) thumbnail.
pub struct Wallpaper {
    pub path: PathBuf,
    pub thumb: Option<img::Handle>,
}

/// The chosen mode and scale of one monitor before "Apply".
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OutputChoice {
    pub resolution: (u32, u32),
    pub hz: u32,
    pub scale: f64,
}

/// Wi-Fi and Bluetooth state, fetched together.
#[derive(Debug, Clone, Default)]
pub struct NetSnapshot {
    pub wifi_enabled: Option<bool>,
    pub has_wifi: bool,
    pub status: Option<NetworkStatus>,
    pub bluetooth: BluetoothState,
    /// Wired and Wi-Fi adapters with their addresses.
    pub links: Vec<Link>,
}

async fn fetch_net() -> NetSnapshot {
    let (wifi_enabled, has_wifi, status, bluetooth, links) = futures::join!(
        network::wifi_enabled(),
        network::has_wifi_device(),
        network::status(),
        bluetooth::state(),
        network::links(),
    );
    NetSnapshot {
        wifi_enabled,
        has_wifi,
        status: Some(status),
        bluetooth,
        links,
    }
}

/// What to do with a Bluetooth device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BtAction {
    Connect,
    Disconnect,
    Pair,
    Forget,
}

#[derive(Debug, Clone)]
pub enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// Sound, Power and Startup pages, night light.
    System(SystemMessage),
    Page(Page),
    Frame(Instant),
    Ipc(String),
    CloseRequested(window::Id),
    Exit,
    /// `shell.toml` written and the reload broadcast sent.
    Saved(Result<(), String>),
    /// A system call finished; failures are shown in the status line.
    Done(Result<(), String>),

    // Appearance
    EnvLoaded(HashMap<String, String>),
    WallpapersListed(Vec<PathBuf>),
    Thumbnail(PathBuf, Option<img::Handle>),
    PickWallpaper(PathBuf),
    WallpaperSet(PathBuf, Result<(), String>),
    WallpaperPath(String),
    WallpaperPathSubmit,
    ChooseFile,
    FileChosen(Option<PathBuf>),
    Accent(Accent),
    AccentInput(String),
    AccentSubmit,
    Blur(bool),
    Glass(f32),
    GlassRelease,
    Motion(Motion),
    PerformanceMode(bool),
    DarkLoaded(Option<bool>),
    Dark(bool),
    Language(bool),

    // Panel & notifications
    Clock24(bool),
    ClockSeconds(bool),
    ShowDate(bool),
    Module(Module, bool),
    Center(Option<CenterState>),
    Dnd(bool),
    ToastSecs(f32),
    ToastRelease,
    Position(NotifyPosition),

    // Dock
    IconSize(f32),
    IconSizeRelease,
    Magnification(bool),
    IntelliHide(bool),
    EntriesLoaded(Arc<Vec<DesktopEntry>>),
    PinMove(usize, bool),
    PinRemove(usize),
    PinsSaved(Result<(), String>),

    // Display, mouse & keyboard
    Outputs(Result<Vec<Output>, String>),
    OutputResolution(String, (u32, u32)),
    OutputRefresh(String, u32),
    OutputScale(String, f64),
    OutputApply(String),
    OutputApplied(Result<(), String>),
    Layout(Layout),
    LayoutSaved(Result<PathBuf, String>),
    InputLoaded(Input),
    /// Change the shown pointer settings without saving (slider drag).
    PointerPreview(Libinput),
    Pointer(Libinput),
    PointerSave,

    // Shortcuts
    KeybindsLoaded(Vec<Keybind>),
    KeyEdit(usize),
    KeyInput(String),
    KeyCancel,
    KeySave,
    KeySaved(Result<(), String>),

    // Network & Bluetooth
    NetRefresh,
    Net(Box<NetSnapshot>),
    WifiToggle(bool),
    WifiScan,
    AccessPoints(Vec<AccessPoint>),
    ApPick(String),
    Password(String),
    WifiConnect,
    WifiForget(String),
    WifiForgotten(Result<(), String>),
    WifiResult(Result<(), String>),
    BtPower(bool),
    BtScan,
    BtScanStop(u64),
    BtDevice(String, BtAction),
    BtPaired(String, Result<(), String>),
    BtResult(String, Result<(), String>),

    // About
    SysInfo(Box<SystemInfo>),
    EnrollKey,
    OpenUrl(&'static str),
}

/// Last save / action result shown under the sidebar.
#[derive(Debug, Clone)]
pub enum Status {
    Idle,
    Saved,
    Failed(String),
}

pub struct App {
    pub page: Page,
    /// 0 → 1 when a page appears (fade + slide).
    pub page_in: Tween,
    pub config: Config,
    pub status: Status,
    pub terminal: String,

    /// Light mode is on, whatever the reason.
    pub light: bool,

    pub wallpapers: Vec<Wallpaper>,
    pub wallpapers_loaded: bool,
    /// A thumbnail is being decoded.
    pub decoding: bool,
    pub wallpaper: Option<PathBuf>,
    pub wallpaper_input: String,
    /// `zenity` or `kdialog`, whichever is installed.
    pub file_chooser: Option<&'static str>,

    /// The custom accent field (`#rrggbb`).
    pub accent_input: String,

    /// Apps prefer their dark style; `None` without `gsettings`.
    pub dark: Option<bool>,

    pub center: Option<CenterState>,

    pub entries: Arc<Vec<DesktopEntry>>,
    pub pin_icons: HashMap<String, IconHandle>,
    pub pins: Vec<String>,

    pub outputs: Option<Result<Vec<Output>, String>>,
    pub output_choice: HashMap<String, OutputChoice>,
    pub applying_output: Option<String>,
    pub night: NightLight,
    pub has_wlsunset: bool,
    /// `None` for a layout that is not offered here.
    pub layout: Option<Layout>,
    pub libinput: Libinput,

    pub keybinds: Vec<Keybind>,
    /// Shortcut being rebound: index into `keybinds` and the typed key.
    pub key_edit: Option<(usize, String)>,

    pub net: NetSnapshot,
    pub access_points: Vec<AccessPoint>,
    pub selected_ap: Option<String>,
    pub password: String,
    pub wifi_busy: bool,
    pub wifi_error: Option<String>,
    /// Device paths with an operation running.
    pub bt_busy: Vec<String>,
    /// Bumped per scan so a stale "stop" timer is ignored.
    pub bt_scan: u64,
    pub bt_scanning: bool,

    pub sound: Sound,
    pub sound_loaded: bool,
    pub power: Power,
    pub power_loaded: bool,
    /// Levels being applied right now.
    pub levels_busy: Vec<Level>,
    /// Bumped with every sound or power change, to drop older snapshots.
    pub revision: u64,

    pub startup: Vec<autostart::App>,
    pub startup_query: String,

    pub sys: Option<SystemInfo>,
    pub has_ujust: bool,
}

impl App {
    fn new(page: Page, config: Config) -> (Self, Task<Message>) {
        theme::apply(&config.appearance);
        koon_core::accent::init();
        let pins = dock_pins::load().unwrap_or_else(|| config.dock.pinned.clone());
        let accent_input = match config.appearance.accent {
            accent @ Accent::Custom(_) => accent.as_str().into_owned(),
            _ => String::new(),
        };
        let mut app = App {
            page,
            page_in: Tween::spring(1.0, spring::SMOOTH),
            terminal: config.terminal.clone(),
            config,
            status: Status::Idle,
            light: false,
            wallpapers: Vec::new(),
            wallpapers_loaded: false,
            decoding: false,
            wallpaper: std::env::var_os(setup::WALLPAPER).map(PathBuf::from),
            wallpaper_input: String::new(),
            file_chooser: ["zenity", "kdialog"]
                .into_iter()
                .find(|c| launch::find_in_path(c).is_some()),
            accent_input,
            dark: None,
            center: None,
            entries: Arc::default(),
            pin_icons: HashMap::new(),
            pins,
            outputs: None,
            output_choice: HashMap::new(),
            applying_output: None,
            night: NightLight::default(),
            has_wlsunset: night_light::installed(),
            layout: None,
            libinput: Libinput::default(),
            keybinds: Vec::new(),
            key_edit: None,
            net: NetSnapshot::default(),
            access_points: Vec::new(),
            selected_ap: None,
            password: String::new(),
            wifi_busy: false,
            wifi_error: None,
            bt_busy: Vec::new(),
            bt_scan: 0,
            bt_scanning: false,
            sound: Sound::default(),
            sound_loaded: false,
            power: Power::default(),
            power_loaded: false,
            levels_busy: Vec::new(),
            revision: 0,
            startup: Vec::new(),
            startup_query: String::new(),
            sys: None,
            has_ujust: launch::find_in_path("ujust").is_some(),
        };
        let enter = app.enter(page);
        (app, enter)
    }

    /// Load what `page` shows. Data that can't change behind our back is
    /// loaded only once.
    fn enter(&mut self, page: Page) -> Task<Message> {
        let system = |m| Task::done(Message::System(m));
        match page {
            Page::Network => Task::batch([
                Task::done(Message::NetRefresh),
                Task::done(Message::WifiScan),
            ]),
            Page::Display => Task::batch([
                Task::perform(display::outputs(), Message::Outputs),
                Task::perform(night_light::read(), |n| {
                    Message::System(SystemMessage::NightLoaded(n))
                }),
            ]),
            Page::Sound => system(SystemMessage::SoundRefresh),
            Page::Power => system(SystemMessage::PowerRefresh),
            Page::Input => Task::perform(setup::read_input(), Message::InputLoaded),
            Page::Appearance => {
                let wallpapers = if self.wallpapers_loaded {
                    self.next_thumbnail()
                } else {
                    Task::batch([
                        Task::perform(setup::read_environment(), Message::EnvLoaded),
                        Task::perform(setup::list_wallpapers(), Message::WallpapersListed),
                    ])
                };
                Task::batch([
                    wallpapers,
                    Task::perform(setup::prefers_dark(), Message::DarkLoaded),
                ])
            }
            Page::Dock => self.load_entries(),
            Page::Startup => Task::batch([
                self.load_entries(),
                Task::perform(autostart::read(), |apps| {
                    Message::System(SystemMessage::StartupLoaded(apps))
                }),
            ]),
            Page::Shortcuts => Task::perform(keybinds::read(), Message::KeybindsLoaded),
            Page::About if self.sys.is_none() => {
                Task::perform(sysinfo::gather(), |s| Message::SysInfo(Box::new(s)))
            }
            Page::About | Page::Panel => Task::none(),
        }
    }

    fn load_entries(&self) -> Task<Message> {
        if self.entries.is_empty() {
            Task::perform(load_entries(), Message::EntriesLoaded)
        } else {
            Task::none()
        }
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run_with(IPC_NAME, ipc::listen).map(Message::Ipc),
            Subscription::run(notify_center::stream).map(Message::Center),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(perf::stream).map(Message::Light),
            window::close_requests().map(Message::CloseRequested),
            anim::frames(self.page_in.is_animating(), Message::Frame),
        ];
        let every = || iced::time::every(REFRESH);
        match self.page {
            Page::Network => subs.push(every().map(|_| Message::NetRefresh)),
            Page::Sound => {
                subs.push(every().map(|_| Message::System(SystemMessage::SoundRefresh)));
            }
            Page::Power => {
                subs.push(every().map(|_| Message::System(SystemMessage::PowerRefresh)));
            }
            _ => {}
        }
        Subscription::batch(subs)
    }

    /// Opacity of the page content (page transition).
    pub fn fade(&self) -> f32 {
        self.page_in.value().clamp(0.0, 1.0)
    }

    /// Write `edits` to shell.toml off-thread, then tell the shell.
    fn save(&mut self, edits: Vec<ConfigEdit>) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config::save_patch(&edits))
                    .await
                    .map_err(|e| e.to_string())??;
                koon_core::dbus::shell::emit_reload().await
            },
            Message::Saved,
        )
    }

    /// [`App::save`] for a setting that also switches compositor effects.
    /// koon-panel does that too when it gets the signal; here it also works
    /// without a running panel.
    fn save_effects(edit: ConfigEdit) -> Task<Message> {
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || config::save_patch(&[edit]))
                    .await
                    .map_err(|e| e.to_string())??;
                perf::sync_compositor().await?;
                koon_core::dbus::shell::emit_reload().await
            },
            Message::Saved,
        )
    }

    /// Tell the shell after a change that is not in shell.toml.
    fn broadcast() -> Task<Message> {
        Task::perform(koon_core::dbus::shell::emit_reload(), Message::Done)
    }

    fn adapter(&self) -> Option<String> {
        self.net.bluetooth.adapter.clone()
    }

    /// End a running Bluetooth scan (BlueZ discovery is per client).
    fn stop_scan(&mut self) -> Task<Message> {
        if !self.bt_scanning {
            return Task::none();
        }
        self.bt_scanning = false;
        self.bt_scan += 1;
        match self.adapter() {
            Some(adapter) => Task::perform(
                async move { bluetooth::stop_discovery(&adapter).await },
                Message::Done,
            ),
            None => Task::none(),
        }
    }

    /// Decode the next missing wallpaper thumbnail (one at a time and only
    /// while the page is shown, so a folder of 4K images never keeps a slow
    /// CPU busy in the background).
    fn next_thumbnail(&mut self) -> Task<Message> {
        if self.decoding || self.page != Page::Appearance {
            return Task::none();
        }
        match self.wallpapers.iter().find(|w| w.thumb.is_none()) {
            Some(w) => {
                self.decoding = true;
                let path = w.path.clone();
                Task::perform(decode_thumbnail(path), |(p, h)| Message::Thumbnail(p, h))
            }
            None => Task::none(),
        }
    }

    fn failed(&mut self, err: String) {
        log::warn!("{err}");
        self.status = Status::Failed(err);
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Light(on) => {
                anim::set_light(on);
                self.light = on;
                Task::none()
            }
            Message::System(message) => self.update_system(message),
            Message::Page(page) => {
                if page == self.page {
                    return Task::none();
                }
                let leave = if self.page == Page::Network {
                    self.stop_scan()
                } else {
                    Task::none()
                };
                self.page = page;
                if !anim::light() {
                    self.page_in.restart(0.0, 1.0);
                }
                let enter = self.enter(page);
                let top = iced::widget::operation::snap_to(
                    pages::PAGE_SCROLL,
                    iced::widget::scrollable::RelativeOffset::START,
                );
                Task::batch([leave, enter, top])
            }
            Message::Frame(now) => {
                self.page_in.tick(now);
                Task::none()
            }
            Message::Ipc(line) => {
                let focus = window::latest().and_then(window::gain_focus);
                match line.trim().strip_prefix("page:").and_then(Page::from_id) {
                    Some(page) => Task::batch([self.update(Message::Page(page)), focus]),
                    None => focus,
                }
            }
            Message::CloseRequested(_) => {
                let stop = self.stop_scan();
                stop.chain(Task::done(Message::Exit))
            }
            Message::Exit => iced::exit(),
            Message::Saved(result) => {
                match result {
                    Ok(()) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    self.failed(err);
                }
                Task::none()
            }
            message => self.update_page(message),
        }
    }

    fn update_page(&mut self, message: Message) -> Task<Message> {
        match message {
            // -------------------------------------------------------------
            // Appearance
            // -------------------------------------------------------------
            Message::EnvLoaded(env) => {
                if let Some(path) = env.get(setup::WALLPAPER).filter(|p| !p.is_empty()) {
                    self.wallpaper = Some(PathBuf::from(path));
                }
                Task::none()
            }
            Message::WallpapersListed(paths) => {
                self.wallpapers_loaded = true;
                self.wallpapers = paths
                    .into_iter()
                    .map(|path| Wallpaper { path, thumb: None })
                    .collect();
                self.next_thumbnail()
            }
            Message::Thumbnail(path, handle) => {
                self.decoding = false;
                match handle {
                    Some(h) => {
                        if let Some(w) = self.wallpapers.iter_mut().find(|w| w.path == path) {
                            w.thumb = Some(h);
                        }
                    }
                    // Undecodable: drop it from the grid.
                    None => self.wallpapers.retain(|w| w.path != path),
                }
                self.next_thumbnail()
            }
            Message::PickWallpaper(path) => {
                let p = path.clone();
                Task::perform(setup::set_wallpaper(path), move |r| {
                    Message::WallpaperSet(p.clone(), r)
                })
            }
            Message::WallpaperSet(path, result) => {
                match result {
                    Ok(()) => {
                        self.status = Status::Saved;
                        self.wallpaper = Some(path);
                    }
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::WallpaperPath(value) => {
                self.wallpaper_input = value;
                Task::none()
            }
            Message::WallpaperPathSubmit => {
                let path = PathBuf::from(self.wallpaper_input.trim());
                if !setup::is_image(&path) {
                    self.failed(format!(
                        "{}: {}",
                        path.display(),
                        strings::NOT_AN_IMAGE.get()
                    ));
                    return Task::none();
                }
                Task::done(Message::PickWallpaper(path))
            }
            Message::ChooseFile => match self.file_chooser {
                Some(tool) => Task::perform(choose_file(tool), Message::FileChosen),
                None => Task::none(),
            },
            Message::FileChosen(Some(path)) => {
                self.wallpaper_input = path.to_string_lossy().into_owned();
                Task::done(Message::PickWallpaper(path))
            }
            Message::FileChosen(None) => Task::none(),
            Message::Accent(accent) => {
                self.config.appearance.accent = accent;
                theme::apply(&self.config.appearance);
                self.save(vec![ConfigEdit::new(
                    "appearance",
                    "accent",
                    accent.as_str(),
                )])
            }
            Message::Glass(value) => {
                self.config.appearance.glass_opacity = value;
                theme::apply(&self.config.appearance);
                Task::none()
            }
            Message::GlassRelease => {
                let v = f64::from(self.config.appearance.glass());
                self.save(vec![ConfigEdit::new("appearance", "glass_opacity", v)])
            }
            Message::Motion(motion) => {
                self.config.appearance.motion = motion;
                theme::apply(&self.config.appearance);
                self.save(vec![ConfigEdit::new(
                    "appearance",
                    "motion",
                    motion.as_str(),
                )])
            }
            Message::AccentInput(value) => {
                self.accent_input = value;
                Task::none()
            }
            Message::AccentSubmit => match koon_core::accent::parse_hex(&self.accent_input) {
                Some(rgb) => Task::done(Message::Accent(Accent::Custom(rgb))),
                None => Task::none(),
            },
            Message::Blur(on) => {
                self.config.appearance.blur = on;
                theme::apply(&self.config.appearance);
                Self::save_effects(ConfigEdit::new("appearance", "blur", on))
            }
            Message::PerformanceMode(on) => {
                self.config.appearance.performance_mode = on;
                Self::save_effects(ConfigEdit::new("appearance", "performance_mode", on))
            }
            Message::DarkLoaded(dark) => {
                self.dark = dark;
                Task::none()
            }
            Message::Dark(dark) => {
                self.dark = Some(dark);
                Task::perform(setup::set_prefers_dark(dark), Message::Saved)
            }
            Message::Language(turkish) => {
                strings::set_turkish(turkish);
                let locale = if turkish {
                    "tr_TR.UTF-8"
                } else {
                    "en_US.UTF-8"
                };
                let vars = vec![(setup::LANG.to_string(), locale.to_string())];
                Task::perform(setup::write_environment(vars), |r| {
                    Message::Saved(r.map(|_| ()))
                })
            }

            // -------------------------------------------------------------
            // Panel & notifications
            // -------------------------------------------------------------
            Message::Clock24(h24) => {
                let (_, seconds) = clock_flags(&self.config.panel.clock_format);
                self.set_clock(h24, seconds)
            }
            Message::ClockSeconds(seconds) => {
                let (h24, _) = clock_flags(&self.config.panel.clock_format);
                self.set_clock(h24, seconds)
            }
            Message::ShowDate(on) => {
                self.config.panel.show_date = on;
                self.save(vec![ConfigEdit::new("panel", "show_date", on)])
            }
            Message::Module(module, on) => {
                module.set(&mut self.config.panel, on);
                self.save(vec![ConfigEdit::new("panel", module.key(), on)])
            }
            Message::Center(center) => {
                self.center = center;
                Task::none()
            }
            Message::Dnd(on) => {
                if let Some(c) = &mut self.center {
                    c.dnd = on;
                }
                Task::perform(notify_center::set_dnd(on), Message::Done)
            }
            Message::ToastSecs(secs) => {
                self.config.notify.default_timeout_ms =
                    (secs.clamp(TOAST_SECS.0, TOAST_SECS.1).round() * 1000.0) as u32;
                Task::none()
            }
            Message::ToastRelease => {
                let ms = i64::from(self.config.notify.default_timeout_ms);
                self.save(vec![ConfigEdit::new("notify", "default_timeout_ms", ms)])
            }
            Message::Position(position) => {
                self.config.notify.position = position;
                self.save(vec![ConfigEdit::new(
                    "notify",
                    "position",
                    position.as_str(),
                )])
            }

            // -------------------------------------------------------------
            // Dock
            // -------------------------------------------------------------
            Message::IconSize(size) => {
                self.config.dock.icon_size = size.clamp(ICON_SIZES.0, ICON_SIZES.1).round() as u16;
                Task::none()
            }
            Message::IconSizeRelease => {
                let size = i64::from(self.config.dock.icon_size);
                self.save(vec![ConfigEdit::new("dock", "icon_size", size)])
            }
            Message::Magnification(on) => {
                self.config.dock.magnification = on;
                self.save(vec![ConfigEdit::new("dock", "magnification", on)])
            }
            Message::IntelliHide(on) => {
                self.config.dock.intelli_hide = on;
                self.save(vec![ConfigEdit::new("dock", "intelli_hide", on)])
            }
            Message::EntriesLoaded(entries) => {
                self.entries = entries;
                // `shell.toml` pins may list alternatives: show the one the
                // dock shows.
                let installed = |id: &str| self.entries.iter().any(|e| e.id == id);
                self.pins = dock_pins::resolve(&self.pins, installed);
                self.refresh_pin_icons();
                Task::none()
            }
            Message::PinMove(i, up) => {
                let j = if up { i.checked_sub(1) } else { Some(i + 1) };
                match j {
                    Some(j) if j < self.pins.len() && i < self.pins.len() => {
                        self.pins.swap(i, j);
                        self.save_pins()
                    }
                    _ => Task::none(),
                }
            }
            Message::PinRemove(i) => {
                if i < self.pins.len() {
                    self.pins.remove(i);
                    return self.save_pins();
                }
                Task::none()
            }
            Message::PinsSaved(result) => match result {
                Ok(()) => {
                    self.status = Status::Saved;
                    Self::broadcast()
                }
                Err(err) => {
                    self.failed(err);
                    Task::none()
                }
            },

            // -------------------------------------------------------------
            // Display, mouse & keyboard
            // -------------------------------------------------------------
            Message::Outputs(result) => {
                if let Ok(outputs) = &result {
                    for o in outputs {
                        if let Some(mode) = o.current_mode() {
                            self.output_choice
                                .entry(o.name.clone())
                                .or_insert(OutputChoice {
                                    resolution: (mode.width, mode.height),
                                    hz: mode.hz(),
                                    scale: o.scale,
                                });
                        }
                    }
                }
                self.outputs = Some(result);
                Task::none()
            }
            Message::OutputResolution(name, resolution) => {
                let fastest = self.output(&name).and_then(|o| {
                    o.modes_for(resolution.0, resolution.1)
                        .first()
                        .map(|m| m.hz())
                });
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.resolution = resolution;
                    // Keep the refresh rate if the new resolution has it.
                    let keeps = self
                        .outputs
                        .as_ref()
                        .and_then(|r| r.as_ref().ok())
                        .is_some_and(|outs| {
                            outs.iter().any(|o| {
                                o.name == name
                                    && o.modes_for(resolution.0, resolution.1)
                                        .iter()
                                        .any(|m| m.hz() == c.hz)
                            })
                        });
                    if !keeps && let Some(hz) = fastest {
                        c.hz = hz;
                    }
                }
                Task::none()
            }
            Message::OutputRefresh(name, hz) => {
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.hz = hz;
                }
                Task::none()
            }
            Message::OutputScale(name, scale) => {
                if let Some(c) = self.output_choice.get_mut(&name) {
                    c.scale = scale;
                }
                Task::none()
            }
            Message::OutputApply(name) => {
                // One at a time: each apply rewrites the saved layout.
                if self.applying_output.is_some() {
                    return Task::none();
                }
                let Some(choice) = self.output_choice.get(&name).copied() else {
                    return Task::none();
                };
                let mode = self.output(&name).and_then(|o| {
                    o.modes_for(choice.resolution.0, choice.resolution.1)
                        .into_iter()
                        .find(|m| m.hz() == choice.hz)
                });
                let Some(mode) = mode else {
                    return Task::none();
                };
                self.applying_output = Some(name.clone());
                Task::perform(
                    async move { display::apply(&name, mode, choice.scale).await },
                    Message::OutputApplied,
                )
            }
            Message::OutputApplied(result) => {
                self.applying_output = None;
                match result {
                    Ok(()) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::perform(display::outputs(), Message::Outputs)
            }
            Message::Layout(layout) => {
                self.layout = Some(layout);
                let vars = vec![(setup::XKB_LAYOUT.to_string(), layout.xkb().to_string())];
                Task::perform(setup::write_environment(vars), Message::LayoutSaved)
            }
            Message::LayoutSaved(result) => {
                match result {
                    Ok(_) => self.status = Status::Saved,
                    Err(err) => self.failed(err),
                }
                Task::none()
            }
            Message::InputLoaded(input) => {
                self.libinput = input.pointer;
                let layout = input
                    .layout
                    .unwrap_or_else(|| koon_core::keyboard::layout_label().to_ascii_lowercase());
                self.layout = Layout::from_xkb(&layout);
                Task::none()
            }
            Message::PointerPreview(settings) => {
                self.libinput = settings;
                Task::none()
            }
            Message::Pointer(settings) => {
                self.libinput = settings;
                Task::done(Message::PointerSave)
            }
            Message::PointerSave => {
                Task::perform(setup::set_libinput(self.libinput), Message::Saved)
            }

            // -------------------------------------------------------------
            // Shortcuts
            // -------------------------------------------------------------
            Message::KeybindsLoaded(list) => {
                self.keybinds = list;
                Task::none()
            }
            Message::KeyEdit(i) => {
                self.key_edit = self.keybinds.get(i).map(|k| (i, k.key.clone()));
                Task::none()
            }
            Message::KeyInput(text) => {
                if let Some((_, typed)) = &mut self.key_edit {
                    *typed = text;
                }
                Task::none()
            }
            Message::KeyCancel => {
                self.key_edit = None;
                Task::none()
            }
            Message::KeySave => {
                let Some((i, key)) = &self.key_edit else {
                    return Task::none();
                };
                let key = key.trim().to_string();
                if self.keybinds.get(*i).is_some_and(|k| k.key == key) {
                    self.key_edit = None;
                    return Task::none();
                }
                Task::perform(keybinds::set_key(*i, key), Message::KeySaved)
            }
            // A refused key stays in the field, to be corrected.
            Message::KeySaved(result) => {
                let reload = if result.is_ok() {
                    self.key_edit = None;
                    Task::perform(keybinds::read(), Message::KeybindsLoaded)
                } else {
                    Task::none()
                };
                Task::batch([Task::done(Message::Saved(result)), reload])
            }

            // -------------------------------------------------------------
            // Network & Bluetooth
            // -------------------------------------------------------------
            Message::NetRefresh => Task::perform(fetch_net(), |n| Message::Net(Box::new(n))),
            Message::Net(snapshot) => {
                self.net = *snapshot;
                Task::none()
            }
            Message::WifiToggle(on) => {
                self.net.wifi_enabled = Some(on);
                Task::perform(network::set_wifi_enabled(on), Message::Done)
                    .chain(Task::done(Message::NetRefresh))
            }
            // The known networks at once, then the result of the scan.
            Message::WifiScan => Task::batch([
                Task::perform(network::access_points(), Message::AccessPoints),
                Task::perform(
                    async {
                        network::request_scan().await;
                        tokio::time::sleep(WIFI_SCAN).await;
                        network::access_points().await
                    },
                    Message::AccessPoints,
                ),
            ]),
            Message::WifiForget(ssid) => Task::perform(
                async move { network::forget(&ssid).await },
                Message::WifiForgotten,
            ),
            Message::WifiForgotten(result) => {
                if let Err(err) = result {
                    self.failed(err);
                }
                Task::batch([
                    Task::done(Message::NetRefresh),
                    Task::perform(network::access_points(), Message::AccessPoints),
                ])
            }
            Message::AccessPoints(aps) => {
                self.access_points = aps;
                Task::none()
            }
            Message::ApPick(ssid) => {
                let needs_password = self
                    .access_points
                    .iter()
                    .find(|a| a.ssid == ssid)
                    .is_some_and(|a| a.secured && !a.known);
                self.wifi_error = None;
                self.password.clear();
                if needs_password {
                    self.selected_ap = Some(ssid);
                    Task::none()
                } else {
                    self.selected_ap = Some(ssid);
                    Task::done(Message::WifiConnect)
                }
            }
            Message::Password(value) => {
                self.password = value;
                Task::none()
            }
            Message::WifiConnect => {
                let Some(ap) = self
                    .selected_ap
                    .as_ref()
                    .and_then(|s| self.access_points.iter().find(|a| &a.ssid == s))
                    .cloned()
                else {
                    return Task::none();
                };
                self.wifi_busy = true;
                let password = (!self.password.is_empty()).then(|| self.password.clone());
                Task::perform(
                    async move { network::connect(&ap, password.as_deref()).await },
                    Message::WifiResult,
                )
            }
            Message::WifiResult(result) => {
                self.wifi_busy = false;
                match result {
                    Ok(()) => {
                        self.selected_ap = None;
                        self.password.clear();
                        self.wifi_error = None;
                    }
                    Err(err) => self.wifi_error = Some(err),
                }
                Task::batch([
                    Task::done(Message::NetRefresh),
                    Task::done(Message::WifiScan),
                ])
            }
            Message::BtPower(on) => {
                let Some(adapter) = self.adapter() else {
                    return Task::none();
                };
                self.net.bluetooth.powered = on;
                let stop = if on { Task::none() } else { self.stop_scan() };
                let power = Task::perform(
                    async move { bluetooth::set_powered(&adapter, on).await },
                    Message::Done,
                );
                Task::batch([stop, power.chain(Task::done(Message::NetRefresh))])
            }
            Message::BtScan => {
                let Some(adapter) = self.adapter() else {
                    return Task::none();
                };
                if self.bt_scanning {
                    return Task::none();
                }
                self.bt_scanning = true;
                self.bt_scan += 1;
                let generation = self.bt_scan;
                Task::batch([
                    Task::perform(
                        async move { bluetooth::start_discovery(&adapter).await },
                        Message::Done,
                    ),
                    Task::perform(tokio::time::sleep(SCAN_WINDOW), move |()| {
                        Message::BtScanStop(generation)
                    }),
                ])
            }
            Message::BtScanStop(generation) => {
                if generation == self.bt_scan {
                    return self.stop_scan();
                }
                Task::none()
            }
            Message::BtDevice(path, action) => {
                if self.bt_busy.contains(&path) {
                    return Task::none();
                }
                self.bt_busy.push(path.clone());
                let adapter = self.adapter().unwrap_or_default();
                match action {
                    BtAction::Pair => Task::perform(
                        async move {
                            let result = bluetooth::pair(&path).await;
                            (path, result)
                        },
                        |(path, result)| Message::BtPaired(path, result),
                    ),
                    action => Task::perform(
                        async move {
                            let result = match action {
                                BtAction::Connect => bluetooth::connect(&path).await,
                                BtAction::Disconnect => bluetooth::disconnect(&path).await,
                                _ => bluetooth::remove_device(&adapter, &path).await,
                            };
                            (path, result)
                        },
                        |(path, result)| Message::BtResult(path, result),
                    ),
                }
            }
            Message::BtPaired(path, result) => match result {
                Ok(()) => Task::perform(
                    async move {
                        let result = bluetooth::trust_and_connect(&path).await;
                        (path, result)
                    },
                    |(path, result)| Message::BtResult(path, result),
                ),
                Err(err) => Task::done(Message::BtResult(path, Err(err))),
            },
            Message::BtResult(path, result) => {
                self.bt_busy.retain(|p| p != &path);
                if let Err(err) = result {
                    self.failed(format!("Bluetooth: {err}"));
                }
                Task::done(Message::NetRefresh)
            }

            // -------------------------------------------------------------
            // About
            // -------------------------------------------------------------
            Message::SysInfo(info) => {
                self.sys = Some(*info);
                Task::none()
            }
            Message::EnrollKey => {
                if let Err(err) = launch::run_command(SECURE_BOOT_COMMAND, true, &self.terminal) {
                    self.failed(err.to_string());
                }
                Task::none()
            }
            Message::OpenUrl(url) => {
                if let Err(err) =
                    launch::spawn_shell(&format!("xdg-open {}", launch::shell_quote(url)), None)
                {
                    self.failed(err.to_string());
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn set_clock(&mut self, h24: bool, seconds: bool) -> Task<Message> {
        let format = clock_format(h24, seconds);
        self.config.panel.clock_format = format.into();
        self.save(vec![ConfigEdit::new("panel", "clock_format", format)])
    }

    fn output(&self, name: &str) -> Option<&Output> {
        self.outputs
            .as_ref()?
            .as_ref()
            .ok()?
            .iter()
            .find(|o| o.name == name)
    }

    /// The installed entry of a pinned id.
    pub fn entry(&self, id: &str) -> Option<&DesktopEntry> {
        self.entries.iter().find(|e| e.id == id)
    }

    fn refresh_pin_icons(&mut self) {
        for id in &self.pins {
            if self.pin_icons.contains_key(id) {
                continue;
            }
            let icon = self
                .entries
                .iter()
                .find(|e| &e.id == id)
                .and_then(|e| e.icon.clone());
            self.pin_icons.insert(
                id.clone(),
                IconHandle::from_icon_name(icon.as_deref(), PIN_ICON),
            );
        }
    }

    fn save_pins(&mut self) -> Task<Message> {
        let pins = self.pins.clone();
        Task::perform(
            async move {
                tokio::task::spawn_blocking(move || dock_pins::save(&pins))
                    .await
                    .map_err(|e| e.to_string())?
                    .map_err(|e| e.to_string())
            },
            Message::PinsSaved,
        )
    }

    fn view(&self) -> Element<'_, Message> {
        pages::view(self)
    }
}

async fn load_entries() -> Arc<Vec<DesktopEntry>> {
    Arc::new(
        tokio::task::spawn_blocking(desktop::load_all)
            .await
            .unwrap_or_default(),
    )
}

/// Decode a small preview of `path` off the UI thread.
async fn decode_thumbnail(path: PathBuf) -> (PathBuf, Option<img::Handle>) {
    let p = path.clone();
    let handle = tokio::task::spawn_blocking(move || {
        let image = ::image::ImageReader::open(&p)
            .ok()?
            .with_guessed_format()
            .ok()?
            .decode()
            .ok()?;
        let thumb = image.thumbnail(320, 180).to_rgba8();
        let (w, h) = thumb.dimensions();
        Some(img::Handle::from_rgba(w, h, thumb.into_raw()))
    })
    .await
    .ok()
    .flatten();
    (path, handle)
}

/// Ask `zenity` or `kdialog` for an image; `None` if cancelled.
async fn choose_file(tool: &'static str) -> Option<PathBuf> {
    let mut cmd = tokio::process::Command::new(tool);
    match tool {
        "zenity" => {
            cmd.args([
                "--file-selection",
                "--title",
                strings::WALLPAPER.get(),
                "--file-filter",
                "Images | *.png *.jpg *.jpeg *.PNG *.JPG *.JPEG",
            ]);
        }
        _ => {
            let home = std::env::var("HOME").unwrap_or_else(|_| "/".into());
            cmd.args(["--getopenfilename", &home, "image/png image/jpeg"]);
        }
    }
    let out = cmd.output().await.ok()?;
    if !out.status.success() {
        return None;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&out.stdout).trim());
    path.is_file().then_some(path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clock_formats_roundtrip() {
        for h24 in [true, false] {
            for seconds in [true, false] {
                assert_eq!(clock_flags(clock_format(h24, seconds)), (h24, seconds));
            }
        }
        assert_eq!(clock_flags("%l:%M %p"), (false, false));
        assert_eq!(clock_flags("%T"), (true, true));
    }

    #[test]
    fn layout_from_xkb() {
        assert_eq!(Layout::from_xkb("tr,us"), Some(Layout::Turkish));
        assert_eq!(Layout::from_xkb("us"), Some(Layout::Us));
        assert_eq!(Layout::from_xkb("de"), None);
    }

    #[test]
    fn pages_have_labels_and_ids() {
        for page in Page::ALL {
            assert!(!page.label().is_empty());
            assert_eq!(Page::from_id(page.id()), Some(page));
        }
        assert_eq!(Page::from_id("nope"), None);
    }
}
