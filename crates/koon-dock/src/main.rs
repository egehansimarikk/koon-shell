//! koon-dock: floating, centred application dock on the bottom edge.
//!
//! Shows pinned apps followed by running apps that are not pinned (after a
//! thin divider), plus an "all apps" button that opens `koon-launcher`.
//!
//! * Icons grow gently in a wave that follows the pointer and spring back
//!   when it leaves; a name bubble above the hovered icon glides from icon
//!   to icon.
//! * Running apps show a dot, the focused one an accent pill.
//! * Left click focuses, cycles, minimises or launches; middle click opens
//!   a new window; right click opens a small menu: New Window, Pin / Unpin
//!   (saved to `~/.config/koon-shell/dock-pins.json` by
//!   `koon_core::dock_pins`), Close.
//! * Optional intelli-hide (`[dock].intelli_hide`): the dock slides off the
//!   screen while the focused window is maximised or fullscreen and comes
//!   back when the pointer touches the bottom 2 px of the screen.
//!
//! The layer surface is taller and wider than the card so the bubble and
//! the menu fit; an input region limits pointer input to what is
//! interactive. [`layout`] holds all the numbers.
//!
//! The dock redraws only when something it shows changes: window titles are
//! filtered out before they reach it, and frames are requested only while a
//! tween moves.

mod layout;
mod strings;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Alignment, Element, Event, Length, Padding, Point, Subscription, Task, event, mouse};
use iced_layershell::actions::ActionCallback;
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer as ShellLayer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Tween, spring};
use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::dock_pins;
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelControl, ToplevelEvent};
use koon_core::widgets::{self, MEDIUM, truncate};

use layout::{
    BOTTOM_GAP, CARD_PAD_X, CARD_PAD_Y, CELL_GAP, CELL_PAD, DIVIDER, EDGE, Input, Layout, MENU_GAP,
    MENU_PADDING, MENU_ROW, MENU_WIDTH, Region, TIP_GAP, TIP_HEIGHT, menu_height,
};

/// Running indicator, inside the card's bottom padding.
const INDICATOR_HEIGHT: f32 = 3.0;
const INDICATOR_BOTTOM: f32 = 2.0;
const RUNNING_WIDTH: f32 = 4.0;
const FOCUSED_WIDTH: f32 = 16.0;
/// Magnification of the icon under the pointer, out of its bottom edge
/// (neighbours follow [`anim::wave_falloff`]).
const WAVE_SCALE: f32 = 1.16;
/// Launch feedback: one hop and an accent flash.
const BOUNCE: Duration = Duration::from_millis(280);
const BOUNCE_HEIGHT: f32 = 6.0;
/// Rise of the name bubble while it fades in, and the longest name shown.
const TIP_RISE: f32 = 4.0;
const TIP_MAX_CHARS: usize = 24;
/// Delay before the dock slides away once it is no longer in use.
const HIDE_DELAY: Duration = Duration::from_millis(700);

fn main() -> Result<(), Box<dyn std::error::Error>> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    let config = Config::load();
    theme::apply(&config.appearance);
    koon_core::accent::init();
    let entries = Arc::new(desktop::load_all());
    let initial = Dock::create(config.clone(), entries.clone());
    let size = initial.size;
    let exclusive_zone = initial.exclusive_zone();

    application(
        move || {
            let mut dock = Dock::create(config.clone(), entries.clone());
            let boot = dock.input_region();
            (dock, boot)
        },
        || "koon-dock".to_string(),
        Dock::update,
        Dock::view,
    )
    .theme(|_: &Dock| theme::theme())
    .style(theme::transparent_surface)
    .subscription(Dock::subscription)
    .settings(Settings {
        layer_settings: LayerShellSettings {
            anchor: Anchor::Bottom,
            layer: ShellLayer::Top,
            exclusive_zone,
            size: Some(size),
            margin: (0, 0, 0, 0),
            keyboard_interactivity: KeyboardInteractivity::None,
            start_mode: StartMode::Active,
            ..Default::default()
        },
        antialiasing: true,
        ..Default::default()
    })
    .run()?;
    Err(koon_core::outputs::surface_lost())
}

/// What a dock slot represents.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum AppKey {
    /// An installed application (index into `Dock::entries`).
    Entry(usize),
    /// A running window with no matching `.desktop` file.
    Orphan(String),
}

/// One rendered slot.
#[derive(Debug, Clone)]
struct Item {
    key: AppKey,
    windows: Vec<Toplevel>,
}

impl Item {
    fn active(&self) -> bool {
        self.windows.iter().any(|w| w.activated)
    }
}

