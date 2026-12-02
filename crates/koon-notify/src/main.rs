//! koon-notify: the Kōon notification centre.
//!
//! Owns `org.freedesktop.Notifications` on the session bus, so every
//! `notify-send`, browser, Steam… notification lands here. New notifications
//! pop up as toasts in the top-right corner (below the panel, on the
//! `Overlay` layer, at most `[notify].max_visible` at once) and are kept in a
//! history drawer that the panel's bell opens. With Do Not Disturb on, only
//! critical notifications pop up; the rest go straight to history.
//!
//! Runs as an iced_layershell daemon: no surface exists while there is
//! nothing to show; the toast stack and the drawer are created on demand.

mod notification;
mod server;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text};
use iced::window::Id;
use iced::{Alignment, Element, Event, Length, Subscription, Task, event};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::config::{Config, NotifyConfig};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::widgets::{self, SEMIBOLD, truncate};

use notification::{Notification, Picture, Urgency};
use server::{CloseReason, ServerEvent};

/// UI strings.
mod strings {
    pub const TITLE: &str = "Notifications";
    pub const EMPTY: &str = "No notifications";
    pub const CLEAR_ALL: &str = "Clear All";
    pub const DND: &str = "Do Not Disturb";
}

const TOAST_HEIGHT: f32 = 96.0;
const TOAST_ACTIONS_HEIGHT: f32 = 36.0;
const TOAST_SPACING: f32 = 8.0;
const ICON: f32 = 36.0;

fn main() -> Result<(), iced_layershell::Error> {
    koon_core::init_logging();
    iced_layershell::disable_clipboard();

    daemon(App::new, "koon-notify", App::update, App::view)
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
        .run()
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    Server(ServerEvent),
    Tick,
    /// User closed a toast or history entry.
    Dismiss(u32),
    /// User clicked an action (`default` for the card itself).
    Invoke(u32, String),
    ToggleDrawer,
    ClearAll,
    SetDnd(bool),
    Escape(Id),
    WindowClosed(Id),
    Emitted(Result<(), String>),
}

