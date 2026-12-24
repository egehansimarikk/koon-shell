//! Kōon Dark: the shared colour palette and widget styles.
//!
//! The palette is intentionally small: a deep navy base, translucent
//! slate "glass" surfaces and two accents (sky and indigo). Keep the
//! decoration colours of `assets/wayfire/wayfire.ini` (`[decoration]`,
//! `[pixdecor]`, backgrounds; its header lists the mapping) in sync when
//! changing colours here so window decorations match the shell.
//!
//! The accent and the glass opacity are user settings (`[appearance]`), so
//! they are functions ([`palette::accent`], [`palette::glass`], …) read at
//! draw time rather than constants; [`apply`] sets them.
//!
//! The general-purpose styles (cards, buttons, tiles, sliders, text via
//! [`text_color`], …) honour [`crate::anim::opacity`] groups: every colour
//! passes through [`crate::anim::group_fade`] exactly once. A style built on
//! top of another one only fades the colours it adds itself.

use iced::border::Radius;
use iced::widget::{
    button, checkbox as iced_checkbox, container, progress_bar, scrollable, slider as iced_slider,
    svg, text_input, toggler as iced_toggler,
};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector, gradient};

use crate::anim::{group_fade as gf, group_opacity};

/// Build a colour from a `0xRRGGBB` literal and an alpha in `0.0..=1.0`.
pub const fn hex(rgb: u32, alpha: f32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: alpha,
    }
}

/// Raw Kōon Dark colours.
///
/// A deep navy base (`#0b0e17`), slate-tinted translucent glass
/// (`rgba(15, 20, 34, 0.82)`) with 1 px slate hairlines
/// (`rgba(148, 163, 184, 0.16)`), and two accents: sky (`#38bdf8`) and
/// indigo (`#6366f1`).
pub mod palette {
    use std::sync::atomic::{AtomicU32, Ordering};

    use super::hex;
    use crate::accent::DEFAULT_ACCENT;
    use crate::config::Accent;
    use iced::Color;

    /// Deepest background.
    pub const BASE: Color = hex(0x0b0e17, 1.0);
    /// Opaque surface for cards and list rows.
    pub const SURFACE: Color = hex(0x141a2b, 1.0);
    /// Hovered surface.
    pub const SURFACE_HOVER: Color = hex(0x1e2639, 0.85);
    /// Pressed / selected surface.
    pub const SURFACE_ACTIVE: Color = hex(0x26314a, 0.95);
    /// Translucent glass used by panel, dock and launcher; its alpha is
    /// `[appearance].glass_opacity` (default 0.82, see [`super::apply`]).
    pub fn glass() -> Color {
        hex(GLASS_RGB, glass_alpha())
    }
    /// Slightly denser glass for overlays that sit above windows (default
    /// 0.92; follows the glass opacity setting, 0.10 denser).
    pub fn glass_strong() -> Color {
        hex(GLASS_RGB, (glass_alpha() + 0.10).min(0.98))
    }
    /// Hairline borders on glass.
    pub const BORDER: Color = hex(0x94a3b8, 0.16);
    /// Borders of focused / hovered elements.
    pub const BORDER_STRONG: Color = hex(0x94a3b8, 0.30);

    pub const TEXT: Color = hex(0xe2e8f0, 1.0);
    pub const TEXT_MUTED: Color = hex(0x94a3b8, 1.0);
    pub const TEXT_DIM: Color = hex(0x64748b, 1.0);

    /// Primary accent: the preset `[appearance].accent` pins (see
    /// [`accent_preset`], [`super::apply`]), or with `"auto"` the wallpaper
    /// accent ([`wall_accent`]).
    pub fn accent() -> Color {
        hex(accent_now(), 1.0)
    }
    /// Accent tint for selected backgrounds.
    pub fn accent_soft() -> Color {
        hex(accent_now(), 0.18)
    }
    /// Text and icons on top of the accent (contrast of at least 4.5:1).
    pub fn accent_on() -> Color {
        super::readable_on(accent())
    }
    /// The `koon-wall` accent, Kōon Sky without one (see
    /// [`super::set_wall_accent`]).
    pub fn wall_accent() -> Color {
        hex(WALL_RGB.load(Ordering::Relaxed), 1.0)
    }

    /// Accent presets offered by `koon-settings`.
    pub const fn accent_preset(accent: Accent) -> Color {
        hex(accent_rgb(accent), 1.0)
    }

    /// Kōon Sky regardless of the accent setting.
    pub const SKY: Color = hex(DEFAULT_ACCENT, 1.0);

    const fn accent_rgb(accent: Accent) -> u32 {
        match accent {
            // `Auto` without a wallpaper palette.
            Accent::Auto | Accent::Sky => DEFAULT_ACCENT,
            Accent::Indigo => 0x6366f1,
            Accent::Emerald => 0x10b981,
            Accent::Rose => 0xf43f5e,
            Accent::Amber => 0xf59e0b,
        }
    }

    const GLASS_RGB: u32 = 0x0f1422;
    /// The pinned preset, or [`FOLLOW_WALLPAPER`].
    static ACCENT_RGB: AtomicU32 = AtomicU32::new(FOLLOW_WALLPAPER);
    static WALL_RGB: AtomicU32 = AtomicU32::new(DEFAULT_ACCENT);
    /// Not a colour: colours are 24-bit.
    const FOLLOW_WALLPAPER: u32 = u32::MAX;

    pub(super) const fn resolve(setting: u32, wall: u32) -> u32 {
        if setting == FOLLOW_WALLPAPER {
            wall
        } else {
            setting
        }
    }

    pub(super) const fn setting(accent: Accent) -> u32 {
        match accent {
            Accent::Auto => FOLLOW_WALLPAPER,
            preset => accent_rgb(preset),
        }
    }

    fn accent_now() -> u32 {
        resolve(
            ACCENT_RGB.load(Ordering::Relaxed),
            WALL_RGB.load(Ordering::Relaxed),
        )
    }

    pub(super) fn set_wall(rgb: u32) {
        WALL_RGB.store(rgb & 0x00ff_ffff, Ordering::Relaxed);
    }
    /// `f32` bits of the glass alpha.
    static GLASS_ALPHA: AtomicU32 = AtomicU32::new(0x3f51_eb85); // 0.82

