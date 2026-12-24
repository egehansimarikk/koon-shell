//! The settings window: the sidebar, shared building blocks and the pages
//! (Sound, Power and Startup in their own modules).
//!
//! Page content sits in an [`anim::opacity`] group (the page transition),
//! so text colours go through `theme::text_color` and images get an
//! explicit opacity.

mod power;
mod sound;
mod startup;

use iced::widget::{
    Space, button, column, container, image as img, mouse_area, row, scrollable, slider, svg, text,
    text_input, toggler,
};
use iced::{Alignment, Element, Font, Length};
use koon_core::anim;
use koon_core::config::{Accent, GLASS_OPACITY_RANGE, Motion, NotifyPosition};
use koon_core::dbus::network::NetworkStatus;
use koon_core::display::SCALES;
use koon_core::icons::{self, symbolic};
use koon_core::night_light::{self, NightLight};
use koon_core::setup::Libinput;
use koon_core::theme::{self, metrics, palette};
use koon_core::widgets::{self, SEMIBOLD, truncate};

use crate::system::{Level, SystemMessage};
use crate::{
    App, BtAction, GITHUB_URL, ICON_SIZES, KOFI_URL, KREOSUS_URL, Layout, Message, Module, Page,
    SECURE_BOOT_COMMAND, Status, TOAST_SECS, clock_flags, strings,
};

const SIDEBAR_WIDTH: f32 = 240.0;
const CONTENT_MAX: f32 = 760.0;
const THUMB_W: f32 = 140.0;
const THUMB_H: f32 = 80.0;
/// Networks listed (strongest first).
const MAX_NETWORKS: usize = 12;
/// Column of an accent swatch and its label.
const SWATCH_W: f32 = 84.0;
/// Placeholder of the custom accent field.
const ACCENT_EXAMPLE: &str = "#8ab4f8";
/// How far a page slides up while it fades in.
const PAGE_RISE: f32 = metrics::SPACE_3;
/// Id of the page's scrollable, to go back to the top on a page change.
pub const PAGE_SCROLL: &str = "page";

pub fn view(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let content = match app.page {
        Page::Network => network(app),
        Page::Display => display(app),
        Page::Sound => sound::view(app),
        Page::Power => power::view(app),
        Page::Input => input(app),
        Page::Appearance => appearance(app),
        Page::Panel => panel(app),
        Page::Dock => dock(app),
        Page::Startup => startup::view(app),
        Page::Shortcuts => shortcuts(app),
        Page::About => about(app),
    };
    let page = column![
        text(app.page.label()).size(metrics::FONT_XL).font(SEMIBOLD),
        content
    ]
    .spacing(metrics::SPACE_4)
    .max_width(CONTENT_MAX);
    let page = scrollable(
        container(page)
            .padding(iced::Padding {
                top: 0.0,
                right: metrics::SPACE_4,
                bottom: metrics::SPACE_2,
                left: metrics::SPACE_1,
            })
            .center_x(Length::Fill),
    )
    .id(PAGE_SCROLL)
    .direction(widgets::thin_scrollbar())
    .height(Length::Fill)
    .style(theme::thin_scrollable);
    let page = anim::transform(anim::opacity(page, o)).translate(0.0, (1.0 - o) * PAGE_RISE);

    row![
        sidebar(app),
        container(page)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding([metrics::SPACE_6, metrics::SPACE_5]),
    ]
    .into()
}

fn sidebar(app: &App) -> Element<'_, Message> {
    let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
        .width(Length::Fixed(28.0))
        .height(Length::Fixed(28.0));
    let header = row![
        logo,
        text(strings::HEADING.get())
            .size(metrics::FONT_LG)
            .font(SEMIBOLD)
    ]
    .spacing(metrics::SPACE_3)
    .align_y(Alignment::Center);

    let mut items = column![];
    for page in Page::ALL {
        let selected = page == app.page;
        let color = if selected {
            palette::TEXT
        } else {
            palette::TEXT_SECONDARY
        };
        let icon_color = if selected { palette::accent() } else { color };
        items = items.push(
            button(
                row![
                    icons::symbolic(page.icon(), 16.0, icon_color),
                    text(page.label())
                        .size(metrics::FONT_MD)
                        .style(theme::text_color(color)),
                ]
                .spacing(metrics::SPACE_3)
                .height(Length::Fill)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .height(Length::Fixed(metrics::TARGET))
            .padding([0.0, metrics::SPACE_3])
            .style(theme::list_row(selected))
            .on_press(Message::Page(page)),
        );
    }

    let status: Element<'_, Message> = match &app.status {
        Status::Idle => Space::new().into(),
        Status::Saved => row![
            icons::symbolic(symbolic::CHECK, 16.0, palette::SUCCESS),
            text(strings::SAVED.get())
                .size(metrics::FONT_SM)
                .style(theme::text_color(palette::TEXT_SECONDARY)),
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center)
        .into(),
        Status::Failed(err) => column![
            text(strings::SAVE_FAILED.get())
                .size(metrics::FONT_SM)
                .style(theme::text_color(palette::DANGER)),
            text(truncate(&strings::error(err), 120))
                .size(metrics::FONT_XS)
                .style(theme::text_color(palette::TEXT_MUTED)),
        ]
        .into(),
    };

    let card = container(
        column![
            header,
            scrollable(items)
                .direction(widgets::thin_scrollbar())
                .height(Length::Fill)
                .style(theme::thin_scrollable),
            status
        ]
        .spacing(metrics::SPACE_5)
        .padding(metrics::SPACE_4),
    )
    .width(Length::Fill)
    .height(Length::Fill)
    .style(theme::popover_card);
    container(card)
        .width(Length::Fixed(SIDEBAR_WIDTH))
        .height(Length::Fill)
        .padding(metrics::SPACE_3)
        .into()
}

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

