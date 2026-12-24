//! System tray: the icon strip left of the bell, and the menu popover.
//!
//! Items come from [`koon_core::dbus::tray::stream`] (the panel is the
//! StatusNotifierWatcher and host). Left click calls `Activate` (or opens
//! the menu for menu-only items and for apps that don't implement
//! `Activate`), middle click `SecondaryActivate`, right click opens the
//! item's DBusMenu in a Kōon popover; items without a DBusMenu get
//! their own `ContextMenu` instead.
//!
//! The popover shares the click-catcher with Quick Settings; only one of
//! the two is open at a time. Like Quick Settings it sizes itself from fixed
//! row heights ([`menu_height`]) and opens and closes with an
//! [`anim::Popover`] spring; the icon of the open menu is tinted with the
//! accent.

use iced::widget::{Space, button, column, container, mouse_area, row, scrollable, text};
use iced::{Alignment, Element, Length, Padding, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use koon_core::anim;
use koon_core::dbus::tray::{self, MenuEntry, MenuKind, Toggle, TrayEvent};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, metrics, palette};
use koon_core::widgets::{self, SEMIBOLD, truncate};

use crate::{ICON_SIZE, Message, Panel};

/// UI strings.
mod strings {
    pub const EMPTY_MENU: &str = "No menu entries";
}

const MENU_WIDTH: u32 = 260;
const PAD: f32 = metrics::SPACE_1;
const HEADER_H: f32 = 28.0;
const ROW_H: f32 = 32.0;
const SEPARATOR_H: f32 = 9.0;
const MARK_SIZE: f32 = 14.0;
/// Inset of the text in a row, and one level of a submenu.
const ROW_PAD: f32 = metrics::SPACE_3;
const INDENT: f32 = metrics::SPACE_4;
/// Longer menus scroll.
const MAX_LIST_H: f32 = 440.0;
const TITLE_MAX_CHARS: usize = 36;

/// The open menu: which item it belongs to and its flattened entries.
#[derive(Debug, Clone)]
pub struct TrayMenu {
    key: String,
    bus: String,
    menu_path: String,
    title: String,
    entries: Vec<MenuEntry>,
}

fn entry_height(entry: &MenuEntry) -> f32 {
    match entry.kind {
        MenuKind::Separator => SEPARATOR_H,
        MenuKind::Item | MenuKind::Submenu => ROW_H,
    }
}

/// Popover height for `menu`; mirrors [`Panel::tray_menu_view`].
fn menu_height(menu: &TrayMenu) -> u32 {
    let list = if menu.entries.is_empty() {
        ROW_H
    } else {
        menu.entries.iter().map(entry_height).sum()
    };
    (PAD * 2.0 + HEADER_H + list.min(MAX_LIST_H)).ceil() as u32
}