    fn glass_alpha() -> f32 {
        f32::from_bits(GLASS_ALPHA.load(Ordering::Relaxed))
    }

    /// Set the runtime accent and glass opacity (see [`super::apply`]).
    pub(super) fn set(accent: Accent, glass: f32) {
        ACCENT_RGB.store(setting(accent), Ordering::Relaxed);
        GLASS_ALPHA.store(glass.to_bits(), Ordering::Relaxed);
    }
    /// Secondary accent (indigo), used in gradients and highlights.
    pub const INDIGO: Color = hex(0x6366f1, 1.0);

    pub const SUCCESS: Color = hex(0x4ade80, 1.0);
    pub const WARNING: Color = hex(0xfbbf24, 1.0);
    pub const DANGER: Color = hex(0xf87171, 1.0);

    /// `color` with a different alpha.
    pub const fn alpha(color: Color, a: f32) -> Color {
        Color { a, ..color }
    }
}

/// Shared metrics so components line up visually.
pub mod metrics {
    /// Height of the top panel (also its exclusive zone).
    pub const PANEL_HEIGHT: u32 = 34;
    /// Corner radius for large glass surfaces (dock, launcher).
    pub const RADIUS_LARGE: f32 = 18.0;
    /// Corner radius for buttons and list rows.
    pub const RADIUS: f32 = 10.0;
    /// Gap between the dock and the bottom screen edge.
    pub const DOCK_MARGIN: i32 = 8;
    /// Gap between popovers (Quick Settings, toasts, drawer) and screen edges.
    pub const POPOVER_MARGIN: i32 = 8;
    /// Width of Quick Settings and the notification drawer.
    pub const POPOVER_WIDTH: u32 = 380;
}

use palette::*;

/// Relative luminance (WCAG 2.1) of an opaque colour.
fn luminance(c: Color) -> f32 {
    let lin = |v: f32| {
        if v <= 0.040_45 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * lin(c.r) + 0.7152 * lin(c.g) + 0.0722 * lin(c.b)
}

/// Contrast ratio (WCAG 2.1) of two opaque colours, 1.0..=21.0.
pub fn contrast(a: Color, b: Color) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

/// The text colour for a filled `background`: the dark base or white,
/// whichever reads better, and black for the few mid tones on which neither
/// reaches 4.5:1.
pub fn readable_on(background: Color) -> Color {
    let best = if contrast(background, BASE) >= contrast(background, Color::WHITE) {
        BASE
    } else {
        Color::WHITE
    };
    if contrast(background, best) >= 4.5 {
        best
    } else {
        Color::BLACK
    }
}

/// Apply `[appearance]`: accent colour, glass opacity and motion mode.
/// Every component calls this at start-up and again on a live config
/// reload; styles read the values each time they are drawn.
pub fn apply(appearance: &crate::config::AppearanceConfig) {
    palette::set(appearance.accent, appearance.glass());
    crate::anim::set_motion(appearance.motion);
}

/// Set the wallpaper accent (`0xRRGGBB`, see [`crate::accent`]). It shows
/// while `[appearance].accent` is `"auto"`.
pub fn set_wall_accent(rgb: u32) {
    palette::set_wall(rgb);
}

/// The iced theme every Kōon component renders with.
pub fn theme() -> Theme {
    Theme::custom(
        "Kōon Dark",
        iced::theme::Palette {
            background: BASE,
            text: TEXT,
            primary: accent(),
            success: SUCCESS,
            warning: WARNING,
            danger: DANGER,
        },
    )
}

/// Layer-surface appearance: fully transparent so the rounded glass
/// containers drawn inside define the visible shape.
pub fn transparent_surface<S>(_state: &S, _theme: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: TEXT,
    }
}

/// Opaque Kōon Dark background for regular (xdg) windows such as
/// `koon-welcome`.
pub fn window_surface<S>(_state: &S, _theme: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: BASE,
        text_color: TEXT,
    }
}

// ---------------------------------------------------------------------------
// Group opacity
// ---------------------------------------------------------------------------

fn faded_background(background: Background) -> Background {
    match background {
        Background::Color(c) => Background::Color(gf(c)),
        Background::Gradient(Gradient::Linear(mut linear)) => {
            for stop in linear.stops.iter_mut().flatten() {
                stop.color = gf(stop.color);
            }
            Background::Gradient(Gradient::Linear(linear))
        }
    }
}

/// Fade every colour of a style by the current [`group_opacity`].
trait Grouped: Sized {
    fn fade_all(self) -> Self;

    fn grouped(self) -> Self {
        if group_opacity() >= 1.0 {
            self
        } else {
            self.fade_all()
        }
    }
}

impl Grouped for container::Style {
    fn fade_all(mut self) -> Self {
        self.text_color = self.text_color.map(gf);
        self.background = self.background.map(faded_background);
        self.border.color = gf(self.border.color);
        self.shadow.color = gf(self.shadow.color);
        self
    }
}

impl Grouped for button::Style {
    fn fade_all(mut self) -> Self {
        self.text_color = gf(self.text_color);
        self.background = self.background.map(faded_background);
        self.border.color = gf(self.border.color);
        self.shadow.color = gf(self.shadow.color);
        self
    }
}

impl Grouped for iced_slider::Style {
    fn fade_all(mut self) -> Self {
        let (a, b) = self.rail.backgrounds;
        self.rail.backgrounds = (faded_background(a), faded_background(b));
        self.rail.border.color = gf(self.rail.border.color);
        self.handle.background = faded_background(self.handle.background);
        self.handle.border_color = gf(self.handle.border_color);
        self
    }
}

impl Grouped for iced_toggler::Style {
    fn fade_all(mut self) -> Self {
        self.background = faded_background(self.background);
        self.background_border_color = gf(self.background_border_color);
        self.foreground = faded_background(self.foreground);
        self.foreground_border_color = gf(self.foreground_border_color);
        self.text_color = self.text_color.map(gf);
        self
    }
}