/// A glass card with a title.
fn card<'a>(title: &'a str, body: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    container(
        column![
            text(title).size(metrics::FONT_LG).font(SEMIBOLD),
            body.into()
        ]
        .spacing(metrics::SPACE_3),
    )
    .padding(metrics::SPACE_4)
    .width(Length::Fill)
    .style(theme::popover_card)
    .into()
}

fn hint<'a>(s: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(s)
        .size(metrics::FONT_SM)
        .style(theme::text_color(palette::TEXT_MUTED))
        .into()
}

fn muted<'a>(s: impl text::IntoFragment<'a>) -> Element<'a, Message> {
    text(s)
        .size(metrics::FONT_MD)
        .style(theme::text_color(palette::TEXT_SECONDARY))
        .into()
}

/// A selectable option card: title, hint (left out if empty), check mark if
/// chosen.
fn choice<'a>(
    title: impl text::IntoFragment<'a>,
    hint_text: &'a str,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if selected {
        icons::symbolic(symbolic::CHECK, 16.0, palette::accent())
    } else {
        Space::new().width(Length::Fixed(16.0)).into()
    };
    let mut label = column![text(title).size(metrics::FONT_MD).font(SEMIBOLD)].width(Length::Fill);
    let two_lines = !hint_text.is_empty();
    if two_lines {
        label = label.push(
            text(hint_text)
                .size(metrics::FONT_SM)
                .style(theme::text_color(palette::TEXT_MUTED)),
        );
    }
    let height = if two_lines {
        metrics::TARGET + metrics::SPACE_4
    } else {
        metrics::TARGET
    };
    button(
        row![label, mark]
            .height(Length::Fill)
            .align_y(Alignment::Center),
    )
    .height(Length::Fixed(height))
    .padding([0.0, metrics::SPACE_3])
    .width(Length::Fill)
    .style(theme::list_row(selected))
    .on_press(on_press)
    .into()
}

/// A button [`metrics::TARGET`] high, its content centred.
fn sized_button<'a>(content: impl Into<Element<'a, Message>>) -> button::Button<'a, Message> {
    button(container(content).center_y(Length::Fill))
        .height(Length::Fixed(metrics::TARGET))
        .padding([0.0, metrics::SPACE_3])
}

/// Padding that makes a text field of body text as high as a button.
fn field_padding() -> [f32; 2] {
    // iced's default line height is 1.3.
    let line = metrics::FONT_MD * 1.3;
    [(metrics::TARGET - line) / 2.0, metrics::SPACE_3]
}

/// A label and its switch. The whole row toggles, not just the switch.
fn switch<'a>(
    label: &'a str,
    on: bool,
    on_toggle: impl Fn(bool) -> Message + 'a,
) -> Element<'a, Message> {
    let press = on_toggle(!on);
    mouse_area(
        container(widgets::switch_row(label, on, on_toggle))
            .center_y(Length::Fixed(metrics::TARGET)),
    )
    .interaction(iced::mouse::Interaction::Pointer)
    .on_press(press)
    .into()
}

/// A small selectable chip (resolutions, refresh rates, scales).
fn chip<'a>(label: String, selected: bool, on_press: Message) -> Element<'a, Message> {
    sized_button(text(label).size(metrics::FONT_SM))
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
        text(label)
            .size(metrics::FONT_MD)
            .width(Length::Fixed(150.0)),
        control.into(),
        text(value)
            .size(metrics::FONT_SM)
            .style(theme::text_color(palette::TEXT_SECONDARY))
            .width(Length::Fixed(56.0))
            .align_x(Alignment::End),
    ]
    .spacing(metrics::SPACE_3)
    .align_y(Alignment::Center)
    .into()
}

/// A volume or brightness slider in percent.
fn level_slider<'a>(label: &'a str, level: Level, percent: u8) -> Element<'a, Message> {
    slider_line(
        label,
        format!("{percent}%"),
        slider(0.0..=100.0, f32::from(percent.min(100)), move |v: f32| {
            Message::System(SystemMessage::Level(level, v.round() as u8))
        })
        .step(1.0_f32)
        .height(widgets::SLIDER_HEIGHT)
        .style(theme::slider),
    )
}

fn small_button<'a>(label: &'a str, on_press: Option<Message>) -> Element<'a, Message> {
    sized_button(text(label).size(metrics::FONT_SM))
        .style(theme::neutral_button)
        .on_press_maybe(on_press)
        .into()
}

fn accent_button<'a>(
    content: impl Into<Element<'a, Message>>,
    on_press: Option<Message>,
) -> Element<'a, Message> {
    sized_button(content)
        .padding([0.0, metrics::SPACE_4])
        .style(theme::accent_button)
        .on_press_maybe(on_press)
        .into()
}

fn icon_button<'a>(icon: &'static [u8], on_press: Option<Message>) -> Element<'a, Message> {
    let color = if on_press.is_some() {
        palette::TEXT_SECONDARY
    } else {
        palette::TEXT_MUTED
    };
    button(container(icons::symbolic(icon, 16.0, color)).center(Length::Fill))
        .width(Length::Fixed(metrics::TARGET))
        .height(Length::Fixed(metrics::TARGET))
        .padding(0)
        .style(theme::ghost_button)
        .on_press_maybe(on_press)
        .into()
}

// ---------------------------------------------------------------------------
// Appearance
// ---------------------------------------------------------------------------

