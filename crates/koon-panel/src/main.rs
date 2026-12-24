//! koon-panel: the thin status bar anchored to the top edge, plus the
//! surfaces it opens.
//!
//! Left: Kōon logo (opens the launcher), workspace pills (`ext-workspace-v1`;
//! the accent pill glides to the active one) and the focused window's title.
//! Centre: date and clock.
//! Right: system tray icons (StatusNotifierItem, see [`tray`]), the
//! notification bell and one system capsule with network, volume (scroll to
//! change it) and battery, which opens **Quick Settings**. Everything is a
//! 28 px target in the 34 px bar and fills in on hover; the item whose
//! popover is open is tinted with the accent.
//!
//! The koon-apps services ([`koon_core::dbus::apps`]) add a recording dot
//! (replay buffer), the pending update count, a power profile / GPU mode
//! badge and an `EQ` tag next to the volume. Clicking a dot or badge opens
//! its app.
//!
//! Nothing here polls: the clock ticks when its text changes
//! ([`koon_core::clock`]), and volume, network, battery, tray, notifications
//! and the window title arrive as events. A bar at rest doesn't redraw.
//!
//! The panel runs as an iced_layershell daemon so it can own several
//! layer surfaces: the bar itself, the Quick Settings popover or a tray
//! menu (with a shared transparent click-catcher behind it) and the
//! volume/brightness OSD.
//!
//! `koon-panel --ctl <command>` forwards a command to the running panel
//! (media keys in `wayfire.ini` use it); see [`ctl`].

mod ctl;
mod osd;
mod quick_settings;
mod tray;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Local, Locale};
use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, container, mouse_area, row, stack, svg, text};
use iced::window::Id;
use iced::{Alignment, Element, Event, Length, Padding, Subscription, Task, event, mouse};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Popover, Tween, spring};
use koon_core::audio::{self, Volume};
use koon_core::clock;
use koon_core::config::Config;
use koon_core::dbus::apps;
use koon_core::dbus::battery::{self, Battery};
use koon_core::dbus::bluetooth::BluetoothState;
use koon_core::dbus::mpris::MediaCommand;
use koon_core::dbus::network::{self, AccessPoint, NetworkStatus};
use koon_core::dbus::notify_center::{self, CenterState};
use koon_core::dbus::power_profiles::PowerProfile;
use koon_core::dbus::session::SessionAction;
use koon_core::dbus::tray::{MenuEntry, TrayEvent, TrayItem};
use koon_core::icons::{self, symbolic};
use koon_core::ipc;
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelEvent};
use koon_core::widgets::{self, MEDIUM, SEMIBOLD, truncate};
use koon_core::workspace::{self, Workspace, WorkspaceControl, WorkspaceEvent};

use ctl::Command;
use osd::{OsdAnim, OsdKind};
use quick_settings::{Hot, QuickSettings, SliderKind, Snapshot};

const TEXT_SIZE: f32 = metrics::FONT_SM;
pub(crate) const ICON_SIZE: f32 = 16.0;
const TITLE_MAX_CHARS: usize = 72;
/// Workspace pill widths (inactive → active). The click target around each
/// is as high as every other one in the bar and reaches the next pill's.
const PILL_MIN: f32 = 8.0;
const PILL_MAX: f32 = 24.0;
const PILL_HEIGHT: f32 = 8.0;
const PILL_SPACING: f32 = 12.0;
/// Scale of a pressed bar capsule or tray icon (small targets dip a little
/// more than Quick Settings tiles).
pub(crate) const CAPSULE_PRESS_SCALE: f32 = 0.94;
pub(crate) const IPC_NAME: &str = "panel";
/// Diameter of the recording and update dots.
const DOT_SIZE: f32 = 6.0;

/// UI strings.
mod strings {
    pub const EQ: &str = "EQ";
    /// Title without a focused window.
    pub const DESKTOP: &str = "Desktop";
}

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();

    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Some(pos) = args.iter().position(|a| a == "--ctl") {
        let code = ctl::run(args.get(pos + 1).map(String::as_str));
        std::process::exit(code);
    }

    daemon(Panel::new, "koon-panel", Panel::update, Panel::view)
        .theme(|_: &Panel, _| theme::theme())
        .style(theme::transparent_surface)
        .subscription(Panel::subscription)
        .settings(Settings {
            layer_settings: LayerShellSettings {
                anchor: Anchor::Top | Anchor::Left | Anchor::Right,
                layer: Layer::Top,
                exclusive_zone: metrics::PANEL_HEIGHT as i32,
                size: Some((0, metrics::PANEL_HEIGHT)),
                keyboard_interactivity: KeyboardInteractivity::None,
                start_mode: start_mode_from_args(&args),
                ..Default::default()
            },
            default_text_size: TEXT_SIZE.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()
}

/// `koon-panel --output DP-1` pins the panel to one monitor.
fn start_mode_from_args(args: &[String]) -> StartMode {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--output"
            && let Some(name) = args.next()
        {
            return StartMode::TargetScreen(name.clone());
        }
    }
    StartMode::Active
}