impl Grouped for iced_checkbox::Style {
    fn fade_all(mut self) -> Self {
        self.background = faded_background(self.background);
        self.icon_color = gf(self.icon_color);
        self.border.color = gf(self.border.color);
        self.text_color = self.text_color.map(gf);
        self
    }
}

impl Grouped for text_input::Style {
    fn fade_all(mut self) -> Self {
        self.background = faded_background(self.background);
        self.border.color = gf(self.border.color);
        self.icon = gf(self.icon);
        self.placeholder = gf(self.placeholder);
        self.value = gf(self.value);
        self.selection = gf(self.selection);
        self
    }
}

impl Grouped for scrollable::Style {
    fn fade_all(mut self) -> Self {
        self.container = self.container.fade_all();
        for rail in [&mut self.vertical_rail, &mut self.horizontal_rail] {
            rail.background = rail.background.map(faded_background);
            rail.border.color = gf(rail.border.color);
            rail.scroller.background = faded_background(rail.scroller.background);
            rail.scroller.border.color = gf(rail.scroller.border.color);
        }
        self.gap = self.gap.map(faded_background);
        self.auto_scroll.background = faded_background(self.auto_scroll.background);
        self.auto_scroll.border.color = gf(self.auto_scroll.border.color);
        self.auto_scroll.shadow.color = gf(self.auto_scroll.shadow.color);
        self.auto_scroll.icon = gf(self.auto_scroll.icon);
        self
    }
}

impl Grouped for progress_bar::Style {
    fn fade_all(mut self) -> Self {
        self.background = faded_background(self.background);
        self.bar = faded_background(self.bar);
        self.border.color = gf(self.border.color);
        self
    }
}

/// Text in `color`, faded with its [`crate::anim::opacity`] group. Use it
/// instead of `text(..).color(..)` inside surfaces that fade.
pub fn text_color(color: Color) -> impl Fn(&Theme) -> iced::widget::text::Style {
    move |_| iced::widget::text::Style {
        color: Some(gf(color)),
    }
}

fn soft_shadow() -> Shadow {
    Shadow {
        color: hex(0x000000, 0.45),
        offset: Vector::new(0.0, 4.0),
        blur_radius: 18.0,
    }
}

/// Flat glass strip used by the top panel.
pub fn panel_bar(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(glass())),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 0.0,
            radius: Radius::from(0.0),
        },
        ..container::Style::default()
    }
}

/// Floating rounded glass card (dock, launcher).
pub fn glass_card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(glass_strong())),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS_LARGE),
        },
        shadow: soft_shadow(),
        ..container::Style::default()
    }
    .grouped()
}

/// Transparent button that lights up on hover (panel items, dock icons).
pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Some(Background::Color(SURFACE_HOVER)),
        button::Status::Pressed => Some(Background::Color(SURFACE_ACTIVE)),
        button::Status::Active | button::Status::Disabled => None,
    };
    button::Style {
        background,
        text_color: TEXT,
        border: Border {
            radius: Radius::from(metrics::RADIUS),
            ..Border::default()
        },
        ..button::Style::default()
    }
    .grouped()
}

/// Button that represents a destructive action (power off, log out).
pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = ghost_button(theme, status);
    style.text_color = gf(DANGER);
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.background = Some(Background::Color(gf(palette::alpha(DANGER, 0.16))));
    }
    style
}

/// Style for a list row; `selected` rows get the accent tint.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = ghost_button(theme, status);
        if selected {
            style.background = Some(Background::Color(gf(accent_soft())));
            style.border = Border {
                color: gf(palette::alpha(accent(), 0.35)),
                width: 1.0,
                radius: Radius::from(metrics::RADIUS),
            };
        }
        style
    }
}

/// A round colour swatch (accent presets); the chosen one gets a ring.
pub fn swatch(color: Color, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (ring, width) = if selected {
            (TEXT, 2.5)
        } else if hovered {
            (BORDER_STRONG, 1.5)
        } else {
            (BORDER, 1.0)
        };
        button::Style {
            background: Some(Background::Color(color)),
            text_color: BASE,
            border: Border {
                color: ring,
                width,
                radius: Radius::from(999.0),
            },
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Frame of an image thumbnail (wallpapers); the chosen one gets an accent
/// ring.
pub fn thumbnail(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (color, width) = if selected {
            (accent(), 2.0)
        } else if hovered {
            (BORDER_STRONG, 1.0)
        } else {
            (BORDER, 1.0)
        };
        button::Style {
            background: Some(Background::Color(SURFACE)),
            text_color: TEXT,
            border: Border {
                color,
                width,
                radius: Radius::from(metrics::RADIUS + 2.0),
            },
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Borderless search field that blends into a glass card.
pub fn search_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => palette::alpha(accent(), 0.70),
        text_input::Status::Hovered => BORDER_STRONG,
        _ => BORDER,
    };
    text_input::Style {
        background: Background::Color(hex(0xffffff, 0.04)),
        border: Border {
            color: border_color,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS),
        },
        icon: TEXT_MUTED,
        placeholder: TEXT_DIM,
        value: TEXT,
        selection: palette::alpha(accent(), 0.35),
    }
    .grouped()
}

/// Thin, unobtrusive scrollbar.
pub fn thin_scrollable(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(hex(0xffffff, 0.18)),
            border: Border {
                radius: Radius::from(3.0),
                ..Border::default()
            },
        },
    };
    style.vertical_rail = rail;
    style.horizontal_rail = rail;
    style.container = container::Style::default();
    style.grouped()
}

/// Tint a monochrome SVG icon with `color`.
pub fn svg_tint(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
    move |_, _| svg::Style {
        color: Some(gf(color)),
    }
}

// ---------------------------------------------------------------------------
// Quick Settings, notifications, lock screen and greeter
// ---------------------------------------------------------------------------

/// Faint inner panel inside a glass card (sections, list groups).
pub fn section(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0xffffff, 0.045))),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS + 4.0),
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Small rounded chip for status read-outs (battery, layout, Caps Lock).
pub fn pill(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0xffffff, 0.06))),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Warning chip (Caps Lock on).
pub fn warning_pill(theme: &Theme) -> container::Style {
    let mut style = pill(theme);
    style.background = Some(Background::Color(gf(palette::alpha(WARNING, 0.14))));
    style.border.color = gf(palette::alpha(WARNING, 0.35));
    style.text_color = Some(gf(WARNING));
    style
}