fn appearance(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let a = &app.config.appearance;

    // Performance mode
    let mut performance = column![
        switch(
            strings::PERFORMANCE.get(),
            a.performance_mode,
            Message::PerformanceMode
        ),
        hint(strings::PERFORMANCE_HINT.get()),
    ]
    .spacing(metrics::SPACE_3);
    if app.light && !a.performance_mode {
        performance = performance.push(hint(strings::PERFORMANCE_AUTO.get()));
    }
    let performance = container(performance)
        .padding(metrics::SPACE_4)
        .width(Length::Fill)
        .style(theme::popover_card);

    // App style
    let style: Element<'_, Message> = match app.dark {
        None => hint(strings::NO_GSETTINGS.get()),
        Some(dark) => column![
            row![
                choice(strings::THEME_DARK.get(), "", dark, Message::Dark(true)),
                choice(strings::THEME_LIGHT.get(), "", !dark, Message::Dark(false)),
            ]
            .spacing(metrics::SPACE_3),
            hint(strings::THEME_HINT.get()),
        ]
        .spacing(metrics::SPACE_3)
        .into(),
    };
    let style = card(strings::THEME.get(), style);

    // Language
    let turkish = strings::turkish();
    let language = card(
        strings::LANGUAGE.get(),
        column![
            row![
                choice(strings::LANG_TR, "", turkish, Message::Language(true)),
                choice(strings::LANG_EN, "", !turkish, Message::Language(false)),
            ]
            .spacing(metrics::SPACE_3),
            hint(strings::LANGUAGE_HINT.get()),
        ]
        .spacing(metrics::SPACE_3),
    );

    // Wallpaper
    // A preview that is still being decoded already takes its place, so
    // nothing moves under the pointer.
    let thumbs = app.wallpapers.iter().map(|w| {
        let selected = app.wallpaper.as_deref() == Some(w.path.as_path());
        let preview: Element<'_, Message> = match &w.thumb {
            Some(handle) => img(handle.clone())
                .width(Length::Fixed(THUMB_W))
                .height(Length::Fixed(THUMB_H))
                .content_fit(iced::ContentFit::Cover)
                .border_radius(metrics::concentric(metrics::RADIUS_MD, metrics::SPACE_1))
                .opacity(o)
                .into(),
            None => Space::new()
                .width(Length::Fixed(THUMB_W))
                .height(Length::Fixed(THUMB_H))
                .into(),
        };
        button(preview)
            .padding(metrics::SPACE_1)
            .style(theme::thumbnail(selected))
            .on_press(Message::PickWallpaper(w.path.clone()))
            .into()
    });
    let grid: Element<'_, Message> = if !app.wallpapers_loaded {
        hint(strings::LOADING.get())
    } else if app.wallpapers.is_empty() {
        hint(strings::NO_WALLPAPERS.get())
    } else {
        row(thumbs)
            .spacing(metrics::SPACE_3)
            .wrap()
            .vertical_spacing(metrics::SPACE_3)
            .into()
    };
    let mut picker = row![
        text_input(strings::WALLPAPER_PATH.get(), &app.wallpaper_input)
            .on_input(Message::WallpaperPath)
            .on_submit(Message::WallpaperPathSubmit)
            .padding(field_padding())
            .size(metrics::FONT_MD)
            .style(theme::password_input(false)),
        small_button(
            strings::SET.get(),
            (!app.wallpaper_input.trim().is_empty()).then_some(Message::WallpaperPathSubmit)
        ),
    ]
    .spacing(metrics::SPACE_2)
    .align_y(Alignment::Center);
    if app.file_chooser.is_some() {
        picker = picker.push(
            sized_button(
                row![
                    icons::symbolic(symbolic::FOLDER, 16.0, palette::TEXT),
                    text(strings::CHOOSE_FILE.get()).size(metrics::FONT_SM)
                ]
                .spacing(metrics::SPACE_2)
                .align_y(Alignment::Center),
            )
            .style(theme::neutral_button)
            .on_press(Message::ChooseFile),
        );
    }
    let wallpaper = card(
        strings::WALLPAPER.get(),
        column![hint(strings::WALLPAPER_HINT.get()), grid, picker].spacing(metrics::SPACE_3),
    );

    // Accent: the presets, and the colour typed below them.
    let typed = koon_core::accent::parse_hex(&app.accent_input).map(Accent::Custom);
    let custom = match a.accent {
        Accent::Custom(_) => typed.or(Some(a.accent)),
        _ => typed,
    };
    let swatches = Accent::ALL.into_iter().chain(custom).map(|accent| {
        let selected = a.accent == accent;
        column![
            button(Space::new())
                .width(Length::Fixed(metrics::TARGET))
                .height(Length::Fixed(metrics::TARGET))
                .padding(0)
                .style(theme::swatch(swatch_color(accent), selected))
                .on_press(Message::Accent(accent)),
            text(accent_label(accent))
                .size(metrics::FONT_XS)
                .style(theme::text_color(if selected {
                    palette::TEXT
                } else {
                    palette::TEXT_SECONDARY
                })),
        ]
        .spacing(metrics::SPACE_2)
        .align_x(Alignment::Center)
        .width(Length::Fixed(SWATCH_W))
        .into()
    });
    let invalid = typed.is_none() && !app.accent_input.trim().is_empty();
    let accent = card(
        strings::ACCENT.get(),
        column![
            row(swatches)
                .spacing(metrics::SPACE_2)
                .wrap()
                .vertical_spacing(metrics::SPACE_3),
            row![
                text(strings::ACCENT_CUSTOM_LABEL.get())
                    .size(metrics::FONT_MD)
                    .width(Length::Fill),
                text_input(ACCENT_EXAMPLE, &app.accent_input)
                    .on_input(Message::AccentInput)
                    .on_submit(Message::AccentSubmit)
                    .padding(field_padding())
                    .size(metrics::FONT_MD)
                    .font(Font::MONOSPACE)
                    .width(Length::Fixed(120.0))
                    .style(theme::password_input(invalid)),
                small_button(
                    strings::SET.get(),
                    typed
                        .filter(|t| *t != a.accent)
                        .map(|_| Message::AccentSubmit)
                ),
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center),
        ]
        .spacing(metrics::SPACE_4),
    );

    // Glass: the opacity only counts while the blur is on.
    let mut glass = column![
        switch(strings::BLUR.get(), a.blur, Message::Blur),
        hint(strings::BLUR_HINT.get()),
    ]
    .spacing(metrics::SPACE_2);
    if a.blur {
        let (lo, hi) = GLASS_OPACITY_RANGE;
        let value = a.glass();
        glass = glass.push(slider_line(
            strings::GLASS_LABEL.get(),
            format!("{:.0}%", value * 100.0),
            slider(lo..=hi, value, Message::Glass)
                .step(0.01_f32)
                .on_release(Message::GlassRelease)
                .height(widgets::SLIDER_HEIGHT)
                .style(theme::slider),
        ));
    }
    let glass = card(strings::GLASS.get(), glass);

    // Motion
    let motion = card(
        strings::MOTION.get(),
        row![
            choice(
                strings::MOTION_SMOOTH.get(),
                strings::MOTION_SMOOTH_HINT.get(),
                a.motion == Motion::Smooth,
                Message::Motion(Motion::Smooth)
            ),
            choice(
                strings::MOTION_FAST.get(),
                strings::MOTION_FAST_HINT.get(),
                a.motion == Motion::Fast,
                Message::Motion(Motion::Fast)
            ),
            choice(
                strings::MOTION_REDUCED.get(),
                strings::MOTION_REDUCED_HINT.get(),
                a.motion == Motion::Reduced,
                Message::Motion(Motion::Reduced)
            ),
        ]
        .spacing(metrics::SPACE_3),
    );

    // The wallpaper card can be very long, so it comes last.
    column![
        performance,
        accent,
        glass,
        motion,
        style,
        language,
        wallpaper
    ]
    .spacing(metrics::SPACE_4)
    .into()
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
        Accent::Custom(_) => strings::ACCENT_CUSTOM,
    }
    .get()
}

