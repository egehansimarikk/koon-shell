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
//!
//! Toasts slide in from the right while fading in, slide out when they are
//! dismissed or expire, and the cards below close the gap; all of it is
//! draw-time movement, the layout stays put. Each toast that expires has one
//! timer, so a popup that just sits there costs nothing. The
//! drawer springs open out of the top-right corner and plays the reverse
//! before its surface goes ([`anim::Popover`], like the panel's popovers).
//! The frame subscription only runs while something is moving.

mod notification;
mod server;

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use koon_core::anim::{self, Popover, Tween, spring};

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{
    Space, button, column, container, mouse_area, opaque, row, scrollable, stack, text,
};
use iced::window::Id;
use iced::{Alignment, Element, Event, Font, Length, Subscription, Task, event};
use iced_layershell::build_pattern::daemon;
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use iced_layershell::settings::{LayerShellSettings, Settings, StartMode};
use iced_layershell::to_layer_message;
use koon_core::config::{Config, NotifyConfig, NotifyPosition};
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
    pub const UNNAMED: &str = "Notification";
}

const TOAST_SPACING: f32 = metrics::SPACE_2;
const PAD: f32 = metrics::SPACE_3;
const ICON: f32 = 36.0;
/// Gap between the picture and the texts.
const ICON_GAP: f32 = metrics::SPACE_3;
const TEXT_GAP: f32 = 2.0;
/// Action buttons and the gap above them.
const ACTION_H: f32 = 32.0;
const ACTION_GAP: f32 = metrics::SPACE_2;
/// Close button, laid over the corner of a card.
const CLOSE: f32 = metrics::TARGET_PANEL;
const CLOSE_INSET: f32 = metrics::SPACE_1;
/// How far (px) a toast travels while sliding in or out.
const SLIDE: f32 = 48.0;
const TOAST_LINES: usize = 2;
const DRAWER_LINES: usize = 4;
/// Width left for the texts of a card.
const TOAST_TEXT: f32 = metrics::TOAST_WIDTH as f32 - PAD * 2.0 - ICON - ICON_GAP;
const DRAWER_TEXT: f32 =
    metrics::POPOVER_WIDTH as f32 - metrics::SPACE_4 * 2.0 - PAD * 2.0 - ICON - ICON_GAP;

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
            default_text_size: metrics::FONT_MD.into(),
            antialiasing: true,
            ..Default::default()
        })
        .run()
}

#[to_layer_message(multi)]
#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Server(ServerEvent),
    /// A toast's time may be up.
    Expire,
    Frame(Instant),
    /// User closed a toast or history entry.
    Dismiss(u32),
    /// User clicked an action (`default` for the card itself).
    Invoke(u32, String),
    ToggleDrawer,
    CloseDrawer,
    ClearAll,
    SetDnd(bool),
    Escape(Id),
    WindowClosed(Id),
    Emitted(Result<(), String>),
    Saved(Result<(), String>),
    /// `org.koon.Shell.ReloadConfig` (koon-settings saved something).
    ReloadConfig,
    /// Light mode turned on or off ([`koon_core::perf`]).
    Light(bool),
}

/// The texts of a card, cut to what it has room for.
struct Texts {
    summary: String,
    body: String,
    body_lines: usize,
}

impl Texts {
    fn new(n: &Notification, width: f32, max_lines: usize) -> Self {
        // The close button reaches into the summary's line.
        let head = width - CLOSE + PAD - CLOSE_INSET;
        let (summary, _) = widgets::fit_lines(&n.summary, metrics::FONT_MD, SEMIBOLD, head, 1);
        let body = n.body.split_whitespace().collect::<Vec<_>>().join(" ");
        let (body, body_lines) =
            widgets::fit_lines(&body, metrics::FONT_SM, Font::DEFAULT, width, max_lines);
        Texts {
            summary,
            body,
            body_lines,
        }
    }

