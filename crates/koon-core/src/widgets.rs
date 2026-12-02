//! Reusable Kōon Dark widgets built from [`crate::theme`] styles.
//!
//! Quick Settings, the notification centre, the lock screen and the greeter
//! compose their UIs from these so tiles, sliders, clocks and avatars look
//! the same everywhere. Everything is generic over the component's message
//! type.

use std::path::Path;

use chrono::{DateTime, Local, Locale};
use iced::widget::{
    Space, button, column, container, image, progress_bar, row, slider, stack, text, text_input,
    toggler,
};
use iced::{Alignment, ContentFit, Element, Font, Length, font};

use crate::dbus::mpris::{MediaCommand, MediaInfo, PlaybackStatus};
use crate::icons::{self, symbolic};
use crate::theme::{self, palette};

/// Semibold variant of the default font.
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

/// Light variant of the default font (large clocks).
pub const LIGHT: Font = Font {
    weight: font::Weight::Light,
    ..Font::DEFAULT
};

/// Shorten `s` to at most `max` characters, ending with `…` if cut.
pub fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

/// Rounded glass card around `content` (popovers, toasts, lock-screen boxes).
pub fn glass_card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> container::Container<'a, M> {
    container(content).style(theme::glass_card)
}

/// Faint inner panel (groups rows inside a glass card).
pub fn section<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> container::Container<'a, M> {
    container(content).padding(10).style(theme::section)
}

/// Height of a [`toggle_tile`], for surfaces that size themselves.
pub const TILE_HEIGHT: f32 = 60.0;

/// Quick-toggle tile: icon, title and status line. Clicking the tile sends
/// `on_toggle`; if `on_more` is given a chevron opens a detail view.
pub fn toggle_tile<'a, M: Clone + 'a>(
    icon: &'static [u8],
    title: &'a str,
    status: String,
    active: bool,
    on_toggle: Option<M>,
    on_more: Option<M>,
) -> Element<'a, M> {
    let tint = if active {
        palette::ACCENT
    } else {
        palette::TEXT_MUTED
    };
    let labels = column![
        text(title).size(13).font(SEMIBOLD),
        text(truncate(&status, 22))
            .size(11)
            .color(palette::TEXT_MUTED)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1);
    let main = button(
        row![icons::symbolic(icon, 18.0, tint), labels]
            .spacing(10)
            .align_y(Alignment::Center),
    )
    .width(Length::Fill)
    .height(Length::Fixed(TILE_HEIGHT))
    .padding([8, 12])
    .style(theme::tile(active))
    .on_press_maybe(on_toggle);

    match on_more {
        None => main.into(),
        Some(more) => row![
            main,
            button(
                container(icons::symbolic(
                    symbolic::CHEVRON_RIGHT,
                    14.0,
                    palette::TEXT_MUTED
                ))
                .center(Length::Fill)
            )
            .width(Length::Fixed(30.0))
            .height(Length::Fixed(TILE_HEIGHT))
            .padding(0)
            .style(theme::tile(active))
            .on_press(more),
        ]
        .spacing(2)
        .into(),
    }
}

/// Height of a [`slider_row`].
pub const SLIDER_ROW_HEIGHT: f32 = 36.0;

/// Icon (optionally clickable, e.g. mute) + 0–100 slider + percentage.
pub fn slider_row<'a, M: Clone + 'a>(
    icon: &'static [u8],
    value: u8,
    dimmed: bool,
    on_icon: Option<M>,
    on_change: impl Fn(u8) -> M + 'a,
    on_release: M,
) -> Element<'a, M> {
    let color = if dimmed {
        palette::TEXT_DIM
    } else {
        palette::TEXT
    };
    let icon = button(icons::symbolic(icon, 16.0, color))
        .padding(6)
        .style(theme::ghost_button)
        .on_press_maybe(on_icon);
    row![
        icon,
        slider(0..=100u8, value.min(100), on_change)
            .on_release(on_release)
            .height(18)
            .style(theme::slider),
        text(format!("{value}%"))
            .size(12)
            .color(palette::TEXT_MUTED)
            .width(Length::Fixed(38.0))
            .align_x(Alignment::End),
    ]
    .spacing(8)
    .height(Length::Fixed(SLIDER_ROW_HEIGHT))
    .align_y(Alignment::Center)
    .into()
}

