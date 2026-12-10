//! koon-panel: the thin status bar anchored to the top edge, plus the
//! surfaces it opens.
//!
//! Left: Kōon logo (opens the launcher), workspace pills (`ext-workspace-v1`;
//! the active pill stretches and lights up with an animation) and the
//! focused window's title.
//! Centre: date and clock.
//! Right: one rounded group of capsules: system tray icons
//! (StatusNotifierItem, see [`tray`]), the notification bell, volume
//! (scroll to change it), network, battery (percentage and charging icon)
//! and power. Capsules fade in a fill and a brighter edge on hover, dip
//! slightly when pressed and glow in the accent while their popover is open;
//! the system capsules open **Quick Settings**, which slides in over 130 ms
//! at full opacity and disappears instantly with its surface. Tray menus spring open out of the top-right
//! corner and play the reverse before their surface goes ([`anim::Popover`]).
//!
//! The koon-apps services ([`koon_core::dbus::apps`]) add a recording dot
//! (replay buffer), a sky badge with the pending update count, a power
//! profile / GPU mode badge and an `EQ` tag on the volume capsule. Clicking a
//! dot or badge opens its app.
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
use iced::{Alignment, Element, Event, Length, Subscription, Task, event, mouse};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Popover, Tween, spring};
use koon_core::audio::{self, Volume};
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
use koon_core::widgets::{SEMIBOLD, truncate};
use koon_core::workspace::{self, Workspace, WorkspaceControl, WorkspaceEvent};

use ctl::Command;
use osd::OsdKind;
use quick_settings::{Hot, QuickSettings, SliderKind, Snapshot};

const TEXT_SIZE: f32 = 13.0;
const ICON_SIZE: f32 = 16.0;
const TITLE_MAX_CHARS: usize = 72;
/// Workspace pill widths (inactive → active).
const PILL_MIN: f32 = 8.0;
const PILL_MAX: f32 = 26.0;
const PILL_HEIGHT: f32 = 8.0;
const PILL_SPACING: f32 = 5.0;
/// Scale of a pressed bar capsule or tray icon (small targets dip a little
/// more than Quick Settings tiles).
pub(crate) const CAPSULE_PRESS_SCALE: f32 = 0.94;
pub(crate) const IPC_NAME: &str = "panel";
/// Accent glow of the bell capsule while Do Not Disturb is on (an open
/// popover glows at 1.0).
const DND_GLOW: f32 = 0.35;
/// Diameter of the recording and update dots.
const DOT_SIZE: f32 = 7.0;