/// Quick-toggle tile; `active` tiles are tinted with the accent.
pub fn tile(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let mut style = tile_glow(
            if active { 1.0 } else { 0.0 },
            if hovered { 1.0 } else { 0.0 },
        )(theme, button::Status::Active);
        // Static tiles (notification actions, welcome) keep a flat look.
        style.shadow = Shadow::default();
        style
    }
}

/// Animated quick-toggle tile. `active` (0 = off, 1 = on) blends the fill,
/// the edge and an accent edge glow; `hover` (0..1) brightens fill and edge
/// and adds a faint light halo. Both come from tweens, so on/off and hover
/// changes fade instead of switching.
pub fn tile_glow(active: f32, hover: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = active.clamp(0.0, 1.0);
        let h = match status {
            button::Status::Disabled => 0.0,
            _ => hover.clamp(0.0, 1.0),
        };
        let off_bg = lerp_color(hex(0xffffff, 0.06), hex(0xffffff, 0.10), h);
        let on_bg = lerp_color(
            palette::alpha(accent(), 0.22),
            palette::alpha(accent(), 0.30),
            h,
        );
        let mut bg = lerp_color(off_bg, on_bg, a);
        if matches!(status, button::Status::Pressed) {
            bg.a = (bg.a + 0.05).min(1.0);
        }
        let off_edge = lerp_color(BORDER, BORDER_STRONG, h);
        let on_edge = lerp_color(
            palette::alpha(accent(), 0.45),
            palette::alpha(accent(), 0.65),
            h,
        );
        let halo = lerp_color(
            hex(0xcbd5e1, 0.08 * h),
            palette::alpha(accent(), 0.22 + 0.10 * h),
            a,
        );
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: TEXT,
            border: Border {
                color: lerp_color(off_edge, on_edge, a),
                width: 1.0,
                radius: Radius::from(metrics::RADIUS + 4.0),
            },
            shadow: Shadow {
                color: halo,
                offset: Vector::ZERO,
                blur_radius: lerp(8.0 * h, 12.0, a),
            },
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Icon colour of a [`tile_glow`] tile: muted when off, accent when on.
pub fn tile_icon(active: f32) -> Color {
    lerp_color(TEXT_MUTED, accent(), active.clamp(0.0, 1.0))
}

/// Filled accent button (primary action: Unlock, Log In, Connect).
/// Disabled it looks like a disabled [`neutral_button`]: a faded accent
/// would leave its label unreadable.
pub fn accent_button(theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.9,
        button::Status::Pressed => 0.8,
        button::Status::Active => 1.0,
        button::Status::Disabled => return neutral_button(theme, status),
    };
    button::Style {
        background: Some(Background::Color(palette::alpha(accent(), alpha))),
        text_color: accent_on(),
        border: Border {
            radius: Radius::from(metrics::RADIUS),
            ..Border::default()
        },
        ..button::Style::default()
    }
    .grouped()
}

/// Round icon button with a faint fill (media controls, submit arrow).
pub fn round_button(_theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.14,
        button::Status::Pressed => 0.2,
        _ => 0.07,
    };
    button::Style {
        background: Some(Background::Color(hex(0xffffff, alpha))),
        text_color: TEXT,
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..button::Style::default()
    }
    .grouped()
}

/// Volume / brightness slider.
pub fn slider(_theme: &Theme, status: iced_slider::Status) -> iced_slider::Style {
    let handle = match status {
        iced_slider::Status::Hovered | iced_slider::Status::Dragged => TEXT,
        iced_slider::Status::Active => palette::alpha(TEXT, 0.92),
    };
    iced_slider::Style {
        rail: iced_slider::Rail {
            backgrounds: (
                Background::Color(accent()),
                Background::Color(hex(0xffffff, 0.12)),
            ),
            width: 6.0,
            border: Border {
                radius: Radius::from(3.0),
                ..Border::default()
            },
        },
        handle: iced_slider::Handle {
            shape: iced_slider::HandleShape::Circle { radius: 8.0 },
            background: Background::Color(handle),
            border_width: 2.0,
            border_color: accent(),
        },
    }
    .grouped()
}

/// [`slider`] whose thumb grows a little as `hover` (0..1, a tween) rises,
/// and stays grown while dragged.
pub fn slider_glow(hover: f32) -> impl Fn(&Theme, iced_slider::Status) -> iced_slider::Style {
    move |theme, status| {
        let h = match status {
            iced_slider::Status::Dragged => 1.0,
            _ => hover.clamp(0.0, 1.0),
        };
        let mut style = slider(theme, status);
        style.handle.shape = iced_slider::HandleShape::Circle {
            radius: lerp(8.0, 9.5, h),
        };
        style.rail.width = lerp(6.0, 7.0, h);
        style
    }
}

/// On/off switch.
pub fn toggler(_theme: &Theme, status: iced_toggler::Status) -> iced_toggler::Style {
    let on = match status {
        iced_toggler::Status::Active { is_toggled }
        | iced_toggler::Status::Hovered { is_toggled }
        | iced_toggler::Status::Disabled { is_toggled } => is_toggled,
    };
    iced_toggler::Style {
        background: Background::Color(if on { accent() } else { hex(0xffffff, 0.16) }),
        background_border_width: 0.0,
        background_border_color: Color::TRANSPARENT,
        foreground: Background::Color(if on { BASE } else { TEXT }),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: Some(TEXT),
        border_radius: None,
        padding_ratio: 0.12,
    }
    .grouped()
}

/// Check box in the accent colour.
pub fn checkbox(_theme: &Theme, status: iced_checkbox::Status) -> iced_checkbox::Style {
    let (checked, hovered) = match status {
        iced_checkbox::Status::Active { is_checked } => (is_checked, false),
        iced_checkbox::Status::Hovered { is_checked } => (is_checked, true),
        iced_checkbox::Status::Disabled { is_checked } => (is_checked, false),
    };
    let background = match (checked, hovered) {
        (true, false) => accent(),
        (true, true) => palette::alpha(accent(), 0.85),
        (false, false) => hex(0xffffff, 0.06),
        (false, true) => hex(0xffffff, 0.12),
    };
    iced_checkbox::Style {
        background: Background::Color(background),
        icon_color: BASE,
        border: Border {
            color: if checked { accent() } else { BORDER_STRONG },
            width: 1.0,
            radius: Radius::from(5.0),
        },
        text_color: Some(TEXT),
    }
    .grouped()
}