/// Per-slot animation state.
#[derive(Debug, Clone, Copy)]
struct CellAnim {
    /// 0 → 1 while hovered (cell fill, accent of the "all apps" glyph).
    hover: Tween,
    /// 0 → 1 magnification from the pointer wave.
    wave: Tween,
    /// 0 → 1 over [`BOUNCE`] after a launch; drives hop + flash.
    bounce: Tween,
    /// 0 → 1 while the app has windows (the dot).
    running: Tween,
    /// 0 → 1 while one of them is focused (the dot becomes the pill).
    focus: Tween,
}

impl Default for CellAnim {
    fn default() -> Self {
        let mut bounce = Tween::new(1.0, BOUNCE, Easing::Linear);
        bounce.snap(1.0);
        Self {
            hover: Tween::new(0.0, anim::FAST, Easing::Smooth),
            wave: Tween::spring(0.0, spring::TRACK),
            bounce,
            running: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            focus: Tween::new(0.0, anim::QUICK, Easing::Smooth),
        }
    }
}

impl CellAnim {
    fn animating(&self) -> bool {
        self.hover.is_animating()
            || self.wave.is_animating()
            || self.bounce.is_animating()
            || self.running.is_animating()
            || self.focus.is_animating()
    }

    fn tick(&mut self, now: Instant) {
        self.hover.tick(now);
        self.wave.tick(now);
        self.bounce.tick(now);
        self.running.tick(now);
        self.focus.tick(now);
    }

    /// Point the wave at `strength` (0 = rest); `leaving` springs back
    /// with a soft bounce instead of tracking.
    fn aim_wave(&mut self, strength: f32, leaving: bool) {
        // Light mode: no magnification (the hover tint still shows).
        let strength = if anim::light() { 0.0 } else { strength };
        self.wave.respring(if leaving {
            spring::SETTLE
        } else {
            spring::TRACK
        });
        self.wave.set(strength);
    }

    /// Draw-time scale of the icon.
    fn scale(&self) -> f32 {
        1.0 + (WAVE_SCALE - 1.0) * self.wave.value()
    }

    /// Launch feedback: hop + accent flash (skipped in light mode).
    fn launch(&mut self) {
        if !anim::light() {
            self.bounce.restart(0.0, 1.0);
        }
    }

    /// Vertical hop after a launch (negative = up).
    fn hop(&self) -> f32 {
        let t = self.bounce.value();
        if t >= 1.0 {
            return 0.0;
        }
        -BOUNCE_HEIGHT * (t * std::f32::consts::PI).sin()
    }

    /// Accent flash after a launch.
    fn flash(&self) -> f32 {
        (1.0 - self.bounce.value()).powi(2)
    }
}

/// Entries of the right-click menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MenuAction {
    NewWindow,
    Pin,
    Unpin,
    Close,
}

impl MenuAction {
    fn label(self, windows: usize) -> &'static str {
        match self {
            MenuAction::NewWindow => strings::NEW_WINDOW,
            MenuAction::Pin => strings::PIN,
            MenuAction::Unpin => strings::UNPIN,
            MenuAction::Close if windows > 1 => strings::CLOSE_ALL,
            MenuAction::Close => strings::CLOSE,
        }
    }
}

/// An open (or closing) context menu.
struct Menu {
    key: AppKey,
    /// Centre x (surface coordinates) of the icon it belongs to.
    center: f32,
    actions: Vec<MenuAction>,
    windows: usize,
    /// 0 → 1 open progress (fade, scale, rise).
    anim: Tween,
    closing: bool,
}

/// The pins file, or `[dock].pinned` with its alternatives resolved
/// against the installed entries.
fn load_pins(config: &Config, entries: &[DesktopEntry]) -> Vec<String> {
    let pins = dock_pins::load().unwrap_or_else(|| config.dock.pinned.clone());
    dock_pins::resolve(&pins, |id| entries.iter().any(|e| e.id == id))
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Toplevel(ToplevelEvent),
    Pressed(AppKey),
    /// Middle click.
    NewWindow(AppKey),
    Hover(AppKey, bool),
    AppsHover(bool),
    /// Pointer position inside the dock card.
    CursorMoved(Point),
    CursorLeft,
    /// Pointer moved anywhere on the surface (only sent with intelli-hide).
    SurfaceMoved,
    /// Pointer left the surface.
    PointerLeft,
    ContextMenu(AppKey),
    Menu(MenuAction),
    /// Click on the surface outside any button.
    Backdrop,
    HideNow(u64),
    PinsSaved(Result<(), String>),
    Frame(Instant),
    OpenLauncher,
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    ReloadConfig,
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
}

