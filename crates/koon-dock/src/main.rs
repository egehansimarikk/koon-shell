//! koon-dock: floating, centred application dock on the bottom edge.
//!
//! Shows pinned apps followed by running apps that are not pinned (after a
//! thin divider), plus an "all apps" capsule that opens `koon-launcher`.
//!
//! * Icons magnify in a wave that follows the pointer and spring back when
//!   it leaves; a glass name bubble floats above the hovered icon and
//!   glides from icon to icon.
//! * Running apps show a dim 6 px bar; the focused one a glowing 14 px
//!   accent light line.
//! * Right click opens a small glass menu: New Window, Pin / Unpin (saved
//!   to `~/.config/koon-shell/dock-pins.json` by `koon_core::dock_pins`),
//!   Close.
//! * Optional intelli-hide (`[dock].intelli_hide`): the dock slides off the
//!   screen while the focused window is maximised or fullscreen and comes
//!   back when the pointer touches the bottom 2 px of the screen.
//!
//! The layer surface is taller and wider than the card so the bubble, the
//! menu and the shadows fit; an input region limits pointer input to the
//! card (the whole surface only while the menu is open, the bottom strip
//! while hidden), so the transparent margins never swallow clicks.
//! All motion is spring/time based and only ticks while something moves.

mod strings;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use iced::widget::{Space, button, column, container, mouse_area, row, stack, text};
use iced::{Alignment, Element, Event, Length, Padding, Point, Subscription, Task, event, mouse};
use iced_layershell::actions::ActionCallback;
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::anim::{self, Easing, Tween, spring};
use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::dock_pins;
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelControl, ToplevelEvent};
use koon_core::widgets::{SEMIBOLD, truncate};

/// Padding inside each icon button.
const CELL_PADDING: u16 = 8;
/// Gap between cells.
const SPACING: f32 = 6.0;
/// Padding inside the glass card.
const CARD_PADDING: u16 = 10;
/// Running indicator: height, gap below the icon and the two widths.
const INDICATOR_HEIGHT: f32 = 3.0;
const INDICATOR_GAP: f32 = 4.0;
const ACTIVE_WIDTH: f32 = 14.0;
const RUNNING_WIDTH: f32 = 6.0;
/// Gap between the card and the bottom screen edge (inside the surface).
const BOTTOM_GAP: f32 = metrics::DOCK_MARGIN as f32;
/// Transparent room left and right of the card (shadow, name bubbles of
/// the outer icons).
const SIDE_ROOM: f32 = 64.0;
/// Closest a bubble or the menu gets to the surface's side edges.
const EDGE: f32 = 6.0;
/// Pointer-sensitive band above the card (magnified icons poke out).
const INPUT_ABOVE_CARD: f32 = 6.0;
/// Magnification of the icon under the pointer (neighbours follow
/// [`anim::wave_falloff`]: 1.12× one cell away, 1.04× two cells away).
const WAVE_SCALE: f32 = 1.24;
/// Lift of the icon under the pointer.
const WAVE_LIFT: f32 = 6.0;
/// Launch feedback: two decaying hops.
const BOUNCE: Duration = Duration::from_millis(650);
const BOUNCE_HEIGHT: f32 = 10.0;
/// Name bubble: height, gap above the card, rise while fading in, and the
/// longest name shown.
const TIP_HEIGHT: f32 = 28.0;
const TIP_GAP: f32 = 14.0;
const TIP_RISE: f32 = 6.0;
const TIP_MAX_CHARS: usize = 24;
/// Context menu geometry (fixed row height; see [`menu_height`]).
const MENU_WIDTH: f32 = 200.0;
const MENU_ROW: f32 = 32.0;
const MENU_PADDING: f32 = 5.0;
const MENU_GAP: f32 = 12.0;
const MENU_MAX_ROWS: usize = 3;
/// Intelli-hide: pointer strip at the screen edge and the delay before the
/// dock slides away once it is no longer in use.
const REVEAL_STRIP: f32 = 2.0;
const HIDE_DELAY: Duration = Duration::from_millis(700);
/// Extra slide distance so the shadow leaves the screen too.
const HIDE_SHADOW: f32 = 48.0;

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    let config = Config::load();
    theme::apply(&config.appearance);
    koon_core::accent::init();
    let entries = Arc::new(desktop::load_all());
    let initial = Dock::create(config.clone(), entries.clone());
    let size = initial.surface_size();
    let exclusive_zone = initial.exclusive_zone();

    application(
        move || {
            let dock = Dock::create(config.clone(), entries.clone());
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
            layer: Layer::Top,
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
    .run()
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
    /// 0 → 1 while hovered (cell background / launcher capsule glow).
    hover: Tween,
    /// 0 → 1 magnification from the pointer wave.
    wave: Tween,
    /// 0 → 1 over [`BOUNCE`] after a launch; drives hop + flash.
    bounce: Tween,
    /// Running indicator width in pixels.
    width: Tween,
    /// 0 → 1 when the app has the focused window (accent light line).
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
            width: Tween::spring(0.0, spring::GLIDE),
            focus: Tween::new(0.0, anim::NORMAL, Easing::Smooth),
        }
    }
}