/// One-pixel hairline between menu groups (use on a 1 px tall container).
pub fn divider(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BORDER_STRONG)),
        ..container::Style::default()
    }
    .grouped()
}

/// Thin progress bar (OSD level, notification timeout).
pub fn progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(hex(0xffffff, 0.10)),
        bar: Background::Color(accent()),
        border: Border {
            radius: Radius::from(999.0),
            ..Border::default()
        },
    }
    .grouped()
}

/// Large password field of the lock screen and greeter; `error` paints the
/// border red after a failed attempt.
pub fn password_input(error: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        let mut style = search_input(theme, status);
        style.background = Background::Color(gf(hex(0xffffff, 0.07)));
        style.border.radius = Radius::from(metrics::RADIUS + 4.0);
        if error {
            style.border.color = gf(DANGER);
            style.border.width = 1.5;
        }
        style
    }
}

/// Password input drawn inside a [`focus_glow`] frame: no own border or
/// fill, so the animated frame defines the look.
pub fn password_input_bare(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = search_input(theme, status);
    style.background = Background::Color(Color::TRANSPARENT);
    style.border = Border {
        radius: Radius::from(metrics::RADIUS + 3.0),
        ..Border::default()
    };
    style
}

/// Notification toast card; critical notifications get a red edge.
pub fn toast(critical: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = glass_card(theme);
        style.border.radius = Radius::from(metrics::RADIUS + 6.0);
        if critical {
            style.border.color = palette::alpha(DANGER, 0.6);
        }
        style
    }
}

/// Fully transparent full-screen surface that closes popovers on click.
pub fn click_catcher(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        ..container::Style::default()
    }
}

/// Lock screen / greeter background when no wallpaper is set: a slow
/// navy-to-indigo gradient.
pub fn backdrop(_theme: &Theme) -> container::Style {
    let gradient = gradient::Linear::new(Radians(2.4))
        .add_stop(0.0, BASE)
        .add_stop(0.6, hex(0x111a2e, 1.0))
        .add_stop(1.0, hex(0x1b1f4b, 1.0));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// Dark veil drawn over a wallpaper so text stays readable.
pub fn scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x05070d, 0.55))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// Circular frame for placeholder avatars of `size` pixels.
pub fn avatar_frame(size: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        container::Style {
            background: Some(Background::Color(SURFACE_ACTIVE)),
            text_color: Some(TEXT),
            border: Border {
                color: BORDER_STRONG,
                width: 1.0,
                radius: Radius::from(size / 2.0),
            },
            ..container::Style::default()
        }
        .grouped()
    }
}

// ---------------------------------------------------------------------------
// Lock screen / greeter (v0.1.4)
// ---------------------------------------------------------------------------

/// Glass of the centred login card (`rgba(15, 20, 34, 0.78)`).
const LOGIN_GLASS: Color = hex(0x0f1422, 0.78);
/// Bright 1 px glass edge.
const GLASS_EDGE: Color = hex(0xffffff, 0.14);

/// The centred login card of the lock screen: translucent glass, a bright
/// hairline and a deep, soft shadow.
pub fn login_card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(LOGIN_GLASS)),
        text_color: Some(TEXT),
        border: Border {
            color: GLASS_EDGE,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS_LARGE + 6.0),
        },
        shadow: Shadow {
            color: hex(0x000000, 0.55),
            offset: Vector::new(0.0, 18.0),
            blur_radius: 48.0,
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Modal dialog (`koon-polkit-agent`): dense enough to stay readable over
/// any window without blur, with a hairline and a deep, soft shadow.
pub fn dialog_card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::alpha(SURFACE, 0.97))),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS_LARGE),
        },
        shadow: Shadow {
            color: hex(0x000000, 0.45),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 40.0,
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Rounded tile behind a dialog's or a row's leading icon, in the accent
/// tint.
pub fn icon_tile(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(accent_soft())),
        text_color: Some(accent()),
        border: Border {
            radius: Radius::from(metrics::RADIUS),
            ..Border::default()
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Neutral filled button next to an [`accent_button`] (Cancel, Back).
pub fn neutral_button(_theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.11,
        button::Status::Pressed => 0.16,
        button::Status::Active => 0.06,
        button::Status::Disabled => 0.03,
    };
    button::Style {
        background: Some(Background::Color(hex(0xffffff, alpha))),
        text_color: if matches!(status, button::Status::Disabled) {
            TEXT_DIM
        } else {
            TEXT
        },
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS),
        },
        ..button::Style::default()
    }
    .grouped()
}

/// Thin accent ring (with a faint halo) around the login avatar.
pub fn avatar_ring(_theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: palette::alpha(accent(), 0.9),
            width: 2.0,
            radius: Radius::from(999.0),
        },
        shadow: Shadow {
            color: palette::alpha(accent(), 0.35),
            offset: Vector::ZERO,
            blur_radius: 18.0,
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Placeholder avatar: the initial on a sky-to-indigo disc.
pub fn avatar_badge(size: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let gradient = gradient::Linear::new(Radians(2.36))
            .add_stop(0.0, accent())
            .add_stop(1.0, INDIGO);
        container::Style {
            background: Some(Background::Gradient(Gradient::Linear(gradient))),
            text_color: Some(hex(0xffffff, 1.0)),
            border: Border {
                color: GLASS_EDGE,
                width: 1.0,
                radius: Radius::from(size / 2.0),
            },
            ..container::Style::default()
        }
        .grouped()
    }
}