struct Dock {
    config: Config,
    entries: Arc<Vec<DesktopEntry>>,
    /// Pinned desktop ids (pins file or `shell.toml`), including ones that
    /// are not installed, so saving never drops them.
    pin_ids: Vec<String>,
    /// Installed pinned apps (indices into `entries`), in order.
    pinned: Vec<usize>,
    /// Open windows. Their titles are not kept up to date.
    windows: Arc<Vec<Toplevel>>,
    /// Pinned apps first, then running apps in window order.
    items: Vec<Item>,
    control: Option<ToplevelControl>,
    icons: HashMap<AppKey, IconHandle>,
    anims: HashMap<AppKey, CellAnim>,
    /// Hover and wave of the "all apps" button.
    apps_anim: CellAnim,
    /// Pointer x inside the card, while it is over the card.
    cursor_x: Option<f32>,
    /// Pointer is somewhere on the surface.
    pointer_inside: bool,
    /// Name bubble: centre x (surface coordinates), opacity, text.
    tip_x: Tween,
    tip_opacity: Tween,
    tip_label: String,
    menu: Option<Menu>,
    /// Intelli-hide: slid away, slide offset, and a generation counter
    /// that cancels pending delayed hides.
    hidden: bool,
    hide_offset: Tween,
    hide_generation: u64,
    /// What the compositor was last told.
    size: (u32, u32),
    region: Option<Region>,
}