struct App {
    config: NotifyConfig,
    conn: Option<zbus::Connection>,
    /// Newest first.
    history: Vec<Notification>,
    /// Ids currently shown as popups, newest first.
    toasts: Vec<u32>,
    dnd: bool,
    toast_surface: Option<Id>,
    toast_size: (u32, u32),
    drawer: Option<Id>,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let config = Config::load().notify;
        let dnd = config.do_not_disturb;
        server::DND.store(dnd, Ordering::Relaxed);
        let app = App {
            config,
            conn: None,
            history: Vec::new(),
            toasts: Vec::new(),
            dnd,
            toast_surface: None,
            toast_size: (0, 0),
            drawer: None,
        };
        (app, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(server::stream).map(Message::Server),
            iced::window::close_events().map(Message::WindowClosed),
            event::listen_with(|event, _status, id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape(id)),
                _ => None,
            }),
        ];
        if !self.toasts.is_empty() {
            subs.push(iced::time::every(Duration::from_millis(100)).map(|_| Message::Tick));
        }
        Subscription::batch(subs)
    }

    fn find(&self, id: u32) -> Option<&Notification> {
        self.history.iter().find(|n| n.id == id)
    }

    fn timeout_of(&self, n: &Notification) -> Option<Duration> {
        n.timeout.map(|t| {
            if t.is_zero() {
                Duration::from_millis(u64::from(self.config.default_timeout_ms.max(1000)))
            } else {
                t
            }
        })
    }

    fn sync_count(&self) {
        server::COUNT.store(self.history.len() as u32, Ordering::Relaxed);
    }

    fn emit(&self, fut: impl FnOnce(zbus::Connection) -> Task<Message>) -> Task<Message> {
        match &self.conn {
            Some(conn) => fut(conn.clone()),
            None => Task::none(),
        }
    }

    fn emit_closed(&self, id: u32, reason: CloseReason) -> Task<Message> {
        self.emit(|conn| Task::perform(server::emit_closed(conn, id, reason), Message::Emitted))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Server(event) => self.on_server(event),
            Message::Tick => {
                let now = Instant::now();
                let mut expired = Vec::new();
                for &id in &self.toasts {
                    if let Some(n) = self.find(id)
                        && let Some(t) = self.timeout_of(n)
                        && now.duration_since(n.shown_at) >= t
                    {
                        expired.push(id);
                    }
                }
                if expired.is_empty() {
                    return Task::none();
                }
                self.toasts.retain(|id| !expired.contains(id));
                // Transient notifications vanish entirely once their popup ends.
                self.history
                    .retain(|n| !(n.transient && expired.contains(&n.id)));
                self.sync_count();
                let mut tasks: Vec<Task<Message>> = expired
                    .into_iter()
                    .map(|id| self.emit_closed(id, CloseReason::Expired))
                    .collect();
                tasks.push(self.sync_toast_surface());
                Task::batch(tasks)
            }
            Message::Dismiss(id) => {
                self.remove(id);
                Task::batch([
                    self.emit_closed(id, CloseReason::Dismissed),
                    self.sync_toast_surface(),
                ])
            }
            Message::Invoke(id, key) => {
                self.remove(id);
                let action = self.emit(|conn| {
                    Task::perform(server::emit_action(conn, id, key), Message::Emitted)
                });
                Task::batch([
                    action,
                    self.emit_closed(id, CloseReason::Dismissed),
                    self.sync_toast_surface(),
                ])
            }
            Message::ToggleDrawer => self.toggle_drawer(),
            Message::ClearAll => {
                let ids: Vec<u32> = self.history.iter().map(|n| n.id).collect();
                self.history.clear();
                self.toasts.clear();
                self.sync_count();
                let mut tasks: Vec<Task<Message>> = ids
                    .into_iter()
                    .map(|id| self.emit_closed(id, CloseReason::Dismissed))
                    .collect();
                tasks.push(self.sync_toast_surface());
                Task::batch(tasks)
            }
            Message::SetDnd(enabled) => {
                self.dnd = enabled;
                server::DND.store(enabled, Ordering::Relaxed);
                if enabled {
                    self.toasts.retain(|id| {
                        self.history
                            .iter()
                            .any(|n| n.id == *id && n.urgency == Urgency::Critical)
                    });
                }
                self.sync_toast_surface()
            }
            Message::Escape(id) if Some(id) == self.drawer => self.close_drawer(),
            Message::Escape(_) => Task::none(),
            Message::WindowClosed(id) => {
                if Some(id) == self.drawer {
                    self.drawer = None;
                }
                if Some(id) == self.toast_surface {
                    self.toast_surface = None;
                }
                Task::none()
            }
            Message::Emitted(result) => {
                if let Err(err) = result {
                    log::debug!("signal emission failed: {err}");
                }
                Task::none()
            }
            _ => Task::none(),
        }
    }

    fn on_server(&mut self, event: ServerEvent) -> Task<Message> {
        match event {
            ServerEvent::Ready(conn) => {
                log::info!("serving org.freedesktop.Notifications");
                self.conn = Some(conn);
                Task::none()
            }
            ServerEvent::Failed(err) => {
                log::error!(
                    "cannot own org.freedesktop.Notifications ({err}); \
                     is another notification daemon (mako, dunst…) running?"
                );
                // Exit cleanly so the session supervisor doesn't restart us.
                iced::exit()
            }
            ServerEvent::Notify(n) => {
                let mut n = *n;
                n.shown_at = Instant::now();
                let id = n.id;
                let popup = !self.dnd || n.urgency == Urgency::Critical;
                // `replaces_id`: update in place.
                self.history.retain(|old| old.id != id);
                self.toasts.retain(|t| *t != id);
                self.history.insert(0, n);
                self.history.truncate(self.config.history_limit.max(1));
                if popup && self.drawer.is_none() {
                    self.toasts.insert(0, id);
                    self.toasts.truncate(self.config.max_visible.max(1));
                }
                self.sync_count();
                self.sync_toast_surface()
            }
            ServerEvent::Close(id) => {
                let known = self.find(id).is_some();
                self.remove(id);
                if !known {
                    return Task::none();
                }
                Task::batch([
                    self.emit_closed(id, CloseReason::Requested),
                    self.sync_toast_surface(),
                ])
            }
            ServerEvent::ToggleDrawer => self.toggle_drawer(),
            ServerEvent::ClearAll => self.update(Message::ClearAll),
            ServerEvent::SetDnd(enabled) => self.update(Message::SetDnd(enabled)),
        }
    }

    fn remove(&mut self, id: u32) {
        self.history.retain(|n| n.id != id);
        self.toasts.retain(|t| *t != id);
        self.sync_count();
    }

    fn toast_card_height(&self, id: u32) -> f32 {
        match self.find(id) {
            Some(n) if n.buttons().next().is_some() => TOAST_HEIGHT + TOAST_ACTIONS_HEIGHT,
            _ => TOAST_HEIGHT,
        }
    }

    fn wanted_toast_size(&self) -> (u32, u32) {
        let cards: f32 = self
            .toasts
            .iter()
            .map(|id| self.toast_card_height(*id))
            .sum();
        let gaps = TOAST_SPACING * self.toasts.len().saturating_sub(1) as f32;
        (metrics::POPOVER_WIDTH, (cards + gaps).ceil() as u32)
    }

    /// Create, resize or remove the toast surface to match `self.toasts`.
    fn sync_toast_surface(&mut self) -> Task<Message> {
        if self.toasts.is_empty() {
            return match self.toast_surface.take() {
                Some(id) => Task::done(Message::RemoveWindow(id)),
                None => Task::none(),
            };
        }
        let size = self.wanted_toast_size();
        match self.toast_surface {
            Some(id) if size != self.toast_size => {
                self.toast_size = size;
                Task::done(Message::SizeChange { id, size })
            }
            Some(_) => Task::none(),
            None => {
                let id = Id::unique();
                self.toast_surface = Some(id);
                self.toast_size = size;
                Task::done(Message::NewLayerShell {
                    settings: NewLayerShellSettings {
                        size: Some(size),
                        layer: Layer::Overlay,
                        anchor: Anchor::Top | Anchor::Right,
                        exclusive_zone: None,
                        margin: Some((metrics::POPOVER_MARGIN, metrics::POPOVER_MARGIN, 0, 0)),
                        keyboard_interactivity: KeyboardInteractivity::None,
                        namespace: Some("koon-notify".into()),
                        ..Default::default()
                    },
                    id,
                })
            }
        }
    }

    fn toggle_drawer(&mut self) -> Task<Message> {
        if self.drawer.is_some() {
            return self.close_drawer();
        }
        let id = Id::unique();
        self.drawer = Some(id);
        // The drawer shows everything; popups would only duplicate it.
        self.toasts.clear();
        Task::batch([
            self.sync_toast_surface(),
            Task::done(Message::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((metrics::POPOVER_WIDTH, 0)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Right | Anchor::Bottom,
                    exclusive_zone: None,
                    margin: Some((
                        metrics::POPOVER_MARGIN,
                        metrics::POPOVER_MARGIN,
                        metrics::POPOVER_MARGIN,
                        0,
                    )),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    namespace: Some("koon-notify-drawer".into()),
                    ..Default::default()
                },
                id,
            }),
        ])
    }

    fn close_drawer(&mut self) -> Task<Message> {
        match self.drawer.take() {
            Some(id) => Task::done(Message::RemoveWindow(id)),
            None => Task::none(),
        }
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Message> {
        if Some(id) == self.drawer {
            self.drawer_view()
        } else if Some(id) == self.toast_surface {
            self.toasts_view()
        } else {
            Space::new().into()
        }
    }

    fn toasts_view(&self) -> Element<'_, Message> {
        let mut stack = column![].spacing(TOAST_SPACING);
        for &id in &self.toasts {
            if let Some(n) = self.find(id) {
                stack = stack.push(self.toast(n));
            }
        }
        stack.width(Length::Fill).into()
    }

    fn toast<'a>(&'a self, n: &'a Notification) -> Element<'a, Message> {
        let progress = match self.timeout_of(n) {
            Some(t) => {
                let left = 1.0 - n.shown_at.elapsed().as_secs_f32() / t.as_secs_f32();
                widgets::progress(left, 3.0)
            }
            None => Space::new().height(Length::Fixed(3.0)).into(),
        };

        let mut content = column![self.card_body(n, 2), Space::new().height(Length::Fill)];
        if n.buttons().next().is_some() {
            content = content.push(self.action_row(n));
        }
        content = content.push(progress).spacing(6);

        let card = container(content)
            .padding([10, 12])
            .width(Length::Fill)
            .height(Length::Fixed(self.toast_card_height(n.id)))
            .clip(true)
            .style(theme::toast(n.urgency == Urgency::Critical));

        let click = if n.has_default_action() {
            Message::Invoke(n.id, "default".into())
        } else {
            Message::Dismiss(n.id)
        };
        mouse_area(card).on_press(click).into()
    }

    /// Icon, app name, summary and body (up to `body_lines` lines).
    fn card_body<'a>(&self, n: &'a Notification, body_lines: usize) -> Element<'a, Message> {
        let picture: Element<'_, Message> = match &n.picture {
            Picture::Icon(handle) => handle.view(ICON),
            Picture::Image(handle) => iced::widget::image(handle.clone())
                .width(Length::Fixed(ICON))
                .height(Length::Fixed(ICON))
                .content_fit(iced::ContentFit::Cover)
                .border_radius(8.0)
                .into(),
            Picture::None => container(icons::symbolic(symbolic::BELL, 18.0, palette::ACCENT))
                .center(Length::Fixed(ICON))
                .style(theme::section)
                .into(),
        };

        let header = row![
            text(if n.app_name.is_empty() {
                "Notification".to_string()
            } else {
                truncate(&n.app_name, 32)
            })
            .size(11)
            .color(palette::TEXT_MUTED),
            Space::new().width(Length::Fill),
            text(n.received.format("%H:%M").to_string())
                .size(11)
                .color(palette::TEXT_DIM),
            button(icons::symbolic(symbolic::CLOSE, 11.0, palette::TEXT_MUTED))
                .padding(3)
                .style(theme::ghost_button)
                .on_press(Message::Dismiss(n.id)),
        ]
        .spacing(6)
        .align_y(Alignment::Center);

        let body_max = 64 * body_lines;
        let mut texts = column![header].spacing(1);
        if !n.summary.is_empty() {
            texts = texts.push(
                text(truncate(&n.summary, 48))
                    .size(13)
                    .font(SEMIBOLD)
                    .wrapping(text::Wrapping::None),
            );
        }
        if !n.body.is_empty() {
            texts = texts.push(
                text(truncate(&n.body.replace('\n', " "), body_max))
                    .size(12)
                    .color(palette::TEXT_MUTED),
            );
        }

        row![picture, texts.width(Length::Fill)]
            .spacing(10)
            .align_y(Alignment::Start)
            .into()
    }

    fn action_row<'a>(&self, n: &'a Notification) -> Element<'a, Message> {
        let mut actions = row![].spacing(6);
        for (key, label) in n.buttons() {
            actions = actions.push(
                button(container(text(truncate(label, 18)).size(12)).center_x(Length::Fill))
                    .width(Length::Fill)
                    .padding([5, 8])
                    .style(theme::tile(false))
                    .on_press(Message::Invoke(n.id, key.clone())),
            );
        }
        actions.into()
    }

    fn drawer_view(&self) -> Element<'_, Message> {
        let header = row![
            text(strings::TITLE).size(16).font(SEMIBOLD),
            text(format!("{}", self.history.len()))
                .size(12)
                .color(palette::TEXT_DIM),
            Space::new().width(Length::Fill),
            button(
                row![
                    icons::symbolic(symbolic::TRASH, 13.0, palette::TEXT_MUTED),
                    text(strings::CLEAR_ALL).size(12)
                ]
                .spacing(6)
                .align_y(Alignment::Center)
            )
            .padding([5, 10])
            .style(theme::ghost_button)
            .on_press_maybe((!self.history.is_empty()).then_some(Message::ClearAll)),
            button(icons::symbolic(symbolic::CLOSE, 13.0, palette::TEXT_MUTED))
                .padding(6)
                .style(theme::ghost_button)
                .on_press(Message::ToggleDrawer),
        ]
        .spacing(8)
        .align_y(Alignment::Center);

        let dnd = widgets::section(
            row![
                icons::symbolic(
                    symbolic::MOON,
                    16.0,
                    if self.dnd {
                        palette::ACCENT
                    } else {
                        palette::TEXT_MUTED
                    }
                ),
                widgets::switch_row(strings::DND, self.dnd, Message::SetDnd),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill);

        let list: Element<'_, Message> = if self.history.is_empty() {
            container(
                column![
                    icons::symbolic(symbolic::BELL, 32.0, palette::TEXT_DIM),
                    text(strings::EMPTY).color(palette::TEXT_DIM),
                ]
                .spacing(10)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into()
        } else {
            let mut items = column![].spacing(8);
            for n in &self.history {
                let mut card = column![self.card_body(n, 4)].spacing(8);
                if n.buttons().next().is_some() {
                    card = card.push(self.action_row(n));
                }
                let card = container(card)
                    .padding([10, 12])
                    .width(Length::Fill)
                    .style(theme::section);
                items = items.push(if n.has_default_action() {
                    Element::from(
                        mouse_area(card).on_press(Message::Invoke(n.id, "default".into())),
                    )
                } else {
                    card.into()
                });
            }
            scrollable(items)
                .height(Length::Fill)
                .style(theme::thin_scrollable)
                .into()
        };

        widgets::glass_card(column![header, dnd, list].spacing(12).padding(16))
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
    }
}
