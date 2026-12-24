//! Reusable Kōon Dark widgets built from [`crate::theme`] styles.
//!
//! Quick Settings, the notification centre, the lock screen and the greeter
//! compose their UIs from these so tiles, sliders, clocks and avatars look
//! the same everywhere. Everything is generic over the component's message
//! type, and everything fades with an [`anim::opacity`] group (images take
//! their opacity as a parameter).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use chrono::{DateTime, Local, Locale};
use iced::widget::{
    Space, button, column, container, image, mouse_area, progress_bar, row, slider, stack, svg,
    text, text_input, toggler,
};
use iced::{Alignment, ContentFit, Element, Font, Length, font};

use crate::anim;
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

/// Animation state of a [`toggle_tile`], from the caller's tweens.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TileLook {
    /// 0 = off, 1 = on (a ~180 ms tween, so colours cross-fade).
    pub active: f32,
    /// Hover of the main part, 0..1.
    pub hover: f32,
    /// Hover of the chevron part, 0..1.
    pub more_hover: f32,
}

/// The two hover targets of a [`toggle_tile`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TilePart {
    Main,
    More,
}

/// Quick-toggle tile: icon, title and status line. Clicking the tile sends
/// `on_toggle`; if `on_more` is given a chevron opens a detail view.
/// `look` drives the on/off and hover glow; `on_hover(part, inside)` reports
/// the pointer entering and leaving each part. Pressing an interactive tile
/// dips it to [`anim::PRESS_SCALE`].
pub fn toggle_tile<'a, M: Clone + 'a>(
    icon: &'static [u8],
    title: &'a str,
    status: String,
    look: TileLook,
    on_toggle: Option<M>,
    on_more: Option<M>,
    on_hover: impl Fn(TilePart, bool) -> M,
) -> Element<'a, M> {
    let interactive = on_toggle.is_some() || on_more.is_some();
    let labels = column![
        text(title).size(13).font(SEMIBOLD),
        text(truncate(&status, 22))
            .size(11)
            .style(theme::text_color(palette::TEXT_MUTED))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1);
    let main = mouse_area(
        button(
            row![
                icons::symbolic(icon, 18.0, theme::tile_icon(look.active)),
                labels
            ]
            .spacing(10)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(TILE_HEIGHT))
        .padding([8, 12])
        .style(theme::tile_glow(look.active, look.hover))
        .on_press_maybe(on_toggle),
    )
    .on_enter(on_hover(TilePart::Main, true))
    .on_exit(on_hover(TilePart::Main, false));

    let tile: Element<'a, M> = match on_more {
        None => main.into(),
        Some(more) => row![
            main,
            mouse_area(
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
                .style(theme::tile_glow(look.active, look.more_hover))
                .on_press(more),
            )
            .on_enter(on_hover(TilePart::More, true))
            .on_exit(on_hover(TilePart::More, false)),
        ]
        .spacing(2)
        .into(),
    };
    if interactive {
        anim::press(tile).into()
    } else {
        tile
    }
}

/// Height of a [`slider_row`].
pub const SLIDER_ROW_HEIGHT: f32 = 36.0;

/// Animation state of a [`slider_row`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SliderLook {
    /// Drawn position, 0.0..=100.0 (a spring following `percent`, so the
    /// fill and thumb glide).
    pub value: f32,
    /// The level the label shows.
    pub percent: u8,
    pub dimmed: bool,
    /// Pointer over the slider, 0..1: the thumb grows a little.
    pub hover: f32,
}

