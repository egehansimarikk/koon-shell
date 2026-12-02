//! koon-launcher: keyboard-driven application launcher on the overlay layer.
//!
//! Type to filter installed applications, ↑/↓ (or Tab / Shift+Tab) to move,
//! Enter to launch, Escape to close. Running `koon-launcher` while it is
//! already open closes it, so a single keybinding toggles it.

use std::collections::HashMap;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{button, column, container, row, scrollable, text, text_input};
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_layershell::application;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::config::Config;
use koon_core::desktop::{self, DesktopEntry};
use koon_core::icons::{self, IconHandle, symbolic};
use koon_core::ipc;
use koon_core::theme::{self, palette};

const IPC_NAME: &str = "launcher";
const ROW_HEIGHT: f32 = 52.0;
const ROW_SPACING: f32 = 2.0;
const ICON_SIZE: u16 = 32;

fn search_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-launcher-search")
}

fn list_id() -> iced::widget::Id {
    iced::widget::Id::new("koon-launcher-list")
}

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();

    // Toggle: if an instance is running, ask it to close and exit.
    if ipc::send(IPC_NAME, "toggle").is_ok() {
        return Ok(());
    }
    if let Err(err) = ipc::serve(IPC_NAME, |msg| {
        if msg == "toggle" || msg == "close" {
            ipc::cleanup(IPC_NAME);
            std::process::exit(0);
        }
    }) {
        log::warn!("launcher IPC unavailable: {err}");
    }

    let config = Config::load();
    let size = (config.launcher.width, config.launcher.height);

    let result = application(
        Launcher::new,
        || "koon-launcher".to_string(),
        Launcher::update,
        Launcher::view,
    )
    .theme(|_: &Launcher| theme::theme())
    .style(theme::transparent_surface)
    .subscription(Launcher::subscription)
    .settings(Settings {
        layer_settings: LayerShellSettings {
            // No anchor + fixed size = centred on the output.
            anchor: Anchor::empty(),
            layer: Layer::Overlay,
            exclusive_zone: 0,
            size: Some(size),
            keyboard_interactivity: KeyboardInteractivity::Exclusive,
            start_mode: StartMode::Active,
            ..Default::default()
        },
        antialiasing: true,
        ..Default::default()
    })
    .run();
    ipc::cleanup(IPC_NAME);
    result
}

#[to_layer_message]
#[derive(Debug, Clone)]
enum Message {
    Query(String),
    Move(isize),
    Activate,
    Launch(usize),
    Close,
}

struct Launcher {
    config: Config,
    entries: Vec<DesktopEntry>,
    query: String,
    /// Indices into `entries`, best match first.
    results: Vec<usize>,
    /// Position within `results`.
    selected: usize,
    icons: HashMap<usize, IconHandle>,
}