/// What the system capsule shows. Nothing until the first report.
#[derive(Debug, Clone, Default)]
struct Status {
    volume: Option<Volume>,
    network: Option<NetworkStatus>,
    battery: Option<Battery>,
}

/// Hoverable capsules of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Module {
    Logo,
    Bell,
    System,
    Replay,
    Updates,
    Perf,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Clock(DateTime<Local>),
    /// A system call finished and there is nothing left to do.
    Finished,
    Frame(Instant),
    Hover(Module, bool),
    Workspace(WorkspaceEvent),
    WorkspaceActivate(u32),
    Volume(Option<Volume>),
    Network(NetworkStatus),
    Battery(Option<Battery>),
    Toplevel(ToplevelEvent),
    OpenLauncher,
    VolumeScroll(mouse::ScrollDelta),
    Bell,
    /// `org.koon.Shell.ReloadConfig` or `--ctl reload-config`.
    ReloadConfig,
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
    /// koon-notify appeared, left or changed (`None`: not running).
    Center(Option<CenterState>),
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    /// koon-apps services (`None`: not running).
    Perf(Option<apps::Perf>),
    Updates(Option<u32>),
    AppAudio(Option<apps::Audio>),
    Replay(Option<bool>),
    /// Start a koon-apps program and close the popovers.
    Launch(&'static str),
    Ipc(String),
    /// Result of a key command: show the OSD with the new level.
    Osd(OsdKind, Option<u8>, bool),
    OsdTimeout(u64),

    // System tray
    Tray(TrayEvent),
    /// Left click on a tray icon (by item key).
    TrayActivate(String),
    TrayActivated(String, Result<(), String>),
    /// Middle click.
    TraySecondary(String),
    /// Right click: fetch and show the item's menu.
    TrayMenuOpen(String),
    TrayMenuLoaded(String, Result<Vec<MenuEntry>, String>),
    TrayMenuClick(i32),
    /// Click on the catcher: close Quick Settings and any tray menu.
    ClosePopovers,

    // Quick Settings
    ToggleQuickSettings,
    CloseQuickSettings,
    QsRefresh,
    QsSnapshot(Box<Snapshot>),
    QsBack,
    QsHover(Hot, bool),
    /// Mouse wheel over a Quick Settings slider.
    QsScroll(SliderKind, mouse::ScrollDelta),
    VolumeDrag(u8),
    VolumeRelease,
    ToggleMute,
    ToggleSinks,
    SelectSink(String),
    BrightnessDrag(u8),
    BrightnessRelease,
    WifiToggle,
    WifiOpen,
    WifiList(Vec<AccessPoint>),
    WifiPick(String),
    WifiPassword(String),
    WifiConnect,
    WifiResult(Result<(), String>),
    BluetoothToggle,
    BluetoothOpen,
    BluetoothState(BluetoothState),
    /// Click on a paired device: connect or disconnect it.
    BluetoothDevice(String, bool),
    /// Restart the 30 s device scan.
    BluetoothScan,
    BluetoothScanStarted(Result<(), String>),
    /// Click on a discovered device: pair, trust and connect it.
    BluetoothPair(String),
    BluetoothPaired(String, Result<(), String>),
    /// A connect / disconnect / pair / forget finished.
    BluetoothOpResult(String, Result<(), String>),
    /// Show (or hide, with `None`) the Forget action of a paired device.
    BluetoothMenu(Option<String>),
    BluetoothForget(String),
    DndToggle,
    /// Gear in the Quick Settings header.
    OpenSettings,
    ProfileCycle,
    Media(MediaCommand),
    TogglePowerMenu,
    Session(SessionAction),

    Escape(Id),
    WindowClosed(Id),
    /// Fire-and-forget system call finished; log failures and refresh.
    Done(Result<(), String>),
}