/// A labelled on/off switch row.
pub fn switch_row<'a, M: Clone + 'a>(
    label: &'a str,
    on: bool,
    on_toggle: impl Fn(bool) -> M + 'a,
) -> Element<'a, M> {
    row![
        text(label).size(13),
        Space::new().width(Length::Fill),
        toggler(on)
            .on_toggle(on_toggle)
            .size(18)
            .style(theme::toggler),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// Thin progress bar for `fraction` in `0.0..=1.0`.
pub fn progress<'a, M: 'a>(fraction: f32, girth: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, fraction.clamp(0.0, 1.0))
        .girth(Length::Fixed(girth))
        .style(theme::progress)
        .into()
}

/// Big typographic clock with the localised date underneath.
pub fn clock_header<'a, M: 'a>(
    now: &DateTime<Local>,
    locale: Locale,
    time_format: &str,
    date_format: &str,
    time_size: f32,
) -> Element<'a, M> {
    column![
        text(now.format(time_format).to_string())
            .size(time_size)
            .font(LIGHT),
        text(now.format_localized(date_format, locale).to_string())
            .size((time_size / 4.5).max(14.0))
            .color(palette::TEXT_MUTED),
    ]
    .spacing(0)
    .align_x(Alignment::Center)
    .into()
}

/// Round avatar: the image at `path`, or `initial` on a placeholder disc.
pub fn avatar<'a, M: 'a>(path: Option<&Path>, initial: char, size: f32) -> Element<'a, M> {
    match path {
        Some(p) => image(image::Handle::from_path(p))
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(size / 2.0)
            .into(),
        None => container(text(initial.to_string()).size(size * 0.42).font(SEMIBOLD))
            .center(Length::Fixed(size))
            .style(theme::avatar_frame(size))
            .into(),
    }
}

/// Height of a [`media_card`].
pub const MEDIA_CARD_HEIGHT: f32 = 76.0;

/// Now-playing card: album art, title/artist and Previous/Play/Next.
pub fn media_card<'a, M: Clone + 'a>(
    info: &MediaInfo,
    on_command: impl Fn(MediaCommand) -> M + 'a,
) -> Element<'a, M> {
    const ART: f32 = 52.0;
    let art: Element<'a, M> = match &info.art {
        Some(path) => image(image::Handle::from_path(path))
            .width(Length::Fixed(ART))
            .height(Length::Fixed(ART))
            .content_fit(ContentFit::Cover)
            .border_radius(theme::metrics::RADIUS)
            .into(),
        None => container(icons::symbolic(symbolic::MUSIC, 22.0, palette::ACCENT))
            .center(Length::Fixed(ART))
            .style(theme::section)
            .into(),
    };
    let title = if info.title.is_empty() {
        info.identity.clone()
    } else {
        info.title.clone()
    };
    let subtitle = if info.artist.is_empty() {
        info.identity.clone()
    } else {
        info.artist.clone()
    };
    let labels = column![
        text(truncate(&title, 30))
            .size(13)
            .font(SEMIBOLD)
            .wrapping(text::Wrapping::None),
        text(truncate(&subtitle, 34))
            .size(12)
            .color(palette::TEXT_MUTED)
            .wrapping(text::Wrapping::None),
    ]
    .spacing(2)
    .width(Length::Fill);

    let control = |icon: &'static [u8], cmd: MediaCommand, enabled: bool| {
        button(
            container(icons::symbolic(
                icon,
                14.0,
                if enabled {
                    palette::TEXT
                } else {
                    palette::TEXT_DIM
                },
            ))
            .center(Length::Fixed(30.0)),
        )
        .padding(0)
        .style(theme::round_button)
        .on_press_maybe(enabled.then(|| on_command(cmd)))
    };
    let play_icon = if info.status == PlaybackStatus::Playing {
        symbolic::PAUSE
    } else {
        symbolic::PLAY
    };
    let controls = row![
        control(
            symbolic::PREVIOUS,
            MediaCommand::Previous,
            info.can_go_previous
        ),
        control(play_icon, MediaCommand::PlayPause, true),
        control(symbolic::NEXT, MediaCommand::Next, info.can_go_next),
    ]
    .spacing(6)
    .align_y(Alignment::Center);

    container(
        row![art, labels, controls]
            .spacing(12)
            .align_y(Alignment::Center),
    )
    .padding(12)
    .height(Length::Fixed(MEDIA_CARD_HEIGHT))
    .width(Length::Fill)
    .style(theme::section)
    .into()
}

