//! The settings window: sidebar and the six pages.
//!
//! Page content sits in an [`anim::opacity`] group (the page transition),
//! so text colours go through `theme::text_color` and images get an
//! explicit opacity.

use iced::widget::{
    Space, button, column, container, image as img, row, scrollable, slider, svg, text, text_input,
};
use iced::{Alignment, Element, Font, Length};
use koon_core::anim;
use koon_core::config::{Accent, GLASS_OPACITY_RANGE, Motion, NotifyPosition};
use koon_core::dbus::network::NetworkStatus;
use koon_core::display::SCALES;
use koon_core::icons::{self, symbolic};
use koon_core::theme::{self, palette};
use koon_core::widgets::{self, LIGHT, SEMIBOLD, truncate};

use crate::{
    App, BtAction, GITHUB_URL, ICON_SIZES, KOFI_URL, KREOSUS_URL, Layout, Message, Module, Page,
    SECURE_BOOT_COMMAND, Status, TOAST_SECS, clock_flags, strings,
};

const SIDEBAR_WIDTH: f32 = 240.0;
const CONTENT_MAX: f32 = 760.0;
const THUMB_W: f32 = 152.0;
const THUMB_H: f32 = 86.0;
/// Networks listed (strongest first).
const MAX_NETWORKS: usize = 12;
/// How far a page slides up while it fades in.
const PAGE_RISE: f32 = 14.0;

pub fn view(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let content = match app.page {
        Page::Appearance => appearance(app),
        Page::Panel => panel(app),
        Page::Dock => dock(app),
        Page::Display => display(app),
        Page::Shortcuts => shortcuts(app),
        Page::Network => network(app),
        Page::About => about(app),
    };
    let page = column![text(app.page.label()).size(26).font(LIGHT), content]
        .spacing(18)
        .max_width(CONTENT_MAX);
    let page = scrollable(
        container(page)
            .padding(iced::Padding {
                top: 0.0,
                right: 18.0,
                bottom: 8.0,
                left: 4.0,
            })
            .center_x(Length::Fill),
    )
    .height(Length::Fill)
    .style(theme::thin_scrollable);
    let page = anim::transform(anim::opacity(page, o)).translate(0.0, (1.0 - o) * PAGE_RISE);

    row![
        sidebar(app),
        container(page)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([24, 20]),
    ]
    .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
        .width(Length::Fixed(28.0))
        .height(Length::Fixed(28.0));
    let header = row![logo, text(strings::HEADING).size(18).font(SEMIBOLD)]
        .spacing(10)
        .align_y(Alignment::Center);

    let mut items = column![].spacing(4);
    for page in Page::ALL {
        let selected = page == app.page;
        let color = if selected {
            palette::TEXT
        } else {
            palette::TEXT_MUTED
        };
        let icon_color = if selected { palette::accent() } else { color };
        items = items.push(
            button(
                row![
                    icons::symbolic(page.icon(), 16.0, icon_color),
                    text(page.label()).size(13).style(theme::text_color(color)),
                ]
                .spacing(10)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding([9, 12])
            .style(theme::list_row(selected))
            .on_press(Message::Page(page)),
        );
    }

    let status: Element<'_, Message> = match &app.status {
        Status::Idle => Space::new().into(),
        Status::Saved => row![
            icons::symbolic(symbolic::CHECK, 13.0, palette::SUCCESS),
            text(strings::SAVED)
                .size(12)
                .style(theme::text_color(palette::TEXT_MUTED)),
        ]
        .spacing(6)
        .align_y(Alignment::Center)
        .into(),
        Status::Failed(err) => column![
            text(strings::SAVE_FAILED)
                .size(12)
                .style(theme::text_color(palette::DANGER)),
            text(truncate(err, 120))
                .size(11)
                .style(theme::text_color(palette::TEXT_DIM)),
        ]
        .spacing(2)
        .into(),
    };

    let card = container(
        column![header, items, Space::new().height(Length::Fill), status]
            .spacing(20)
            .padding(16),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::glass_card);
    container(card)
        .width(Length::Fixed(SIDEBAR_WIDTH))
        .height(Length::Fill)
        .padding(12)
        .into()
}

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

/// A glass card with a title.
fn card<'a>(title: &'a str, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(column![text(title).size(15).font(SEMIBOLD), body.into()].spacing(14))
        .padding(18)
        .width(Length::Fill)
        .style(theme::glass_card)
        .into()
}