impl Panel {
    /// Tray icons, or `None` when no item is visible.
    pub(crate) fn tray_strip(&self) -> Option<Element<'_, Message>> {
        let mut strip = row![].align_y(Alignment::Center);
        let mut any = false;
        for item in self.tray_items.iter().filter(|i| i.visible()) {
            any = true;
            // The menu (also while it fades out) belongs to this item.
            let glow = if self.tray_menu.as_ref().is_some_and(|m| m.key == item.key) {
                self.tray_glow.value()
            } else {
                0.0
            };
            let attention = item.status == tray::ItemStatus::NeedsAttention;
            let icon = button(item.icon.view(ICON_SIZE))
                .padding((metrics::TARGET_PANEL - ICON_SIZE) / 2.0)
                .style(theme::tray_icon(glow, attention))
                .on_press(Message::TrayActivate(item.key.clone()));
            strip = strip.push(
                anim::press(
                    mouse_area(icon)
                        .on_right_press(Message::TrayMenuOpen(item.key.clone()))
                        .on_middle_press(Message::TraySecondary(item.key.clone())),
                )
                .scale(crate::CAPSULE_PRESS_SCALE),
            );
        }
        any.then(|| strip.into())
    }

    pub(crate) fn update_tray(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Tray(TrayEvent::Items(items)) => {
                self.tray_items = items;
                let gone = self
                    .tray_menu
                    .as_ref()
                    .is_some_and(|m| !self.tray_items.iter().any(|i| i.key == m.key));
                if gone {
                    return self.close_tray_menu();
                }
                Task::none()
            }
            Message::Tray(TrayEvent::Unavailable(_)) => {
                self.tray_items = Default::default();
                Task::none()
            }
            Message::TrayActivate(key) => {
                let Some(item) = self.tray_item(&key) else {
                    return Task::none();
                };
                if item.item_is_menu && item.menu.is_some() {
                    return Task::done(Message::TrayMenuOpen(key));
                }
                let (bus, path) = (item.bus.clone(), item.path.clone());
                let task = Task::perform(tray::activate(bus, path), move |r| {
                    Message::TrayActivated(key.clone(), r)
                });
                Task::batch([self.close_tray_menu(), task])
            }
            Message::TrayActivated(key, result) => match result {
                Ok(()) => Task::none(),
                Err(err) => {
                    // libappindicator items have no Activate: show the menu.
                    log::debug!("tray: Activate failed ({err}); opening the menu");
                    match self.tray_item(&key) {
                        Some(item) if item.menu.is_some() => Task::done(Message::TrayMenuOpen(key)),
                        _ => Task::none(),
                    }
                }
            },
            Message::TraySecondary(key) => match self.tray_item(&key) {
                Some(item) => Task::perform(
                    tray::secondary_activate(item.bus.clone(), item.path.clone()),
                    Message::Done,
                ),
                None => Task::none(),
            },
            Message::TrayMenuOpen(key) => {
                // Right-clicking the icon of the open menu closes it.
                if self.tray_surface.is_some()
                    && self.tray_menu.as_ref().is_some_and(|m| m.key == key)
                {
                    return self.close_tray_menu();
                }
                let Some(item) = self.tray_item(&key) else {
                    return Task::none();
                };
                let (bus, path) = (item.bus.clone(), item.path.clone());
                match item.menu.clone() {
                    Some(menu_path) => Task::perform(tray::menu(bus, menu_path), move |r| {
                        Message::TrayMenuLoaded(key.clone(), r)
                    }),
                    None => Task::perform(tray::context_menu(bus, path), Message::Done),
                }
            }
            Message::TrayMenuLoaded(key, result) => {
                let Some(item) = self.tray_item(&key) else {
                    return Task::none();
                };
                match result {
                    Ok(entries) if !entries.is_empty() => {
                        let menu = TrayMenu {
                            key,
                            bus: item.bus.clone(),
                            menu_path: item.menu.clone().unwrap_or_default(),
                            title: item.title.clone(),
                            entries,
                        };
                        self.open_tray_menu(menu)
                    }
                    other => {
                        if let Err(err) = other {
                            log::debug!("tray: no DBusMenu for {key} ({err})");
                        }
                        Task::perform(
                            tray::context_menu(item.bus.clone(), item.path.clone()),
                            Message::Done,
                        )
                    }
                }
            }
            Message::TrayMenuClick(id) => {
                // A menu that is fading out no longer takes clicks.
                if self.tray_surface.is_none() {
                    return Task::none();
                }
                let Some(menu) = self.tray_menu.clone() else {
                    return Task::none();
                };
                let click = Task::perform(
                    tray::menu_clicked(menu.bus, menu.menu_path, id),
                    Message::Done,
                );
                Task::batch([self.close_tray_menu(), click])
            }
            _ => Task::none(),
        }
    }

    fn tray_item(&self, key: &str) -> Option<&tray::TrayItem> {
        self.tray_items.iter().find(|i| i.key == key)
    }

    fn open_tray_menu(&mut self, menu: TrayMenu) -> Task<Message> {
        let height = menu_height(&menu);
        self.tray_menu = Some(menu);
        // Already open (another item's menu): swap content and resize.
        if let Some(id) = self.tray_surface {
            return Task::done(Message::SizeChange {
                id,
                size: (MENU_WIDTH, height),
            });
        }
        // Quick Settings and the menu share one catcher; with the menu not
        // yet open, closing Quick Settings also drops the old catcher.
        let close_qs = self.close_quick_settings();
        let catcher = iced::window::Id::unique();
        self.catcher = Some(catcher);
        let catcher_task = Task::done(Message::NewLayerShell {
            settings: crate::catcher_settings(),
            id: catcher,
        });
        self.tray_pop.open();
        // Still fading out: reuse that surface for the new menu.
        if let Some(id) = self.tray_closing.take() {
            self.tray_surface = Some(id);
            return Task::batch([
                close_qs,
                catcher_task,
                Task::done(Message::SizeChange {
                    id,
                    size: (MENU_WIDTH, height),
                }),
            ]);
        }
        let surface = iced::window::Id::unique();
        self.tray_surface = Some(surface);
        Task::batch([
            close_qs,
            catcher_task,
            Task::done(Message::NewLayerShell {
                settings: NewLayerShellSettings {
                    size: Some((MENU_WIDTH, height)),
                    layer: Layer::Overlay,
                    anchor: Anchor::Top | Anchor::Right,
                    exclusive_zone: None,
                    margin: Some((metrics::POPOVER_MARGIN, metrics::POPOVER_MARGIN, 0, 0)),
                    keyboard_interactivity: KeyboardInteractivity::OnDemand,
                    namespace: Some("koon-tray-menu".into()),
                    ..Default::default()
                },
                id: surface,
            }),
        ])
    }

    /// Start closing the menu (the surface goes when the animation ends,
    /// see [`Panel::tray_menu_frame`]); the catcher goes at once unless
    /// Quick Settings uses it.
    pub(crate) fn close_tray_menu(&mut self) -> Task<Message> {
        let Some(id) = self.tray_surface.take() else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        if let Some(old) = self.tray_closing.replace(id) {
            tasks.push(self.remove_surface(old));
        }
        self.tray_pop.close();
        if self.qs_surface.is_none()
            && let Some(catcher) = self.catcher.take()
        {
            tasks.push(self.remove_surface(catcher));
        }
        Task::batch(tasks)
    }

    /// Advance the menu's transition; remove the surface once it has closed.
    pub(crate) fn tray_menu_frame(&mut self, now: std::time::Instant) -> Task<Message> {
        self.tray_pop.tick(now);
        if self.tray_pop.is_closed()
            && let Some(id) = self.tray_closing.take()
        {
            self.tray_menu = None;
            return self.remove_surface(id);
        }
        Task::none()
    }

    pub(crate) fn tray_menu_view(&self) -> Element<'_, Message> {
        let Some(menu) = &self.tray_menu else {
            return Space::new().into();
        };
        let header = container(
            text(truncate(&menu.title, TITLE_MAX_CHARS))
                .size(metrics::FONT_SM)
                .font(SEMIBOLD)
                .style(theme::text_color(palette::TEXT_SECONDARY)),
        )
        .height(Length::Fixed(HEADER_H))
        .padding([0.0, ROW_PAD])
        .align_y(Alignment::Center);

        let list: Element<'_, Message> = if menu.entries.is_empty() {
            container(text(strings::EMPTY_MENU).style(theme::text_color(palette::TEXT_MUTED)))
                .height(Length::Fixed(ROW_H))
                .padding([0.0, ROW_PAD])
                .align_y(Alignment::Center)
                .into()
        } else {
            let rows = column(menu.entries.iter().map(entry_view));
            scrollable(rows)
                .direction(widgets::thin_scrollbar())
                .style(theme::thin_scrollable)
                .height(Length::Fill)
                .into()
        };

        self.tray_pop.view(
            widgets::popover_card(column![header, list])
                .padding(PAD)
                .width(Length::Fill)
                .height(Length::Fill)
                .clip(true),
        )
    }
}