impl CellAnim {
    fn animating(&self) -> bool {
        self.hover.is_animating()
            || self.wave.is_animating()
            || self.bounce.is_animating()
            || self.width.is_animating()
            || self.focus.is_animating()
    }

    fn tick(&mut self, now: Instant) {
        self.hover.tick(now);
        self.wave.tick(now);
        self.bounce.tick(now);
        self.width.tick(now);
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

    /// Draw-time scale and vertical offset of the icon.
    fn scale(&self) -> f32 {
        1.0 + (WAVE_SCALE - 1.0) * self.wave.value()
    }

    fn lift(&self) -> f32 {
        -WAVE_LIFT * self.wave.value() + self.hop()
    }

    /// Launch feedback: hop + accent flash (skipped in light mode).
    fn launch(&mut self) {
        if !anim::light() {
            self.bounce.restart(0.0, 1.0);
        }
    }

    /// Vertical hop of the launch bounce (negative = up).
    fn hop(&self) -> f32 {
        let t = self.bounce.value();
        if t >= 1.0 {
            return 0.0;
        }
        -BOUNCE_HEIGHT * (t * std::f32::consts::TAU).sin().abs() * (1.0 - t)
    }

    /// Accent flash of the launch bounce.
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

/// Card and surface measurements, all derived from the same constants as
/// the view.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    card_w: f32,
    card_h: f32,
    width: f32,
    height: f32,
}

impl Geometry {
    fn card_x(&self) -> f32 {
        (self.width - self.card_w) / 2.0
    }

    fn card_top(&self) -> f32 {
        self.height - BOTTOM_GAP - self.card_h
    }