fn hint<'a>(s: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(s)
        .size(12)
        .style(theme::text_color(palette::TEXT_DIM))
        .into()
}

fn muted<'a>(s: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(s)
        .size(13)
        .style(theme::text_color(palette::TEXT_MUTED))
        .into()
}

/// A selectable option card: title, hint, check mark if chosen.
fn choice<'a>(
    title: &'a str,
    hint_text: &'a str,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if selected {
        icons::symbolic(symbolic::CHECK, 16.0, palette::accent())
    } else {
        Space::new().width(Length::Fixed(16.0)).into()
    };
    button(
        row![
            column![
                text(title).font(SEMIBOLD),
                text(hint_text)
                    .size(12)
                    .style(theme::text_color(palette::TEXT_DIM)),
            ]
            .spacing(2)
            .width(Length::Fill),
            mark,
        ]
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::list_row(selected))
    .on_press(on_press)
    .into()
}

/// A small selectable chip (resolutions, refresh rates, scales).
fn chip<'a>(label: String, selected: bool, on_press: Message) -> Element<'a, Message> {
    button(text(label).size(12))
        .padding([6, 12])
        .style(theme::list_row(selected))
        .on_press(on_press)
        .into()
}

/// Label, slider, value read-out.
fn slider_line<'a>(
    label: &'a str,
    value: String,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        text(label).size(13).width(Length::Fixed(150.0)),
        control.into(),
        text(value)
            .size(12)
            .style(theme::text_color(palette::TEXT_MUTED))
            .width(Length::Fixed(56.0))
            .align_x(Alignment::End),
    ]
    .spacing(12)
    .align_y(Alignment::Center)
    .into()
}

fn small_button<'a>(label: &'a str, on_press: Option<Message>) -> Element<'a, Message> {
    button(text(label).size(12))
        .padding([6, 12])
        .style(theme::tile(false))
        .on_press_maybe(on_press)
        .into()
}

fn icon_button<'a>(icon: &'static [u8], on_press: Option<Message>) -> Element<'a, Message> {
    let color = if on_press.is_some() {
        palette::TEXT_MUTED
    } else {
        palette::TEXT_DIM
    };
    button(icons::symbolic(icon, 14.0, color))
        .padding(6)
        .style(theme::ghost_button)
        .on_press_maybe(on_press)
        .into()
}

// ---------------------------------------------------------------------------
// 1. Appearance
// ---------------------------------------------------------------------------

