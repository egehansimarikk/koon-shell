//! koon-dock: floating, centred application dock on the bottom edge.
//!
//! Shows pinned apps (from `shell.toml`) followed by running apps that are
//! not pinned, plus an "all apps" button that opens `koon-launcher`.
//! Clicking an app focuses its window (cycling through several, minimising
//! a lone focused one) or launches it when it is not running.

use std::collections::HashMap;
use std::sync::Arc;

use iced::widget::{Space, button, column, container, row};
use iced::{Alignment, Background, Element, Length, Shadow, Subscription, Task};
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::toplevel::{self, Toplevel, ToplevelControl, ToplevelEvent};

/// Padding inside each icon button.
const CELL_PADDING: u16 = 8;
/// Gap between cells.
const SPACING: u32 = 6;
/// Padding inside the glass card.
const CARD_PADDING: u16 = 10;
/// Height reserved below icons for the running indicator.
const INDICATOR_HEIGHT: u16 = 4;
const INDICATOR_GAP: u32 = 3;

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    let config = Config::load();
    let entries = Arc::new(desktop::load_all());
    let initial = Dock::new(config.clone(), entries.clone());
    let size = initial.surface_size();
    let exclusive_zone = if config.dock.exclusive {
        size.1 as i32
    } else {
        0
    };

    application(
        move || Dock::new(config.clone(), entries.clone()),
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
            margin: (0, 0, metrics::DOCK_MARGIN, 0),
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

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Toplevel(ToplevelEvent),
    Pressed(AppKey),
    OpenLauncher,
}

struct Dock {
    config: Config,
    entries: Arc<Vec<DesktopEntry>>,
    pinned: Vec<usize>,
    windows: Arc<Vec<Toplevel>>,
    control: Option<ToplevelControl>,
    icons: HashMap<AppKey, IconHandle>,
    size: (u32, u32),
}

impl Dock {
    fn new(config: Config, entries: Arc<Vec<DesktopEntry>>) -> Self {
        let pinned = config
            .dock
            .pinned
            .iter()
            .filter_map(|id| entries.iter().position(|e| &e.id == id))
            .fold(Vec::new(), |mut acc, idx| {
                if !acc.contains(&idx) {
                    acc.push(idx);
                }
                acc
            });
        if pinned.is_empty() {
            log::info!("no pinned apps installed; edit [dock].pinned in shell.toml");
        }
        let mut dock = Dock {
            config,
            entries,
            pinned,
            windows: Arc::default(),
            control: None,
            icons: HashMap::new(),
            size: (0, 0),
        };
        dock.refresh_icons();
        dock.size = dock.surface_size();
        dock
    }