    fn height(&self) -> f32 {
        let mut h = widgets::line_height(metrics::FONT_XS);
        if !self.summary.is_empty() {
            h += TEXT_GAP + widgets::line_height(metrics::FONT_MD);
        }
        if self.body_lines > 0 {
            h += TEXT_GAP + self.body_lines as f32 * widgets::line_height(metrics::FONT_SM);
        }
        h
    }
}

/// A notification kept in the drawer.
struct Entry {
    n: Notification,
    texts: Texts,
}

/// A popup on screen: a snapshot of the notification plus its animation.
struct Toast {
    n: Notification,
    texts: Texts,
    /// 0 = off-screen (slid out, collapsed), 1 = fully shown.
    shown: Tween,
    leaving: bool,
}

impl Toast {
    fn new(n: Notification) -> Self {
        let mut shown = Tween::spring(0.0, spring::SMOOTH);
        shown.set(1.0);
        Toast {
            texts: Texts::new(&n, TOAST_TEXT, TOAST_LINES),
            n,
            shown,
            leaving: false,
        }
    }

    fn height(&self) -> f32 {
        let actions = if self.n.buttons().next().is_some() {
            ACTION_GAP + ACTION_H
        } else {
            0.0
        };
        PAD * 2.0 + self.texts.height().max(ICON) + actions
    }

    fn leave(&mut self) {
        if !self.leaving {
            self.leaving = true;
            self.shown.respring(spring::EXIT);
            self.shown.set(0.0);
        }
    }
}

struct App {
    config: NotifyConfig,
    conn: Option<zbus::Connection>,
    /// We own `org.freedesktop.Notifications` (else we are queued for it).
    owns_standard_name: bool,
    /// Newest first.
    history: Vec<Entry>,
    /// Popups, newest first; leaving ones stay until they have slid out.
    toasts: Vec<Toast>,
    dnd: bool,
    toast_surface: Option<Id>,
    toast_size: (u32, u32),
    /// The open drawer surface (`None` while it closes).
    drawer: Option<Id>,
    /// A drawer surface playing its closing animation.
    drawer_closing: Option<Id>,
    drawer_pop: Popover,
}

impl App {
    fn new() -> (Self, Task<Message>) {
        let full = Config::load();
        theme::apply(&full.appearance);
        koon_core::accent::init();
        let config = full.notify;
        // The last toggle wins over the configured default.
        let dnd = koon_core::state::load_dnd().unwrap_or(config.do_not_disturb);
        server::DND.store(dnd, Ordering::Relaxed);
        let app = App {
            config,
            conn: None,
            owns_standard_name: false,
            history: Vec::new(),
            toasts: Vec::new(),
            dnd,
            toast_surface: None,
            toast_size: (0, 0),
            drawer: None,
            drawer_closing: None,
            drawer_pop: Popover::new(),
        };
        (app, Task::none())
    }