fn appearance(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let a = &app.config.appearance;

    // Wallpaper
    let thumbs = app.wallpapers.iter().filter_map(|w| {
        let handle = w.thumb.clone()?;
        let selected = app.wallpaper.as_deref() == Some(w.path.as_path());
        Some(
            button(
                img(handle)
                    .width(Length::Fixed(THUMB_W))
                    .height(Length::Fixed(THUMB_H))
                    .content_fit(iced::ContentFit::Cover)
                    .border_radius(8.0)
                    .opacity(o),
            )
            .padding(3)
            .style(theme::thumbnail(selected))
            .on_press(Message::PickWallpaper(w.path.clone()))
            .into(),
        )
    });
    let grid: Element<'_, Message> = if !app.wallpapers_loaded {
        hint(strings::LOADING)
    } else if app.wallpapers.is_empty() {
        hint(strings::NO_WALLPAPERS)
    } else {
        row(thumbs).spacing(10).wrap().vertical_spacing(10).into()
    };
    let mut picker = row![
        text_input(strings::WALLPAPER_PATH, &app.wallpaper_input)
            .on_input(Message::WallpaperPath)
            .on_submit(Message::WallpaperPathSubmit)
            .padding([8, 10])
            .size(13)
            .style(theme::password_input(false)),
        small_button(
            strings::SET,
            (!app.wallpaper_input.trim().is_empty()).then_some(Message::WallpaperPathSubmit)
        ),
    ]
    .spacing(8)
    .align_y(Alignment::Center);
    if app.file_chooser.is_some() {
        picker = picker.push(
            button(
                row![
                    icons::symbolic(symbolic::FOLDER, 14.0, palette::TEXT),
                    text(strings::CHOOSE_FILE).size(12)
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([6, 12])
            .style(theme::tile(false))
            .on_press(Message::ChooseFile),
        );
    }
    let wallpaper = card(
        strings::WALLPAPER,
        column![hint(strings::WALLPAPER_HINT), grid, picker].spacing(12),
    );

    // Accent
    let swatches = Accent::ALL.into_iter().map(|accent| {
        let selected = a.accent == accent;
        column![
            button(
                Space::new()
                    .width(Length::Fixed(30.0))
                    .height(Length::Fixed(30.0))
            )
            .padding(0)
            .style(theme::swatch(swatch_color(accent), selected))
            .on_press(Message::Accent(accent)),
            text(accent_label(accent))
                .size(11)
                .style(theme::text_color(if selected {
                    palette::TEXT
                } else {
                    palette::TEXT_MUTED
                })),
        ]
        .spacing(6)
        .align_x(Alignment::Center)
        .width(Length::Fixed(84.0))
        .into()
    });
    let accent = card(strings::ACCENT, row(swatches).spacing(8));

    // Glass
    let (lo, hi) = GLASS_OPACITY_RANGE;
    let glass_value = a.glass();
    let glass = card(
        strings::GLASS,
        slider_line(
            strings::GLASS_LABEL,
            format!("{:.0}%", glass_value * 100.0),
            slider(lo..=hi, glass_value, Message::Glass)
                .step(0.01_f32)
                .on_release(Message::GlassRelease)
                .style(theme::slider),
        ),
    );

    // Motion
    let motion = card(
        strings::MOTION,
        row![
            choice(
                strings::MOTION_SMOOTH,
                strings::MOTION_SMOOTH_HINT,
                a.motion == Motion::Smooth,
                Message::Motion(Motion::Smooth)
            ),
            choice(
                strings::MOTION_FAST,
                strings::MOTION_FAST_HINT,
                a.motion == Motion::Fast,
                Message::Motion(Motion::Fast)
            ),
            choice(
                strings::MOTION_REDUCED,
                strings::MOTION_REDUCED_HINT,
                a.motion == Motion::Reduced,
                Message::Motion(Motion::Reduced)
            ),
        ]
        .spacing(10),
    );

    column![wallpaper, accent, glass, motion].spacing(16).into()
}

fn swatch_color(accent: Accent) -> iced::Color {
    match accent {
        Accent::Auto => palette::wall_accent(),
        preset => palette::accent_preset(preset),
    }
}

fn accent_label(accent: Accent) -> &'static str {
    match accent {
        Accent::Auto => strings::ACCENT_AUTO,
        Accent::Sky => strings::ACCENT_SKY,
        Accent::Indigo => strings::ACCENT_INDIGO,
        Accent::Emerald => strings::ACCENT_EMERALD,
        Accent::Rose => strings::ACCENT_ROSE,
        Accent::Amber => strings::ACCENT_AMBER,
    }
}

// ---------------------------------------------------------------------------
// 2. Panel & notifications
// ---------------------------------------------------------------------------

