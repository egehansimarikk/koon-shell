//! Reusable Kōon Dark widgets built from [`crate::theme`] styles.
//!
//! Quick Settings, the notification centre, the lock screen and the greeter
//! compose their UIs from these so tiles, sliders, clocks and avatars look
//! the same everywhere. Everything is generic over the component's message
//! type, and everything fades with an [`anim::opacity`] group (images take
//! their opacity as a parameter).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local, Locale};
use iced::advanced::text::{self as core_text, Paragraph as _};
use iced::widget::{
    Space, button, column, container, image, mouse_area, progress_bar, row, slider, stack, text,
    text_input, toggler,
};
use iced::{Alignment, ContentFit, Element, Font, Length, font, widget};

use crate::anim;
use crate::dbus::battery::Battery;
use crate::dbus::mpris::{MediaCommand, MediaInfo, PlaybackStatus};
use crate::dbus::network::NetworkStatus;
use crate::icons::{self, symbolic};
use crate::theme::{self, metrics, palette};
use crate::users::UserAccount;

type Paragraph = <iced::Renderer as core_text::Renderer>::Paragraph;

/// Semibold variant of the default font.
pub const SEMIBOLD: Font = Font {
    weight: font::Weight::Semibold,
    ..Font::DEFAULT
};

/// Medium variant of the default font (small labels, panel items).
pub const MEDIUM: Font = Font {
    weight: font::Weight::Medium,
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

/// Line height of body text ([`fit_lines`] measures with it).
pub fn line_height(size: f32) -> f32 {
    // 11/14, 12/16, 13/18, 15/20, 20/26 (`DESIGN.md` § 3).
    match size {
        s if s <= metrics::FONT_XS => 14.0,
        s if s <= metrics::FONT_SM => 16.0,
        s if s <= metrics::FONT_MD => 18.0,
        s if s <= metrics::FONT_LG => 20.0,
        s => (s * 1.3).round(),
    }
}

/// Shorten `s` (ending with `…` if cut) until it takes at most `max_lines`
/// lines at `width`, and tell how many it takes. Lays the text out, so call
/// it when the text arrives, not in `view`.
pub fn fit_lines(s: &str, size: f32, font: Font, width: f32, max_lines: usize) -> (String, usize) {
    let lines = |s: &str| {
        let p = Paragraph::with_text(core_text::Text {
            content: s,
            bounds: iced::Size::new(width, f32::INFINITY),
            size: size.into(),
            line_height: core_text::LineHeight::Absolute(line_height(size).into()),
            font,
            align_x: core_text::Alignment::Default,
            align_y: iced::alignment::Vertical::Top,
            shaping: core_text::Shaping::Advanced,
            wrapping: core_text::Wrapping::WordOrGlyph,
        });
        (p.min_bounds().height / line_height(size)).round() as usize
    };
    if s.is_empty() {
        return (String::new(), 0);
    }
    // No line holds more than one character per 2 px.
    let cap = (width / 2.0) as usize * max_lines;
    let whole = truncate(s, cap);
    let n = lines(&whole);
    if n <= max_lines {
        return (whole, n);
    }
    let (mut fits, mut over) = (1, whole.chars().count());
    while over - fits > 1 {
        let mid = usize::midpoint(fits, over);
        if lines(&truncate(s, mid)) <= max_lines {
            fits = mid;
        } else {
            over = mid;
        }
    }
    (truncate(s, fits), max_lines)
}

/// The 4 px scrollbar that goes with [`theme::thin_scrollable`].
pub fn thin_scrollbar() -> widget::scrollable::Direction {
    widget::scrollable::Direction::Vertical(
        widget::scrollable::Scrollbar::new()
            .width(4)
            .scroller_width(4),
    )
}

/// The light along the top edge of a glass surface with corners of `radius`;
/// lay it over the card in a `stack!`.
pub fn edge_light<'a, M: 'a>(radius: f32) -> Element<'a, M> {
    let line = Space::new().width(Length::Fill).height(Length::Fixed(1.0));
    container(container(line).style(theme::edge_light))
        .padding([0.0, radius])
        .into()
}