impl Dock {
    fn create(config: Config, entries: Arc<Vec<DesktopEntry>>) -> Self {
        let pin_ids = load_pins(&config, &entries);
        let mut dock = Dock {
            config,
            entries,
            pin_ids,
            pinned: Vec::new(),
            windows: Arc::default(),
            items: Vec::new(),
            control: None,
            icons: HashMap::new(),
            anims: HashMap::new(),
            apps_anim: CellAnim::default(),
            cursor_x: None,
            pointer_inside: false,
            tip_x: Tween::spring(0.0, spring::GLIDE),
            tip_opacity: Tween::spring(0.0, spring::SMOOTH),
            tip_label: String::new(),
            menu: None,
            hidden: false,
            hide_offset: Tween::spring(0.0, spring::SMOOTH),
            hide_generation: 0,
            size: (0, 0),
            region: None,
        };
        dock.resolve_pins();
        if dock.pinned.is_empty() {
            log::info!("no pinned apps installed; right-click an app to pin it");
        }
        dock.sync_items();
        dock.size = dock.surface_size();
        dock
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(toplevel::states_stream).map(Message::Toplevel),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
            anim::frames(self.animating(), Message::Frame),
            event::listen_with(|event, _status, _id| match event {
                Event::Mouse(mouse::Event::CursorLeft) => Some(Message::PointerLeft),
                _ => None,
            }),
        ])
    }

    fn animating(&self) -> bool {
        self.anims.values().any(CellAnim::animating)
            || self.apps_anim.animating()
            || self.tip_x.is_animating()
            || self.tip_opacity.is_animating()
            || self.hide_offset.is_animating()
            || self.menu.as_ref().is_some_and(|m| m.anim.is_animating())
    }

    // -----------------------------------------------------------------------
    // Model
    // -----------------------------------------------------------------------

    /// Rebuild the slots after the pins or the windows changed.
    fn sync_items(&mut self) {
        self.items = self.collect_items();
        self.refresh_icons();
        self.sync_indicators();
    }

    /// Map `pin_ids` to installed entries (first match, no duplicates).
    fn resolve_pins(&mut self) {
        let mut pinned = Vec::new();
        for id in &self.pin_ids {
            if let Some(idx) = self.entries.iter().position(|e| &e.id == id)
                && !pinned.contains(&idx)
            {
                pinned.push(idx);
            }
        }
        self.pinned = pinned;
    }

    /// Point every running indicator at its new state.
    fn sync_indicators(&mut self) {
        for item in &self.items {
            let a = self.anims.entry(item.key.clone()).or_default();
            a.running.set(f32::from(!item.windows.is_empty()));
            a.focus.set(f32::from(item.active()));
        }
        // Forget slots that disappeared.
        let items = &self.items;
        self.anims.retain(|k, _| items.iter().any(|i| &i.key == k));
    }

    /// Pinned apps first, then running apps in window order.
    fn collect_items(&self) -> Vec<Item> {
        let mut items: Vec<Item> = self
            .pinned
            .iter()
            .map(|&idx| Item {
                key: AppKey::Entry(idx),
                windows: Vec::new(),
            })
            .collect();

        for window in self.windows.iter() {
            let key = self.key_for_window(window);
            match items.iter_mut().find(|i| i.key == key) {
                Some(item) => item.windows.push(window.clone()),
                None => items.push(Item {
                    key,
                    windows: vec![window.clone()],
                }),
            }
        }
        items
    }

    fn key_for_window(&self, window: &Toplevel) -> AppKey {
        // Prefer pinned entries so a pinned app's windows land on its icon.
        self.pinned
            .iter()
            .copied()
            .find(|&i| self.entries[i].matches_app_id(&window.app_id))
            .or_else(|| {
                self.entries
                    .iter()
                    .position(|e| e.matches_app_id(&window.app_id))
            })
            .map(AppKey::Entry)
            .unwrap_or_else(|| AppKey::Orphan(window.app_id.clone()))
    }

    fn windows_of(&self, key: &AppKey) -> &[Toplevel] {
        self.items
            .iter()
            .find(|i| &i.key == key)
            .map_or(&[], |i| &i.windows)
    }

    fn name_of(&self, key: &AppKey) -> String {
        let name = match key {
            AppKey::Entry(i) => self.entries[*i].name.as_str(),
            AppKey::Orphan(app_id) => app_id.as_str(),
        };
        truncate(name, TIP_MAX_CHARS)
    }

    fn refresh_icons(&mut self) {
        // Sharp at the wave's full size too.
        let size = (f32::from(self.config.dock.icon_size) * WAVE_SCALE).ceil() as u16;
        for item in &self.items {
            if self.icons.contains_key(&item.key) {
                continue;
            }
            let handle = match &item.key {
                AppKey::Entry(i) => {
                    IconHandle::from_icon_name(self.entries[*i].icon.as_deref(), size)
                }
                AppKey::Orphan(app_id) => IconHandle::from_icon_name(Some(app_id), size),
            };
            self.icons.insert(item.key.clone(), handle);
        }
    }

    // -----------------------------------------------------------------------
    // Geometry
    // -----------------------------------------------------------------------

    fn layout(&self) -> Layout {
        Layout {
            icon: f32::from(self.config.dock.icon_size),
            pinned: self.pinned.len(),
            slots: self.items.len(),
        }
    }

    fn surface_size(&self) -> (u32, u32) {
        let (width, height) = self.layout().surface();
        (width as u32, height as u32)
    }

    fn exclusive_zone(&self) -> i32 {
        if self.config.dock.exclusive && !self.config.dock.intelli_hide {
            self.layout().exclusive_zone().ceil() as i32
        } else {
            0
        }
    }

    /// Restrict pointer input to what is actually interactive. Nothing is
    /// sent if that hasn't changed.
    fn input_region(&mut self) -> Task<Message> {
        let input = if self.menu.as_ref().is_some_and(|m| !m.closing) {
            Input::Surface
        } else if self.hidden {
            Input::Strip
        } else {
            Input::Card {
                gap: self.config.dock.intelli_hide,
            }
        };
        let region = self.layout().region(input);
        if self.region.replace(region) == Some(region) {
            return Task::none();
        }
        let (x, y, w, h) = region;
        Task::done(Message::SetInputRegion(ActionCallback::new(
            move |region| {
                region.add(x, y, w, h);
            },
        )))
    }

    /// Resize (and re-reserve) after the slot list changed, and keep the
    /// input region on the card.
    fn apply_geometry(&mut self) -> Task<Message> {
        let size = self.surface_size();
        let mut tasks = Vec::new();
        if size != self.size {
            self.size = size;
            tasks.push(Task::done(Message::SizeChange(size)));
            if self.exclusive_zone() > 0 {
                tasks.push(Task::done(Message::ExclusiveZoneChange(
                    self.exclusive_zone(),
                )));
            }
        }
        tasks.push(self.input_region());
        Task::batch(tasks)
    }

    // -----------------------------------------------------------------------
    // Pointer wave and name bubble
    // -----------------------------------------------------------------------

    /// Retarget every icon's magnification from the pointer position and
    /// move the name bubble over the icon under the pointer.
    fn sync_wave(&mut self) {
        let layout = self.layout();
        let cursor = if self.hidden { None } else { self.cursor_x };
        let magnify = self.config.dock.magnification;
        let strength = |center: f32| {
            cursor
                .filter(|_| magnify)
                .map_or(0.0, |x| anim::wave_falloff((x - center) / layout.pitch()))
        };
        let leaving = cursor.is_none();
        for (pos, item) in self.items.iter().enumerate() {
            self.anims
                .entry(item.key.clone())
                .or_default()
                .aim_wave(strength(layout.center(pos)), leaving);
        }
        self.apps_anim
            .aim_wave(strength(layout.center(layout.slots)), leaving);

        // Bubble: only within one cell of an icon and while no menu is up.
        let distance = |pos: usize, x: f32| (x - layout.center(pos)).abs();
        let target = cursor.filter(|_| self.menu.is_none()).and_then(|x| {
            (0..=layout.slots)
                .min_by(|&a, &b| distance(a, x).total_cmp(&distance(b, x)))
                .filter(|&pos| distance(pos, x) <= layout.pitch() / 2.0 + 1.0)
        });
        let Some(pos) = target else {
            self.tip_opacity.set(0.0);
            return;
        };
        let x = layout.card_x() + layout.center(pos);
        if self.tip_opacity.value() < 0.05 {
            // Appear in place instead of sliding in from the last icon.
            self.tip_x.snap(x);
        } else {
            self.tip_x.set(x);
        }
        self.tip_label = match self.items.get(pos) {
            Some(item) => self.name_of(&item.key),
            None => strings::APPS.to_string(),
        };
        self.tip_opacity.set(1.0);
    }

    // -----------------------------------------------------------------------
    // Intelli-hide
    // -----------------------------------------------------------------------

    /// The focused window covers the dock area. Window geometry is not
    /// exposed to clients on Wayland, so a maximised or fullscreen focused
    /// window stands for "overlaps the dock".
    fn covered(&self) -> bool {
        self.windows
            .iter()
            .any(|w| w.activated && !w.minimized && (w.maximized || w.fullscreen))
    }

    fn engaged(&self) -> bool {
        self.pointer_inside || self.cursor_x.is_some() || self.menu.is_some()
    }

    /// Schedule a hide or reveal according to the current state.
    fn sync_visibility(&mut self) -> Task<Message> {
        if !self.config.dock.intelli_hide {
            return Task::none();
        }
        if self.covered() && !self.engaged() {
            if self.hidden {
                return Task::none();
            }
            self.hide_generation += 1;
            let generation = self.hide_generation;
            Task::perform(tokio::time::sleep(HIDE_DELAY), move |()| {
                Message::HideNow(generation)
            })
        } else {
            // Cancel a pending hide.
            self.hide_generation += 1;
            if self.hidden {
                self.reveal()
            } else {
                Task::none()
            }
        }
    }

    fn hide(&mut self) -> Task<Message> {
        self.hidden = true;
        self.cursor_x = None;
        self.sync_wave();
        self.tip_opacity.set(0.0);
        // The raised icons and the hairline leave the screen too.
        let distance = self.layout().exclusive_zone() + TIP_GAP;
        self.hide_offset.respring(spring::SMOOTH);
        self.hide_offset.set(distance);
        self.input_region()
    }

    fn reveal(&mut self) -> Task<Message> {
        self.hidden = false;
        self.hide_offset.respring(spring::SMOOTH);
        self.hide_offset.set(0.0);
        self.input_region()
    }

    // -----------------------------------------------------------------------
    // Context menu
    // -----------------------------------------------------------------------

    fn open_menu(&mut self, key: AppKey) -> Task<Message> {
        let Some(pos) = self.items.iter().position(|i| i.key == key) else {
            return Task::none();
        };
        let windows = self.items[pos].windows.len();
        let mut actions = Vec::new();
        if let AppKey::Entry(idx) = key {
            actions.push(MenuAction::NewWindow);
            actions.push(if self.pinned.contains(&idx) {
                MenuAction::Unpin
            } else {
                MenuAction::Pin
            });
        }
        if windows > 0 {
            actions.push(MenuAction::Close);
        }
        if actions.is_empty() {
            return Task::none();
        }
        let layout = self.layout();
        let center = layout.card_x() + layout.center(pos);
        let mut anim = Tween::spring(0.0, spring::POPOVER);
        anim.set(1.0);
        self.menu = Some(Menu {
            key,
            center,
            actions,
            windows,
            anim,
            closing: false,
        });
        self.tip_opacity.set(0.0);
        self.input_region()
    }

    fn close_menu(&mut self) -> Task<Message> {
        match &mut self.menu {
            Some(menu) if !menu.closing => {
                menu.closing = true;
                menu.anim.respring(spring::POPOVER_EXIT);
                menu.anim.set(0.0);
                Task::batch([self.input_region(), self.sync_visibility()])
            }
            _ => Task::none(),
        }
    }

    fn run_menu_action(&mut self, action: MenuAction) -> Task<Message> {
        let Some(key) = self
            .menu
            .as_ref()
            .filter(|m| !m.closing)
            .map(|m| m.key.clone())
        else {
            return Task::none();
        };
        let mut tasks = vec![self.close_menu()];
        match (action, &key) {
            (MenuAction::NewWindow, _) => self.launch(&key),
            (MenuAction::Pin, AppKey::Entry(idx)) => {
                let id = self.entries[*idx].id.clone();
                if !self.pin_ids.contains(&id) {
                    self.pin_ids.push(id);
                }
                tasks.push(self.pins_changed());
            }
            (MenuAction::Unpin, AppKey::Entry(idx)) => {
                let id = &self.entries[*idx].id;
                self.pin_ids.retain(|p| p != id);
                tasks.push(self.pins_changed());
            }
            (MenuAction::Close, _) => {
                if let Some(control) = &self.control {
                    for window in self.windows_of(&key) {
                        control.close(window.id);
                    }
                }
            }
            _ => {}
        }
        Task::batch(tasks)
    }

    /// Start a new instance of an installed app.
    fn launch(&mut self, key: &AppKey) {
        let AppKey::Entry(idx) = key else {
            return;
        };
        let entry = &self.entries[*idx];
        match koon_core::launch::launch_entry(entry, &self.config.terminal) {
            Ok(()) => self.anims.entry(key.clone()).or_default().launch(),
            Err(err) => log::error!("failed to launch {}: {err}", entry.id),
        }
    }

    /// Apply a reloaded `shell.toml` (and pins file): icon size,
    /// magnification, intelli-hide, exclusive zone, pins, appearance.
    fn reload_config(&mut self) -> Task<Message> {
        log::info!("reloading config");
        let config = Config::load();
        theme::apply(&config.appearance);
        if config.dock.icon_size != self.config.dock.icon_size {
            // Icons are rasterised at the configured size.
            self.icons.clear();
        }
        self.pin_ids = load_pins(&config, &self.entries);
        self.config = config;
        self.resolve_pins();
        self.sync_items();
        self.sync_wave();
        let visibility = if !self.config.dock.intelli_hide && self.hidden {
            self.reveal()
        } else {
            self.sync_visibility()
        };
        // Always re-send the zone: turning `exclusive` off must send 0.
        let zone = Task::done(Message::ExclusiveZoneChange(self.exclusive_zone()));
        Task::batch([self.apply_geometry(), zone, visibility])
    }

    /// Re-layout after a pin change and save the pins in the background.
    fn pins_changed(&mut self) -> Task<Message> {
        self.resolve_pins();
        self.sync_items();
        self.sync_wave();
        let pins = self.pin_ids.clone();
        let save = Task::perform(
            async move {
                match tokio::task::spawn_blocking(move || dock_pins::save(&pins)).await {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(err)) => Err(err.to_string()),
                    Err(err) => Err(err.to_string()),
                }
            },
            Message::PinsSaved,
        );
        Task::batch([self.apply_geometry(), save])
    }

    // -----------------------------------------------------------------------
    // Update
    // -----------------------------------------------------------------------

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Ready(control)) => {
                self.control = Some(control);
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                self.sync_items();
                self.sync_wave();
                Task::batch([self.apply_geometry(), self.sync_visibility()])
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("running-app indicators disabled: {reason}");
                Task::none()
            }
            Message::Pressed(key) => {
                let close = self.close_menu();
                if !self.activate(&key) {
                    self.launch(&key);
                }
                close
            }
            Message::NewWindow(key) => {
                let close = self.close_menu();
                self.launch(&key);
                close
            }
            Message::Hover(key, inside) => {
                self.anims
                    .entry(key)
                    .or_default()
                    .hover
                    .set(if inside { 1.0 } else { 0.0 });
                Task::none()
            }
            Message::AppsHover(inside) => {
                self.apps_anim.hover.set(if inside { 1.0 } else { 0.0 });
                Task::none()
            }
            Message::CursorMoved(position) => {
                self.pointer_inside = true;
                self.cursor_x = Some(position.x);
                self.sync_wave();
                self.sync_visibility()
            }
            Message::CursorLeft => {
                self.cursor_x = None;
                self.sync_wave();
                self.sync_visibility()
            }
            Message::SurfaceMoved => {
                // While hidden only the bottom strip takes input, so any
                // motion here means the pointer touched the screen edge.
                self.pointer_inside = true;
                self.sync_visibility()
            }
            Message::PointerLeft => {
                self.pointer_inside = false;
                self.cursor_x = None;
                self.sync_wave();
                let close = self.close_menu();
                Task::batch([close, self.sync_visibility()])
            }
            Message::ContextMenu(key) => {
                if self.hidden {
                    return Task::none();
                }
                if self
                    .menu
                    .as_ref()
                    .is_some_and(|m| !m.closing && m.key == key)
                {
                    return self.close_menu();
                }
                self.open_menu(key)
            }
            Message::Menu(action) => self.run_menu_action(action),
            Message::Backdrop => self.close_menu(),
            Message::HideNow(generation) => {
                let still_wanted = self.config.dock.intelli_hide
                    && generation == self.hide_generation
                    && self.covered()
                    && !self.engaged();
                if still_wanted && !self.hidden {
                    self.hide()
                } else {
                    Task::none()
                }
            }
            Message::PinsSaved(result) => {
                if let Err(err) = result {
                    log::error!("cannot save {}: {err}", dock_pins::path().display());
                }
                Task::none()
            }
            Message::Frame(now) => {
                for a in self.anims.values_mut() {
                    a.tick(now);
                }
                self.apps_anim.tick(now);
                self.tip_x.tick(now);
                self.tip_opacity.tick(now);
                self.hide_offset.tick(now);
                if let Some(menu) = &mut self.menu {
                    menu.anim.tick(now);
                    if menu.closing && (!menu.anim.is_animating() || menu.anim.value() <= 0.01) {
                        self.menu = None;
                        // The bubble may come back for the icon under the pointer.
                        self.sync_wave();
                    }
                }
                Task::none()
            }
            Message::ReloadConfig => self.reload_config(),
            Message::Light(on) => {
                anim::set_light(on);
                if on {
                    // Settle any wave or bounce in flight.
                    for a in self.anims.values_mut() {
                        a.wave.snap(0.0);
                        a.bounce.snap(1.0);
                    }
                }
                Task::none()
            }
            Message::OpenLauncher => {
                if let Err(err) = koon_core::launch::spawn_shell("koon-launcher", None) {
                    log::error!("cannot start koon-launcher: {err}");
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    /// Focus, cycle or minimise the app's windows. `false` if it has none.
    fn activate(&self, key: &AppKey) -> bool {
        let windows = self.windows_of(key);
        let Some(control) = self.control.as_ref().filter(|_| !windows.is_empty()) else {
            return false;
        };
        match windows.iter().position(|w| w.activated) {
            // A single focused window: minimise it (macOS/Windows behaviour).
            Some(_) if windows.len() == 1 => control.minimize(windows[0].id),
            // Several windows: cycle to the next one.
            Some(pos) => control.activate(windows[(pos + 1) % windows.len()].id),
            None => control.activate(windows[0].id),
        }
        true
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn view(&self) -> Element<'_, Message> {
        let layout = self.layout();
        let card = anim::transform(self.card(&layout)).translate(0.0, self.hide_offset.value());
        let base = container(card)
            .center_x(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(Padding::ZERO.bottom(BOTTOM_GAP));

        let mut layers = stack![base];
        if !self.hidden {
            if let Some(tip) = self.tooltip(&layout) {
                layers = layers.push(tip);
            }
            if let Some(menu) = self.menu_layer(&layout) {
                layers = layers.push(menu);
            }
        }
        let mut surface = mouse_area(layers);
        // Only intelli-hide cares where the pointer is outside the card.
        if self.config.dock.intelli_hide {
            surface = surface.on_move(|_| Message::SurfaceMoved);
        }
        if self.menu.is_some() {
            surface = surface.on_press(Message::Backdrop);
        }
        surface.into()
    }

    fn card(&self, layout: &Layout) -> Element<'_, Message> {
        let cell = layout.cell();
        let mut cells = row![].spacing(CELL_GAP);
        for (pos, item) in self.items.iter().enumerate() {
            if layout.split() == Some(pos) {
                cells = cells.push(divider(layout));
            }
            let a = self.anims.get(&item.key).copied().unwrap_or_default();
            let icon = self.icons.get(&item.key).map_or_else(
                || icons::symbolic(symbolic::APP_FALLBACK, layout.icon, palette::TEXT_SECONDARY),
                |handle| handle.view(layout.icon),
            );
            let slot = mouse_area(
                button(self.raised(icon, &a))
                    .padding(CELL_PAD)
                    .width(Length::Fixed(cell))
                    .height(Length::Fixed(cell))
                    .style(theme::dock_cell(self.cell_hover(&a), a.flash()))
                    .on_press(Message::Pressed(item.key.clone())),
            )
            .on_enter(Message::Hover(item.key.clone(), true))
            .on_exit(Message::Hover(item.key.clone(), false))
            .on_middle_press(Message::NewWindow(item.key.clone()))
            .on_right_press(Message::ContextMenu(item.key.clone()));
            cells = cells.push(stack![slot, indicator(&a)]);
        }

        let a = &self.apps_anim;
        let glyph = icons::symbolic(
            symbolic::APPS,
            (layout.icon * 0.42).round(),
            theme::dock_launcher_glyph(a.hover.value()),
        );
        // As large as the artwork of most app icons, which leave a margin.
        let tile = container(glyph)
            .center(Length::Fixed((layout.icon * 0.88).round()))
            .style(theme::dock_launcher_tile(a.hover.value()));
        let apps = mouse_area(
            button(self.raised(container(tile).center(Length::Fixed(layout.icon)).into(), a))
                .padding(CELL_PAD)
                .width(Length::Fixed(cell))
                .height(Length::Fixed(cell))
                .style(theme::dock_cell(self.cell_hover(a), 0.0))
                .on_press(Message::OpenLauncher),
        )
        .on_enter(Message::AppsHover(true))
        .on_exit(Message::AppsHover(false));
        if !self.items.is_empty() {
            cells = cells.push(divider(layout));
        }
        cells = cells.push(apps);

        let card = container(cells)
            .padding([CARD_PAD_Y, CARD_PAD_X])
            .width(Length::Fixed(layout.card_width()))
            .height(Length::Fixed(layout.card_height()))
            .style(theme::shell_card);
        let card = widgets::glass(card, theme::dock_shadow);
        // The whole card tracks the pointer so the wave keeps rolling over
        // gaps and dividers; it only settles once the pointer leaves.
        mouse_area(card)
            .on_move(Message::CursorMoved)
            .on_exit(Message::CursorLeft)
            .into()
    }

    /// An icon growing out of its bottom edge, plus the launch hop.
    fn raised<'a>(&self, icon: Element<'a, Message>, a: &CellAnim) -> Element<'a, Message> {
        anim::transform(icon)
            .origin(0.5, 1.0)
            .scale(a.scale())
            .translate(0.0, a.hop())
            .into()
    }

    /// The hover fill stands in for the wave when there is none.
    fn cell_hover(&self, a: &CellAnim) -> f32 {
        if self.config.dock.magnification && !anim::light() {
            0.0
        } else {
            a.hover.value()
        }
    }

    /// Floating name bubble centred over `tip_x`.
    fn tooltip(&self, layout: &Layout) -> Option<Element<'_, Message>> {
        let o = self.tip_opacity.value().clamp(0.0, 1.0);
        if o < 0.01 {
            return None;
        }
        let bubble = container(
            text(self.tip_label.as_str())
                .size(metrics::FONT_SM)
                .font(MEDIUM)
                .color(theme::dock_tooltip_text(o))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([0.0, metrics::SPACE_2])
        .center_y(Length::Fixed(TIP_HEIGHT))
        .style(theme::dock_tooltip(o));

        // Laid out in the middle and moved from there at draw time, so
        // neither its width nor a layout pass per frame is needed.
        let shift = self.tip_x.value() - layout.surface().0 / 2.0;
        let rise = anim::lerp(TIP_RISE, 0.0, o);
        Some(
            container(anim::transform(bubble).translate(shift, rise))
                .center_x(Length::Fill)
                .align_bottom(Length::Fill)
                .padding(Padding::ZERO.bottom(layout.exclusive_zone() + TIP_GAP))
                .into(),
        )
    }

    /// Right-click menu above its icon.
    fn menu_layer(&self, layout: &Layout) -> Option<Element<'_, Message>> {
        let menu = self.menu.as_ref()?;
        let o = menu.anim.value().clamp(0.0, 1.0);
        let rows = menu.actions.iter().map(|&action| {
            let label = text(action.label(menu.windows)).size(metrics::FONT_MD);
            button(container(label).center_y(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fixed(MENU_ROW))
                .padding([0.0, metrics::SPACE_3])
                .style(if action == MenuAction::Close {
                    theme::danger_button
                } else {
                    theme::ghost_button
                })
                .on_press(Message::Menu(action))
                .into()
        });
        let panel = container(column(rows))
            .padding(MENU_PADDING)
            .width(Length::Fixed(MENU_WIDTH))
            .height(Length::Fixed(menu_height(menu.actions.len())))
            .style(theme::popover_card);
        let panel = anim::transform(anim::opacity(panel, o).interactive(!menu.closing))
            .origin(0.5, 1.0)
            .scale(anim::lerp(0.96, 1.0, o))
            .translate(0.0, anim::lerp(TIP_RISE, 0.0, o));

        let width = layout.surface().0;
        let x = (menu.center - MENU_WIDTH / 2.0).clamp(EDGE, width - MENU_WIDTH - EDGE);
        Some(
            container(panel)
                .align_bottom(Length::Fill)
                .padding(
                    Padding::ZERO
                        .left(x)
                        .bottom(layout.exclusive_zone() + MENU_GAP),
                )
                .into(),
        )
    }
}