fn panel(app: &App) -> Element<'_, Message> {
    let p = &app.config.panel;
    let (h24, seconds) = clock_flags(&p.clock_format);
    let clock = card(
        strings::CLOCK,
        column![
            widgets::switch_row(strings::CLOCK_24H, h24, Message::Clock24),
            widgets::switch_row(strings::CLOCK_SECONDS, seconds, Message::ClockSeconds),
            widgets::switch_row(strings::CLOCK_DATE, p.show_date, Message::ShowDate),
        ]
        .spacing(12),
    );

    let modules =
        card(
            strings::MODULES,
            column(Module::ALL.into_iter().map(|m| {
                widgets::switch_row(m.label(), m.get(p), move |on| Message::Module(m, on))
            }))
            .spacing(12),
        );

    let n = &app.config.notify;
    let dnd: Element<'_, Message> = match app.center {
        Some(center) => widgets::switch_row(strings::DND, center.dnd, Message::Dnd),
        None => row![
            text(strings::DND).size(13),
            Space::new().width(Length::Fill),
            text(strings::NOTIFY_OFFLINE)
                .size(12)
                .style(theme::text_color(palette::TEXT_DIM)),
        ]
        .align_y(Alignment::Center)
        .into(),
    };
    let secs = (n.default_timeout_ms as f32 / 1000.0).clamp(TOAST_SECS.0, TOAST_SECS.1);
    let notifications = card(
        strings::NOTIFICATIONS,
        column![
            row![
                icons::symbolic(
                    symbolic::MOON,
                    16.0,
                    if app.center.is_some_and(|c| c.dnd) {
                        palette::accent()
                    } else {
                        palette::TEXT_MUTED
                    }
                ),
                dnd
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            hint(strings::DND_HINT),
            slider_line(
                strings::TOAST_DURATION,
                format!("{secs:.0} s"),
                slider(TOAST_SECS.0..=TOAST_SECS.1, secs, Message::ToastSecs)
                    .step(1.0_f32)
                    .on_release(Message::ToastRelease)
                    .style(theme::slider),
            ),
            text(strings::POSITION).size(13),
            row![
                choice(
                    strings::TOP_RIGHT,
                    NotifyPosition::TopRight.as_str(),
                    n.position == NotifyPosition::TopRight,
                    Message::Position(NotifyPosition::TopRight)
                ),
                choice(
                    strings::BOTTOM_RIGHT,
                    NotifyPosition::BottomRight.as_str(),
                    n.position == NotifyPosition::BottomRight,
                    Message::Position(NotifyPosition::BottomRight)
                ),
            ]
            .spacing(10),
        ]
        .spacing(12),
    );

    column![clock, modules, notifications].spacing(16).into()
}

// ---------------------------------------------------------------------------
// 3. Dock
// ---------------------------------------------------------------------------

fn dock(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let d = &app.config.dock;
    let size = f32::from(d.icon_size).clamp(ICON_SIZES.0, ICON_SIZES.1);
    let look = card(
        strings::DOCK_LOOK,
        column![
            slider_line(
                strings::ICON_SIZE,
                format!("{size:.0} px"),
                slider(ICON_SIZES.0..=ICON_SIZES.1, size, Message::IconSize)
                    .step(1.0_f32)
                    .on_release(Message::IconSizeRelease)
                    .style(theme::slider),
            ),
            widgets::switch_row(
                strings::MAGNIFICATION,
                d.magnification,
                Message::Magnification
            ),
            widgets::switch_row(strings::INTELLI_HIDE, d.intelli_hide, Message::IntelliHide),
            hint(strings::INTELLI_HIDE_HINT),
        ]
        .spacing(12),
    );

    let last = app.pins.len().saturating_sub(1);
    let rows = app.pins.iter().enumerate().map(|(i, id)| {
        let entry = app.entry(id);
        let icon: Element<'_, Message> = match app.pin_icons.get(id) {
            Some(handle) => handle.view_faded(28.0, o),
            None => Space::new().width(Length::Fixed(28.0)).into(),
        };
        let name = entry.map_or_else(|| id.clone(), |e| e.name.clone());
        let detail = if entry.is_some() {
            id.clone()
        } else {
            format!("{id} · {}", strings::NOT_INSTALLED)
        };
        container(
            row![
                icon,
                column![
                    text(truncate(&name, 40)).size(13).style(theme::text_color(
                        if entry.is_some() {
                            palette::TEXT
                        } else {
                            palette::TEXT_DIM
                        }
                    )),
                    text(truncate(&detail, 60))
                        .size(11)
                        .style(theme::text_color(palette::TEXT_DIM)),
                ]
                .spacing(1)
                .width(Length::Fill),
                icon_button(
                    symbolic::CHEVRON_UP,
                    (i > 0).then_some(Message::PinMove(i, true))
                ),
                icon_button(
                    symbolic::CHEVRON_DOWN,
                    (i < last).then_some(Message::PinMove(i, false))
                ),
                icon_button(symbolic::TRASH, Some(Message::PinRemove(i))),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([6, 10])
        .style(theme::section)
        .into()
    });
    let pinned: Element<'_, Message> = if app.pins.is_empty() {
        hint(strings::NO_PINS)
    } else {
        column(rows).spacing(6).into()
    };

    column![look, card(strings::PINNED, pinned)]
        .spacing(16)
        .into()
}

// ---------------------------------------------------------------------------
// 4. Display & input
// ---------------------------------------------------------------------------