/// Icon (optionally clickable, e.g. mute) + 0–100 slider + percentage.
/// `on_hover(inside)` reports the pointer entering and leaving the slider.
pub fn slider_row<'a, M: Clone + 'a>(
    icon: &'static [u8],
    look: SliderLook,
    on_icon: Option<M>,
    on_change: impl Fn(u8) -> M + 'a,
    on_release: M,
    on_hover: impl Fn(bool) -> M,
) -> Element<'a, M> {
    let color = if look.dimmed {
        palette::TEXT_DIM
    } else {
        palette::TEXT
    };
    let icon = button(icons::symbolic(icon, 16.0, color))
        .padding(6)
        .style(theme::ghost_button)
        .on_press_maybe(on_icon);
    let slider = slider(0.0..=100.0, look.value.clamp(0.0, 100.0), move |v: f32| {
        on_change(v.round().clamp(0.0, 100.0) as u8)
    })
    .step(1.0_f32)
    .on_release(on_release)
    .height(20)
    .style(theme::slider_glow(look.hover));
    row![
        icon,
        mouse_area(slider)
            .on_enter(on_hover(true))
            .on_exit(on_hover(false)),
        text(format!("{}%", look.percent))
            .size(12)
            .style(theme::text_color(palette::TEXT_MUTED))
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
            .style(theme::text_color(palette::TEXT_MUTED)),
    ]
    .spacing(0)
    .align_x(Alignment::Center)
    .into()
}

/// The picture at `path`, read once per process and decoded by content:
/// iced would go by the file extension, which AccountsService icons lack.
fn avatar_handle(path: &Path) -> Option<image::Handle> {
    static CACHE: Mutex<Option<HashMap<PathBuf, Option<image::Handle>>>> = Mutex::new(None);
    let mut cache = CACHE.lock().ok()?;
    cache
        .get_or_insert_default()
        .entry(path.to_path_buf())
        .or_insert_with(|| std::fs::read(path).ok().map(image::Handle::from_bytes))
        .clone()
}

/// Round avatar: the image at `path`, or `initial` on a placeholder disc.
pub fn avatar<'a, M: 'a>(path: Option<&Path>, initial: char, size: f32) -> Element<'a, M> {
    avatar_faded(path, initial, size, 1.0)
}

/// [`avatar`] inside a fading surface: the picture takes `opacity`
/// explicitly (the placeholder fades with its group).
pub fn avatar_faded<'a, M: 'a>(
    path: Option<&Path>,
    initial: char,
    size: f32,
    opacity: f32,
) -> Element<'a, M> {
    match path.and_then(avatar_handle) {
        Some(handle) => image(handle)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(size / 2.0)
            .opacity(opacity.clamp(0.0, 1.0))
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
    media_card_faded(info, on_command, 1.0)
}

/// [`media_card`] inside a fading surface: the album art takes `opacity`
/// explicitly (everything else fades with its group).
pub fn media_card_faded<'a, M: Clone + 'a>(
    info: &MediaInfo,
    on_command: impl Fn(MediaCommand) -> M + 'a,
    opacity: f32,
) -> Element<'a, M> {
    const ART: f32 = 52.0;
    let art: Element<'a, M> = match &info.art {
        Some(path) => image(image::Handle::from_path(path))
            .width(Length::Fixed(ART))
            .height(Length::Fixed(ART))
            .content_fit(ContentFit::Cover)
            .border_radius(theme::metrics::RADIUS)
            .opacity(opacity.clamp(0.0, 1.0))
            .into(),
        None => container(icons::symbolic(symbolic::MUSIC, 22.0, palette::accent()))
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
            .style(theme::text_color(palette::TEXT_MUTED))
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
            text(label).size(12).style(theme::text_color(color))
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

/// Full-screen background like [`backdrop`], with a soft ambient light
/// (sky and indigo) behind the centre. `breath` (0..1) makes the light
/// swell and fade slightly.
pub fn ambient_backdrop<'a, M: 'a>(
    wallpaper: Option<&Path>,
    breath: f32,
    content: impl Into<Element<'a, M>>,
) -> Element<'a, M> {
    static GLOW: OnceLock<svg::Handle> = OnceLock::new();
    let handle = GLOW
        .get_or_init(|| svg::Handle::from_memory(theme::ambient_glow_svg().into_bytes()))
        .clone();
    let b = breath.clamp(0.0, 1.0);
    let glow = anim::transform(
        svg(handle)
            .width(Length::Fill)
            .height(Length::Fill)
            .content_fit(ContentFit::Fill)
            .opacity(anim::lerp(0.62, 1.0, b)),
    )
    .scale(anim::lerp(0.97, 1.04, b));
    let layered = stack![
        glow,
        container(content).width(Length::Fill).height(Length::Fill)
    ]
    .width(Length::Fill)
    .height(Length::Fill);
    backdrop(wallpaper, layered)
}