/// A floating glass `card` ([`theme::shell_card`]) with its lit edge and a
/// `shadow` ([`theme::launcher_shadow`], [`theme::dock_shadow`]). The shadow
/// needs room in the layer surface around the card.
pub fn glass<'a, M: 'a>(
    card: impl Into<Element<'a, M>>,
    shadow: fn(&iced::Theme) -> container::Style,
) -> Element<'a, M> {
    container(stack![card.into(), edge_light(metrics::RADIUS_XL)])
        .style(shadow)
        .into()
}

/// Elevated card around `content` (popovers, menus, the drawer).
pub fn popover_card<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> container::Container<'a, M> {
    container(content).style(theme::popover_card)
}

/// Faint inner panel (groups rows inside a card).
pub fn section<'a, M: 'a>(content: impl Into<Element<'a, M>>) -> container::Container<'a, M> {
    container(content)
        .padding(metrics::SPACE_3)
        .style(theme::section)
}

/// `s` with every digit in a cell of the same width, so clocks, percentages
/// and timers don't jitter as their value changes. (Inter's digits are
/// proportional and iced has no setting for the `tnum` font feature.)
pub fn tabular<'a, M: 'a>(
    s: &str,
    size: f32,
    font: Font,
    color: iced::Color,
) -> widget::Row<'a, M> {
    let cell = digit_width(size, font);
    let label = |s: String| {
        text(s)
            .size(size)
            .font(font)
            .wrapping(text::Wrapping::None)
            .style(theme::text_color(color))
    };
    // Digits get a cell each; everything between them stays one run.
    let mut out = row![].align_y(Alignment::Center);
    let mut run = String::new();
    for c in s.chars() {
        if c.is_ascii_digit() {
            if !run.is_empty() {
                out = out.push(label(std::mem::take(&mut run)));
            }
            out = out.push(
                label(c.to_string())
                    .width(Length::Fixed(cell))
                    .align_x(Alignment::Center),
            );
        } else {
            run.push(c);
        }
    }
    if !run.is_empty() {
        out = out.push(label(run));
    }
    out
}

/// Width of the widest digit, measured once per size and weight.
fn digit_width(size: f32, font: Font) -> f32 {
    static CACHE: Mutex<Vec<(u32, font::Weight, f32)>> = Mutex::new(Vec::new());
    let key = (size.to_bits(), font.weight);
    let Ok(mut cache) = CACHE.lock() else {
        return size * 0.65;
    };
    if let Some(&(.., width)) = cache.iter().find(|(s, w, _)| (*s, *w) == key) {
        return width;
    }
    let width = ('0'..='9')
        .map(|digit| {
            let mut buffer = [0; 4];
            Paragraph::with_text(core_text::Text {
                content: &*digit.encode_utf8(&mut buffer),
                bounds: iced::Size::INFINITE,
                size: size.into(),
                line_height: core_text::LineHeight::default(),
                font,
                align_x: core_text::Alignment::Default,
                align_y: iced::alignment::Vertical::Top,
                shaping: core_text::Shaping::Basic,
                wrapping: core_text::Wrapping::None,
            })
            .min_bounds()
            .width
        })
        .fold(0.0, f32::max);
    // Whole physical pixels at 100 % scaling keep the digits crisp.
    let width = width.ceil();
    cache.push((key.0, key.1, width));
    width
}

/// Height of a [`toggle_tile`], for surfaces that size themselves.
pub const TILE_HEIGHT: f32 = 56.0;
/// Round chip behind a tile's icon.
const TILE_CHIP: f32 = 32.0;