    fn subscription(&self) -> Subscription<Message> {
        Subscription::run(toplevel::stream).map(Message::Toplevel)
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

    /// Layer-surface size needed to fit every slot.
    fn surface_size(&self) -> (u32, u32) {
        let icon = u32::from(self.config.dock.icon_size);
        let cell_w = icon + 2 * u32::from(CELL_PADDING);
        let cells = self.items().len() as u32 + 1; // + launcher button
        let spacing = SPACING;
        // separator: 1px rule plus one extra gap
        let width = 2 * u32::from(CARD_PADDING) + cells * cell_w + cells * spacing + 1;
        let height =
            2 * u32::from(CARD_PADDING) + cell_w + INDICATOR_GAP + u32::from(INDICATOR_HEIGHT);
        (width + 2, height + 2) // +2: card border
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Toplevel(ToplevelEvent::Ready(control)) => {
                self.control = Some(control);
                Task::none()
            }
            Message::Toplevel(ToplevelEvent::Changed(windows)) => {
                self.windows = windows;
                self.refresh_icons();
                self.resize()
            }
            Message::Toplevel(ToplevelEvent::Unavailable(reason)) => {
                log::warn!("running-app indicators disabled: {reason}");
                Task::none()
            }
            Message::Pressed(key) => {
                self.activate_or_launch(&key);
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

    fn resize(&mut self) -> Task<Message> {
        let size = self.surface_size();
        if size == self.size {
            return Task::none();
        }
        self.size = size;
        let mut tasks = vec![Task::done(Message::SizeChange(size))];
        if self.config.dock.exclusive {
            tasks.push(Task::done(Message::ExclusiveZoneChange(size.1 as i32)));
        }
        Task::batch(tasks)
    }

    fn activate_or_launch(&self, key: &AppKey) {
        let windows: Vec<Toplevel> = self
            .windows
            .iter()
            .filter(|w| &self.key_for_window(w) == key)
            .cloned()
            .collect();

        if let (Some(control), false) = (&self.control, windows.is_empty()) {
            match windows.iter().position(|w| w.activated) {
                // A single focused window: minimise it (macOS/Windows behaviour).
                Some(_) if windows.len() == 1 => control.minimize(windows[0].id),
                // Several windows: cycle to the next one.
                Some(pos) => control.activate(windows[(pos + 1) % windows.len()].id),
                None => control.activate(windows[0].id),
            }
            return;
        }

        if let AppKey::Entry(idx) = key
            && let Err(err) =
                koon_core::launch::launch_entry(&self.entries[*idx], &self.config.terminal)
        {
            log::error!("failed to launch {}: {err}", self.entries[*idx].id);
        }
    }

    fn view(&self) -> Element<'_, Message> {
        let icon_size = f32::from(self.config.dock.icon_size);
        let mut cells = row![].spacing(SPACING).align_y(Alignment::Start);

        for item in self.items() {
            let icon = self
                .icons
                .get(&item.key)
                .map(|h| h.view(icon_size))
                .unwrap_or_else(|| {
                    icons::symbolic(symbolic::APP_FALLBACK, icon_size, palette::TEXT_MUTED)
                });
            let indicator = indicator(item.windows.len(), item.active());
            let cell = column![
                button(icon)
                    .padding(CELL_PADDING)
                    .style(theme::ghost_button)
                    .on_press(Message::Pressed(item.key.clone())),
                indicator,
            ]
            .spacing(INDICATOR_GAP)
            .align_x(Alignment::Center);
            cells = cells.push(cell);
        }

        let separator = container(
            Space::new()
                .width(Length::Fixed(1.0))
                .height(Length::Fixed(icon_size * 0.8)),
        )
        .style(|_| container::Style {
            background: Some(Background::Color(palette::BORDER_STRONG)),
            ..container::Style::default()
        });
        let apps_button = button(icons::symbolic(
            symbolic::APPS,
            icon_size * 0.6,
            palette::TEXT,
        ))
        .padding(f32::from(CELL_PADDING) + icon_size * 0.2)
        .style(theme::ghost_button)
        .on_press(Message::OpenLauncher);

        cells = cells.push(
            container(separator)
                .height(Length::Fixed(icon_size + 2.0 * f32::from(CELL_PADDING)))
                .center_y(Length::Fixed(icon_size + 2.0 * f32::from(CELL_PADDING))),
        );
        cells = cells.push(apps_button);

        let card = container(cells).padding(CARD_PADDING).style(|t| {
            let mut style = theme::glass_card(t);
            style.shadow = Shadow::default(); // no room for it on a tight surface
            style
        });

        container(card).center(Length::Fill).into()
    }
}

/// Running indicator: an accent pill for the focused app, one dot per
/// window (max 3) otherwise, and an empty spacer when not running.
fn indicator<'a>(count: usize, active: bool) -> Element<'a, Message> {
    let h = f32::from(INDICATOR_HEIGHT);
    let dot = |w: f32, color| {
        container(
            Space::new()
                .width(Length::Fixed(w))
                .height(Length::Fixed(h)),
        )
        .style(move |_| container::Style {
            background: Some(Background::Color(color)),
            border: iced::Border {
                radius: (h / 2.0).into(),
                ..iced::Border::default()
            },
            ..container::Style::default()
        })
    };
    if count == 0 {
        return Space::new().height(Length::Fixed(h)).into();
    }
    if active {
        return dot(16.0, palette::ACCENT).into();
    }
    let mut dots = row![].spacing(3);
    for _ in 0..count.min(3) {
        dots = dots.push(dot(h, palette::TEXT_MUTED));
    }
    dots.into()
}