impl Launcher {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load();
        let entries = desktop::load_all();
        let mut launcher = Launcher {
            config,
            entries,
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            icons: HashMap::new(),
        };
        launcher.filter();
        (launcher, iced::widget::operation::focus(search_id()))
    }

    fn subscription(&self) -> Subscription<Message> {
        // Listen regardless of capture status: the focused text input
        // swallows some keys we still want (Escape, arrows).
        event::listen_with(|event, _status, _window| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                match key.as_ref() {
                    Key::Named(Named::Escape) => Some(Message::Close),
                    Key::Named(Named::Enter) => Some(Message::Activate),
                    Key::Named(Named::ArrowDown) => Some(Message::Move(1)),
                    Key::Named(Named::ArrowUp) => Some(Message::Move(-1)),
                    Key::Named(Named::PageDown) => Some(Message::Move(6)),
                    Key::Named(Named::PageUp) => Some(Message::Move(-6)),
                    Key::Named(Named::Tab) if modifiers.shift() => Some(Message::Move(-1)),
                    Key::Named(Named::Tab) => Some(Message::Move(1)),
                    _ => None,
                }
            }
            _ => None,
        })
    }

    /// Recompute results for the current query and resolve icons lazily for
    /// the rows that will actually be shown.
    fn filter(&mut self) {
        let mut results = desktop::search(&self.entries, &self.query);
        results.truncate(self.config.launcher.max_results.max(1));
        for &idx in &results {
            self.icons.entry(idx).or_insert_with(|| {
                IconHandle::from_icon_name(self.entries[idx].icon.as_deref(), ICON_SIZE)
            });
        }
        self.results = results;
        self.selected = 0;
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Query(query) => {
                self.query = query;
                self.filter();
                self.scroll_to_selected()
            }
            Message::Move(delta) => {
                if self.results.is_empty() {
                    return Task::none();
                }
                let last = self.results.len() as isize - 1;
                self.selected = (self.selected as isize + delta).clamp(0, last) as usize;
                self.scroll_to_selected()
            }
            Message::Activate => match self.results.get(self.selected) {
                Some(&idx) => self.launch(idx),
                None => Task::none(),
            },
            Message::Launch(idx) => self.launch(idx),
            Message::Close => close(),
            _ => Task::none(),
        }
    }

    fn launch(&self, idx: usize) -> Task<Message> {
        let entry = &self.entries[idx];
        if let Err(err) = koon_core::launch::launch_entry(entry, &self.config.terminal) {
            log::error!("failed to launch {}: {err}", entry.id);
        }
        close()
    }

    fn scroll_to_selected(&self) -> Task<Message> {
        let visible = self.config.launcher.height as f32 - 90.0;
        let y = (self.selected as f32 * (ROW_HEIGHT + ROW_SPACING) - visible / 2.0
            + ROW_HEIGHT / 2.0)
            .max(0.0);
        iced::widget::operation::scroll_to(list_id(), scrollable::AbsoluteOffset { x: 0.0, y })
    }

    fn view(&self) -> Element<'_, Message> {
        let search = row![
            icons::symbolic(symbolic::SEARCH, 18.0, palette::TEXT_MUTED),
            text_input("Search applications…", &self.query)
                .id(search_id())
                .on_input(Message::Query)
                .padding([10, 12])
                .size(17)
                .style(theme::search_input),
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let body: Element<'_, Message> = if self.results.is_empty() {
            container(text("No matching applications").color(palette::TEXT_DIM))
                .center(Length::Fill)
                .into()
        } else {
            let mut list = column![].spacing(ROW_SPACING);
            for (pos, &idx) in self.results.iter().enumerate() {
                list = list.push(self.result_row(pos, idx));
            }
            scrollable(list.padding([0, 6]))
                .id(list_id())
                .height(Length::Fill)
                .style(theme::thin_scrollable)
                .into()
        };

        let hint = text("↑↓ select · Enter launch · Esc close")
            .size(11)
            .color(palette::TEXT_DIM);

        let card = column![search, body, container(hint).center_x(Length::Fill)]
            .spacing(12)
            .padding(16);

        container(card)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::glass_card)
            .into()
    }

    fn result_row(&self, pos: usize, idx: usize) -> Element<'_, Message> {
        let entry = &self.entries[idx];
        let icon = self
            .icons
            .get(&idx)
            .map(|h| h.view(f32::from(ICON_SIZE)))
            .unwrap_or_else(|| {
                icons::symbolic(
                    symbolic::APP_FALLBACK,
                    f32::from(ICON_SIZE),
                    palette::TEXT_MUTED,
                )
            });

        let subtitle = entry
            .generic_name
            .as_deref()
            .or(entry.comment.as_deref())
            .unwrap_or("");
        let labels = column![
            text(&entry.name).size(15),
            text(subtitle)
                .size(12)
                .color(palette::TEXT_MUTED)
                .wrapping(iced::widget::text::Wrapping::None),
        ]
        .spacing(2);

        button(row![icon, labels].spacing(12).align_y(Alignment::Center))
            .width(Length::Fill)
            .height(Length::Fixed(ROW_HEIGHT))
            .padding([6, 10])
            .style(theme::list_row(pos == self.selected))
            .on_press(Message::Launch(idx))
            .into()
    }
}

fn close() -> Task<Message> {
    ipc::cleanup(IPC_NAME);
    iced::exit()
}