/// Animation state of a [`toggle_tile`], from the caller's tweens.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct TileLook {
    /// 0 = off, 1 = on (a ~140 ms tween, so colours cross-fade).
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
/// `look` drives the on/off and hover colours; `on_hover(part, inside)` reports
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
    // The chevron takes its share of the width.
    let status_chars = if on_more.is_some() { 13 } else { 20 };
    let labels = column![
        text(title)
            .size(metrics::FONT_MD)
            .font(SEMIBOLD)
            .wrapping(text::Wrapping::None),
        text(truncate(&status, status_chars))
            .size(metrics::FONT_XS)
            .style(theme::text_color(palette::TEXT_SECONDARY))
            .wrapping(text::Wrapping::None),
    ]
    .spacing(1);
    let chip = container(icons::symbolic(icon, 16.0, theme::tile_icon(look.active)))
        .center(Length::Fixed(TILE_CHIP))
        .style(theme::tile_chip(look.active));
    let main = mouse_area(
        button(
            row![chip, container(labels).width(Length::Fill).clip(true)]
                .spacing(metrics::SPACE_2)
                .height(Length::Fill)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(Length::Fixed(TILE_HEIGHT))
        .padding([0, 12])
        .style(theme::tile_fade(look.active, look.hover))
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
                        palette::TEXT_SECONDARY
                    ))
                    .center(Length::Fill)
                )
                .width(Length::Fixed(28.0))
                .height(Length::Fixed(TILE_HEIGHT))
                .padding(0)
                .style(theme::tile_fade(look.active, look.more_hover))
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
/// Height of its slider, and so of the handle.
pub const SLIDER_HEIGHT: f32 = 24.0;

/// Animation state of a [`slider_row`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SliderLook {
    /// Drawn position, 0.0..=100.0 (a spring following `percent`, so the
    /// fill and thumb glide).
    pub value: f32,
    /// The level the label shows.
    pub percent: u8,
    pub dimmed: bool,
}

/// Icon (optionally clickable, e.g. mute) + 0–100 slider + percentage.
pub fn slider_row<'a, M: Clone + 'a>(
    icon: &'static [u8],
    look: SliderLook,
    on_icon: Option<M>,
    on_change: impl Fn(u8) -> M + 'a,
    on_release: M,
) -> Element<'a, M> {
    let color = if look.dimmed {
        palette::TEXT_MUTED
    } else {
        palette::TEXT
    };
    let icon = button(icons::symbolic(icon, 16.0, color))
        .padding((metrics::TARGET_PANEL - 16.0) / 2.0)
        .style(theme::ghost_button)
        .on_press_maybe(on_icon);
    let slider = slider(0.0..=100.0, look.value.clamp(0.0, 100.0), move |v: f32| {
        on_change(v.round().clamp(0.0, 100.0) as u8)
    })
    .step(1.0_f32)
    .on_release(on_release)
    .height(SLIDER_HEIGHT)
    .style(theme::slider_dimmed(look.dimmed));
    row![
        icon,
        slider,
        container(tabular(
            &format!("{}%", look.percent),
            metrics::FONT_SM,
            MEDIUM,
            palette::TEXT_SECONDARY
        ))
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
        text(label).size(metrics::FONT_MD),
        Space::new().width(Length::Fill),
        toggler(on)
            .on_toggle(on_toggle)
            .size(20)
            .style(theme::toggler),
    ]
    .align_y(Alignment::Center)
    .into()
}

/// A selectable option card: title, hint (left out if empty), check mark if
/// chosen.
pub fn choice<'a, M: Clone + 'a>(
    title: impl text::IntoFragment<'a>,
    hint_text: &'a str,
    selected: bool,
    on_press: M,
) -> Element<'a, M> {
    let mark: Element<'a, M> = if selected {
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
                .style(theme::text_color(palette::TEXT_SECONDARY)),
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
    .style(theme::choice_card(selected))
    .on_press(on_press)
    .into()
}

/// A button [`metrics::TARGET`] high, its content centred.
pub fn sized_button<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
) -> button::Button<'a, M> {
    button(container(content).center_y(Length::Fill))
        .height(Length::Fixed(metrics::TARGET))
        .padding([0.0, metrics::SPACE_3])
}

/// The primary [`sized_button`] of a card or window.
pub fn accent_button<'a, M: Clone + 'a>(
    content: impl Into<Element<'a, M>>,
    on_press: Option<M>,
) -> Element<'a, M> {
    sized_button(content)
        .padding([0.0, metrics::SPACE_4])
        .style(theme::accent_button)
        .on_press_maybe(on_press)
        .into()
}