/// Small rounded status chip with an icon and a label.
pub fn status_pill<'a, M: 'a>(
    icon: &'static [u8],
    label: String,
    color: iced::Color,
) -> Element<'a, M> {
    container(
        row![
            icons::symbolic(icon, 14.0, color),
            text(label).size(12).color(color)
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .style(theme::pill)
    .into()
}

// ---------------------------------------------------------------------------
// Lock screen / greeter
// ---------------------------------------------------------------------------

/// Full-screen background: the wallpaper under a dark scrim, or the Kōon
/// gradient. Always opaque.
pub fn backdrop<'a, M: 'a>(
    wallpaper: Option<&Path>,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    let content = container(content).width(Length::Fill).height(Length::Fill);
    match wallpaper {
        Some(path) => stack![
            container(
                image(image::Handle::from_path(path))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .content_fit(ContentFit::Cover)
            )
            .style(theme::backdrop),
            content.style(theme::scrim),
        ]
        .into(),
        None => content.style(theme::backdrop).into(),
    }
}

/// Width of the password field on the lock screen and greeter.
pub const PASSWORD_WIDTH: f32 = 320.0;

/// Password entry with a round submit button. `error` paints it red;
/// `busy` disables it while PAM / greetd is checking.
#[allow(clippy::too_many_arguments)]
pub fn password_field<'a, M: Clone + 'a>(
    id: iced::widget::Id,
    placeholder: &'a str,
    value: &'a str,
    error: bool,
    busy: bool,
    on_input: impl Fn(String) -> M + 'a,
    on_submit: M,
) -> Element<'a, M> {
    let mut input = text_input(placeholder, value)
        .id(id)
        .secure(true)
        .padding([12, 16])
        .size(15)
        .style(theme::password_input(error));
    if !busy {
        input = input.on_input(on_input).on_submit(on_submit.clone());
    }
    let submit = button(
        container(icons::symbolic(
            symbolic::ARROW_RIGHT,
            16.0,
            if busy {
                palette::TEXT_DIM
            } else {
                palette::TEXT
            },
        ))
        .center(Length::Fixed(40.0)),
    )
    .padding(0)
    .style(theme::round_button)
    .on_press_maybe((!busy && !value.is_empty()).then_some(on_submit));
    row![input, submit]
        .spacing(8)
        .width(Length::Fixed(PASSWORD_WIDTH + 48.0))
        .align_y(Alignment::Center)
        .into()
}

/// "Caps Lock is on" warning chip.
pub fn caps_lock_warning<'a, M: 'a>(label: &'a str) -> Element<'a, M> {
    container(
        row![
            icons::symbolic(symbolic::ALERT, 13.0, palette::WARNING),
            text(label).size(12)
        ]
        .spacing(6)
        .align_y(Alignment::Center),
    )
    .padding([4, 10])
    .style(theme::warning_pill)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncates_by_chars() {
        assert_eq!(truncate("Kōon", 10), "Kōon");
        assert_eq!(truncate("Şımarık Egehan", 8), "Şımarık…");
    }
}