fn entry_view(entry: &MenuEntry) -> Element<'_, Message> {
    let indent = f32::from(entry.depth) * INDENT;
    match entry.kind {
        MenuKind::Separator => container(
            container(Space::new())
                .width(Length::Fill)
                .height(Length::Fixed(1.0))
                .style(theme::divider),
        )
        .height(Length::Fixed(SEPARATOR_H))
        .padding([0.0, ROW_PAD])
        .align_y(Alignment::Center)
        .into(),
        MenuKind::Submenu => container(
            text(entry.label.as_str())
                .size(metrics::FONT_SM)
                .font(SEMIBOLD)
                .style(theme::text_color(palette::TEXT_MUTED)),
        )
        .width(Length::Fill)
        .height(Length::Fixed(ROW_H))
        .padding(Padding {
            left: ROW_PAD + indent,
            right: ROW_PAD,
            ..Padding::ZERO
        })
        .align_y(Alignment::Center)
        .into(),
        MenuKind::Item => {
            let color = if entry.enabled {
                palette::TEXT
            } else {
                palette::TEXT_MUTED
            };
            let mut content = row![].spacing(metrics::SPACE_2).align_y(Alignment::Center);
            match entry.toggle {
                Toggle::Check(true) | Toggle::Radio(true) => {
                    content = content.push(icons::symbolic(
                        symbolic::CHECK,
                        MARK_SIZE,
                        palette::accent(),
                    ));
                }
                Toggle::Check(false) | Toggle::Radio(false) => {
                    content = content.push(Space::new().width(Length::Fixed(MARK_SIZE)));
                }
                Toggle::None => {}
            }
            content = content.push(
                text(entry.label.as_str())
                    .size(metrics::FONT_MD)
                    .style(theme::text_color(color)),
            );
            button(container(content).center_y(Length::Fill))
                .width(Length::Fill)
                .height(Length::Fixed(ROW_H))
                .padding(Padding {
                    top: 0.0,
                    bottom: 0.0,
                    left: ROW_PAD + indent,
                    right: ROW_PAD,
                })
                .style(theme::ghost_button)
                .on_press_maybe(entry.enabled.then_some(Message::TrayMenuClick(entry.id)))
                .into()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(kind: MenuKind) -> MenuEntry {
        MenuEntry {
            id: 1,
            label: "x".into(),
            enabled: true,
            kind,
            toggle: Toggle::None,
            depth: 0,
        }
    }

    fn menu(entries: Vec<MenuEntry>) -> TrayMenu {
        TrayMenu {
            key: String::new(),
            bus: String::new(),
            menu_path: String::new(),
            title: String::new(),
            entries,
        }
    }

    #[test]
    fn height_follows_rows_and_caps() {
        let base = (PAD * 2.0 + HEADER_H) as u32;
        assert_eq!(menu_height(&menu(vec![])), base + ROW_H as u32);
        let three = vec![
            entry(MenuKind::Item),
            entry(MenuKind::Separator),
            entry(MenuKind::Item),
        ];
        assert_eq!(
            menu_height(&menu(three)),
            base + (ROW_H * 2.0 + SEPARATOR_H) as u32
        );
        let many = vec![entry(MenuKind::Item); 100];
        assert_eq!(menu_height(&menu(many)), base + MAX_LIST_H as u32);
    }
}