fn display(app: &App) -> Element<'_, Message> {
    let outputs: Element<'_, Message> = match &app.outputs {
        None => hint(strings::LOADING),
        Some(Err(err)) => hint(err.as_str()),
        Some(Ok(outputs)) => {
            let persistence = if app.has_kanshi {
                strings::DISPLAY_HINT
            } else {
                strings::DISPLAY_HINT_NO_KANSHI
            };
            let mut col = column![hint(persistence)].spacing(16);
            for o in outputs {
                let title = if o.description.is_empty() {
                    o.name.clone()
                } else {
                    format!("{} — {}", o.name, truncate(&o.description, 48))
                };
                let Some(choice) = app.output_choice.get(&o.name).copied() else {
                    col = col.push(column![text(title).font(SEMIBOLD), hint(strings::DISABLED)]);
                    continue;
                };
                let resolutions = o.resolutions().into_iter().take(8).map(|(w, h)| {
                    chip(
                        format!("{w}×{h}"),
                        choice.resolution == (w, h),
                        Message::OutputResolution(o.name.clone(), (w, h)),
                    )
                });
                let rates = o
                    .modes_for(choice.resolution.0, choice.resolution.1)
                    .into_iter()
                    .map(|m| {
                        chip(
                            format!("{} Hz", m.hz()),
                            choice.hz == m.hz(),
                            Message::OutputRefresh(o.name.clone(), m.hz()),
                        )
                    });
                let scales = SCALES.into_iter().map(|s| {
                    chip(
                        format!("{:.0}%", s * 100.0),
                        (choice.scale - s).abs() < 0.01,
                        Message::OutputScale(o.name.clone(), s),
                    )
                });
                let busy = app.applying_output.as_deref() == Some(o.name.as_str());
                let current = o.current_mode().map(|m| OutputChoiceKey {
                    resolution: (m.width, m.height),
                    hz: m.hz(),
                    scale: o.scale,
                });
                let changed = current
                    != Some(OutputChoiceKey {
                        resolution: choice.resolution,
                        hz: choice.hz,
                        scale: choice.scale,
                    });
                let apply = button(
                    text(if busy {
                        strings::APPLYING
                    } else {
                        strings::APPLY
                    })
                    .font(SEMIBOLD),
                )
                .padding([7, 16])
                .style(theme::accent_button)
                .on_press_maybe(
                    (app.applying_output.is_none() && changed)
                        .then_some(Message::OutputApply(o.name.clone())),
                );
                col = col.push(
                    column![
                        text(title).font(SEMIBOLD),
                        text(strings::RESOLUTION).size(12),
                        row(resolutions).spacing(6).wrap().vertical_spacing(6),
                        text(strings::REFRESH).size(12),
                        row(rates).spacing(6).wrap().vertical_spacing(6),
                        text(strings::SCALE).size(12),
                        row(scales).spacing(6),
                        apply,
                    ]
                    .spacing(8),
                );
            }
            col.into()
        }
    };

    let keyboard = card(
        strings::KEYBOARD,
        row![
            choice(
                strings::LAYOUT_TR,
                strings::LAYOUT_TR_HINT,
                app.layout == Layout::Turkish,
                Message::Layout(Layout::Turkish)
            ),
            choice(
                strings::LAYOUT_US,
                strings::LAYOUT_US_HINT,
                app.layout == Layout::Us,
                Message::Layout(Layout::Us)
            ),
        ]
        .spacing(10),
    );

    let speed = app.libinput.pointer_speed;
    let pointer = card(
        strings::POINTER,
        column![
            widgets::switch_row(
                strings::NATURAL_SCROLL,
                app.libinput.natural_scroll,
                Message::NaturalScroll
            ),
            slider_line(
                strings::POINTER_SPEED,
                format!("{speed:+.1}"),
                slider(-1.0..=1.0, speed, Message::PointerSpeed)
                    .step(0.1_f32)
                    .on_release(Message::PointerRelease)
                    .style(theme::slider),
            ),
        ]
        .spacing(12),
    );

    column![card(strings::DISPLAYS, outputs), keyboard, pointer]
        .spacing(16)
        .into()
}

/// Comparable mode + scale (to enable "Apply" only on a change).
#[derive(PartialEq)]
struct OutputChoiceKey {
    resolution: (u32, u32),
    hz: u32,
    scale: f64,
}

// ---------------------------------------------------------------------------
// 5. Network & Bluetooth
// ---------------------------------------------------------------------------