// ---------------------------------------------------------------------------
// Panel & notifications
// ---------------------------------------------------------------------------

fn panel(app: &App) -> Element<'_, Message> {
    let p = &app.config.panel;
    let (h24, seconds) = clock_flags(&p.clock_format);
    let clock = card(
        strings::CLOCK.get(),
        column![
            switch(strings::CLOCK_24H.get(), h24, Message::Clock24),
            switch(strings::CLOCK_SECONDS.get(), seconds, Message::ClockSeconds),
            switch(strings::CLOCK_DATE.get(), p.show_date, Message::ShowDate),
        ]
        .spacing(metrics::SPACE_1),
    );

    let modules = card(
        strings::MODULES.get(),
        column(
            Module::ALL
                .into_iter()
                .map(|m| switch(m.label(), m.get(p), move |on| Message::Module(m, on))),
        )
        .spacing(metrics::SPACE_1),
    );

    let n = &app.config.notify;
    let dnd: Element<'_, Message> = match app.center {
        Some(center) => switch(strings::DND.get(), center.dnd, Message::Dnd),
        None => row![
            text(strings::DND.get()).size(metrics::FONT_MD),
            Space::new().width(Length::Fill),
            text(strings::NOTIFY_OFFLINE.get())
                .size(metrics::FONT_SM)
                .style(theme::text_color(palette::TEXT_MUTED)),
        ]
        .align_y(Alignment::Center)
        .into(),
    };
    let secs = (n.default_timeout_ms as f32 / 1000.0).clamp(TOAST_SECS.0, TOAST_SECS.1);
    let notifications = card(
        strings::NOTIFICATIONS.get(),
        column![
            row![
                icons::symbolic(
                    symbolic::MOON,
                    16.0,
                    if app.center.is_some_and(|c| c.dnd) {
                        palette::accent()
                    } else {
                        palette::TEXT_SECONDARY
                    }
                ),
                dnd
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center),
            hint(strings::DND_HINT.get()),
            slider_line(
                strings::TOAST_DURATION.get(),
                format!("{secs:.0} s"),
                slider(TOAST_SECS.0..=TOAST_SECS.1, secs, Message::ToastSecs)
                    .step(1.0_f32)
                    .on_release(Message::ToastRelease)
                    .height(widgets::SLIDER_HEIGHT)
                    .style(theme::slider),
            ),
            text(strings::POSITION.get()).size(metrics::FONT_MD),
            row![
                choice(
                    strings::TOP_RIGHT.get(),
                    NotifyPosition::TopRight.as_str(),
                    n.position == NotifyPosition::TopRight,
                    Message::Position(NotifyPosition::TopRight)
                ),
                choice(
                    strings::BOTTOM_RIGHT.get(),
                    NotifyPosition::BottomRight.as_str(),
                    n.position == NotifyPosition::BottomRight,
                    Message::Position(NotifyPosition::BottomRight)
                ),
            ]
            .spacing(metrics::SPACE_3),
        ]
        .spacing(metrics::SPACE_3),
    );

    column![clock, modules, notifications]
        .spacing(metrics::SPACE_4)
        .into()
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

fn dock(app: &App) -> Element<'_, Message> {
    let o = app.fade();
    let d = &app.config.dock;
    let size = f32::from(d.icon_size).clamp(ICON_SIZES.0, ICON_SIZES.1);
    let look = card(
        strings::DOCK_LOOK.get(),
        column![
            slider_line(
                strings::ICON_SIZE.get(),
                format!("{size:.0} px"),
                slider(ICON_SIZES.0..=ICON_SIZES.1, size, Message::IconSize)
                    .step(1.0_f32)
                    .on_release(Message::IconSizeRelease)
                    .height(widgets::SLIDER_HEIGHT)
                    .style(theme::slider),
            ),
            switch(
                strings::MAGNIFICATION.get(),
                d.magnification,
                Message::Magnification
            ),
            switch(
                strings::INTELLI_HIDE.get(),
                d.intelli_hide,
                Message::IntelliHide
            ),
            hint(strings::INTELLI_HIDE_HINT.get()),
        ]
        .spacing(metrics::SPACE_1),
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
            format!("{id} · {}", strings::NOT_INSTALLED.get())
        };
        container(
            row![
                icon,
                column![
                    text(truncate(&name, 40))
                        .size(metrics::FONT_MD)
                        .style(theme::text_color(if entry.is_some() {
                            palette::TEXT
                        } else {
                            palette::TEXT_MUTED
                        })),
                    text(truncate(&detail, 60))
                        .size(metrics::FONT_XS)
                        .style(theme::text_color(palette::TEXT_MUTED)),
                ]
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
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center),
        )
        .padding([metrics::SPACE_1, metrics::SPACE_3])
        .style(theme::section)
        .into()
    });
    let pinned: Element<'_, Message> = if app.pins.is_empty() {
        hint(strings::NO_PINS.get())
    } else {
        column(rows).spacing(metrics::SPACE_2).into()
    };

    column![look, card(strings::PINNED.get(), pinned)]
        .spacing(metrics::SPACE_4)
        .into()
}