/// Status capsule on the lock screen: readable glass with a bright edge.
pub fn glass_pill(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(glass())),
        text_color: Some(TEXT),
        border: Border {
            color: GLASS_EDGE,
            width: 1.0,
            radius: Radius::from(999.0),
        },
        shadow: Shadow {
            color: hex(0x000000, 0.30),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 10.0,
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Small glass button of the lock screen's power bar. `armed` (0..1)
/// tints it red while it waits for the confirming second click.
pub fn glass_button(armed: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = armed.clamp(0.0, 1.0);
        let fill = match status {
            button::Status::Hovered => 0.92,
            button::Status::Pressed => 1.0,
            _ => 0.78,
        };
        let base = palette::alpha(SURFACE, fill);
        button::Style {
            background: Some(Background::Color(lerp_color(
                base,
                palette::alpha(DANGER, 0.22),
                a,
            ))),
            text_color: lerp_color(TEXT, DANGER, a),
            border: Border {
                color: lerp_color(GLASS_EDGE, palette::alpha(DANGER, 0.6), a),
                width: 1.0,
                radius: Radius::from(999.0),
            },
            shadow: Shadow {
                color: hex(0x000000, 0.30),
                offset: Vector::new(0.0, 2.0),
                blur_radius: 10.0,
            },
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Icon colour of a [`glass_button`].
pub fn glass_button_icon(armed: f32) -> Color {
    lerp_color(TEXT, DANGER, armed.clamp(0.0, 1.0))
}

/// `#rrggbb` of a colour (alpha ignored), for generated SVGs.
fn css_hex(color: Color) -> String {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", c(color.r), c(color.g), c(color.b))
}

/// SVG of the ambient light behind the lock screen's centre: a soft sky
/// glow over a wider indigo one (radial gradients fading to nothing).
pub fn ambient_glow_svg() -> String {
    let (sky, indigo) = (css_hex(accent()), css_hex(INDIGO));
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1600 1000" preserveAspectRatio="none"><defs><radialGradient id="i" cx="0.56" cy="0.56" r="0.5"><stop offset="0" stop-color="{indigo}" stop-opacity="0.30"/><stop offset="0.55" stop-color="{indigo}" stop-opacity="0.10"/><stop offset="1" stop-color="{indigo}" stop-opacity="0"/></radialGradient><radialGradient id="s" cx="0.45" cy="0.46" r="0.36"><stop offset="0" stop-color="{sky}" stop-opacity="0.24"/><stop offset="0.6" stop-color="{sky}" stop-opacity="0.06"/><stop offset="1" stop-color="{sky}" stop-opacity="0"/></radialGradient></defs><rect width="1600" height="1000" fill="url(#i)"/><rect width="1600" height="1000" fill="url(#s)"/></svg>"#
    )
}

// ---------------------------------------------------------------------------
// Animated styles (v0.1.3). `t` / `opacity` parameters come from
// `crate::anim::Tween`s, so these interpolate between resting and
// hovered/selected looks instead of switching abruptly.
// ---------------------------------------------------------------------------

use crate::anim::{fade, lerp, lerp_color};

/// Glass card faded by `opacity` (launcher opening/closing, toasts).
pub fn glass_card_faded(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = glass_card(theme);
        style.background = Some(Background::Color(fade(glass_strong(), opacity)));
        style.border.color = fade(BORDER, opacity);
        style.shadow.color = fade(style.shadow.color, opacity);
        style.text_color = Some(fade(TEXT, opacity));
        style
    }
}

/// Darkened full-screen veil behind the launcher.
pub fn dim_backdrop(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(hex(
            0x05070d,
            0.45 * opacity.clamp(0.0, 1.0),
        ))),
        ..container::Style::default()
    }
}

/// A small round status light (recording, pending updates).
pub fn status_dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(color)),
        border: Border {
            radius: Radius::from(999.0),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

/// Rounded group that holds the panel's right-hand modules.
pub fn module_group(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x94a3b8, 0.05))),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER,
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..container::Style::default()
    }
}

/// Panel module capsule. `hover` (0..1) fades in the fill and brightens the
/// edge; `active` (0..1, a tween) blends in the accent fill, edge and glow
/// of a capsule whose popover is open.
pub fn capsule(hover: f32, active: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let pressed = matches!(status, button::Status::Pressed);
        let h = hover.clamp(0.0, 1.0);
        let a = active.clamp(0.0, 1.0);
        let rest = lerp_color(hex(0x94a3b8, 0.0), hex(0x94a3b8, 0.12), h);
        let mut bg = lerp_color(rest, palette::alpha(accent(), 0.16 + 0.04 * h), a);
        if pressed {
            bg.a = (bg.a + 0.06).min(1.0);
        }
        let rest_edge = lerp_color(hex(0x94a3b8, 0.0), hex(0xcbd5e1, 0.32), h);
        let edge = lerp_color(rest_edge, palette::alpha(accent(), 0.55), a);
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: TEXT,
            border: Border {
                color: edge,
                width: 1.0,
                radius: Radius::from(999.0),
            },
            // Soft halo: light on hover, accent while the popover is open.
            shadow: Shadow {
                color: lerp_color(hex(0xcbd5e1, 0.10 * h), palette::alpha(accent(), 0.32), a),
                offset: Vector::ZERO,
                blur_radius: lerp(10.0 * h, 12.0, a),
            },
            ..button::Style::default()
        }
    }
}

/// Tray icon in the panel: a ghost button that glows in the accent like a
/// [`capsule`] while its menu is open (`open`, 0..1); items asking for
/// attention get a soft accent fill.
pub fn tray_icon(open: f32, attention: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = ghost_button(theme, status);
        let o = open.clamp(0.0, 1.0);
        let base = match style.background {
            Some(Background::Color(c)) => c,
            _ if attention => accent_soft(),
            _ => Color::TRANSPARENT,
        };
        if o > 0.0 {
            style.background = Some(Background::Color(lerp_color(
                base,
                palette::alpha(accent(), 0.18),
                o,
            )));
            style.border.color = palette::alpha(accent(), 0.5 * o);
            style.border.width = 1.0;
            style.shadow = Shadow {
                color: palette::alpha(accent(), 0.28 * o),
                offset: Vector::ZERO,
                blur_radius: 10.0 * o,
            };
        } else if attention {
            style.background = Some(Background::Color(base));
        }
        style
    }
}