fn shortcuts(app: &App) -> Element<'_, Message> {
    if app.keybinds.is_empty() {
        return card(strings::PAGE_SHORTCUTS, hint(strings::SHORTCUTS_EMPTY));
    }
    let mut col = column![hint(strings::SHORTCUTS_HINT)].spacing(6);
    for (i, k) in app.keybinds.iter().enumerate() {
        let editing = app.key_edit.as_ref().filter(|(at, _)| *at == i);
        let line: Element<'_, Message> = if let Some((_, typed)) = editing {
            let valid = koon_core::keybinds::valid_key(typed.trim());
            row![
                column![
                    text(k.action.as_str()).size(13),
                    hint(strings::SHORTCUTS_KEY_HINT)
                ]
                .width(Length::Fill),
                text_input(&k.key, typed)
                    .on_input(Message::KeyInput)
                    .on_submit(Message::KeySave)
                    .padding([6, 10])
                    .size(13)
                    .width(Length::Fixed(160.0))
                    .style(theme::password_input(!valid)),
                small_button(strings::SAVE, valid.then_some(Message::KeySave)),
                small_button(strings::CANCEL, Some(Message::KeyCancel)),
            ]
            .spacing(8)
            .align_y(Alignment::Center)
            .into()
        } else {
            let mut keys = row![
                text(k.pretty_key())
                    .size(13)
                    .font(SEMIBOLD)
                    .style(theme::text_color(palette::accent()))
            ]
            .spacing(8)
            .align_y(Alignment::Center);
            if k.on_release {
                keys = keys.push(hint(strings::ON_RELEASE));
            }
            row![
                text(k.action.as_str()).size(13).width(Length::Fill),
                keys,
                small_button(strings::EDIT, Some(Message::KeyEdit(i))),
            ]
            .spacing(12)
            .align_y(Alignment::Center)
            .into()
        };
        col = col.push(container(line).padding([6, 4]));
    }
    card(strings::PAGE_SHORTCUTS, col)
}

fn network(app: &App) -> Element<'_, Message> {
    column![wifi(app), bluetooth(app)].spacing(16).into()
}

fn wifi(app: &App) -> Element<'_, Message> {
    let net = &app.net;
    if !net.has_wifi {
        return card(strings::WIFI, hint(strings::NO_WIFI));
    }
    let enabled = net.wifi_enabled.unwrap_or(false);
    let status = match &net.status {
        None => strings::LOADING.to_string(),
        Some(NetworkStatus::Disconnected | NetworkStatus::Unknown) => {
            strings::NOT_CONNECTED.to_string()
        }
        Some(s) => format!("{} {}", strings::CONNECTED_TO, s.label()),
    };
    let mut col = column![
        widgets::switch_row(strings::WIFI, enabled, Message::WifiToggle),
        muted(status),
    ]
    .spacing(12);

    if enabled {
        col = col.push(
            row![
                text(strings::NETWORKS).size(13).font(SEMIBOLD),
                Space::new().width(Length::Fill),
                small_button(strings::SCAN, Some(Message::WifiScan)),
            ]
            .align_y(Alignment::Center),
        );
        if app.access_points.is_empty() {
            col = col.push(hint(strings::NO_NETWORKS));
        }
        for ap in app.access_points.iter().take(MAX_NETWORKS) {
            let selected = app.selected_ap.as_deref() == Some(ap.ssid.as_str());
            let mut line = row![
                icons::symbolic(
                    symbolic::WIFI,
                    15.0,
                    if ap.active {
                        palette::accent()
                    } else {
                        palette::TEXT_MUTED
                    }
                ),
                text(truncate(&ap.ssid, 40)).size(13).width(Length::Fill),
            ]
            .spacing(10)
            .align_y(Alignment::Center);
            if ap.secured {
                line = line.push(icons::symbolic(symbolic::LOCK, 12.0, palette::TEXT_DIM));
            }
            line = line.push(
                text(format!("{}%", ap.strength))
                    .size(12)
                    .style(theme::text_color(palette::TEXT_DIM)),
            );
            if ap.active {
                line = line.push(icons::symbolic(symbolic::CHECK, 14.0, palette::accent()));
            }
            col = col.push(
                button(line)
                    .width(Length::Fill)
                    .padding([8, 12])
                    .style(theme::list_row(selected || ap.active))
                    .on_press_maybe(
                        (!ap.active && !app.wifi_busy).then(|| Message::ApPick(ap.ssid.clone())),
                    ),
            );
            let needs_password = ap.secured && !ap.known;
            if selected && needs_password {
                let mut input = text_input(strings::PASSWORD, &app.password)
                    .secure(true)
                    .on_input(Message::Password)
                    .padding([8, 10])
                    .size(13)
                    .style(theme::password_input(app.wifi_error.is_some()));
                if !app.wifi_busy {
                    input = input.on_submit(Message::WifiConnect);
                }
                col = col.push(
                    row![
                        input,
                        button(
                            text(if app.wifi_busy {
                                strings::CONNECTING
                            } else {
                                strings::CONNECT
                            })
                            .font(SEMIBOLD)
                        )
                        .padding([7, 16])
                        .style(theme::accent_button)
                        .on_press_maybe((!app.wifi_busy).then_some(Message::WifiConnect)),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                );
            } else if selected && app.wifi_busy {
                col = col.push(hint(strings::CONNECTING));
            }
            if selected && let Some(err) = &app.wifi_error {
                col = col.push(
                    text(truncate(err, 160))
                        .size(12)
                        .style(theme::text_color(palette::DANGER)),
                );
            }
        }
    }
    card(strings::WIFI, col)
}