    /// Distance the card travels to leave the screen.
    fn hide_distance(&self) -> f32 {
        self.card_h + BOTTOM_GAP + HIDE_SHADOW
    }
}

/// The pins file, or `[dock].pinned` with its alternatives resolved
/// against the installed entries.
fn load_pins(config: &Config, entries: &[DesktopEntry]) -> Vec<String> {
    let pins = dock_pins::load().unwrap_or_else(|| config.dock.pinned.clone());
    dock_pins::resolve(&pins, |id| entries.iter().any(|e| e.id == id))
}

fn menu_height(rows: usize) -> f32 {
    2.0 * MENU_PADDING + rows as f32 * MENU_ROW
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Toplevel(ToplevelEvent),
    Pressed(AppKey),
    Hover(AppKey, bool),
    AppsHover(bool),
    /// Pointer position inside the dock card.
    CursorMoved(Point),
    CursorLeft,
    /// Pointer moved anywhere on the surface (reveal strip included).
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
    windows: Arc<Vec<Toplevel>>,
    control: Option<ToplevelControl>,
    icons: HashMap<AppKey, IconHandle>,
    anims: HashMap<AppKey, CellAnim>,
    /// Hover, wave and glow of the "all apps" capsule.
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
    size: (u32, u32),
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
        };
        dock.resolve_pins();
        if dock.pinned.is_empty() {
            log::info!("no pinned apps installed; right-click an app to pin it");
        }
        dock.refresh_icons();
        dock.sync_indicators();
        dock.size = dock.surface_size();
        dock
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::batch([
            Subscription::run(toplevel::stream).map(Message::Toplevel),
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

    /// Point every running indicator at its new width / focus state.
    fn sync_indicators(&mut self) {
        let items = self.items();
        for item in &items {
            let a = self.anims.entry(item.key.clone()).or_default();
            let width = if item.active() {
                ACTIVE_WIDTH
            } else if !item.windows.is_empty() {
                RUNNING_WIDTH
            } else {
                0.0
            };
            a.width.set(width);
            a.focus.set(if item.active() { 1.0 } else { 0.0 });
        }
        // Forget slots that disappeared.
        self.anims.retain(|k, _| items.iter().any(|i| &i.key == k));
    }

    /// Pinned apps first, then running apps in window order.
    fn items(&self) -> Vec<Item> {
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

    fn windows_of(&self, key: &AppKey) -> Vec<Toplevel> {
        self.windows
            .iter()
            .filter(|w| &self.key_for_window(w) == key)
            .cloned()
            .collect()
    }

    fn name_of(&self, key: &AppKey) -> String {
        let name = match key {
            AppKey::Entry(i) => self.entries[*i].name.as_str(),
            AppKey::Orphan(app_id) => app_id.as_str(),
        };
        truncate(name, TIP_MAX_CHARS)
    }

    fn refresh_icons(&mut self) {
        let size = self.config.dock.icon_size;
        for item in self.items() {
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

    /// Width of one icon cell (all cells, the apps capsule included).
    fn cell_width(&self) -> f32 {
        f32::from(self.config.dock.icon_size) + 2.0 * f32::from(CELL_PADDING)
    }

    /// Are there running apps that aren't pinned (shown after a divider)?
    fn has_split(&self, items: &[Item]) -> bool {
        !self.pinned.is_empty() && items.len() > self.pinned.len()
    }

    /// Horizontal centre of every slot (in `items` order) and of the apps
    /// capsule, measured from the left edge of the icon row, plus the
    /// row's total width. Mirrors the row built in [`Dock::card`].
    fn cell_centers(&self, items: &[Item]) -> (Vec<f32>, f32, f32) {
        let cell_w = self.cell_width();
        let split_at = self.has_split(items).then_some(self.pinned.len());
        let mut x = 0.0;
        let mut centers = Vec::with_capacity(items.len());
        for pos in 0..items.len() {
            if split_at == Some(pos) {
                x += 1.0 + SPACING; // divider
            }
            centers.push(x + cell_w / 2.0);
            x += cell_w + SPACING;
        }
        x += 1.0 + SPACING; // divider before the apps capsule
        let apps = x + cell_w / 2.0;
        (centers, apps, x + cell_w)
    }

    fn geometry(&self) -> Geometry {
        let items = self.items();
        let (_, _, row_w) = self.cell_centers(&items);
        let pad = 2.0 * f32::from(CARD_PADDING);
        let card_w = row_w + pad;
        let card_h = pad + self.cell_width() + INDICATOR_GAP + INDICATOR_HEIGHT;
        let top_room =
            (menu_height(MENU_MAX_ROWS) + MENU_GAP).max(TIP_HEIGHT + TIP_GAP + TIP_RISE) + 4.0;
        Geometry {
            card_w,
            card_h,
            width: (card_w + 2.0 * SIDE_ROOM)
                .max(MENU_WIDTH + 2.0 * EDGE)
                .ceil(),
            height: (top_room + card_h + BOTTOM_GAP).ceil(),
        }
    }

    fn surface_size(&self) -> (u32, u32) {
        let g = self.geometry();
        (g.width as u32, g.height as u32)
    }

    fn exclusive_zone(&self) -> i32 {
        if self.config.dock.exclusive && !self.config.dock.intelli_hide {
            let g = self.geometry();
            (g.card_h + BOTTOM_GAP).ceil() as i32
        } else {
            0
        }
    }

    /// Restrict pointer input to what is actually interactive.
    fn input_region(&self) -> Task<Message> {
        let g = self.geometry();
        let (x, y, w, h) = if self.menu.as_ref().is_some_and(|m| !m.closing) {
            (0.0, 0.0, g.width, g.height)
        } else if self.hidden {
            (0.0, g.height - REVEAL_STRIP, g.width, REVEAL_STRIP)
        } else {
            // The card plus the gap below it, so the pointer can come up
            // from the screen edge without leaving the dock.
            let top = (g.card_top() - INPUT_ABOVE_CARD).max(0.0);
            (g.card_x(), top, g.card_w, g.height - top)
        };
        let (x, y, w, h) = (
            x.floor() as i32,
            y.floor() as i32,
            w.ceil() as i32,
            h.ceil() as i32,
        );
        Task::done(Message::SetInputRegion(ActionCallback::new(
            move |region| {
                region.add(x, y, w, h);
            },
        )))
    }

    /// Resize (and re-reserve) after the slot list changed; always
    /// refreshes the input region.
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
        let items = self.items();
        let (centers, apps_center, _) = self.cell_centers(&items);
        let pitch = self.cell_width() + SPACING;
        let cursor = if self.hidden { None } else { self.cursor_x };
        let magnify = self.config.dock.magnification;
        let strength = |center: f32| {
            cursor
                .filter(|_| magnify)
                .map_or(0.0, |x| anim::wave_falloff((x - center) / pitch))
        };
        let leaving = cursor.is_none();

        let mut nearest: Option<(f32, f32, String)> = None; // (distance, centre, label)
        for (item, &center) in items.iter().zip(&centers) {
            self.anims
                .entry(item.key.clone())
                .or_default()
                .aim_wave(strength(center), leaving);
            if let Some(x) = cursor {
                let d = (x - center).abs();
                if nearest.as_ref().is_none_or(|(best, ..)| d < *best) {
                    nearest = Some((d, center, self.name_of(&item.key)));
                }
            }
        }
        self.apps_anim.aim_wave(strength(apps_center), leaving);
        if let Some(x) = cursor {
            let d = (x - apps_center).abs();
            if nearest.as_ref().is_none_or(|(best, ..)| d < *best) {
                nearest = Some((d, apps_center, strings::APPS.to_string()));
            }
        }

        // Bubble: only within one cell of an icon and while no menu is up.
        let target = nearest.filter(|(d, ..)| *d <= pitch / 2.0 + 1.0 && self.menu.is_none());
        match target {
            Some((_, center, label)) => {
                let g = self.geometry();
                let x = g.card_x() + f32::from(CARD_PADDING) + center;
                if self.tip_opacity.value() < 0.05 {
                    // Appear in place instead of sliding in from the last icon.
                    self.tip_x.snap(x);
                } else {
                    self.tip_x.set(x);
                }
                self.tip_label = label;
                self.tip_opacity.set(1.0);
            }
            None => self.tip_opacity.set(0.0),
        }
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
        let distance = self.geometry().hide_distance();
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
        let items = self.items();
        let Some(pos) = items.iter().position(|i| i.key == key) else {
            return Task::none();
        };
        let windows = items[pos].windows.len();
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
        let (centers, ..) = self.cell_centers(&items);
        let g = self.geometry();
        let center = g.card_x() + f32::from(CARD_PADDING) + centers[pos];
        let mut anim = Tween::spring(0.0, spring::SMOOTH);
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
                menu.anim.respring(spring::EXIT);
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
            (MenuAction::NewWindow, AppKey::Entry(idx)) => {
                let entry = &self.entries[*idx];
                match koon_core::launch::launch_entry(entry, &self.config.terminal) {
                    Ok(()) => self.anims.entry(key).or_default().launch(),
                    Err(err) => log::error!("failed to launch {}: {err}", entry.id),
                }
            }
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
        self.refresh_icons();
        self.sync_indicators();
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
        self.refresh_icons();
        self.sync_indicators();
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
                self.refresh_icons();
                self.sync_indicators();
                self.sync_wave();
                Task::batch([self.apply_geometry(), self.sync_visibility()])
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("running-app indicators disabled: {reason}");
                Task::none()
            }
            Message::Pressed(key) => {
                let close = self.close_menu();
                if self.activate_or_launch(&key) {
                    self.anims.entry(key).or_default().launch();
                }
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
                self.cursor_x = Some(position.x - f32::from(CARD_PADDING));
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

    /// Focus/cycle/minimise the app's windows, or launch it. Returns
    /// `true` when a new process was started.
    fn activate_or_launch(&self, key: &AppKey) -> bool {
        let windows = self.windows_of(key);

        if let (Some(control), false) = (&self.control, windows.is_empty()) {
            match windows.iter().position(|w| w.activated) {
                // A single focused window: minimise it (macOS/Windows behaviour).
                Some(_) if windows.len() == 1 => control.minimize(windows[0].id),
                // Several windows: cycle to the next one.
                Some(pos) => control.activate(windows[(pos + 1) % windows.len()].id),
                None => control.activate(windows[0].id),
            }
            return false;
        }

        if let AppKey::Entry(idx) = key {
            match koon_core::launch::launch_entry(&self.entries[*idx], &self.config.terminal) {
                Ok(()) => return true,
                Err(err) => log::error!("failed to launch {}: {err}", self.entries[*idx].id),
            }
        }
        false
    }

    // -----------------------------------------------------------------------
    // View
    // -----------------------------------------------------------------------

    fn view(&self) -> Element<'_, Message> {
        let g = self.geometry();
        let card = anim::transform(self.card(&g)).translate(0.0, self.hide_offset.value());
        let base = container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .center_x(Length::Fill)
            .align_bottom(Length::Fill)
            .padding(Padding::ZERO.bottom(BOTTOM_GAP));

        let mut layers = stack![base];
        if !self.hidden {
            if let Some(tip) = self.tooltip(&g) {
                layers = layers.push(tip);
            }
            if let Some(menu) = self.menu_layer(&g) {
                layers = layers.push(menu);
            }
        }
        mouse_area(layers)
            .on_move(|_| Message::SurfaceMoved)
            .on_press(Message::Backdrop)
            .into()
    }

    /// The glass card: layered shadow, top light line, icon row.
    fn card(&self, g: &Geometry) -> Element<'_, Message> {
        let icon_size = f32::from(self.config.dock.icon_size);
        let cell_h = self.cell_width();
        let mut cells = row![].spacing(SPACING).align_y(Alignment::Start);
        let items = self.items();
        let split_at = self.has_split(&items).then_some(self.pinned.len());

        for (pos, item) in items.into_iter().enumerate() {
            if split_at == Some(pos) {
                cells = cells.push(separator(icon_size, cell_h));
            }
            let a = self.anims.get(&item.key).copied().unwrap_or_default();
            let icon = self
                .icons
                .get(&item.key)
                .map(|h| h.view(icon_size))
                .unwrap_or_else(|| {
                    icons::symbolic(symbolic::APP_FALLBACK, icon_size, palette::TEXT_MUTED)
                });
            let lifted = anim::transform(
                button(icon)
                    .padding(CELL_PADDING)
                    .style(theme::dock_cell(a.hover.value(), a.flash()))
                    .on_press(Message::Pressed(item.key.clone())),
            )
            .scale(a.scale())
            .translate(0.0, a.lift());
            let cell = column![
                mouse_area(lifted)
                    .on_enter(Message::Hover(item.key.clone(), true))
                    .on_exit(Message::Hover(item.key.clone(), false))
                    .on_right_press(Message::ContextMenu(item.key.clone())),
                indicator(&a),
            ]
            .spacing(INDICATOR_GAP)
            .align_x(Alignment::Center);
            cells = cells.push(cell);
        }

        // "All apps" in its own glass capsule; same footprint as a cell.
        let glow = self.apps_anim.hover.value();
        let apps = anim::transform(
            mouse_area(
                button(icons::symbolic(
                    symbolic::APPS,
                    icon_size * 0.6,
                    theme::dock_launcher_glyph(glow),
                ))
                .padding(f32::from(CELL_PADDING) + icon_size * 0.2)
                .style(theme::dock_launcher(glow))
                .on_press(Message::OpenLauncher),
            )
            .on_enter(Message::AppsHover(true))
            .on_exit(Message::AppsHover(false)),
        )
        .scale(self.apps_anim.scale())
        .translate(0.0, self.apps_anim.lift());

        cells = cells.push(separator(icon_size, cell_h));
        cells = cells.push(apps);

        // Inner light line along the top edge, under the icons.
        let radius = metrics::RADIUS_LARGE + 4.0;
        let top_light = container(
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
                .style(theme::dock_top_light),
        )
        .width(Length::Fill)
        .padding(Padding::ZERO.top(1.0).left(radius).right(radius));

        let content = stack![container(cells).padding(CARD_PADDING)].push_under(top_light);
        let card = container(content)
            .width(Length::Fixed(g.card_w))
            .height(Length::Fixed(g.card_h))
            .style(theme::dock_card);
        // The whole card tracks the pointer so the wave keeps rolling over
        // gaps and dividers; it only settles once the pointer leaves.
        let card = mouse_area(card)
            .on_move(Message::CursorMoved)
            .on_exit(Message::CursorLeft);
        container(card).style(theme::dock_depth).into()
    }

    /// Floating name bubble centred over `tip_x`.
    fn tooltip(&self, g: &Geometry) -> Option<Element<'_, Message>> {
        let o = self.tip_opacity.value().clamp(0.0, 1.0);
        if o < 0.01 {
            return None;
        }
        let bubble = container(
            text(self.tip_label.as_str())
                .size(13)
                .font(SEMIBOLD)
                .color(theme::dock_tooltip_text(o))
                .wrapping(iced::widget::text::Wrapping::None),
        )
        .padding([0, 12])
        .height(Length::Fixed(TIP_HEIGHT))
        .center_y(Length::Fixed(TIP_HEIGHT))
        .style(theme::dock_tooltip(o));

        // Centre the bubble on `c` without knowing its width: centre it in
        // a band of width 2·c (left half) or 2·(W − c) (right half).
        let c = self.tip_x.value().clamp(EDGE, g.width - EDGE);
        let (left, right) = if c > g.width / 2.0 {
            (2.0 * c - g.width, 0.0)
        } else {
            (0.0, g.width - 2.0 * c)
        };
        let band = container(bubble)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .padding(Padding::ZERO.left(left).right(right));
        let above_bottom = g.height - g.card_top() + TIP_GAP;
        let rise = anim::lerp(TIP_RISE, 0.0, o);
        Some(
            column![
                Space::new().height(Length::Fill),
                anim::transform(band).translate(0.0, rise),
                Space::new().height(Length::Fixed(above_bottom)),
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        )
    }

    /// Right-click menu above its icon.
    fn menu_layer(&self, g: &Geometry) -> Option<Element<'_, Message>> {
        let menu = self.menu.as_ref()?;
        let o = menu.anim.value().clamp(0.0, 1.0);
        let mut rows = column![];
        for &action in &menu.actions {
            let label = container(text(action.label(menu.windows)).size(13))
                .height(Length::Fill)
                .center_y(Length::Fill);
            let mut entry = button(label)
                .width(Length::Fill)
                .height(Length::Fixed(MENU_ROW))
                .padding([0, 10])
                .style(theme::dock_menu_item(action == MenuAction::Close, o));
            if !menu.closing {
                entry = entry.on_press(Message::Menu(action));
            }
            rows = rows.push(entry);
        }
        let panel = container(rows)
            .padding(MENU_PADDING)
            .width(Length::Fixed(MENU_WIDTH))
            .height(Length::Fixed(menu_height(menu.actions.len())))
            .style(theme::dock_menu(o));
        let panel = anim::transform(panel)
            .scale(anim::lerp(0.96, 1.0, o))
            .translate(0.0, anim::lerp(8.0, 0.0, o));

        let x = (menu.center - MENU_WIDTH / 2.0).clamp(EDGE, g.width - MENU_WIDTH - EDGE);
        let above_bottom = g.height - g.card_top() + MENU_GAP;
        Some(
            column![
                Space::new().height(Length::Fill),
                row![Space::new().width(Length::Fixed(x)), panel],
                Space::new().height(Length::Fixed(above_bottom)),
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into(),
        )
    }
}

/// 1 px vertical divider, centred on the icon row.
fn separator<'a>(icon_size: f32, cell_h: f32) -> Element<'a, Message> {
    container(
        container(
            Space::new()
                .width(Length::Fixed(1.0))
                .height(Length::Fixed(icon_size * 0.8)),
        )
        .style(theme::divider),
    )
    .height(Length::Fixed(cell_h))
    .center_y(Length::Fixed(cell_h))
    .into()
}

/// Running indicator: nothing (not running), a dim 6 px bar (running in
/// the background) or a glowing 14 px accent light line (focused).
fn indicator<'a>(a: &CellAnim) -> Element<'a, Message> {
    let w = a.width.value();
    if w < 0.5 {
        return Space::new().height(Length::Fixed(INDICATOR_HEIGHT)).into();
    }
    container(
        Space::new()
            .width(Length::Fixed(w))
            .height(Length::Fixed(INDICATOR_HEIGHT)),
    )
    .style(theme::dock_indicator(a.focus.value()))
    .into()
}