/// Workspace pill; `t` is 0 for inactive and 1 for the active workspace.
pub fn workspace_pill(t: f32, urgent: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let rest = if urgent {
            palette::alpha(WARNING, 0.75)
        } else if hovered {
            palette::alpha(TEXT, 0.55)
        } else {
            palette::alpha(TEXT_MUTED, 0.45)
        };
        button::Style {
            background: Some(Background::Color(lerp_color(rest, accent(), t))),
            text_color: BASE,
            border: Border {
                color: palette::alpha(accent(), 0.5 * t),
                width: if t > 0.01 { 1.0 } else { 0.0 },
                radius: Radius::from(999.0),
            },
            shadow: Shadow {
                color: palette::alpha(accent(), 0.45 * t),
                offset: Vector::ZERO,
                blur_radius: 8.0 * t,
            },
            ..button::Style::default()
        }
    }
}

/// The accent pill that glides over the active workspace slot;
/// `intensity` fades its glow in and out with its width.
pub fn workspace_indicator(intensity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let t = intensity.clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(accent())),
            border: Border {
                color: palette::alpha(accent(), 0.5 * t),
                width: 1.0,
                radius: Radius::from(999.0),
            },
            shadow: Shadow {
                color: palette::alpha(accent(), 0.45 * t),
                offset: Vector::ZERO,
                blur_radius: 8.0 * t,
            },
            ..container::Style::default()
        }
    }
}

/// Category tab (launcher): filled accent when active.
pub fn tab_pill(active: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let rest_bg = if hovered {
            hex(0x94a3b8, 0.14)
        } else {
            hex(0x94a3b8, 0.06)
        };
        button::Style {
            background: Some(Background::Color(lerp_color(
                rest_bg,
                palette::alpha(accent(), 0.20),
                active,
            ))),
            text_color: lerp_color(TEXT_MUTED, accent(), active),
            border: Border {
                color: lerp_color(BORDER, palette::alpha(accent(), 0.55), active),
                width: 1.0,
                radius: Radius::from(999.0),
            },
            ..button::Style::default()
        }
    }
}

/// Keyboard-key chip (`Enter`, `Tab`, `Esc`).
pub fn kbd(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x94a3b8, 0.10))),
        text_color: Some(TEXT_MUTED),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::from(5.0),
        },
        ..container::Style::default()
    }
}

/// Mode / category badge (accent outline).
pub fn badge(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(palette::alpha(accent(), 0.12))),
        text_color: Some(accent()),
        border: Border {
            color: palette::alpha(accent(), 0.35),
            width: 1.0,
            radius: Radius::from(999.0),
        },
        ..container::Style::default()
    }
}

/// Launcher result row: transparent (the moving highlight sits beneath it)
/// with a faint hover.
pub fn result_row(_theme: &Theme, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Some(Background::Color(hex(0x94a3b8, 0.06))),
        button::Status::Pressed => Some(Background::Color(hex(0x94a3b8, 0.10))),
        _ => None,
    };
    button::Style {
        background,
        text_color: TEXT,
        border: Border {
            radius: Radius::from(metrics::RADIUS),
            ..Border::default()
        },
        ..button::Style::default()
    }
}

/// The sliding selection highlight behind launcher rows.
pub fn selection_highlight(_theme: &Theme) -> container::Style {
    let gradient = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, palette::alpha(accent(), 0.20))
        .add_stop(1.0, palette::alpha(INDIGO, 0.14));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        border: Border {
            color: palette::alpha(accent(), 0.40),
            width: 1.0,
            radius: Radius::from(metrics::RADIUS),
        },
        ..container::Style::default()
    }
}

/// Large launcher search field: accent border when focused.
pub fn launcher_search(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = search_input(theme, status);
    style.background = Background::Color(Color::TRANSPARENT);
    style.border.width = 0.0;
    style.icon = accent();
    style
}

/// Frame around a focused text field; `glow` (0..1) fades in an accent
/// border and halo. `error` turns it red.
pub fn focus_glow(glow: f32, error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let color = if error { DANGER } else { accent() };
        let g = glow.clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(hex(0x94a3b8, 0.05))),
            text_color: Some(TEXT),
            border: Border {
                color: lerp_color(BORDER, palette::alpha(color, 0.85), g),
                width: lerp(1.0, 1.5, g),
                radius: Radius::from(metrics::RADIUS + 4.0),
            },
            shadow: Shadow {
                color: palette::alpha(color, 0.35 * g),
                offset: Vector::ZERO,
                blur_radius: 14.0 * g,
            },
            ..container::Style::default()
        }
    }
}

/// Light catching the dock's top edge (`rgba(255, 255, 255, 0.09)`).
const DOCK_TOP_LIGHT: Color = hex(0xffffff, 0.09);
/// Kōon Dark glass for the dock's tooltip and context menu.
const DOCK_FLOAT: Color = hex(0x0f1422, 0.94);
const DOCK_RADIUS: f32 = metrics::RADIUS_LARGE + 4.0;

/// The floating dock: denser glass with a clearly visible light edge and
/// a tight contact shadow (see [`dock_depth`] for the wide one).
pub fn dock_card(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(glass())),
        text_color: Some(TEXT),
        border: Border {
            color: hex(0xcbd5e1, 0.22),
            width: 1.0,
            radius: Radius::from(DOCK_RADIUS),
        },
        shadow: Shadow {
            color: hex(0x000000, 0.32),
            offset: Vector::new(0.0, 3.0),
            blur_radius: 10.0,
        },
        ..container::Style::default()
    }
}

/// Wrapper around [`dock_card`] that only casts the wide, soft ambient
/// shadow; together they read as layered depth.
pub fn dock_depth(_theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            radius: Radius::from(DOCK_RADIUS),
            ..Border::default()
        },
        shadow: Shadow {
            color: hex(0x000000, 0.34),
            offset: Vector::new(0.0, 12.0),
            blur_radius: 32.0,
        },
        ..container::Style::default()
    }
}