// ---------------------------------------------------------------------------
// Display & night light
// ---------------------------------------------------------------------------

fn display(app: &App) -> Element<'_, Message> {
    let outputs: Element<'_, Message> = match &app.outputs {
        None => hint(strings::LOADING.get()),
        Some(Err(err)) => hint(strings::error(err)),
        Some(Ok(outputs)) => {
            let mut col = column![hint(strings::DISPLAY_HINT.get())].spacing(metrics::SPACE_4);
            for o in outputs {
                let title = if o.description.is_empty() {
                    o.name.clone()
                } else {
                    format!("{} — {}", o.name, truncate(&o.description, 48))
                };
                let Some(choice) = app.output_choice.get(&o.name).copied() else {
                    col = col.push(column![
                        text(title).size(metrics::FONT_MD).font(SEMIBOLD),
                        hint(strings::DISABLED.get())
                    ]);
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
                            match m.hz() {
                                // Virtual outputs have no refresh rate.
                                0 => "—".to_string(),
                                hz => format!("{hz} Hz"),
                            },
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
                let apply = accent_button(
                    text(if busy {
                        strings::APPLYING.get()
                    } else {
                        strings::APPLY.get()
                    })
                    .size(metrics::FONT_MD)
                    .font(SEMIBOLD),
                    (app.applying_output.is_none() && changed)
                        .then_some(Message::OutputApply(o.name.clone())),
                );
                col = col.push(
                    column![
                        text(title).size(metrics::FONT_MD).font(SEMIBOLD),
                        text(strings::RESOLUTION.get()).size(metrics::FONT_SM),
                        row(resolutions)
                            .spacing(metrics::SPACE_2)
                            .wrap()
                            .vertical_spacing(metrics::SPACE_2),
                        text(strings::REFRESH.get()).size(metrics::FONT_SM),
                        row(rates)
                            .spacing(metrics::SPACE_2)
                            .wrap()
                            .vertical_spacing(metrics::SPACE_2),
                        text(strings::SCALE.get()).size(metrics::FONT_SM),
                        row(scales).spacing(metrics::SPACE_2),
                        apply,
                    ]
                    .spacing(metrics::SPACE_2),
                );
            }
            col.into()
        }
    };

    column![
        card(strings::DISPLAYS.get(), outputs),
        night_light_card(app)
    ]
    .spacing(metrics::SPACE_4)
    .into()
}

fn night_light_card(app: &App) -> Element<'_, Message> {
    let title = strings::NIGHT_LIGHT.get();
    if !app.has_wlsunset {
        return card(title, hint(strings::NO_WLSUNSET.get()));
    }
    let night = app.night;
    let set = |night: NightLight| Message::System(SystemMessage::Night(night));
    let mut col = column![switch(title, night.enabled, move |enabled| {
        set(NightLight { enabled, ..night })
    })]
    .spacing(metrics::SPACE_3);
    if night.enabled {
        let (lo, hi) = night_light::TEMPERATURE;
        let temperature = slider(
            f32::from(lo)..=f32::from(hi),
            f32::from(night.temperature),
            move |v: f32| {
                Message::System(SystemMessage::NightPreview(NightLight {
                    temperature: v as u16,
                    ..night
                }))
            },
        )
        .step(100.0_f32)
        .on_release(Message::System(SystemMessage::NightApply))
        .height(widgets::SLIDER_HEIGHT)
        .style(theme::slider);
        col = col
            .push(slider_line(
                strings::NIGHT_TEMPERATURE.get(),
                format!("{} K", night.temperature),
                temperature,
            ))
            .push(
                row![
                    choice(
                        strings::NIGHT_SUNSET.get(),
                        strings::NIGHT_SUNSET_HINT.get(),
                        !night.all_day,
                        set(NightLight {
                            all_day: false,
                            ..night
                        })
                    ),
                    choice(
                        strings::NIGHT_ALL_DAY.get(),
                        strings::NIGHT_ALL_DAY_HINT.get(),
                        night.all_day,
                        set(NightLight {
                            all_day: true,
                            ..night
                        })
                    ),
                ]
                .spacing(metrics::SPACE_3),
            );
    }
    card(title, col)
}

// ---------------------------------------------------------------------------
// Mouse & keyboard
// ---------------------------------------------------------------------------