/// UI strings.
mod strings {
    pub const EQ: &str = "EQ";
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

#[derive(Debug, Clone)]
struct Status {
    volume: Option<Volume>,
    network: NetworkStatus,
    battery: Option<Battery>,
}

async fn fetch_status() -> Status {
    let (volume, network, battery) =
        futures::join!(audio::get(), network::status(), battery::status());
    Status {
        volume,
        network,
        battery,
    }
}

/// Hoverable capsules of the bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Module {
    Logo,
    Bell,
    Volume,
    Network,
    Battery,
    Power,
    Replay,
    Updates,
    Perf,
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Tick,
    Frame(Instant),
    Hover(Module, bool),
    Workspace(WorkspaceEvent),
    WorkspaceActivate(u32),
    Refresh,
    Status(Status),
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
    status: Option<Status>,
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
            status: None,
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
        (panel, Task::done(Message::Refresh))
    }

    fn subscription(&self) -> Subscription<Message> {
        let interval = Duration::from_secs(self.config.panel.status_interval_secs.max(1));
        let mut subs = vec![
            iced::time::every(Duration::from_secs(1)).map(|_| Message::Tick),
            iced::time::every(interval).map(|_| Message::Refresh),
            Subscription::run(toplevel::stream).map(Message::Toplevel),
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
            || self.qs.is_animating()
    }

    fn hover_value(&self, module: Module) -> f32 {
        self.hover.get(&module).map_or(0.0, Tween::value)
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
            Message::Tick => {
                self.now = Local::now();
                Task::none()
            }
            Message::Frame(now) => {
                for t in self.pills.values_mut().chain(self.hover.values_mut()) {
                    t.tick(now);
                }
                self.pill_x.tick(now);
                self.pill_w.tick(now);
                self.qs_glow.tick(now);
                self.tray_glow.tick(now);
                Task::batch([self.quick_settings_frame(now), self.tray_menu_frame(now)])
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
            Message::Refresh => Task::perform(fetch_status(), Message::Status),
            Message::Status(status) => {
                // Volume changed elsewhere (bar wheel, media keys): the open
                // Quick Settings slider glides there now, not at its next
                // refresh. Not while the user drags it.
                if self.qs_surface.is_some() && self.qs.volume_drag_idle() {
                    self.qs.set_volume(status.volume);
                }
                let warn = battery::should_warn(status.battery, &mut self.battery_warned);
                let percent = status.battery.map_or(0, |b| b.percent);
                self.status = Some(status);
                if warn {
                    return Task::perform(battery::notify_low(percent), |()| Message::Tick);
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
                Task::done(Message::Refresh)
            }
            Message::Light(on) => {
                log::info!("light mode {}", if on { "on" } else { "off" });
                anim::set_light(on);
                // The panel is the one long-running component that owns the
                // compositor side: blur and window animations off / back.
                Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || {
                            koon_core::wayfire::set_light_effects(on).map_err(|e| e.to_string())
                        })
                        .await
                        .map_err(|e| e.to_string())?
                    },
                    Message::Done,
                )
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
                let refresh = Task::done(Message::Refresh);
                let Some(level) = level else {
                    return refresh;
                };
                Task::batch([self.show_osd(kind, level, muted), refresh])
            }
            Message::OsdTimeout(generation) => {
                if generation != self.osd_generation {
                    return Task::none();
                }
                self.osd = None;
                match self.osd_surface.take() {
                    Some(id) => self.remove_surface(id),
                    None => Task::none(),
                }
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
                Task::batch([Task::done(Message::Refresh), Task::done(Message::QsRefresh)])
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
        let volume = Some(Volume {
            percent: audio.volume.min(150) as u8,
            muted: audio.muted,
        });
        if let Some(status) = &mut self.status {
            status.volume = volume;
        }
        if self.qs_surface.is_some() {
            self.qs.set_volume(volume);
        }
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
        let mut left = row![self.logo()].spacing(8).align_y(Alignment::Center);
        if panel.show_workspaces
            && let Some(pills) = self.workspace_pills()
        {
            left = left.push(pills);
        }
        left = left.push(self.window_title());

        let time = self.now.format(&panel.clock_format).to_string();
        let mut center = row![].spacing(8).align_y(Alignment::Center);
        if panel.show_date {
            let date = self
                .now
                .format_localized(&panel.date_format, self.locale)
                .to_string();
            center = center.push(text(date).color(palette::TEXT_MUTED));
        }
        let center = center.push(text(time).font(SEMIBOLD));

        let mut modules = row![].spacing(2).align_y(Alignment::Center);
        if self.replay {
            modules = modules.push(self.replay_dot());
        }
        if panel.show_tray
            && let Some(tray) = self.tray_strip()
        {
            modules = modules.push(tray);
        }
        if let Some(badge) = self.updates_badge() {
            modules = modules.push(badge);
        }
        if let Some(badge) = self.perf_badge() {
            modules = modules.push(badge);
        }
        if let Some(bell) = self.bell() {
            modules = modules.push(bell);
        }
        for capsule in self.status_capsules() {
            modules = modules.push(capsule);
        }
        let right = container(modules)
            .padding([2, 3])
            .style(theme::module_group);

        let bar = row![
            container(left).width(Length::Fill).align_left(Length::Fill),
            center,
            container(right)
                .width(Length::Fill)
                .align_right(Length::Fill),
        ]
        .align_y(Alignment::Center)
        .padding([0, 8])
        .height(Length::Fill);

        container(bar)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::panel_bar)
            .into()
    }

    /// A hover-animated capsule button that reports enter/leave and dips
    /// when pressed. `active` (0..1) is the accent glow of an open popover.
    fn capsule<'a>(
        &self,
        module: Module,
        content: impl Into<Element<'a, Message>>,
        active: f32,
        on_press: Message,
    ) -> Element<'a, Message> {
        let hover = self.hover_value(module);
        anim::press(
            mouse_area(
                button(content)
                    .padding([3, 10])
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
            .width(Length::Fixed(18.0))
            .height(Length::Fixed(18.0));
        self.capsule(Module::Logo, logo, 0.0, Message::OpenLauncher)
    }

    /// One dot per workspace; the active slot is wide, and a single accent
    /// pill glides (spring on x offset and width) from slot to slot on top.
    fn workspace_pills(&self) -> Option<Element<'_, Message>> {
        if self.workspaces.len() < 2 {
            return None;
        }
        let mut pills = row![].spacing(PILL_SPACING).align_y(Alignment::Center);
        let mut total = -PILL_SPACING;
        for ws in self.workspaces.iter() {
            let t = self.pills.get(&ws.id).map_or(0.0, Tween::value);
            let width = anim::lerp(PILL_MIN, PILL_MAX, t).max(PILL_MIN * 0.6);
            total += width + PILL_SPACING;
            pills = pills.push(
                button(Space::new())
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(PILL_HEIGHT))
                    .padding(0)
                    .style(theme::workspace_pill(0.0, ws.urgent))
                    .on_press(Message::WorkspaceActivate(ws.id)),
            );
        }

        // Clamp to the row so a spring overshoot never resizes the bar.
        let x = self.pill_x.value().clamp(0.0, total.max(0.0));
        let w = self.pill_w.value().clamp(0.0, (total - x).max(0.0));
        let glow = (w / PILL_MAX).clamp(0.0, 1.0);
        let accent = row![
            Space::new().width(Length::Fixed(x)),
            container(Space::new())
                .width(Length::Fixed(w))
                .height(Length::Fixed(PILL_HEIGHT))
                .style(theme::workspace_indicator(glow)),
        ]
        .height(Length::Fixed(PILL_HEIGHT));

        // Always a stack (even with a zero-width pill) so the widget tree,
        // and the slots' hover state, stays stable.
        Some(container(stack![pills, accent]).padding([0, 6]).into())
    }

    fn window_title(&self) -> Element<'_, Message> {
        let active = self.windows.iter().find(|w| w.activated);
        let label = match active {
            Some(w) if !w.title.is_empty() => truncate(&w.title, TITLE_MAX_CHARS),
            Some(w) => w.app_id.clone(),
            None => "Desktop".to_string(),
        };
        let color = if active.is_some() {
            palette::TEXT
        } else {
            palette::TEXT_DIM
        };
        text(label)
            .color(color)
            .wrapping(iced::widget::text::Wrapping::None)
            .into()
    }

    /// Bell for the notification drawer; hidden unless koon-notify runs.
    /// With Do Not Disturb on it is a struck-through bell on a soft accent
    /// glow.
    fn bell(&self) -> Option<Element<'_, Message>> {
        let center = self.center?;
        let (icon, color) = if center.dnd {
            (symbolic::BELL_OFF, palette::accent())
        } else if center.count > 0 {
            (symbolic::BELL, palette::accent())
        } else {
            (symbolic::BELL, palette::TEXT)
        };
        let mut content = row![icons::symbolic(icon, ICON_SIZE, color)]
            .spacing(4)
            .align_y(Alignment::Center);
        if center.count > 0 {
            content = content.push(text(center.count.to_string()).size(11).color(color));
        }
        let glow = if center.dnd { DND_GLOW } else { 0.0 };
        Some(self.capsule(Module::Bell, content, glow, Message::Bell))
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

    /// Sky dot and count while updates are pending.
    fn updates_badge(&self) -> Option<Element<'_, Message>> {
        if self.updates == 0 {
            return None;
        }
        let content = row![
            dot(palette::SKY),
            text(self.updates.to_string()).size(11).color(palette::SKY)
        ]
        .spacing(5)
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
            palette::TEXT_MUTED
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
            .spacing(5)
            .align_y(Alignment::Center);
        if !label.is_empty() {
            content = content.push(text(label).size(12).color(color));
        }
        Some(self.capsule(Module::Perf, content, 0.0, Message::Launch("koon-perf")))
    }

    /// Volume (scrollable), network, battery and power capsules; each
    /// opens Quick Settings.
    fn status_capsules(&self) -> Vec<Element<'_, Message>> {
        let active = self.qs_glow.value();
        let panel = &self.config.panel;
        let mut out = Vec::new();

        if let Some(status) = &self.status {
            if panel.show_volume
                && let Some(vol) = status.volume
            {
                let (icon, color) = if vol.muted {
                    (symbolic::VOLUME_MUTED, palette::TEXT_DIM)
                } else {
                    (symbolic::VOLUME, palette::TEXT)
                };
                let mut content = row![
                    icons::symbolic(icon, ICON_SIZE, color),
                    text(format!("{}%", vol.percent)).color(color)
                ]
                .spacing(5)
                .align_y(Alignment::Center);
                if self.qs.eq() {
                    content = content.push(text(strings::EQ).size(10).color(palette::accent()));
                }
                out.push(
                    mouse_area(self.capsule(
                        Module::Volume,
                        content,
                        active,
                        Message::ToggleQuickSettings,
                    ))
                    .on_scroll(Message::VolumeScroll)
                    .into(),
                );
            }

            let (icon, color) = match &status.network {
                NetworkStatus::Wifi { .. } => (symbolic::WIFI, palette::TEXT),
                NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
                    (symbolic::ETHERNET, palette::TEXT)
                }
                NetworkStatus::Disconnected => (symbolic::OFFLINE, palette::WARNING),
                NetworkStatus::Unknown => (symbolic::OFFLINE, palette::TEXT_DIM),
            };
            let mut label = status.network.label();
            if let NetworkStatus::Wifi { strength, .. } = status.network {
                label = format!("{} · {strength}%", truncate(&label, 18));
            }
            if panel.show_network {
                out.push(
                    self.capsule(
                        Module::Network,
                        row![
                            icons::symbolic(icon, ICON_SIZE, color),
                            text(label).color(palette::TEXT_MUTED)
                        ]
                        .spacing(5)
                        .align_y(Alignment::Center),
                        active,
                        Message::ToggleQuickSettings,
                    ),
                );
            }

            if let Some(bat) = status.battery {
                let (icon, color) = battery_look(bat);
                let mut content = row![icons::symbolic(icon, ICON_SIZE, color)]
                    .spacing(5)
                    .align_y(Alignment::Center);
                if panel.show_battery_percent {
                    content = content.push(text(format!("{}%", bat.percent)).color(color));
                }
                out.push(self.capsule(
                    Module::Battery,
                    content,
                    active,
                    Message::ToggleQuickSettings,
                ));
            }
        }

        out.push(self.capsule(
            Module::Power,
            icons::symbolic(symbolic::POWER, ICON_SIZE, palette::TEXT),
            active,
            Message::ToggleQuickSettings,
        ));
        out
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
pub(crate) fn battery_look(bat: Battery) -> (&'static [u8], iced::Color) {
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
    (icon, color)
}