struct Panel {
    config: Config,
    locale: Locale,
    now: DateTime<Local>,
    windows: Arc<Vec<Toplevel>>,
    status: Status,
    /// Latch for the low-battery notification.
    battery_warned: bool,
    /// The notification centre, followed live over D-Bus.
    center: Option<CenterState>,
    /// Pending updates; kept when koon-hub quits, as it only serves while
    /// its window is open.
    updates: u32,
    /// The instant replay buffer is recording.
    replay: bool,
    qs: QuickSettings,
    /// The open Quick Settings surface.
    qs_surface: Option<Id>,
    /// Accent glow of the system capsules while Quick Settings is open.
    qs_glow: Tween,
    /// Current height of the Quick Settings surface.
    qs_height: u32,
    catcher: Option<Id>,
    tray_items: Arc<Vec<TrayItem>>,
    /// The menu shown (kept while its surface fades out).
    tray_menu: Option<tray::TrayMenu>,
    tray_surface: Option<Id>,
    tray_closing: Option<Id>,
    tray_pop: Popover,
    tray_glow: Tween,
    osd_surface: Option<Id>,
    osd_anim: OsdAnim,
    /// Surfaces asked to go ([`Panel::remove_surface`]) that the
    /// compositor hasn't closed yet; they draw nothing meanwhile.
    removing: Vec<Id>,
    osd: Option<(OsdKind, u8, bool)>,
    osd_generation: u64,
    last_live_apply: Instant,
    workspaces: Arc<Vec<Workspace>>,
    workspace_control: Option<WorkspaceControl>,
    /// Per-workspace 0 → 1 "active" spring (slot width).
    pills: HashMap<u32, Tween>,
    /// The accent pill that glides between slots: x offset and width.
    pill_x: Tween,
    pill_w: Tween,
    hover: HashMap<Module, Tween>,
}