fn input(app: &App) -> Element<'_, Message> {
    let keyboard = card(
        strings::KEYBOARD.get(),
        row![
            choice(
                strings::LAYOUT_TR.get(),
                "tr",
                app.layout == Some(Layout::Turkish),
                Message::Layout(Layout::Turkish)
            ),
            choice(
                strings::LAYOUT_US.get(),
                "us",
                app.layout == Some(Layout::Us),
                Message::Layout(Layout::Us)
            ),
        ]
        .spacing(metrics::SPACE_3),
    );

    let p = app.libinput;
    let speed = |value: f32, with: fn(Libinput, f32) -> Libinput| {
        slider_line(
            strings::POINTER_SPEED.get(),
            format!("{value:+.1}"),
            slider(-1.0..=1.0, value, move |v| {
                Message::PointerPreview(with(p, v))
            })
            .step(0.1_f32)
            .on_release(Message::PointerSave)
            .height(widgets::SLIDER_HEIGHT)
            .style(theme::slider),
        )
    };
    let mouse = card(
        strings::MOUSE.get(),
        column![
            speed(p.mouse_speed, |p, mouse_speed| Libinput {
                mouse_speed,
                ..p
            }),
            switch(
                strings::NATURAL_SCROLL.get(),
                p.mouse_natural_scroll,
                move |mouse_natural_scroll| Message::Pointer(Libinput {
                    mouse_natural_scroll,
                    ..p
                })
            ),
        ]
        .spacing(metrics::SPACE_1),
    );
    let touchpad = card(
        strings::TOUCHPAD.get(),
        column![
            speed(p.touchpad_speed, |p, touchpad_speed| Libinput {
                touchpad_speed,
                ..p
            }),
            switch(
                strings::NATURAL_SCROLL.get(),
                p.touchpad_natural_scroll,
                move |touchpad_natural_scroll| Message::Pointer(Libinput {
                    touchpad_natural_scroll,
                    ..p
                })
            ),
            switch(
                strings::TAP_TO_CLICK.get(),
                p.tap_to_click,
                move |tap_to_click| Message::Pointer(Libinput { tap_to_click, ..p })
            ),
        ]
        .spacing(metrics::SPACE_1),
    );
    column![keyboard, mouse, touchpad]
        .spacing(metrics::SPACE_4)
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
// Shortcuts
// ---------------------------------------------------------------------------

fn shortcuts(app: &App) -> Element<'_, Message> {
    if app.keybinds.is_empty() {
        return card(
            strings::PAGE_SHORTCUTS.get(),
            hint(strings::SHORTCUTS_EMPTY.get()),
        );
    }
    let mut col = column![hint(strings::SHORTCUTS_HINT.get())].spacing(metrics::SPACE_2);
    for (i, k) in app.keybinds.iter().enumerate() {
        let editing = app.key_edit.as_ref().filter(|(at, _)| *at == i);
        let line: Element<'_, Message> = if let Some((_, typed)) = editing {
            let valid = koon_core::keybinds::valid_key(typed.trim());
            row![
                column![
                    text(strings::action(&k.action)).size(metrics::FONT_MD),
                    hint(strings::SHORTCUTS_KEY_HINT.get())
                ]
                .width(Length::Fill),
                text_input(&k.key, typed)
                    .on_input(Message::KeyInput)
                    .on_submit(Message::KeySave)
                    .padding(field_padding())
                    .size(metrics::FONT_MD)
                    .width(Length::Fixed(230.0))
                    .style(theme::password_input(!valid)),
                small_button(strings::SAVE.get(), valid.then_some(Message::KeySave)),
                small_button(strings::CANCEL.get(), Some(Message::KeyCancel)),
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center)
            .into()
        } else {
            let mut keys = row![
                text(k.pretty_key())
                    .size(metrics::FONT_MD)
                    .font(SEMIBOLD)
                    .style(theme::text_color(palette::accent()))
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center);
            if k.on_release {
                keys = keys.push(hint(strings::ON_RELEASE.get()));
            }
            row![
                text(strings::action(&k.action))
                    .size(metrics::FONT_MD)
                    .width(Length::Fill),
                keys,
                small_button(strings::EDIT.get(), Some(Message::KeyEdit(i))),
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center)
            .into()
        };
        col = col.push(container(line).padding([0.0, metrics::SPACE_1]));
    }
    card(strings::PAGE_SHORTCUTS.get(), col)
}

// ---------------------------------------------------------------------------
// Network & Bluetooth
// ---------------------------------------------------------------------------

fn network(app: &App) -> Element<'_, Message> {
    column![wifi(app), links(app), bluetooth(app)]
        .spacing(metrics::SPACE_4)
        .into()
}

/// Wired and Wi-Fi adapters with their addresses.
fn links(app: &App) -> Element<'_, Message> {
    let title = strings::CONNECTIONS.get();
    if app.net.status.is_none() {
        return card(title, hint(strings::LOADING.get()));
    }
    if app.net.links.is_empty() {
        return card(title, hint(strings::NO_LINKS.get()));
    }
    let mut col = column![].spacing(metrics::SPACE_3);
    for link in &app.net.links {
        let (icon, kind) = if link.wifi {
            (symbolic::WIFI, strings::WIFI)
        } else {
            (symbolic::ETHERNET, strings::ETHERNET)
        };
        let (color, state) = if link.connected {
            (palette::accent(), strings::CONNECTED)
        } else {
            (palette::TEXT_SECONDARY, strings::NOT_CONNECTED)
        };
        let mut rows = column![
            row![
                icons::symbolic(icon, 16.0, color),
                text(format!("{} ({})", kind.get(), link.interface))
                    .size(metrics::FONT_MD)
                    .font(SEMIBOLD)
                    .width(Length::Fill),
                hint(state.get()),
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center),
        ]
        .spacing(metrics::SPACE_2);
        for (label, value) in [
            (strings::IP, link.addresses.join(", ")),
            (strings::GATEWAY.get(), link.gateway.clone()),
            (strings::DNS, link.dns.join(", ")),
            (strings::MAC, link.mac.clone()),
        ] {
            if !value.is_empty() {
                rows = rows.push(info_row(label, value));
            }
        }
        col = col.push(rows);
    }
    card(title, col)
}