fn bluetooth(app: &App) -> Element<'_, Message> {
    let bt = &app.net.bluetooth;
    if bt.adapter.is_none() {
        return card(strings::BLUETOOTH, hint(strings::NO_BLUETOOTH));
    }
    let mut col = column![widgets::switch_row(
        strings::BLUETOOTH,
        bt.powered,
        Message::BtPower
    )]
    .spacing(12);
    if !bt.powered {
        return card(strings::BLUETOOTH, col);
    }

    col = col.push(text(strings::MY_DEVICES).size(13).font(SEMIBOLD));
    if bt.devices.is_empty() {
        col = col.push(hint(strings::NO_DEVICES));
    }
    for dev in &bt.devices {
        let busy = app.bt_busy.contains(&dev.path);
        let state = if dev.connected {
            strings::CONNECTED
        } else {
            strings::PAIRED
        };
        let mut detail = state.to_string();
        if let Some(b) = dev.battery {
            detail = format!("{detail} · {b}%");
        }
        let (label, action) = if dev.connected {
            (strings::DISCONNECT, BtAction::Disconnect)
        } else {
            (strings::CONNECT, BtAction::Connect)
        };
        col = col.push(device_row(
            &dev.name,
            detail,
            dev.connected,
            vec![
                small_button(
                    label,
                    (!busy).then(|| Message::BtDevice(dev.path.clone(), action)),
                ),
                small_button(
                    strings::FORGET,
                    (!busy).then(|| Message::BtDevice(dev.path.clone(), BtAction::Forget)),
                ),
            ],
        ));
    }

    col = col.push(
        row![
            text(strings::AVAILABLE).size(13).font(SEMIBOLD),
            Space::new().width(Length::Fill),
            small_button(
                if app.bt_scanning {
                    strings::SEARCHING
                } else {
                    strings::SEARCH_DEVICES
                },
                (!app.bt_scanning).then_some(Message::BtScan)
            ),
        ]
        .align_y(Alignment::Center),
    );
    for dev in &bt.available {
        let busy = app.bt_busy.contains(&dev.path);
        let detail = dev.rssi.map(|r| format!("{r} dBm")).unwrap_or_default();
        col = col.push(device_row(
            &dev.name,
            detail,
            false,
            vec![small_button(
                strings::PAIR,
                (!busy).then(|| Message::BtDevice(dev.path.clone(), BtAction::Pair)),
            )],
        ));
    }
    card(strings::BLUETOOTH, col)
}

fn device_row<'a>(
    name: &str,
    detail: String,
    connected: bool,
    actions: Vec<Element<'a, Message>>,
) -> Element<'a, Message> {
    let mut line = row![
        icons::symbolic(
            symbolic::BLUETOOTH,
            15.0,
            if connected {
                palette::accent()
            } else {
                palette::TEXT_MUTED
            }
        ),
        column![
            text(truncate(name, 40)).size(13),
            text(detail)
                .size(11)
                .style(theme::text_color(palette::TEXT_DIM)),
        ]
        .spacing(1)
        .width(Length::Fill),
    ]
    .spacing(10)
    .align_y(Alignment::Center);
    for a in actions {
        line = line.push(a);
    }
    container(line)
        .padding([6, 10])
        .style(theme::section)
        .into()
}