/// 1 px vertical line, centred on the icon row.
fn divider<'a>(layout: &Layout) -> Element<'a, Message> {
    let line = Space::new()
        .width(Length::Fixed(1.0))
        .height(Length::Fixed((layout.icon * 0.6).round()));
    container(container(line).style(theme::divider))
        .center_x(Length::Fixed(DIVIDER))
        .center_y(Length::Fixed(layout.cell()))
        .into()
}

/// Running indicator on the card's bottom padding: a dot that cross-fades
/// into the accent pill while the app is focused.
fn indicator<'a>(a: &CellAnim) -> Element<'a, Message> {
    let mark = |width: f32, focus: f32, opacity: f32| {
        let bar = Space::new()
            .width(Length::Fixed(width))
            .height(Length::Fixed(INDICATOR_HEIGHT));
        container(anim::opacity(
            container(bar).style(theme::dock_indicator(focus)),
            opacity,
        ))
        .center_x(Length::Fill)
    };
    let running = a.running.value();
    let focus = a.focus.value();
    let marks = stack![
        mark(RUNNING_WIDTH, 0.0, running * (1.0 - focus)),
        mark(FOCUSED_WIDTH, 1.0, focus),
    ];
    // The cell ends where the card's padding begins: draw below it.
    anim::transform(
        container(marks)
            .align_bottom(Length::Fill)
            .align_x(Alignment::Center),
    )
    .translate(0.0, CARD_PAD_Y - INDICATOR_BOTTOM)
    .into()
}