fn wifi(app: &App) -> Element<'_, Message> {
    let net = &app.net;
    if !net.has_wifi {
        return card(strings::WIFI.get(), hint(strings::NO_WIFI.get()));
    }
    let enabled = net.wifi_enabled.unwrap_or(false);
    let status = match &net.status {
        None => strings::LOADING.get().to_string(),
        Some(NetworkStatus::Disconnected | NetworkStatus::Unknown) => {
            strings::NOT_CONNECTED.get().to_string()
        }
        Some(s) => format!("{} {}", strings::CONNECTED_TO.get(), s.label()),
    };
    let mut col = column![
        switch(strings::WIFI.get(), enabled, Message::WifiToggle),
        muted(status),
    ]
    .spacing(metrics::SPACE_3);

    if enabled {
        col = col.push(
            row![
                text(strings::NETWORKS.get())
                    .size(metrics::FONT_MD)
                    .font(SEMIBOLD),
                Space::new().width(Length::Fill),
                small_button(strings::SCAN.get(), Some(Message::WifiScan)),
            ]
            .align_y(Alignment::Center),
        );
        if app.access_points.is_empty() {
            col = col.push(hint(strings::NO_NETWORKS.get()));
        }
        for ap in app.access_points.iter().take(MAX_NETWORKS) {
            let selected = app.selected_ap.as_deref() == Some(ap.ssid.as_str());
            let mut line = row![
                icons::symbolic(
                    symbolic::WIFI,
                    16.0,
                    if ap.active {
                        palette::accent()
                    } else {
                        palette::TEXT_SECONDARY
                    }
                ),
                text(truncate(&ap.ssid, 40))
                    .size(metrics::FONT_MD)
                    // The connected one is a disabled button, not a dim one.
                    .style(theme::text_color(palette::TEXT))
                    .width(Length::Fill),
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center);
            if ap.secured {
                line = line.push(icons::symbolic(symbolic::LOCK, 16.0, palette::TEXT_MUTED));
            }
            line = line.push(
                text(format!("{}%", ap.strength))
                    .size(metrics::FONT_SM)
                    .style(theme::text_color(palette::TEXT_MUTED)),
            );
            if ap.active {
                line = line.push(icons::symbolic(symbolic::CHECK, 16.0, palette::accent()));
            }
            let mut entry = row![
                sized_button(line)
                    .width(Length::Fill)
                    .style(theme::list_row(selected || ap.active))
                    .on_press_maybe(
                        (!ap.active && !app.wifi_busy).then(|| Message::ApPick(ap.ssid.clone())),
                    ),
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center);
            if ap.known {
                entry = entry.push(small_button(
                    strings::FORGET.get(),
                    (!app.wifi_busy).then(|| Message::WifiForget(ap.ssid.clone())),
                ));
            }
            col = col.push(entry);
            let needs_password = ap.secured && !ap.known;
            if selected && needs_password {
                let mut input = text_input(strings::PASSWORD.get(), &app.password)
                    .secure(true)
                    .on_input(Message::Password)
                    .padding(field_padding())
                    .size(metrics::FONT_MD)
                    .style(theme::password_input(app.wifi_error.is_some()));
                if !app.wifi_busy {
                    input = input.on_submit(Message::WifiConnect);
                }
                col = col.push(
                    row![
                        input,
                        accent_button(
                            text(if app.wifi_busy {
                                strings::CONNECTING.get()
                            } else {
                                strings::CONNECT.get()
                            })
                            .size(metrics::FONT_MD)
                            .font(SEMIBOLD),
                            (!app.wifi_busy).then_some(Message::WifiConnect)
                        ),
                    ]
                    .spacing(metrics::SPACE_2)
                    .align_y(Alignment::Center),
                );
            } else if selected && app.wifi_busy {
                col = col.push(hint(strings::CONNECTING.get()));
            }
            if selected && let Some(err) = &app.wifi_error {
                col = col.push(
                    text(truncate(&strings::error(err), 160))
                        .size(metrics::FONT_SM)
                        .style(theme::text_color(palette::DANGER)),
                );
            }
        }
    }
    card(strings::WIFI.get(), col)
}

fn bluetooth(app: &App) -> Element<'_, Message> {
    let bt = &app.net.bluetooth;
    if bt.adapter.is_none() {
        return card(strings::BLUETOOTH.get(), hint(strings::NO_BLUETOOTH.get()));
    }
    let mut col = column![switch(
        strings::BLUETOOTH.get(),
        bt.powered,
        Message::BtPower
    )]
    .spacing(metrics::SPACE_3);
    if !bt.powered {
        return card(strings::BLUETOOTH.get(), col);
    }

    col = col.push(
        text(strings::MY_DEVICES.get())
            .size(metrics::FONT_MD)
            .font(SEMIBOLD),
    );
    if bt.devices.is_empty() {
        col = col.push(hint(strings::NO_DEVICES.get()));
    }
    for dev in &bt.devices {
        let busy = app.bt_busy.contains(&dev.path);
        let state = if dev.connected {
            strings::CONNECTED.get()
        } else {
            strings::PAIRED.get()
        };
        let mut detail = state.to_string();
        if let Some(b) = dev.battery {
            detail = format!("{detail} · {b}%");
        }
        let (label, action) = if dev.connected {
            (strings::DISCONNECT.get(), BtAction::Disconnect)
        } else {
            (strings::CONNECT.get(), BtAction::Connect)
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
                    strings::FORGET.get(),
                    (!busy).then(|| Message::BtDevice(dev.path.clone(), BtAction::Forget)),
                ),
            ],
        ));
    }

    col = col.push(
        row![
            text(strings::AVAILABLE.get())
                .size(metrics::FONT_MD)
                .font(SEMIBOLD),
            Space::new().width(Length::Fill),
            small_button(
                if app.bt_scanning {
                    strings::SEARCHING.get()
                } else {
                    strings::SEARCH_DEVICES.get()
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
                strings::PAIR.get(),
                (!busy).then(|| Message::BtDevice(dev.path.clone(), BtAction::Pair)),
            )],
        ));
    }
    card(strings::BLUETOOTH.get(), col)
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
            16.0,
            if connected {
                palette::accent()
            } else {
                palette::TEXT_SECONDARY
            }
        ),
        column![
            text(truncate(name, 40)).size(metrics::FONT_MD),
            text(detail)
                .size(metrics::FONT_XS)
                .style(theme::text_color(palette::TEXT_MUTED)),
        ]
        .width(Length::Fill),
    ]
    .spacing(metrics::SPACE_3)
    .align_y(Alignment::Center);
    for a in actions {
        line = line.push(a);
    }
    container(line)
        .padding([metrics::SPACE_1, metrics::SPACE_3])
        .style(theme::section)
        .into()
}