// ---------------------------------------------------------------------------
// 6. About
// ---------------------------------------------------------------------------

fn about(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
        .width(Length::Fixed(64.0))
        .height(Length::Fixed(64.0))
        .opacity(o);
    let header = container(
        row![
            logo,
            column![
                text(strings::OS_NAME).size(28).font(LIGHT),
                container(
                    text(format!("koon-shell v{}", env!("CARGO_PKG_VERSION")))
                        .size(12)
                        .font(Font::MONOSPACE)
                        .style(theme::text_color(palette::accent())),
                )
                .padding([3, 10])
                .style(theme::badge),
            ]
            .spacing(6),
        ]
        .spacing(18)
        .align_y(Alignment::Center),
    )
    .padding(18)
    .width(Length::Fill)
    .style(theme::glass_card);

    let hardware: Element<'_, Message> = match &app.sys {
        None => hint(strings::LOADING),
        Some(s) => {
            let cpu = if s.threads > 0 {
                format!("{} ({} threads)", s.cpu, s.threads)
            } else {
                s.cpu.clone()
            };
            let mut rows = vec![
                info_row(strings::OS, s.os.clone()),
                info_row(strings::KERNEL, s.kernel.clone()),
                info_row(strings::HOSTNAME, s.hostname.clone()),
                info_row(strings::CPU, cpu),
            ];
            for gpu in &s.gpus {
                rows.push(info_row(strings::GPU, gpu.clone()));
            }
            rows.push(info_row(strings::MEMORY, s.memory_label()));
            column(rows).spacing(8).into()
        }
    };

    let mut secure_boot = column![
        text(strings::SECURE_BOOT_BODY)
            .size(13)
            .style(theme::text_color(palette::TEXT_MUTED)),
        row![
            container(text(SECURE_BOOT_COMMAND).font(Font::MONOSPACE).size(13))
                .padding([4, 10])
                .style(theme::pill),
            container(
                row![
                    text(strings::MOK_PASSWORD_LABEL).size(12),
                    text(strings::MOK_PASSWORD)
                        .font(Font::MONOSPACE)
                        .size(13)
                        .style(theme::text_color(palette::accent())),
                ]
                .spacing(6)
                .align_y(Alignment::Center),
            )
            .padding([4, 10])
            .style(theme::badge),
        ]
        .spacing(8)
        .align_y(Alignment::Center),
        button(
            row![
                icons::symbolic(symbolic::LOCK, 14.0, palette::BASE),
                text(strings::ENROLL).font(SEMIBOLD)
            ]
            .spacing(8)
            .align_y(Alignment::Center)
        )
        .padding([8, 18])
        .style(theme::accent_button)
        .on_press_maybe(app.has_ujust.then_some(Message::EnrollKey)),
    ]
    .spacing(12);
    if !app.has_ujust {
        secure_boot = secure_boot.push(hint(strings::NO_UJUST));
    }

    let link = |icon: &'static [u8], label: &'static str, url: &'static str| {
        button(
            row![
                icons::symbolic(icon, 14.0, palette::TEXT),
                text(label).size(13),
                icons::symbolic(symbolic::EXTERNAL, 12.0, palette::TEXT_DIM),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding([8, 14])
        .style(theme::tile(false))
        .on_press(Message::OpenUrl(url))
    };
    let links = row![
        link(symbolic::CODE, strings::GITHUB, GITHUB_URL),
        link(symbolic::HEART, strings::KOFI, KOFI_URL),
        link(symbolic::HEART, strings::KREOSUS, KREOSUS_URL),
    ]
    .spacing(10);

    column![
        header,
        card(strings::HARDWARE, hardware),
        card(strings::SECURE_BOOT, secure_boot),
        card(strings::PROJECT, links),
    ]
    .spacing(16)
    .into()
}

fn info_row<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    row![
        text(label)
            .size(13)
            .style(theme::text_color(palette::TEXT_MUTED))
            .width(Length::Fixed(150.0)),
        text(value).size(13),
    ]
    .spacing(12)
    .into()
}