/// Thin progress bar for `fraction` in `0.0..=1.0`.
pub fn progress<'a, M: 'a>(fraction: f32, girth: f32) -> Element<'a, M> {
    progress_bar(0.0..=1.0, fraction.clamp(0.0, 1.0))
        .girth(Length::Fixed(girth))
        .style(theme::progress)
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
            .border_radius(theme::metrics::RADIUS_MD)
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
            .style(theme::text_color(palette::TEXT_SECONDARY))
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
                    palette::TEXT_MUTED
                },
            ))
            .center(Length::Fixed(32.0)),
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
    .spacing(8)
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
        .spacing(8)
        .align_y(Alignment::Center),
    )
    .padding([4, 12])
    .style(theme::pill)
    .into()
}

// ---------------------------------------------------------------------------
// Lock screen / greeter
// ---------------------------------------------------------------------------

/// Full-screen background: the wallpaper under a dark scrim, or a gradient
/// with a hint of the accent. Always opaque.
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

/// Animation and state of a [`password_field`].
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct PasswordLook {
    /// Paint the frame red (after a failed attempt).
    pub error: bool,
    /// PAM / greetd is checking: input disabled, spinner in the button.
    pub busy: bool,
    /// Accent focus frame, 0..1 (from an [`crate::anim::Tween`]).
    pub focus: f32,
    /// Show the typed characters instead of dots.
    pub revealed: bool,
    /// Spinner angle in radians while `busy`.
    pub spin: f32,
}

/// Height of a [`password_entry`].
pub const PASSWORD_HEIGHT: f32 = 40.0;

/// The framed password input shared by the lock screen, the greeter and the
/// polkit dialog: `look.focus` fades the frame into the accent, `look.error`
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
        .padding([0.0, metrics::SPACE_3])
        .size(metrics::FONT_LG)
        .width(Length::Fill)
        .style(theme::bare_input);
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
                container(icons::symbolic(eye, 16.0, palette::TEXT_SECONDARY))
                    .center(Length::Fixed(metrics::TARGET)),
            )
            .padding(0)
            .style(theme::ghost_button)
            .on_press(on_reveal),
        );
    }
    // The eye button keeps the same 2 px to all three edges.
    container(inner)
        .padding(2)
        .height(Length::Fixed(PASSWORD_HEIGHT))
        .align_y(Alignment::Center)
        .style(theme::field_frame(look.focus, look.error))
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
    .width(Length::Fill);
    let glyph = if look.busy {
        icons::symbolic_rotated(symbolic::SPINNER, 18.0, palette::accent(), look.spin)
    } else {
        let color = if value.is_empty() {
            palette::TEXT_MUTED
        } else {
            palette::accent_on()
        };
        icons::symbolic(symbolic::ARROW_RIGHT, 16.0, color)
    };
    let submit = button(container(glyph).center(Length::Fixed(PASSWORD_HEIGHT)))
        .padding(0)
        .style(theme::round_accent_button)
        .on_press_maybe((!look.busy && !value.is_empty()).then_some(on_submit));
    row![field, submit]
        .spacing(metrics::SPACE_2)
        .width(Length::Fill)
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

/// The lock screen's display clock: large time with the localised date
/// underneath.
pub fn display_clock<'a, M: 'a>(
    now: &DateTime<Local>,
    locale: Locale,
    time_format: &str,
    date_format: &str,
    time_size: f32,
) -> Element<'a, M> {
    column![
        tabular(
            &now.format(time_format).to_string(),
            time_size,
            SEMIBOLD,
            palette::TEXT
        ),
        text(now.format_localized(date_format, locale).to_string())
            .size(metrics::FONT_LG)
            .style(theme::text_color(palette::TEXT_SECONDARY)),
    ]
    .spacing(2)
    .align_x(Alignment::Center)
    .into()
}