// ---------------------------------------------------------------------------
// About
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
                text(strings::OS_NAME).size(metrics::FONT_XL).font(SEMIBOLD),
                container(
                    text(format!("koon-shell v{}", env!("CARGO_PKG_VERSION")))
                        .size(metrics::FONT_SM)
                        .font(Font::MONOSPACE)
                        .style(theme::text_color(palette::accent())),
                )
                .padding([metrics::SPACE_1, metrics::SPACE_2])
                .style(theme::badge),
            ]
            .spacing(metrics::SPACE_2),
        ]
        .spacing(metrics::SPACE_4)
        .align_y(Alignment::Center),
    )
    .padding(metrics::SPACE_4)
    .width(Length::Fill)
    .style(theme::popover_card);

    let (software, hardware): (Element<'_, Message>, Element<'_, Message>) = match &app.sys {
        None => (hint(strings::LOADING.get()), hint(strings::LOADING.get())),
        Some(s) => {
            let mut software = vec![info_row(strings::OS.get(), s.os.clone())];
            if let Some(version) = &s.image_version {
                software.push(info_row(strings::IMAGE_VERSION.get(), version.clone()));
            }
            software.push(info_row("koon-shell", env!("CARGO_PKG_VERSION").into()));
            software.push(info_row(
                "Wayfire",
                s.wayfire
                    .clone()
                    .unwrap_or_else(|| strings::NOT_INSTALLED.get().into()),
            ));
            software.push(info_row(strings::KERNEL.get(), s.kernel.clone()));
            software.push(info_row(strings::HOSTNAME.get(), s.hostname.clone()));

            let cpu = if s.threads > 0 {
                format!("{} ({} {})", s.cpu, s.threads, strings::THREADS.get())
            } else {
                s.cpu.clone()
            };
            let mut hardware = vec![info_row(strings::CPU.get(), cpu)];
            for gpu in &s.gpus {
                hardware.push(info_row(strings::GPU.get(), gpu.clone()));
            }
            hardware.push(info_row(strings::MEMORY.get(), s.memory_label()));
            (
                column(software).spacing(metrics::SPACE_2).into(),
                column(hardware).spacing(metrics::SPACE_2).into(),
            )
        }
    };

    let mut secure_boot = column![
        text(strings::SECURE_BOOT_BODY.get())
            .size(metrics::FONT_MD)
            .style(theme::text_color(palette::TEXT_SECONDARY)),
        row![
            container(
                text(SECURE_BOOT_COMMAND)
                    .font(Font::MONOSPACE)
                    .size(metrics::FONT_MD)
            )
            .padding([metrics::SPACE_1, metrics::SPACE_3])
            .style(theme::pill),
            container(
                row![
                    text(strings::PASSWORD.get()).size(metrics::FONT_SM),
                    text(strings::MOK_PASSWORD)
                        .font(Font::MONOSPACE)
                        .size(metrics::FONT_MD)
                        .style(theme::text_color(palette::accent())),
                ]
                .spacing(metrics::SPACE_2)
                .align_y(Alignment::Center),
            )
            .padding([metrics::SPACE_1, metrics::SPACE_3])
            .style(theme::badge),
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center),
        accent_button(
            row![
                icons::symbolic(
                    symbolic::LOCK,
                    16.0,
                    if app.has_ujust {
                        palette::accent_on()
                    } else {
                        palette::TEXT_MUTED
                    }
                ),
                text(strings::ENROLL.get())
                    .size(metrics::FONT_MD)
                    .font(SEMIBOLD)
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center),
            app.has_ujust.then_some(Message::EnrollKey)
        ),
    ]
    .spacing(metrics::SPACE_3);
    if !app.has_ujust {
        secure_boot = secure_boot.push(hint(strings::NO_UJUST.get()));
    }

    let link = |icon: &'static [u8], label: &'static str, url: &'static str| {
        sized_button(
            row![
                icons::symbolic(icon, 16.0, palette::TEXT),
                text(label).size(metrics::FONT_MD),
                icons::symbolic(symbolic::EXTERNAL, 16.0, palette::TEXT_MUTED),
            ]
            .spacing(metrics::SPACE_2)
            .align_y(Alignment::Center),
        )
        .style(theme::neutral_button)
        .on_press(Message::OpenUrl(url))
    };
    let links = row![
        link(symbolic::CODE, strings::GITHUB, GITHUB_URL),
        link(symbolic::HEART, strings::KOFI, KOFI_URL),
        link(symbolic::HEART, strings::KREOSUS, KREOSUS_URL),
    ]
    .spacing(metrics::SPACE_3);

    column![
        header,
        card(strings::SOFTWARE.get(), software),
        card(strings::HARDWARE.get(), hardware),
        card(strings::SECURE_BOOT.get(), secure_boot),
        card(strings::PROJECT.get(), links),
    ]
    .spacing(metrics::SPACE_4)
    .into()
}

fn info_row<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    row![
        text(label)
            .size(metrics::FONT_MD)
            .style(theme::text_color(palette::TEXT_SECONDARY))
            .width(Length::Fixed(150.0)),
        text(value).size(metrics::FONT_MD),
    ]
    .spacing(metrics::SPACE_3)
    .into()
}