    fn subscription(&self) -> Subscription<Message> {
        let mut subs = vec![
            Subscription::run(server::stream).map(Message::Server),
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
            Subscription::run(koon_core::dbus::shell::reload_stream)
                .map(|()| Message::ReloadConfig),
            Subscription::run(koon_core::perf::stream).map(Message::Light),
            iced::window::close_events().map(Message::WindowClosed),
            event::listen_with(|event, _status, id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed {
                    key: Key::Named(Named::Escape),
                    ..
                }) => Some(Message::Escape(id)),
                _ => None,
            }),
        ];
        subs.push(anim::frames(
            self.toasts.iter().any(|t| t.shown.is_animating()) || self.drawer_pop.is_animating(),
            Message::Frame,
        ));
        Subscription::batch(subs)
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

    /// Wake up when toast `n` runs out. A toast that was replaced or
    /// dismissed meanwhile is simply not due yet, or gone.
    fn expire_later(&self, n: &Notification) -> Task<Message> {
        match self.timeout_of(n) {
            Some(limit) => Task::perform(tokio::time::sleep(limit), |()| Message::Expire),
            None => Task::none(),
        }
    }

    /// Ids of toasts that are on screen and not leaving.
    fn visible(&self) -> impl Iterator<Item = &Toast> {
        self.toasts.iter().filter(|t| !t.leaving)
    }

    /// Start the slide-out of toast `id`.
    fn leave(&mut self, id: u32) {
        for t in self.toasts.iter_mut().filter(|t| t.n.id == id) {
            t.leave();
        }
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

    /// Handle `message`, then tell D-Bus clients if the history count
    /// changed.
    fn update(&mut self, message: Message) -> Task<Message> {
        let before = self.history.len();
        let task = self.handle(message);
        if self.history.len() == before {
            return task;
        }
        let count = self.emit(|conn| Task::perform(server::emit_count(conn), Message::Emitted));
        Task::batch([task, count])
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WallAccent(rgb) => {
                theme::set_wall_accent(rgb);
                Task::none()
            }
            Message::Server(event) => self.on_server(event),
            Message::Frame(now) => {
                for t in &mut self.toasts {
                    t.shown.tick(now);
                }
                self.drawer_pop.tick(now);
                let drawer_gone = match self.drawer_closing {
                    Some(id) if self.drawer_pop.is_closed() => {
                        self.drawer_closing = None;
                        Task::done(Message::RemoveWindow(id))
                    }
                    _ => Task::none(),
                };
                let before = self.toasts.len();
                // A leaving toast is dropped once it is out of sight.
                self.toasts.retain(|t| {
                    !(t.leaving && (!t.shown.is_animating() || t.shown.value() <= 0.01))
                });
                if self.toasts.len() == before {
                    return drawer_gone;
                }
                Task::batch([drawer_gone, self.sync_toast_surface()])
            }
            Message::Expire => {
                let now = Instant::now();
                let expired: Vec<u32> = self
                    .visible()
                    .filter(|t| {
                        self.timeout_of(&t.n)
                            .is_some_and(|limit| now.duration_since(t.n.shown_at) >= limit)
                    })
                    .map(|t| t.n.id)
                    .collect();
                if expired.is_empty() {
                    return Task::none();
                }
                for &id in &expired {
                    self.leave(id);
                }
                // Transient notifications vanish entirely once their popup ends.
                self.history
                    .retain(|e| !(e.n.transient && expired.contains(&e.n.id)));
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
            Message::CloseDrawer => self.close_drawer(),
            Message::ClearAll => {
                let ids: Vec<u32> = self.history.iter().map(|e| e.n.id).collect();
                self.history.clear();
                self.toasts.iter_mut().for_each(Toast::leave);
                self.sync_count();
                let mut tasks: Vec<Task<Message>> = ids
                    .into_iter()
                    .map(|id| self.emit_closed(id, CloseReason::Dismissed))
                    .collect();
                tasks.push(self.sync_toast_surface());
                Task::batch(tasks)
            }
            Message::SetDnd(enabled) => {
                server::DND.store(enabled, Ordering::Relaxed);
                if enabled == self.dnd {
                    return Task::none();
                }
                self.dnd = enabled;
                log::info!("do not disturb {}", if enabled { "on" } else { "off" });
                if enabled {
                    for t in &mut self.toasts {
                        if !shows_popup(true, t.n.urgency) {
                            t.leave();
                        }
                    }
                }
                let save = Task::perform(
                    async move {
                        tokio::task::spawn_blocking(move || koon_core::state::save_dnd(enabled))
                            .await
                            .map_err(|e| e.to_string())?
                            .map_err(|e| e.to_string())
                    },
                    Message::Saved,
                );
                let emit = self
                    .emit(|conn| Task::perform(server::emit_dnd(conn, enabled), Message::Emitted));
                Task::batch([save, emit, self.sync_toast_surface()])
            }
            Message::Light(on) => {
                anim::set_light(on);
                Task::none()
            }
            Message::ReloadConfig => {
                log::info!("reloading config");
                let full = Config::load();
                theme::apply(&full.appearance);
                let moved = full.notify.position != self.config.position;
                self.config = full.notify;
                self.history.truncate(self.config.history_limit.max(1));
                let max = self.config.max_visible.max(1);
                for t in self.toasts.iter_mut().filter(|t| !t.leaving).skip(max) {
                    t.leave();
                }
                self.sync_count();
                // A new corner needs a new surface (anchors are fixed).
                let old = if moved {
                    self.toast_surface.take()
                } else {
                    None
                };
                let remove = match old {
                    Some(id) => Task::done(Message::RemoveWindow(id)),
                    None => Task::none(),
                };
                Task::batch([remove, self.sync_toast_surface()])
            }
            Message::Saved(result) => {
                if let Err(err) = result {
                    log::warn!(
                        "cannot save {}: {err}",
                        koon_core::state::dnd_path().display()
                    );
                }
                Task::none()
            }
            Message::Escape(id) if Some(id) == self.drawer => self.close_drawer(),
            Message::Escape(_) => Task::none(),
            Message::WindowClosed(id) => {
                if Some(id) == self.drawer {
                    self.drawer = None;
                }
                if Some(id) == self.drawer_closing {
                    self.drawer_closing = None;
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
            ServerEvent::Ready(conn, primary) => {
                if primary {
                    log::info!("serving org.freedesktop.Notifications and org.koon.Notify");
                } else {
                    log::warn!(
                        "another notification daemon owns org.freedesktop.Notifications; \
                         serving org.koon.Notify and waiting to take over"
                    );
                }
                self.conn = Some(conn);
                self.owns_standard_name = primary;
                Task::none()
            }
            ServerEvent::AcquiredStandardName => {
                // The bus also announces the initial acquisition.
                if !self.owns_standard_name {
                    self.owns_standard_name = true;
                    log::info!("took over org.freedesktop.Notifications");
                }
                Task::none()
            }
            ServerEvent::Failed(err) => {
                log::error!(
                    "cannot start the notification centre ({err}); is koon-notify already running?"
                );
                // Exit cleanly so the session supervisor doesn't restart us.
                iced::exit()
            }
            ServerEvent::Notify(n) => {
                let mut n = *n;
                n.shown_at = Instant::now();
                let id = n.id;
                let popup = shows_popup(self.dnd, n.urgency);
                // `replaces_id`: update in place.
                self.history.retain(|old| old.n.id != id);
                self.history.insert(
                    0,
                    Entry {
                        texts: Texts::new(&n, DRAWER_TEXT, DRAWER_LINES),
                        n: n.clone(),
                    },
                );
                self.history.truncate(self.config.history_limit.max(1));
                let mut expire = Task::none();
                if let Some(i) = self.toasts.iter().position(|t| t.n.id == id && !t.leaving) {
                    expire = self.expire_later(&n);
                    self.toasts[i].texts = Texts::new(&n, TOAST_TEXT, TOAST_LINES);
                    self.toasts[i].n = n;
                } else if popup && self.drawer.is_none() {
                    expire = self.expire_later(&n);
                    self.toasts.insert(0, Toast::new(n));
                    // Older popups beyond the limit slide out.
                    let max = self.config.max_visible.max(1);
                    for t in self.toasts.iter_mut().filter(|t| !t.leaving).skip(max) {
                        t.leave();
                    }
                }
                self.sync_count();
                Task::batch([expire, self.sync_toast_surface()])
            }
            ServerEvent::Close(id) => {
                let known = self.history.iter().any(|e| e.n.id == id);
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
            ServerEvent::ClearAll => self.handle(Message::ClearAll),
            ServerEvent::SetDnd(enabled) => self.handle(Message::SetDnd(enabled)),
        }
    }

    fn remove(&mut self, id: u32) {
        self.history.retain(|e| e.n.id != id);
        self.leave(id);
        self.sync_count();
    }

    /// Room for every card, leaving ones included, so the surface only
    /// shrinks after a slide-out has finished.
    fn wanted_toast_size(&self) -> (u32, u32) {
        let cards: f32 = self.toasts.iter().map(Toast::height).sum();
        let gaps = TOAST_SPACING * self.toasts.len().saturating_sub(1) as f32;
        (metrics::TOAST_WIDTH, (cards + gaps).ceil() as u32)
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
                let m = metrics::TOAST_MARGIN;
                let (anchor, margin) = match self.config.position {
                    NotifyPosition::TopRight => (Anchor::Top | Anchor::Right, (m, m, 0, 0)),
                    NotifyPosition::BottomRight => (Anchor::Bottom | Anchor::Right, (0, m, m, 0)),
                };
                Task::done(Message::NewLayerShell {
                    settings: NewLayerShellSettings {
                        size: Some(size),
                        layer: Layer::Overlay,
                        anchor,
                        exclusive_zone: None,
                        margin: Some(margin),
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
        // The drawer shows everything; popups would only duplicate it.
        self.toasts.clear();
        self.drawer_pop.open();
        // Still fading out: bring it back instead of opening a new one.
        if let Some(id) = self.drawer_closing.take() {
            self.drawer = Some(id);
            return self.sync_toast_surface();
        }
        let id = Id::unique();
        self.drawer = Some(id);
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

    /// Start the closing animation; the surface goes when it has played.
    fn close_drawer(&mut self) -> Task<Message> {
        let Some(id) = self.drawer.take() else {
            return Task::none();
        };
        self.drawer_pop.close();
        match self.drawer_closing.replace(id) {
            Some(old) => Task::done(Message::RemoveWindow(old)),
            None => Task::none(),
        }
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn view(&self, id: Id) -> Element<'_, Message> {
        if Some(id) == self.drawer || Some(id) == self.drawer_closing {
            self.drawer_view()
        } else if Some(id) == self.toast_surface {
            self.toasts_view()
        } else {
            Space::new().into()
        }
    }

    fn toasts_view(&self) -> Element<'_, Message> {
        // Every card has its full slot in the layout; what moves is drawn
        // moved. A card is pulled towards the anchored edge by the part of
        // each slot before it that isn't shown yet (or any more).
        // Newest nearest the screen edge: top first in the top corner,
        // bottom last in the bottom corner.
        let top = self.config.position == NotifyPosition::TopRight;
        let mut hidden = 0.0;
        let mut cards = Vec::with_capacity(self.toasts.len());
        for t in &self.toasts {
            let shown = t.shown.value().clamp(0.0, 1.0);
            let y = if top { -hidden } else { hidden };
            cards.push(Element::from(
                anim::transform(self.toast(t, shown)).translate((1.0 - shown) * SLIDE, y),
            ));
            hidden += (t.height() + TOAST_SPACING) * (1.0 - shown);
        }
        if !top {
            cards.reverse();
        }
        let stack = container(column(cards).spacing(TOAST_SPACING).width(Length::Fill));
        if top {
            stack.align_top(Length::Fill).into()
        } else {
            stack.align_bottom(Length::Fill).into()
        }
    }

    fn toast<'a>(&'a self, t: &'a Toast, opacity: f32) -> Element<'a, Message> {
        let n = &t.n;
        let mut content = column![
            container(card_body(n, &t.texts, opacity))
                .height(Length::Fixed(t.texts.height().max(ICON)))
        ]
        .spacing(ACTION_GAP);
        if n.buttons().next().is_some() {
            content = content.push(action_row(n));
        }
        let card = container(content)
            .padding(PAD)
            .width(Length::Fill)
            .height(Length::Fixed(t.height()))
            .clip(true)
            .style(theme::toast(n.urgency == Urgency::Critical));

        let click = if n.has_default_action() {
            Message::Invoke(n.id, "default".into())
        } else {
            Message::Dismiss(n.id)
        };
        anim::opacity(
            closable(mouse_area(card).on_press(click).into(), n.id),
            opacity,
        )
        .into()
    }

    fn drawer_view(&self) -> Element<'_, Message> {
        let header = row![
            text(strings::TITLE).size(metrics::FONT_LG).font(SEMIBOLD),
            text(self.history.len().to_string())
                .size(metrics::FONT_SM)
                .style(theme::text_color(palette::TEXT_MUTED)),
            Space::new().width(Length::Fill),
            button(
                container(
                    row![
                        icons::symbolic(symbolic::TRASH, 14.0, palette::TEXT_SECONDARY),
                        text(strings::CLEAR_ALL).size(metrics::FONT_SM)
                    ]
                    .spacing(metrics::SPACE_2)
                    .align_y(Alignment::Center)
                )
                .center_y(Length::Fill)
            )
            .height(Length::Fixed(metrics::TARGET))
            .padding([0.0, metrics::SPACE_3])
            .style(theme::ghost_button)
            .on_press_maybe((!self.history.is_empty()).then_some(Message::ClearAll)),
            button(
                container(icons::symbolic(symbolic::CLOSE, 14.0, palette::TEXT))
                    .center(Length::Fill)
            )
            .width(Length::Fixed(metrics::TARGET))
            .height(Length::Fixed(metrics::TARGET))
            .padding(0)
            .style(theme::round_button)
            .on_press(Message::ToggleDrawer),
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center);

        let dnd = widgets::section(
            row![
                icons::symbolic(
                    symbolic::MOON,
                    16.0,
                    if self.dnd {
                        palette::accent()
                    } else {
                        palette::TEXT_SECONDARY
                    }
                ),
                widgets::switch_row(strings::DND, self.dnd, Message::SetDnd),
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill);

        let list: Element<'_, Message> = if self.history.is_empty() {
            container(
                column![
                    icons::symbolic(symbolic::BELL, 24.0, palette::TEXT_MUTED),
                    text(strings::EMPTY).style(theme::text_color(palette::TEXT_MUTED)),
                ]
                .spacing(metrics::SPACE_3)
                .align_x(Alignment::Center),
            )
            .center_x(Length::Fill)
            .padding([metrics::SPACE_6, 0.0])
            .into()
        } else {
            let mut items = column![].spacing(metrics::SPACE_2);
            for Entry { n, texts } in &self.history {
                let mut card =
                    column![card_body(n, texts, self.drawer_pop.opacity())].spacing(ACTION_GAP);
                if n.buttons().next().is_some() {
                    card = card.push(action_row(n));
                }
                let card = widgets::section(card).width(Length::Fill);
                let card = if n.has_default_action() {
                    mouse_area(card)
                        .on_press(Message::Invoke(n.id, "default".into()))
                        .into()
                } else {
                    card.into()
                };
                items = items.push(closable(card, n.id));
            }
            scrollable(items)
                .direction(widgets::thin_scrollbar())
                .style(theme::thin_scrollable)
                .into()
        };

        // As tall as its content; a click below it closes it.
        let card = self.drawer_pop.view(
            widgets::popover_card(
                column![header, dnd, list]
                    .spacing(metrics::SPACE_3)
                    .padding(metrics::SPACE_4),
            )
            .width(Length::Fill),
        );
        stack![
            mouse_area(Space::new().width(Length::Fill).height(Length::Fill))
                .on_press(Message::CloseDrawer),
            opaque(card),
        ]
        .into()
    }
}

/// Icon, app name and time, summary and body. `opacity` fades the picture
/// (images can't follow an [`anim::opacity`] group).
fn card_body<'a>(n: &'a Notification, texts: &'a Texts, opacity: f32) -> Element<'a, Message> {
    let picture: Element<'_, Message> = match &n.picture {
        Picture::Icon(handle) => handle.view_faded(ICON, opacity),
        Picture::Image(handle) => iced::widget::image(handle.clone())
            .width(Length::Fixed(ICON))
            .height(Length::Fixed(ICON))
            .content_fit(iced::ContentFit::Cover)
            .border_radius(metrics::RADIUS_SM)
            .opacity(opacity.clamp(0.0, 1.0))
            .into(),
        Picture::None => container(icons::symbolic(symbolic::BELL, 20.0, palette::accent()))
            .center(Length::Fixed(ICON))
            .style(theme::section)
            .into(),
    };
    let line = |s: String, size: f32, color| {
        text(s)
            .size(size)
            .line_height(iced::Pixels(widgets::line_height(size)))
            .style(theme::text_color(color))
    };

    let app = if n.app_name.is_empty() {
        strings::UNNAMED.to_string()
    } else {
        truncate(&n.app_name, 24)
    };
    let received = n.received.format("%H:%M");
    let mut column = column![
        line(
            format!("{app} · {received}"),
            metrics::FONT_XS,
            palette::TEXT_SECONDARY
        )
        .wrapping(text::Wrapping::None)
    ]
    .spacing(TEXT_GAP);
    if !texts.summary.is_empty() {
        column = column.push(
            line(texts.summary.clone(), metrics::FONT_MD, palette::TEXT)
                .font(SEMIBOLD)
                .wrapping(text::Wrapping::None),
        );
    }
    if !texts.body.is_empty() {
        column = column.push(
            line(
                texts.body.clone(),
                metrics::FONT_SM,
                palette::TEXT_SECONDARY,
            )
            .wrapping(text::Wrapping::WordOrGlyph),
        );
    }
    row![picture, column.width(Length::Fill)]
        .spacing(ICON_GAP)
        .into()
}

fn action_row(n: &Notification) -> Element<'_, Message> {
    let mut actions = row![].spacing(metrics::SPACE_2);
    for (key, label) in n.buttons() {
        actions = actions.push(
            button(
                container(text(truncate(label, 18)).size(metrics::FONT_SM)).center(Length::Fill),
            )
            .width(Length::Fill)
            .height(Length::Fixed(ACTION_H))
            .padding([0.0, metrics::SPACE_2])
            .style(theme::neutral_button)
            .on_press(Message::Invoke(n.id, key.clone())),
        );
    }
    actions.into()
}

/// `card` with a close button over its top right corner.
fn closable(card: Element<'_, Message>, id: u32) -> Element<'_, Message> {
    let close = button(
        container(icons::symbolic(
            symbolic::CLOSE,
            12.0,
            palette::TEXT_SECONDARY,
        ))
        .center(Length::Fill),
    )
    .width(Length::Fixed(CLOSE))
    .height(Length::Fixed(CLOSE))
    .padding(0)
    .style(theme::ghost_button)
    .on_press(Message::Dismiss(id));
    stack![
        card,
        container(close)
            .align_right(Length::Fill)
            .padding(CLOSE_INSET),
    ]
    .into()
}

/// Whether a notification of `urgency` pops up as a toast: with Do Not
/// Disturb on only critical ones do (the rest still go to history).
fn shows_popup(dnd: bool, urgency: Urgency) -> bool {
    !dnd || urgency == Urgency::Critical
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toast_height_follows_its_texts() {
        let toast = |body: &str, actions: &[&str]| {
            Toast::new(Notification::from_raw(notification::RawNotification {
                id: 1,
                app_name: "App".into(),
                app_icon: String::new(),
                summary: "Summary".into(),
                body: body.into(),
                actions: actions.iter().map(ToString::to_string).collect(),
                hints: Default::default(),
                expire_timeout: -1,
            }))
            .height()
        };
        assert_eq!(toast("", &[]), 60.0);
        assert_eq!(toast("One line", &[]), 76.0);
        let long = "many words ".repeat(50);
        assert_eq!(toast(&long, &[]), 92.0);
        assert_eq!(toast(&long, &["open", "Open"]), 132.0);
    }

    #[test]
    fn dnd_keeps_only_critical_popups() {
        assert!(shows_popup(false, Urgency::Low));
        assert!(shows_popup(false, Urgency::Normal));
        assert!(!shows_popup(true, Urgency::Low));
        assert!(!shows_popup(true, Urgency::Normal));
        assert!(shows_popup(true, Urgency::Critical));
    }
}