/// Width of the password field on the lock screen and greeter.
pub const PASSWORD_WIDTH: f32 = 320.0;

/// Animation and state of a [`password_field`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PasswordLook {
    /// Paint the frame red (after a failed attempt).
    pub error: bool,
    /// PAM / greetd is checking: input disabled, spinner in the button.
    pub busy: bool,
    /// Accent focus ring, 0..1 (from an [`crate::anim::Tween`]).
    pub glow: f32,
    /// Show the typed characters instead of dots.
    pub revealed: bool,
    /// Spinner angle in radians while `busy`.
    pub spin: f32,
}

/// Height of a [`password_entry`].
pub const PASSWORD_HEIGHT: f32 = 42.0;

/// The framed password input shared by the lock screen, the greeter and the
/// polkit dialog: `look.glow` fades in the accent focus ring, `look.error`
/// paints it red, `look.busy` makes it read-only. With `on_reveal` an eye
/// button inside the frame shows / hides the typed text. Set the width on
/// the returned container.
pub fn password_entry<'a, M: Clone + 'a>(
    id: iced::widget::Id,
    placeholder: &'a str,
    value: &'a str,
    look: PasswordLook,
    on_input: impl Fn(String) -> M + 'a,
    on_submit: M,
    on_reveal: Option<M>,
) -> container::Container<'a, M> {
    let mut input = text_input(placeholder, value)
        .id(id)
        .secure(!look.revealed)
        .padding([10, 14])
        .size(15)
        .width(Length::Fill)
        .style(theme::password_input_bare);
    if !look.busy {
        input = input.on_input(on_input).on_submit(on_submit);
    }
    let mut inner = row![input].align_y(Alignment::Center);
    if let Some(on_reveal) = on_reveal {
        let eye = if look.revealed {
            symbolic::EYE_OFF
        } else {
            symbolic::EYE
        };
        inner = inner.push(
            button(
                container(icons::symbolic(eye, 16.0, palette::TEXT_MUTED))
                    .center(Length::Fixed(36.0)),
            )
            .padding(0)
            .style(theme::ghost_button)
            .on_press(on_reveal),
        );
        inner = inner.push(Space::new().width(Length::Fixed(2.0)));
    }
    container(inner)
        .padding(1)
        .height(Length::Fixed(PASSWORD_HEIGHT))
        .align_y(Alignment::Center)
        .style(theme::focus_glow(look.glow, look.error))
}

/// [`password_entry`] with a round submit button. While `look.busy` (PAM /
/// greetd is checking) the submit arrow is a spinner.
pub fn password_field<'a, M: Clone + 'a>(
    id: iced::widget::Id,
    placeholder: &'a str,
    value: &'a str,
    look: PasswordLook,
    on_input: impl Fn(String) -> M + 'a,
    on_submit: M,
    on_reveal: Option<M>,
) -> Element<'a, M> {
    let field = password_entry(
        id,
        placeholder,
        value,
        look,
        on_input,
        on_submit.clone(),
        on_reveal,
    )
    .width(Length::Fixed(PASSWORD_WIDTH));
    let glyph = if look.busy {
        icons::symbolic_rotated(symbolic::SPINNER, 18.0, palette::accent(), look.spin)
    } else {
        icons::symbolic(symbolic::ARROW_RIGHT, 16.0, palette::TEXT)
    };
    let submit = button(container(glyph).center(Length::Fixed(40.0)))
        .padding(0)
        .style(theme::round_button)
        .on_press_maybe((!look.busy && !value.is_empty()).then_some(on_submit));
    row![field, submit]
        .spacing(8)
        .width(Length::Fixed(PASSWORD_WIDTH + 48.0))
        .align_y(Alignment::Center)
        .into()
}

/// Height of the buttons in dialogs and settings.
pub const DIALOG_BUTTON_HEIGHT: f32 = 36.0;