impl Panel {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load();
        theme::apply(&config.appearance);
        koon_core::accent::init();
        let panel = Panel {
            config,
            locale: koon_core::locale::system_locale(),
            now: Local::now(),
            windows: Arc::default(),
            status: Status::default(),
            battery_warned: false,
            center: None,
            updates: 0,
            replay: false,
            qs: QuickSettings::default(),
            qs_surface: None,
            qs_glow: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            qs_height: 0,
            catcher: None,
            tray_items: Arc::default(),
            tray_menu: None,
            tray_surface: None,
            tray_closing: None,
            tray_pop: Popover::new(),
            tray_glow: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            osd_surface: None,
            osd_anim: OsdAnim::default(),
            removing: Vec::new(),
            osd: None,
            osd_generation: 0,
            last_live_apply: Instant::now(),
            workspaces: Arc::default(),
            workspace_control: None,
            pills: HashMap::new(),
            pill_x: Tween::spring(0.0, spring::GLIDE),
            pill_w: Tween::spring(0.0, spring::GLIDE),
            hover: HashMap::new(),
        };
        (panel, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let panel = &self.config.panel;
        // Only without `pactl`; everything else reports its own changes.
        let volume_poll = Duration::from_secs(panel.status_interval_secs.max(1));
        let mut subs = vec![
            Subscription::run_with(clock::Precision::of(&panel.clock_format), |precision| {
                clock::stream(*precision)
            })
            .map(Message::Clock),
            Subscription::run_with(volume_poll, |poll| audio::stream(*poll)).map(Message::Volume),
            Subscription::run(network::stream).map(Message::Network),
            Subscription::run(battery::stream).map(Message::Battery),
            Subscription::run(toplevel::active_stream).map(Message::Toplevel),
            Subscription::run(workspace::stream).map(Message::Workspace),
            anim::frames(self.animating(), Message::Frame),
            Subscription::run(koon_core::dbus::tray::stream).map(Message::Tray),
            Subscription::run(notify_center::stream).map(Message::Center),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(apps::perf_stream).map(Message::Perf),
            Subscription::run(apps::updates_stream).map(Message::Updates),
            Subscription::run(apps::audio_stream).map(Message::AppAudio),
            Subscription::run(apps::replay_stream).map(Message::Replay),
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
            Subscription::run_with(IPC_NAME, ipc::listen).map(Message::Ipc),
            iced::window::close_events().map(Message::WindowClosed),
            event::listen_with(|event, _status, id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape(id)),
                _ => None,
            }),
        ];
        if self.qs_surface.is_some() {
            subs.push(iced::time::every(Duration::from_secs(2)).map(|_| Message::QsRefresh));
        }
        Subscription::batch(subs)
    }

    fn animating(&self) -> bool {
        self.pills.values().any(Tween::is_animating)
            || self.pill_x.is_animating()
            || self.pill_w.is_animating()
            || self.hover.values().any(Tween::is_animating)
            || self.qs_glow.is_animating()
            || self.tray_glow.is_animating()
            || self.tray_pop.is_animating()
            || self.osd_anim.is_animating()
            || self.qs.is_animating()
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.dispatch(message);
        Task::batch([task, self.sync_animations()])
    }

    /// Point the state-driven tweens at the new state after every message.
    fn sync_animations(&mut self) -> Task<Message> {
        self.qs_glow
            .set(if self.qs_surface.is_some() { 1.0 } else { 0.0 });
        self.tray_glow.set(if self.tray_surface.is_some() {
            1.0
        } else {
            0.0
        });
        self.sync_quick_settings()
    }

    fn dispatch(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Clock(now) => {
                self.now = now;
                Task::none()
            }
            Message::Finished => Task::none(),
            Message::Frame(now) => {
                for t in self.pills.values_mut().chain(self.hover.values_mut()) {
                    t.tick(now);
                }
                self.pill_x.tick(now);
                self.pill_w.tick(now);
                self.qs_glow.tick(now);
                self.tray_glow.tick(now);
                Task::batch([
                    self.quick_settings_frame(now),
                    self.tray_menu_frame(now),
                    self.osd_frame(now),
                ])
            }
            Message::Hover(module, inside) => {
                self.hover
                    .entry(module)
                    .or_insert_with(|| Tween::new(0.0, anim::FAST, Easing::Smooth))
                    .set(if inside { 1.0 } else { 0.0 });
                Task::none()
            }
            Message::Workspace(WorkspaceEvent::Ready(control)) => {
                self.workspace_control = Some(control);
                Task::none()
            }
            Message::Workspace(WorkspaceEvent::Changed(list)) => {
                let first = self.pills.is_empty();
                // Where the accent pill lands: the active slot in the
                // final layout (slots reflow on the same spring).
                let mut x = 0.0;
                let mut active_x = None;
                for ws in list.iter() {
                    let pill = self
                        .pills
                        .entry(ws.id)
                        .or_insert_with(|| Tween::spring(0.0, spring::GLIDE));
                    let target = if ws.active { 1.0 } else { 0.0 };
                    if first {
                        pill.snap(target);
                    } else {
                        pill.set(target);
                    }
                    if ws.active && active_x.is_none() {
                        active_x = Some(x);
                    }
                    x += anim::lerp(PILL_MIN, PILL_MAX, target) + PILL_SPACING;
                }
                self.pills.retain(|id, _| list.iter().any(|w| w.id == *id));
                let (target_x, target_w) = match active_x {
                    Some(x) => (x, PILL_MAX),
                    // No active workspace: shrink in place.
                    None => (self.pill_x.target(), 0.0),
                };
                if first || self.pill_w.value() < 0.5 {
                    // Appear where the active slot is instead of sliding in
                    // from the left edge.
                    self.pill_x.snap(target_x);
                } else {
                    self.pill_x.set(target_x);
                }
                if first {
                    self.pill_w.snap(target_w);
                } else {
                    self.pill_w.set(target_w);
                }
                self.workspaces = list;
                Task::none()
            }
            Message::Workspace(WorkspaceEvent::Unavailable(reason)) => {
                log::info!("workspace pills hidden: {reason}");
                Task::none()
            }
            Message::WorkspaceActivate(id) => {
                if let Some(control) = &self.workspace_control {
                    control.activate(id);
                }
                Task::none()
            }
            Message::Volume(volume) => {
                self.set_volume(volume);
                Task::none()
            }
            Message::Network(network) => {
                self.status.network = Some(network);
                Task::none()
            }
            Message::Battery(battery) => {
                self.status.battery = battery;
                if battery::should_warn(battery, &mut self.battery_warned) {
                    let percent = battery.map_or(0, |b| b.percent);
                    return Task::perform(battery::notify_low(percent), |()| Message::Finished);
                }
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
            Message::VolumeScroll(delta) => {
                let y = match delta {
                    mouse::ScrollDelta::Lines { y, .. } => y,
                    mouse::ScrollDelta::Pixels { y, .. } => y,
                };
                if y == 0.0 {
                    return Task::none();
                }
                let cmd = if y > 0.0 {
                    Command::VolumeUp
                } else {
                    Command::VolumeDown
                };
                self.run_command(cmd)
            }
            Message::Bell => Task::perform(notify_center::toggle_drawer(), Message::Done),
            Message::ReloadConfig => {
                log::info!("reloading config");
                self.config = Config::load();
                theme::apply(&self.config.appearance);
                // `[appearance].blur` may have changed; writes nothing if not.
                Task::perform(koon_core::perf::sync_compositor(), Message::Done)
            }
            Message::Light(on) => {
                log::info!("light mode {}", if on { "on" } else { "off" });
                anim::set_light(on);
                // The panel is the one long-running component that owns the
                // compositor side: blur and window animations off / back.
                Task::perform(koon_core::perf::sync_compositor(), Message::Done)
            }
            Message::Center(center) => {
                self.center = center;
                self.qs.set_center(center);
                Task::none()
            }
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Perf(perf) => {
                self.qs.set_perf(perf);
                Task::none()
            }
            Message::Updates(count) => {
                if let Some(count) = count {
                    self.updates = count;
                }
                Task::none()
            }
            Message::AppAudio(audio) => {
                self.apply_app_audio(audio);
                Task::none()
            }
            Message::Replay(active) => {
                self.replay = active.unwrap_or(false);
                Task::none()
            }
            Message::Launch(program) => {
                if let Err(err) = koon_core::launch::spawn_shell(program, None) {
                    log::error!("cannot start {program}: {err}");
                }
                Task::done(Message::ClosePopovers)
            }
            Message::Ipc(line) => match Command::parse(&line) {
                Some(cmd) => self.run_command(cmd),
                None => {
                    log::warn!("unknown panel command: {line}");
                    Task::none()
                }
            },
            Message::Osd(kind, level, muted) => {
                let Some(level) = level else {
                    return Task::none();
                };
                match kind {
                    OsdKind::Volume => self.set_volume(Some(Volume {
                        percent: level,
                        muted,
                    })),
                    OsdKind::Brightness => self.qs.set_brightness(level),
                }
                self.show_osd(kind, level, muted)
            }
            Message::OsdTimeout(generation) => {
                if generation == self.osd_generation {
                    self.osd_anim.hide();
                }
                Task::none()
            }
            Message::Escape(id) if Some(id) == self.qs_surface => self.close_quick_settings(),
            Message::Escape(id) if Some(id) == self.tray_surface => self.close_tray_menu(),
            Message::Escape(_) => Task::none(),
            Message::WindowClosed(id) => {
                self.removing.retain(|r| *r != id);
                if Some(id) == self.qs_surface {
                    self.qs_surface = None;
                }
                if Some(id) == self.catcher {
                    self.catcher = None;
                }
                if Some(id) == self.osd_surface {
                    self.osd_surface = None;
                }
                if Some(id) == self.tray_surface {
                    self.tray_surface = None;
                }
                if Some(id) == self.tray_closing {
                    self.tray_closing = None;
                }
                if self.tray_surface.is_none() && self.tray_closing.is_none() {
                    self.tray_menu = None;
                }
                Task::none()
            }
            Message::Done(result) => {
                if let Err(err) = result {
                    log::warn!("{err}");
                }
                Task::done(Message::QsRefresh)
            }
            Message::ClosePopovers => {
                // Quick Settings first: it keeps the catcher while a tray
                // menu is open, and closing the menu then removes it.
                let qs = self.close_quick_settings();
                Task::batch([qs, self.close_tray_menu()])
            }
            message @ (Message::Tray(_)
            | Message::TrayActivate(_)
            | Message::TrayActivated(..)
            | Message::TraySecondary(_)
            | Message::TrayMenuOpen(_)
            | Message::TrayMenuLoaded(..)
            | Message::TrayMenuClick(_)) => self.update_tray(message),
            message => self.update_quick_settings(message),
        }
    }

    /// Execute a media-key style command and show the OSD for it.
    fn run_command(&mut self, cmd: Command) -> Task<Message> {
        let step = self.config.osd.step.clamp(1, 50) as i8;
        match cmd {
            Command::QuickSettings => self.toggle_quick_settings(),
            Command::Notifications => Task::done(Message::Bell),
            Command::ReloadConfig => Task::done(Message::ReloadConfig),
            cmd => Task::perform(ctl::execute(cmd, step), |(kind, level, muted)| {
                Message::Osd(kind, level, muted)
            }),
        }
    }

    /// A new output volume from whoever noticed first. The open Quick
    /// Settings slider glides there, except while the user drags it.
    fn set_volume(&mut self, volume: Option<Volume>) {
        // A query that fails once doesn't mean the output is gone.
        if volume.is_none() {
            return;
        }
        self.status.volume = volume;
        if self.qs.volume_drag_idle() {
            self.qs.set_volume(volume);
        }
    }

    /// Volume, mute and EQ state from koon-audio. A slider being dragged
    /// keeps its own value.
    fn apply_app_audio(&mut self, audio: Option<apps::Audio>) {
        self.qs.set_eq(audio.is_some_and(|a| a.eq_enabled));
        let Some(audio) = audio else {
            return;
        };
        if !self.qs.volume_drag_idle() {
            return;
        }
        self.set_volume(Some(Volume {
            percent: audio.volume.min(150) as u8,
            muted: audio.muted,
        }));
    }

    // -----------------------------------------------------------------------
    // Bar
    // -----------------------------------------------------------------------

    /// Ask the compositor to close surface `id`. Until it is gone the
    /// surface may still be redrawn, and an id that matches no popover
    /// would fall through to the bar view in [`Panel::view`] (one frame of
    /// the bar squeezed into the popover's size), so it draws nothing.
    pub(crate) fn remove_surface(&mut self, id: Id) -> Task<Message> {
        if !self.removing.contains(&id) {
            self.removing.push(id);
        }
        Task::done(Message::RemoveWindow(id))
    }

    fn view(&self, id: Id) -> Element<'_, Message> {
        if self.removing.contains(&id) {
            return Space::new().into();
        }
        let id = Some(id);
        if id == self.qs_surface {
            self.quick_settings_view()
        } else if id == self.tray_surface || id == self.tray_closing {
            self.tray_menu_view()
        } else if id == self.catcher {
            mouse_area(
                container(Space::new())
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(theme::click_catcher),
            )
            .on_press(Message::ClosePopovers)
            .into()
        } else if id == self.osd_surface {
            self.osd_view()
        } else {
            self.bar_view()
        }
    }

    fn bar_view(&self) -> Element<'_, Message> {
        let panel = &self.config.panel;
        let mut left = row![self.logo()]
            .spacing(metrics::SPACE_1)
            .align_y(Alignment::Center);
        if panel.show_workspaces
            && let Some(pills) = self.workspace_pills()
        {
            left = left.push(pills);
        }
        left = left.push(self.window_title());

        let mut center = row![].spacing(metrics::SPACE_2).align_y(Alignment::Center);
        if panel.show_date {
            let date = self
                .now
                .format_localized(&panel.date_format, self.locale)
                .to_string();
            center = center.push(text(date).font(MEDIUM).color(palette::TEXT_SECONDARY));
        }
        let time = self.now.format(&panel.clock_format).to_string();
        let center = center.push(widgets::tabular(&time, TEXT_SIZE, SEMIBOLD, palette::TEXT));

        let mut right = row![].align_y(Alignment::Center);
        if self.replay {
            right = right.push(self.replay_dot());
        }
        if panel.show_tray
            && let Some(tray) = self.tray_strip()
        {
            right = right.push(tray);
        }
        if let Some(badge) = self.updates_badge() {
            right = right.push(badge);
        }
        if let Some(badge) = self.perf_badge() {
            right = right.push(badge);
        }
        if let Some(bell) = self.bell() {
            right = right.push(bell);
        }
        let right = right.push(self.system_capsule());

        let bar = row![
            container(left).align_left(Length::Fill).clip(true),
            center,
            container(right).align_right(Length::Fill),
        ]
        .spacing(metrics::SPACE_4)
        .align_y(Alignment::Center)
        .padding([0.0, metrics::SPACE_1])
        .height(Length::Fill);

        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::panel_bar)
            .into()
    }

    /// A hover-animated button of the bar that dips when pressed. `active`
    /// (0..1) is the accent tint of an open popover.
    fn capsule<'a>(
        &self,
        module: Module,
        content: impl Into<Element<'a, Message>>,
        active: f32,
        on_press: Message,
    ) -> Element<'a, Message> {
        let hover = self.hover.get(&module).map_or(0.0, Tween::value);
        anim::press(
            mouse_area(
                button(container(content).center_y(Length::Fill))
                    .height(Length::Fixed(metrics::TARGET_PANEL))
                    .padding([0.0, metrics::SPACE_2])
                    .style(theme::capsule(hover, active))
                    .on_press(on_press),
            )
            .on_enter(Message::Hover(module, true))
            .on_exit(Message::Hover(module, false)),
        )
        .scale(CAPSULE_PRESS_SCALE)
        .into()
    }

    fn logo(&self) -> Element<'_, Message> {
        let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
            .width(Length::Fixed(ICON_SIZE))
            .height(Length::Fixed(ICON_SIZE));
        self.capsule(Module::Logo, logo, 0.0, Message::OpenLauncher)
    }

    /// One dot per workspace; the active slot is wide, and a single accent
    /// pill glides (spring on x offset and width) from slot to slot on top.
    fn workspace_pills(&self) -> Option<Element<'_, Message>> {
        if self.workspaces.len() < 2 {
            return None;
        }
        let around = [
            (metrics::TARGET_PANEL - PILL_HEIGHT) / 2.0,
            PILL_SPACING / 2.0,
        ];
        let mut pills = row![];
        let mut total = -PILL_SPACING;
        for ws in self.workspaces.iter() {
            let t = self.pills.get(&ws.id).map_or(0.0, Tween::value);
            let width = anim::lerp(PILL_MIN, PILL_MAX, t).max(PILL_MIN * 0.6);
            total += width + PILL_SPACING;
            let activate = Message::WorkspaceActivate(ws.id);
            let pill = button(Space::new())
                .width(Length::Fixed(width))
                .height(Length::Fixed(PILL_HEIGHT))
                .padding(0)
                .style(theme::workspace_pill(0.0, ws.urgent))
                .on_press(activate.clone());
            pills = pills.push(mouse_area(container(pill).padding(around)).on_press(activate));
        }

        // Clamp to the row so a spring overshoot never resizes the bar.
        let x = self.pill_x.value().clamp(0.0, total.max(0.0));
        let w = self.pill_w.value().clamp(0.0, (total - x).max(0.0));
        let accent = container(
            container(Space::new())
                .width(Length::Fixed(w))
                .height(Length::Fixed(PILL_HEIGHT))
                .style(theme::workspace_indicator),
        )
        .padding(Padding {
            top: around[0],
            left: around[1] + x,
            ..Padding::ZERO
        });

        // Always a stack (even with a zero-width pill) so the widget tree,
        // and the slots' hover state, stays stable.
        Some(stack![pills, accent].into())
    }

    fn window_title(&self) -> Element<'_, Message> {
        let active = self.windows.iter().find(|w| w.activated);
        let (label, color) = match active {
            Some(w) if !w.title.is_empty() => (truncate(&w.title, TITLE_MAX_CHARS), palette::TEXT),
            Some(w) => (w.app_id.clone(), palette::TEXT),
            None => (strings::DESKTOP.to_string(), palette::TEXT_MUTED),
        };
        container(
            text(label)
                .font(MEDIUM)
                .color(color)
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([0.0, metrics::SPACE_1])
        .into()
    }

    /// Bell for the notification drawer; hidden unless koon-notify runs.
    /// Struck through while Do Not Disturb is on.
    fn bell(&self) -> Option<Element<'_, Message>> {
        let center = self.center?;
        let color = if center.count > 0 && !center.dnd {
            palette::accent()
        } else {
            palette::TEXT
        };
        let icon = if center.dnd {
            symbolic::BELL_OFF
        } else {
            symbolic::BELL
        };
        let mut content = row![icons::symbolic(icon, ICON_SIZE, color)]
            .spacing(metrics::SPACE_1)
            .align_y(Alignment::Center);
        if center.count > 0 {
            content = content.push(count(center.count as usize, color));
        }
        Some(self.capsule(Module::Bell, content, 0.0, Message::Bell))
    }

    /// Shown while the instant replay buffer records.
    fn replay_dot(&self) -> Element<'_, Message> {
        self.capsule(
            Module::Replay,
            dot(palette::DANGER),
            0.0,
            Message::Launch("koon-capture"),
        )
    }

    /// Dot and count while updates are pending.
    fn updates_badge(&self) -> Option<Element<'_, Message>> {
        if self.updates == 0 {
            return None;
        }
        let content = row![
            dot(palette::accent()),
            count(self.updates as usize, palette::accent())
        ]
        .spacing(metrics::SPACE_1)
        .align_y(Alignment::Center);
        Some(self.capsule(Module::Updates, content, 0.0, Message::Launch("koon-hub")))
    }

    /// Power profile and GPU mode from koon-perf, in the warning colour
    /// while a GPU switch waits for a logout or reboot.
    fn perf_badge(&self) -> Option<Element<'_, Message>> {
        let perf = self.qs.perf()?;
        let color = if perf.action_required {
            palette::WARNING
        } else {
            palette::TEXT_SECONDARY
        };
        let icon = if perf.profile == Some(PowerProfile::PowerSaver) {
            symbolic::LEAF
        } else {
            symbolic::GAUGE
        };
        let label = [perf.profile.map(PowerProfile::label), perf.gpu.as_deref()]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" · ");
        let mut content = row![icons::symbolic(icon, ICON_SIZE, color)]
            .spacing(metrics::SPACE_1)
            .align_y(Alignment::Center);
        if !label.is_empty() {
            content = content.push(text(label).font(MEDIUM).color(color));
        }
        Some(self.capsule(Module::Perf, content, 0.0, Message::Launch("koon-perf")))
    }

    /// Network, volume and battery at a glance. Opens Quick Settings, which
    /// has the names and numbers; scrolling changes the volume.
    fn system_capsule(&self) -> Element<'_, Message> {
        let panel = &self.config.panel;
        let status = &self.status;
        let glyph = |icon, color| icons::symbolic(icon, ICON_SIZE, color);
        let mut items: Vec<Element<'_, Message>> = Vec::new();

        if panel.show_network
            && let Some(network) = &status.network
        {
            items.push(match network {
                NetworkStatus::Wifi { strength, .. } => {
                    glyph(symbolic::wifi(*strength), palette::TEXT)
                }
                NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
                    glyph(symbolic::ETHERNET, palette::TEXT)
                }
                NetworkStatus::Disconnected => glyph(symbolic::OFFLINE, palette::WARNING),
                NetworkStatus::Unknown => glyph(symbolic::OFFLINE, palette::TEXT_MUTED),
            });
        }
        if panel.show_volume
            && let Some(volume) = status.volume
        {
            items.push(if volume.muted {
                glyph(symbolic::VOLUME_MUTED, palette::TEXT_MUTED)
            } else {
                glyph(symbolic::VOLUME, palette::TEXT)
            });
            if self.qs.eq() {
                items.push(
                    text(strings::EQ)
                        .size(metrics::FONT_XS)
                        .font(MEDIUM)
                        .color(palette::accent())
                        .into(),
                );
            }
        }
        if let Some(battery) = status.battery {
            let (icon, color) = battery_look(battery);
            let mut item = row![glyph(icon, color)]
                .spacing(metrics::SPACE_1)
                .align_y(Alignment::Center);
            if panel.show_battery_percent {
                let label = format!("{}%", battery.percent);
                item = item.push(widgets::tabular(&label, TEXT_SIZE, MEDIUM, color));
            }
            items.push(item.into());
        }
        // Quick Settings must stay reachable with everything switched off.
        if items.is_empty() {
            items.push(glyph(symbolic::SETTINGS, palette::TEXT));
        }

        let content = row(items)
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center);
        mouse_area(self.capsule(
            Module::System,
            content,
            self.qs_glow.value(),
            Message::ToggleQuickSettings,
        ))
        .on_scroll(Message::VolumeScroll)
        .into()
    }
}