/// [`avatar`] inside a thin accent ring.
pub fn avatar_ringed<'a, M: 'a>(path: Option<&Path>, initial: char, size: f32) -> Element<'a, M> {
    let inner: Element<'a, M> = match path {
        Some(_) => avatar(path, initial, size),
        None => container(
            text(initial.to_uppercase().to_string())
                .size(size * 0.42)
                .font(SEMIBOLD),
        )
        .center(Length::Fixed(size))
        .style(theme::avatar_frame(size))
        .into(),
    };
    container(inner).padding(4).style(theme::avatar_ring).into()
}

/// [`status_pill`] directly on the wallpaper (lock screen).
pub fn glass_pill<'a, M: 'a>(
    icon: &'static [u8],
    label: String,
    color: iced::Color,
) -> Element<'a, M> {
    container(
        row![
            icons::symbolic(icon, 16.0, color),
            text(label)
                .size(metrics::FONT_SM)
                .font(MEDIUM)
                .style(theme::text_color(color))
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center),
    )
    .center_y(Length::Fixed(metrics::TARGET_PANEL))
    .padding([0.0, metrics::SPACE_3])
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
                .center_y(Length::Fixed(metrics::TARGET))
                .padding([0.0, metrics::SPACE_3]),
        )
        .padding(0)
        .style(theme::glass_button(armed))
        .on_press(on_press),
    )
    .into()
}

/// The line below a password field: the error, else that Caps Lock is on,
/// else `info`. An error keeps the Caps Lock note, its likely cause. The
/// height is reserved, so nothing jumps.
pub fn auth_status<'a, M: 'a>(
    error: Option<&str>,
    caps_lock: Option<&str>,
    info: Option<&str>,
) -> Element<'a, M> {
    let (icon, message, color) = match (error, caps_lock, info) {
        (Some(error), None, _) => (symbolic::ALERT, truncate(error, 58), palette::DANGER),
        (Some(error), Some(caps), _) => (
            symbolic::ALERT,
            format!("{} · {caps}", truncate(error, 36)),
            palette::DANGER,
        ),
        (None, Some(caps), _) => (symbolic::ALERT, caps.to_string(), palette::WARNING),
        (None, None, Some(info)) => (symbolic::INFO, truncate(info, 58), palette::TEXT_SECONDARY),
        (None, None, None) => {
            return Space::new()
                .height(Length::Fixed(AUTH_STATUS_HEIGHT))
                .into();
        }
    };
    container(
        row![
            icons::symbolic(icon, 14.0, color),
            text(message)
                .size(metrics::FONT_SM)
                .wrapping(text::Wrapping::None)
                .style(theme::text_color(color)),
        ]
        .spacing(metrics::SPACE_2)
        .align_y(Alignment::Center),
    )
    .height(Length::Fixed(AUTH_STATUS_HEIGHT))
    .align_y(Alignment::Center)
    .padding([0.0, metrics::SPACE_1])
    .into()
}

/// Height of [`auth_status`].
pub const AUTH_STATUS_HEIGHT: f32 = 20.0;

/// The centred card of the lock screen and greeter: who logs in, `extra`
/// (other accounts), the password `field` and its [`auth_status`].
pub fn login_card<'a, M: 'a>(
    user: Option<&UserAccount>,
    extra: Option<Element<'a, M>>,
    field: impl Into<Element<'a, M>>,
    status: Element<'a, M>,
) -> Element<'a, M> {
    const AVATAR: f32 = 80.0;
    let mut content = column![match user {
        Some(u) => avatar_ringed(u.avatar.as_deref(), u.initial(), AVATAR),
        None => avatar_ringed(None, '?', AVATAR),
    }]
    .spacing(metrics::SPACE_4)
    .align_x(Alignment::Center);
    if let Some(u) = user {
        content = content.push(
            text(truncate(&u.real_name, 32))
                .size(metrics::FONT_XL)
                .font(SEMIBOLD),
        );
    }
    if let Some(extra) = extra {
        content = content.push(extra);
    }
    content = content.push(
        column![field.into(), container(status).width(Length::Fill)].spacing(metrics::SPACE_1),
    );
    container(content)
        .width(Length::Fixed(metrics::DIALOG_WIDTH))
        .padding(iced::Padding {
            top: metrics::SPACE_6,
            right: metrics::SPACE_6,
            bottom: metrics::SPACE_4,
            left: metrics::SPACE_6,
        })
        .style(theme::login_card)
        .into()
}