/// 1 px inner highlight along the dock's top edge, fading out towards the
/// rounded corners as if lit from above.
pub fn dock_top_light(_theme: &Theme) -> container::Style {
    let gradient = gradient::Linear::new(Radians(std::f32::consts::FRAC_PI_2))
        .add_stop(0.0, palette::alpha(DOCK_TOP_LIGHT, 0.0))
        .add_stop(0.2, DOCK_TOP_LIGHT)
        .add_stop(0.8, DOCK_TOP_LIGHT)
        .add_stop(1.0, palette::alpha(DOCK_TOP_LIGHT, 0.0));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        ..container::Style::default()
    }
}

/// Dock icon cell: hover fill and a short accent flash when `flash` > 0.
pub fn dock_cell(hover: f32, flash: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, _| {
        let fill = lerp_color(hex(0x94a3b8, 0.0), hex(0x94a3b8, 0.10), hover);
        let fill = lerp_color(fill, palette::alpha(accent(), 0.30), flash.clamp(0.0, 1.0));
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: TEXT,
            border: Border {
                color: palette::alpha(accent(), 0.6 * flash.clamp(0.0, 1.0)),
                width: if flash > 0.01 { 1.0 } else { 0.0 },
                radius: Radius::from(metrics::RADIUS + 2.0),
            },
            ..button::Style::default()
        }
    }
}

/// The dock's "all apps" button: its own small glass capsule that lights
/// up in the accent colour (fill, edge and glow) as `hover` rises.
pub fn dock_launcher(hover: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let h = hover.clamp(0.0, 1.0);
        let mut fill = lerp_color(hex(0x94a3b8, 0.08), palette::alpha(accent(), 0.18), h);
        if matches!(status, button::Status::Pressed) {
            fill = palette::alpha(accent(), 0.28);
        }
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: lerp_color(TEXT, accent(), h),
            border: Border {
                color: lerp_color(hex(0xcbd5e1, 0.18), palette::alpha(accent(), 0.6), h),
                width: 1.0,
                radius: Radius::from(metrics::RADIUS + 4.0),
            },
            shadow: Shadow {
                color: palette::alpha(accent(), 0.40 * h),
                offset: Vector::ZERO,
                blur_radius: 14.0 * h,
            },
            ..button::Style::default()
        }
    }
}

/// Colour of the dock's "all apps" glyph for a `hover` of 0..1.
pub fn dock_launcher_glyph(hover: f32) -> Color {
    lerp_color(TEXT, accent(), hover.clamp(0.0, 1.0))
}

/// Running indicator: a dim bar for background apps that turns into a
/// glowing accent light line as `focus` goes to 1.
pub fn dock_indicator(focus: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let f = focus.clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(lerp_color(
                palette::alpha(TEXT_MUTED, 0.55),
                accent(),
                f,
            ))),
            border: Border {
                radius: Radius::from(999.0),
                ..Border::default()
            },
            shadow: Shadow {
                color: palette::alpha(accent(), 0.75 * f),
                offset: Vector::ZERO,
                blur_radius: 7.0 * f,
            },
            ..container::Style::default()
        }
    }
}

/// Floating app-name bubble above a dock icon, faded by `opacity`.
pub fn dock_tooltip(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let o = opacity.clamp(0.0, 1.0);
        container::Style {
            background: Some(Background::Color(fade(DOCK_FLOAT, o))),
            text_color: Some(fade(TEXT, o)),
            border: Border {
                color: fade(hex(0xcbd5e1, 0.18), o),
                width: 1.0,
                radius: Radius::from(metrics::RADIUS),
            },
            shadow: Shadow {
                color: fade(hex(0x000000, 0.35), o),
                offset: Vector::new(0.0, 4.0),
                blur_radius: 12.0,
            },
            ..container::Style::default()
        }
    }
}

/// Text colour inside [`dock_tooltip`].
pub fn dock_tooltip_text(opacity: f32) -> Color {
    fade(TEXT, opacity)
}

/// Compact glass context menu of the dock, faded by `opacity`.
pub fn dock_menu(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = dock_tooltip(opacity)(theme);
        style.border.radius = Radius::from(metrics::RADIUS + 2.0);
        style.shadow = Shadow {
            color: fade(hex(0x000000, 0.45), opacity.clamp(0.0, 1.0)),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 24.0,
        };
        style
    }
}

/// Row of [`dock_menu`]; `danger` for destructive entries (Close).
pub fn dock_menu_item(
    danger: bool,
    opacity: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = if danger {
            danger_button(theme, status)
        } else {
            ghost_button(theme, status)
        };
        let o = opacity.clamp(0.0, 1.0);
        style.text_color = fade(style.text_color, o);
        style.background = style.background.map(|b| match b {
            Background::Color(c) => Background::Color(fade(c, o)),
            other => other,
        });
        style
    }
}

/// Toast card with an `opacity` for slide/fade transitions.
pub fn toast_faded(critical: bool, opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = toast(critical)(theme);
        style.background = style.background.map(|b| match b {
            Background::Color(c) => Background::Color(fade(c, opacity)),
            other => other,
        });
        style.border.color = fade(style.border.color, opacity);
        style.shadow.color = fade(style.shadow.color, opacity);
        style
    }
}

#[cfg(test)]
mod accent_tests {
    use super::palette::{resolve, setting};
    use super::{contrast, hex, readable_on};
    use crate::config::Accent;

    #[test]
    fn text_on_any_accent_is_readable() {
        // Every 16th step of the RGB cube, not only the presets: wallpaper
        // accents can be anything.
        for r in (0..=255u32).step_by(17) {
            for g in (0..=255u32).step_by(17) {
                for b in (0..=255u32).step_by(17) {
                    let accent = hex(r << 16 | g << 8 | b, 1.0);
                    let ratio = contrast(accent, readable_on(accent));
                    assert!(ratio >= 4.5, "{r:02x}{g:02x}{b:02x}: {ratio}");
                }
            }
        }
    }

    #[test]
    fn only_auto_follows_the_wallpaper() {
        assert_eq!(resolve(setting(Accent::Auto), 0xa855f7), 0xa855f7);
        assert_eq!(resolve(setting(Accent::Sky), 0xa855f7), 0x38bdf8);
        assert_eq!(resolve(setting(Accent::Rose), 0xa855f7), 0xf43f5e);
    }
}