/// A full-width dialog button; `primary` ones are filled with the accent.
/// `spin` (radians) puts a spinner in front of the label of a button that
/// is disabled while it works.
pub fn dialog_button<'a, M: Clone + 'a>(
    label: &'a str,
    primary: bool,
    spin: Option<f32>,
    on_press: Option<M>,
) -> Element<'a, M> {
    let mut content = row![].spacing(8).align_y(Alignment::Center);
    if let Some(spin) = spin {
        content = content.push(icons::symbolic_rotated(
            symbolic::SPINNER,
            14.0,
            palette::accent(),
            spin,
        ));
    }
    content = content.push(text(label).size(13).font(SEMIBOLD));
    let button = button(container(content).center(Length::Fill))
        .width(Length::Fill)
        .height(Length::Fixed(DIALOG_BUTTON_HEIGHT))
        .padding(0)
        .on_press_maybe(on_press);
    if primary {
        button.style(theme::accent_button).into()
    } else {
        button.style(theme::neutral_button).into()
    }
}

/// `s` with a hair space between characters: light letter spacing for
/// large display type (iced's text has no tracking setting).
pub fn letter_spaced(s: &str) -> String {
    let mut out = String::with_capacity(s.len() * 4);
    for (i, c) in s.chars().enumerate() {
        if i > 0 {
            out.push('\u{200A}');
        }
        out.push(c);
    }
    out
}

/// The lock screen's display clock: large, light and slightly tracked
/// time with the localised date in soft grey underneath.
pub fn display_clock<'a, M: 'a>(
    now: &DateTime<Local>,
    locale: Locale,
    time_format: &str,
    date_format: &str,
    time_size: f32,
) -> Element<'a, M> {
    column![
        text(letter_spaced(&now.format(time_format).to_string()))
            .size(time_size)
            .font(LIGHT),
        text(now.format_localized(date_format, locale).to_string())
            .size((time_size / 4.6).max(14.0))
            .style(theme::text_color(palette::TEXT_MUTED)),
    ]
    .spacing(2)
    .align_x(Alignment::Center)
    .into()
}

/// [`avatar`] inside a thin accent ring; without a picture the initial
/// sits on a sky-to-indigo badge.
pub fn avatar_ringed<'a, M: 'a>(path: Option<&Path>, initial: char, size: f32) -> Element<'a, M> {
    let inner: Element<'a, M> = match path {
        Some(_) => avatar(path, initial, size),
        None => container(
            text(initial.to_uppercase().to_string())
                .size(size * 0.42)
                .font(SEMIBOLD),
        )
        .center(Length::Fixed(size))
        .style(theme::avatar_badge(size))
        .into(),
    };
    container(inner).padding(4).style(theme::avatar_ring).into()
}

/// [`status_pill`] in readable glass with a bright edge (lock screen).
pub fn glass_pill<'a, M: 'a>(
    icon: &'static [u8],
    label: String,
    color: iced::Color,
) -> Element<'a, M> {
    container(
        row![
            icons::symbolic(icon, 15.0, color),
            text(label)
                .size(13)
                .font(SEMIBOLD)
                .style(theme::text_color(color))
        ]
        .spacing(7)
        .align_y(Alignment::Center),
    )
    .padding([6, 13])
    .style(theme::glass_pill)
    .into()
}

/// Small round glass action button (lock-screen power bar). With a
/// `label` (the confirmation prompt) it widens into a capsule; `armed`
/// (0..1) tints it red.
pub fn glass_action<'a, M: Clone + 'a>(
    icon: &'static [u8],
    label: Option<&'a str>,
    armed: f32,
    on_press: M,
) -> Element<'a, M> {
    let glyph = icons::symbolic(icon, 16.0, theme::glass_button_icon(armed));
    let content: Element<'a, M> = match label {
        Some(label) => row![
            glyph,
            text(label)
                .size(13)
                .style(theme::text_color(theme::glass_button_icon(armed)))
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into(),
        None => glyph,
    };
    anim::press(
        button(
            container(content)
                .center_y(Length::Fixed(40.0))
                .padding([0, 12]),
        )
        .padding(0)
        .style(theme::glass_button(armed))
        .on_press(on_press),
    )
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

    #[test]
    fn letter_spacing_puts_hair_spaces_between_chars() {
        assert_eq!(
            letter_spaced("12:05"),
            "1\u{200A}2\u{200A}:\u{200A}0\u{200A}5"
        );
        assert_eq!(letter_spaced(""), "");
    }
}