/// Battery, keyboard layout and network as [`glass_pill`]s (lock screen and
/// greeter). Unknown ones are left out.
pub fn system_pills<'a, M: 'a>(
    battery: Option<Battery>,
    layout: String,
    network: &NetworkStatus,
) -> widget::Row<'a, M> {
    let mut pills = row![].spacing(metrics::SPACE_2).align_y(Alignment::Center);
    if let Some(bat) = battery {
        let color = match bat.percent {
            _ if bat.charging => palette::SUCCESS,
            0..=15 => palette::DANGER,
            16..=30 => palette::WARNING,
            _ => palette::TEXT,
        };
        pills = pills.push(glass_pill(
            symbolic::battery(bat.percent, bat.charging),
            format!("{}%", bat.percent),
            color,
        ));
    }
    pills = pills.push(glass_pill(symbolic::KEYBOARD, layout, palette::TEXT));
    if let Some((icon, color)) = network_look(network) {
        pills = pills.push(glass_pill(icon, truncate(&network.label(), 18), color));
    }
    pills
}

/// Icon and colour of the network pill (`None`: no NetworkManager, nothing
/// to say).
fn network_look(status: &NetworkStatus) -> Option<(&'static [u8], iced::Color)> {
    match status {
        NetworkStatus::Wifi { strength, .. } => Some((symbolic::wifi(*strength), palette::TEXT)),
        NetworkStatus::Wired { .. } | NetworkStatus::Other { .. } => {
            Some((symbolic::ETHERNET, palette::TEXT))
        }
        NetworkStatus::Disconnected => Some((symbolic::OFFLINE, palette::TEXT_SECONDARY)),
        NetworkStatus::Unknown => None,
    }
}

/// Lock screen and greeter: the clock at the top, the login card in the
/// centre, `bottom` and the status pills in the top right corner, each in
/// its own layer so that none moves another.
pub fn session_screen<'a, M: 'a>(
    wallpaper: Option<&Path>,
    clock: Element<'a, M>,
    card: Element<'a, M>,
    bottom: Element<'a, M>,
    status: Element<'a, M>,
) -> Element<'a, M> {
    backdrop(
        wallpaper,
        stack![
            container(clock)
                .center_x(Length::Fill)
                .padding(iced::padding::top(56)),
            container(card).center(Length::Fill),
            container(bottom)
                .center_x(Length::Fill)
                .align_bottom(Length::Fill)
                .padding(iced::padding::bottom(metrics::SPACE_6)),
            container(status)
                .align_right(Length::Fill)
                .padding(metrics::SPACE_4),
        ]
        .width(Length::Fill)
        .height(Length::Fill),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_pill_is_hidden_without_networkmanager() {
        assert!(network_look(&NetworkStatus::Unknown).is_none());
        assert!(network_look(&NetworkStatus::Disconnected).is_some());
    }

    #[test]
    fn text_is_cut_to_the_lines_there_are() {
        let fit = |s: &str, n| fit_lines(s, metrics::FONT_SM, Font::DEFAULT, 200.0, n);
        assert_eq!(fit("", 2), (String::new(), 0));
        assert_eq!(fit("Short", 2), ("Short".into(), 1));
        let long = "word ".repeat(200);
        let (cut, lines) = fit(&long, 2);
        assert_eq!(lines, 2);
        assert!(cut.ends_with('…') && cut.len() > 40, "{cut}");
        // Cut text still takes exactly the lines it was cut to.
        assert_eq!(fit(&cut, 3), (cut.clone(), 2));
        // One word wider than the card wraps inside the word.
        assert_eq!(fit(&"x".repeat(500), 1).1, 1);
    }

    #[test]
    fn truncates_by_chars() {
        assert_eq!(truncate("Kōon", 10), "Kōon");
        assert_eq!(truncate("Şımarık Egehan", 8), "Şımarık…");
    }
}