/// A small round status light.
fn dot<'a>(color: iced::Color) -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fixed(DOT_SIZE))
        .height(Length::Fixed(DOT_SIZE))
        .style(theme::status_dot(color))
        .into()
}

/// The number next to an icon or dot.
fn count<'a>(n: usize, color: iced::Color) -> Element<'a, Message> {
    widgets::tabular(&n.to_string(), metrics::FONT_XS, SEMIBOLD, color).into()
}

/// The transparent full-screen surface behind a popover (Quick Settings or a
/// tray menu) that closes it on outside clicks. Exclusive zone 0 keeps it
/// clear of the panel and dock, which stay usable.
pub(crate) fn catcher_settings() -> NewLayerShellSettings {
    NewLayerShellSettings {
        size: Some((0, 0)),
        layer: Layer::Top,
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        exclusive_zone: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        namespace: Some("koon-panel-catcher".into()),
        ..Default::default()
    }
}

/// Icon and colour for a battery level.
pub(crate) fn battery_look(battery: Battery) -> (&'static [u8], iced::Color) {
    let color = match battery.percent {
        _ if battery.charging => palette::SUCCESS,
        0..=15 => palette::DANGER,
        16..=30 => palette::WARNING,
        _ => palette::TEXT,
    };
    (symbolic::battery(battery.percent, battery.charging), color)
}
