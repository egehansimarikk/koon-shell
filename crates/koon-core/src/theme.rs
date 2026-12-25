//! Kōon Dark: the design tokens of `DESIGN.md` and the widget styles built
//! from them.
//!
//! The palette is a neutral near-black with translucent surfaces that are
//! told apart by luminance and a 1 px hairline, white overlays for
//! interactive states, and **one** accent. Keep the colours of
//! `assets/wayfire/wayfire.ini` (its header lists the mapping) in sync when
//! changing colours here so window decorations match the shell.
//!
//! The accent, the surface opacity and blur are user settings
//! (`[appearance]`), so they are functions ([`palette::accent`],
//! [`palette::surface_base`], …) read at draw time rather than constants;
//! [`apply`] sets them.
//!
//! The styles honour [`crate::anim::opacity`] groups: every colour passes
//! through [`crate::anim::group_fade`] exactly once. A style built on top of
//! another one only fades the colours it adds itself. Animated parameters
//! only ever change colours: no style animates a border width, a shadow
//! radius or anything else that would change geometry per frame.

use iced::border::Radius;
use iced::widget::{
    button, checkbox as iced_checkbox, container, progress_bar, scrollable, slider as iced_slider,
    svg, text_input, toggler as iced_toggler,
};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector, gradient};

use crate::anim::{fade, group_fade as gf, group_opacity, lerp_color};

/// Build a colour from a `0xRRGGBB` literal and an alpha in `0.0..=1.0`.
pub const fn hex(rgb: u32, alpha: f32) -> Color {
    Color {
        r: ((rgb >> 16) & 0xff) as f32 / 255.0,
        g: ((rgb >> 8) & 0xff) as f32 / 255.0,
        b: (rgb & 0xff) as f32 / 255.0,
        a: alpha,
    }
}

/// The colour tokens (`DESIGN.md` § 2).
pub mod palette {
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    use super::hex;
    use crate::accent::DEFAULT_ACCENT;
    use crate::config::{Accent, GLASS_OPACITY_DEFAULT};
    use iced::Color;

    const BASE_RGB: u32 = 0x121216;
    const ELEVATED_RGB: u32 = 0x1c1d24;
    /// Surfaces without blur behind them: neutral and nearly opaque.
    const OPAQUE_RGB: u32 = 0x141418;
    const OPAQUE_ALPHA: f32 = 0.94;

    /// Opaque `surface-base`: window backgrounds, the deepest layer.
    pub const BASE: Color = hex(BASE_RGB, 1.0);
    /// Opaque `surface-elevated`: cards inside windows.
    pub const SURFACE: Color = hex(ELEVATED_RGB, 1.0);

    /// `surface-base`: panel, dock, launcher and lock card, which the
    /// compositor blurs. Its alpha is `[appearance].glass_opacity`; without
    /// blur (switched off, or light mode) it is the opaque fallback.
    pub fn surface_base() -> Color {
        if blurred() {
            hex(BASE_RGB, glass_alpha())
        } else {
            hex(OPAQUE_RGB, OPAQUE_ALPHA.max(glass_alpha()))
        }
    }
    /// `surface-elevated`: popovers, menus, toasts and dialogs. They are
    /// never blurred, so they stay dense enough to read over any window.
    pub fn surface_elevated() -> Color {
        hex(ELEVATED_RGB, OPAQUE_ALPHA.max(glass_alpha()))
    }

    /// `surface-interactive`: resting fill of buttons, rows and chips.
    pub const INTERACTIVE: Color = hex(0xffffff, 0.06);
    /// `surface-hover`.
    pub const HOVER: Color = hex(0xffffff, 0.11);
    /// `surface-pressed`.
    pub const PRESSED: Color = hex(0xffffff, 0.16);
    /// `border-subtle`: the hairline on surfaces and cards.
    pub const BORDER: Color = hex(0xffffff, 0.09);
    /// `border-glass`: the rim of the glass surfaces ([`super::glass`]).
    pub const BORDER_GLASS: Color = hex(0xffffff, 0.13);
    /// `edge-light`: the lit line along the top of a glass surface.
    pub const EDGE_LIGHT: Color = hex(0xffffff, 0.40);
    /// `border-strong`: focused inputs, the ring of a selected item.
    pub const BORDER_STRONG: Color = hex(0xffffff, 0.18);

    /// `text-primary`: labels, the clock, headings.
    pub const TEXT: Color = hex(0xf4f5f8, 1.0);
    /// `text-secondary`: metadata, inactive icons, hints.
    pub const TEXT_SECONDARY: Color = hex(0xb0b6c6, 1.0);
    /// `text-glass`: secondary text right on the panel's glass or on a tinted
    /// selection, where whatever shines through eats into the contrast.
    pub const TEXT_GLASS: Color = hex(0xf4f5f8, 0.82);
    /// `text-muted`: disabled states, timestamps.
    pub const TEXT_MUTED: Color = hex(0x747b8e, 1.0);

    /// `accent-success`.
    pub const SUCCESS: Color = hex(0x81c995, 1.0);
    /// `accent-warning`.
    pub const WARNING: Color = hex(0xfdd663, 1.0);
    /// `accent-danger`.
    pub const DANGER: Color = hex(0xf28b82, 1.0);

    /// `accent-primary`: the colour `[appearance].accent` pins, or with
    /// `"auto"` the wallpaper accent ([`wall_accent`]).
    pub fn accent() -> Color {
        hex(accent_now(), 1.0)
    }
    /// Accent tint for selected backgrounds.
    pub fn accent_soft() -> Color {
        hex(accent_now(), 0.18)
    }
    /// `accent-on-primary`: text and icons on top of the accent (contrast
    /// of at least 4.5:1).
    pub fn accent_on() -> Color {
        super::readable_on(accent())
    }
    /// The `koon-wall` accent, or the neutral fallback without one (see
    /// [`super::set_wall_accent`]).
    pub fn wall_accent() -> Color {
        hex(WALL_RGB.load(Ordering::Relaxed), 1.0)
    }

    /// The colour of an accent setting (`Auto` = the fallback).
    pub fn accent_preset(accent: Accent) -> Color {
        hex(accent_rgb(accent), 1.0)
    }

    fn accent_rgb(accent: Accent) -> u32 {
        match accent {
            // `Auto` without a wallpaper palette.
            Accent::Auto => DEFAULT_ACCENT,
            Accent::Sky => 0x38bdf8,
            Accent::Indigo => 0x818cf8,
            Accent::Emerald => 0x34d399,
            Accent::Rose => 0xfb7185,
            Accent::Amber => 0xfbbf24,
            Accent::Custom(rgb) => super::legible_accent(rgb),
        }
    }

    /// The pinned colour, or [`FOLLOW_WALLPAPER`].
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

    pub(super) fn setting(accent: Accent) -> u32 {
        match accent {
            Accent::Auto => FOLLOW_WALLPAPER,
            pinned => accent_rgb(pinned),
        }
    }

    fn accent_now() -> u32 {
        resolve(
            ACCENT_RGB.load(Ordering::Relaxed),
            WALL_RGB.load(Ordering::Relaxed),
        )
    }

    pub(super) fn set_wall(rgb: u32) {
        WALL_RGB.store(super::legible_accent(rgb), Ordering::Relaxed);
    }

    /// `f32` bits of the `surface-base` alpha.
    static GLASS_ALPHA: AtomicU32 = AtomicU32::new(GLASS_OPACITY_DEFAULT.to_bits());
    static BLUR: AtomicBool = AtomicBool::new(true);

    fn glass_alpha() -> f32 {
        f32::from_bits(GLASS_ALPHA.load(Ordering::Relaxed))
    }

    /// Whether the compositor blurs behind the large shell surfaces.
    fn blurred() -> bool {
        BLUR.load(Ordering::Relaxed) && !crate::anim::light()
    }

    /// Set the runtime accent, opacity and blur (see [`super::apply`]).
    pub(super) fn set(accent: Accent, glass: f32, blur: bool) {
        ACCENT_RGB.store(setting(accent), Ordering::Relaxed);
        GLASS_ALPHA.store(glass.to_bits(), Ordering::Relaxed);
        BLUR.store(blur, Ordering::Relaxed);
    }

    /// `color` with a different alpha.
    pub const fn alpha(color: Color, a: f32) -> Color {
        Color { a, ..color }
    }
}

/// Layout tokens (`DESIGN.md` §§ 3–5) so components line up visually.
pub mod metrics {
    /// The 4 px spacing grid.
    pub const SPACE_1: f32 = 4.0;
    pub const SPACE_2: f32 = 8.0;
    pub const SPACE_3: f32 = 12.0;
    pub const SPACE_4: f32 = 16.0;
    pub const SPACE_5: f32 = 20.0;
    pub const SPACE_6: f32 = 24.0;

    /// Small chips, tooltips, inline buttons.
    pub const RADIUS_SM: f32 = 6.0;
    /// Tiles behind app icons (launcher rows).
    pub const RADIUS_TILE: f32 = 8.0;
    /// List rows, inputs, icon hover backgrounds, buttons.
    pub const RADIUS_MD: f32 = 10.0;
    /// Popovers, notification cards, cards inside dialogs.
    pub const RADIUS_LG: f32 = 14.0;
    /// Outer shell of dock, launcher and dialogs.
    pub const RADIUS_XL: f32 = 18.0;
    /// Fully round ends (switches, indicators, chips).
    pub const RADIUS_PILL: f32 = 9999.0;

    /// Radius of something `padding` px inside a corner of `outer`: both
    /// arcs share a centre.
    pub const fn concentric(outer: f32, padding: f32) -> f32 {
        let inner = outer - padding;
        if inner < 4.0 { 4.0 } else { inner }
    }

    /// Badges, compact tooltips.
    pub const FONT_XS: f32 = 11.0;
    /// Panel items, captions.
    pub const FONT_SM: f32 = 12.0;
    /// Body, settings rows, notifications.
    pub const FONT_MD: f32 = 13.0;
    /// Section titles, dialog headers.
    pub const FONT_LG: f32 = 15.0;
    /// Launcher header, page titles.
    pub const FONT_XL: f32 = 20.0;
    /// Clock of the lock screen and greeter.
    pub const FONT_DISPLAY: f32 = 64.0;

    /// Smallest clickable area in the panel …
    pub const TARGET_PANEL: f32 = 28.0;
    /// … and in dialogs and settings.
    pub const TARGET: f32 = 36.0;

    /// Height of the top panel (also its exclusive zone).
    pub const PANEL_HEIGHT: u32 = 34;
    /// Gap between the dock and the bottom screen edge.
    pub const DOCK_MARGIN: i32 = 8;
    /// Gap between popovers (Quick Settings, menus, drawer) and screen edges.
    pub const POPOVER_MARGIN: i32 = 8;
    /// Notification popups: card width and gap to the panel and screen edge.
    pub const TOAST_WIDTH: u32 = 340;
    pub const TOAST_MARGIN: i32 = 12;
    /// Authentication dialog and the login card of lock screen and greeter.
    pub const DIALOG_WIDTH: f32 = 420.0;
    /// Width of Quick Settings and the notification drawer.
    pub const POPOVER_WIDTH: u32 = 380;
}

use metrics::{RADIUS_LG, RADIUS_MD, RADIUS_PILL, RADIUS_SM, RADIUS_XL, concentric};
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

/// `rgb`, lightened just enough to stand out on the dark surfaces: a dark
/// wallpaper or custom colour would otherwise hide every indicator, icon and
/// focus ring drawn in it.
fn legible_accent(rgb: u32) -> u32 {
    /// WCAG minimum for icons and control outlines.
    const MIN: f32 = 4.5;
    let c = hex(rgb & 0x00ff_ffff, 1.0);
    // Brighter in the same hue first, then paler.
    let peak = c.r.max(c.g).max(c.b).max(1.0 / 255.0);
    let vivid = Color::from_rgb(c.r / peak, c.g / peak, c.b / peak);
    let steps = |from, to| (0..=20).map(move |i| lerp_color(from, to, i as f32 / 20.0));
    let lightened = steps(c, vivid)
        .chain(steps(vivid, Color::WHITE))
        .find(|c| contrast(*c, SURFACE) >= MIN)
        .unwrap_or(Color::WHITE);
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u32;
    byte(lightened.r) << 16 | byte(lightened.g) << 8 | byte(lightened.b)
}

/// Apply `[appearance]`: accent, surface opacity, blur, font and motion.
/// Every component calls this at start-up and again on a live config
/// reload; styles read the values each time they are drawn. (The font is
/// the exception: a running component keeps the one it started with.)
pub fn apply(appearance: &crate::config::AppearanceConfig) {
    palette::set(appearance.accent, appearance.glass(), appearance.blur);
    crate::anim::set_motion(appearance.motion);
    crate::fonts::init(&appearance.font);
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

/// Layer-surface appearance: fully transparent so the rounded cards drawn
/// inside define the visible shape.
pub fn transparent_surface<S>(_state: &S, _theme: &Theme) -> iced::theme::Style {
    iced::theme::Style {
        background_color: Color::TRANSPARENT,
        text_color: TEXT,
    }
}

/// Opaque background for regular (xdg) windows such as `koon-welcome`.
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

// ---------------------------------------------------------------------------
// Building blocks
// ---------------------------------------------------------------------------

fn border(color: Color, radius: f32) -> Border {
    Border {
        color,
        width: 1.0,
        radius: Radius::from(radius),
    }
}

fn no_border(radius: f32) -> Border {
    Border {
        radius: Radius::from(radius),
        ..Border::default()
    }
}

/// `top` drawn over `base`. iced doesn't draw a border over the fill, it
/// draws it instead: a translucent hairline would be a see-through ring
/// around a surface, so it has to be mixed with the fill first.
fn over(top: Color, base: Color) -> Color {
    let a = top.a + base.a * (1.0 - top.a);
    if a <= f32::EPSILON {
        return Color::TRANSPARENT;
    }
    let mix = |t: f32, b: f32| (t * top.a + b * base.a * (1.0 - top.a)) / a;
    Color {
        r: mix(top.r, base.r),
        g: mix(top.g, base.g),
        b: mix(top.b, base.b),
        a,
    }
}

/// A filled container with a hairline.
fn filled(background: Color, edge: Color, radius: f32) -> container::Style {
    container::Style {
        background: Some(Background::Color(background)),
        text_color: Some(TEXT),
        border: border(over(edge, background), radius),
        ..container::Style::default()
    }
}

/// Interactive fill of a button status on top of a resting `rest`.
fn state_fill(status: button::Status, rest: Color) -> Color {
    match status {
        button::Status::Hovered => HOVER,
        button::Status::Pressed => PRESSED,
        button::Status::Active | button::Status::Disabled => rest,
    }
}

/// `base` with `amount` (0..1) of a hover on top.
fn hover_mix(base: Color, amount: f32) -> Color {
    lerp_color(base, HOVER, amount.clamp(0.0, 1.0))
}

const NOTHING: Color = hex(0xffffff, 0.0);

/// Direction of a gradient from top to bottom / from left to right.
const DOWN: Radians = Radians(std::f32::consts::PI);
const RIGHT: Radians = Radians(std::f32::consts::FRAC_PI_2);

fn blend(angle: Radians, from: Color, to: Color) -> Background {
    gradient::Linear::new(angle)
        .add_stop(0.0, from)
        .add_stop(1.0, to)
        .into()
}

/// The body of a glass surface: `base` with a breath of the accent, lit
/// from above. Only the colour changes, never the alpha, so text keeps the
/// contrast the opacity setting promises.
fn glass_body(base: Color, lift: f32) -> (Color, Color) {
    /// Share of the accent in the tint.
    const TINT: f32 = 0.05;
    let tinted = palette::alpha(lerp_color(base, accent(), TINT), base.a);
    (lighten(tinted, lift), tinted)
}

/// White at the top edge of cards. The panel gets less: it has text right
/// there, and often a bright sky behind it.
const LIFT_CARD: f32 = 0.07;
const LIFT_PANEL: f32 = 0.03;

/// The material of every Kōon surface: a lit, tinted body and a rim.
/// [`edge_light`] along the top completes it (`widgets::glass`).
fn glass(base: Color, radius: f32) -> container::Style {
    let (top, bottom) = glass_body(base, LIFT_CARD);
    container::Style {
        background: Some(blend(DOWN, top, bottom)),
        text_color: Some(TEXT),
        // One colour all around, so it is mixed with the middle of the body.
        border: border(over(BORDER_GLASS, lerp_color(top, bottom, 0.5)), radius),
        ..container::Style::default()
    }
}

/// A shadow or glow `drop` px below its quad. None in light mode: the
/// software renderer would draw it beneath translucent fills too.
fn shadow(color: Color, drop: f32, blur: f32) -> Shadow {
    if crate::anim::light() {
        return Shadow::default();
    }
    Shadow {
        color,
        offset: Vector::new(0.0, drop),
        blur_radius: blur,
    }
}

/// A shadow on a quad of its own: iced draws none for gradient fills.
fn cast_shadow(strength: f32, drop: f32, blur: f32) -> container::Style {
    container::Style {
        border: no_border(RADIUS_XL),
        shadow: shadow(hex(0x000000, strength), drop, blur),
        ..container::Style::default()
    }
}

// ---------------------------------------------------------------------------
// Surfaces
// ---------------------------------------------------------------------------

/// The top panel's strip: the glass of the dock and launcher, edge to edge,
/// so without a rim ([`panel_edge`] closes it off at the bottom).
pub fn panel_bar(_theme: &Theme) -> container::Style {
    let (top, bottom) = glass_body(surface_base(), LIFT_PANEL);
    container::Style {
        background: Some(blend(DOWN, top, bottom)),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// The panel's lower edge (use on a 1 px tall container).
pub fn panel_edge(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BORDER_GLASS)),
        ..container::Style::default()
    }
}

/// Outer shell of the large blurred surfaces (launcher, dock, lock card):
/// `surface-base` glass.
pub fn shell_card(_theme: &Theme) -> container::Style {
    glass(surface_base(), RADIUS_XL).grouped()
}

/// Shadow of the launcher, which floats above everything.
pub fn launcher_shadow(_theme: &Theme) -> container::Style {
    cast_shadow(0.55, 16.0, 48.0)
}

/// Shadow of the dock, which hovers just above the wallpaper.
pub fn dock_shadow(_theme: &Theme) -> container::Style {
    cast_shadow(0.36, 4.0, 16.0)
}

/// Light caught by the top edge of a glass surface: brightest in the middle,
/// gone where the corners begin (use on a 1 px tall container).
pub fn edge_light(_theme: &Theme) -> container::Style {
    let light = gradient::Linear::new(RIGHT)
        .add_stop(0.0, NOTHING)
        .add_stop(0.25, EDGE_LIGHT)
        .add_stop(0.75, EDGE_LIGHT)
        .add_stop(1.0, NOTHING);
    container::Style {
        background: Some(light.into()),
        ..container::Style::default()
    }
    .grouped()
}

/// Popovers, menus, drawers and toasts: `surface-elevated` glass.
/// No shadow: their surfaces are exactly as large as the card.
pub fn popover_card(_theme: &Theme) -> container::Style {
    glass(surface_elevated(), RADIUS_LG).grouped()
}

/// Modal dialog (`koon-polkit-agent`): the popover surface with the outer
/// shell radius and a soft shadow that lifts it off the dimmed screen.
pub fn dialog_card(_theme: &Theme) -> container::Style {
    let mut style = filled(surface_elevated(), BORDER, RADIUS_XL);
    style.shadow = Shadow {
        color: hex(0x000000, 0.36),
        offset: Vector::new(0.0, 8.0),
        blur_radius: 32.0,
    };
    style.grouped()
}

/// Group of rows inside a card: one step lighter, with a hairline.
pub fn section(_theme: &Theme) -> container::Style {
    filled(INTERACTIVE, BORDER, concentric(RADIUS_LG, metrics::SPACE_1)).grouped()
}

/// One-pixel hairline between groups (use on a 1 px tall container).
pub fn divider(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BORDER)),
        ..container::Style::default()
    }
    .grouped()
}

/// Fully transparent full-screen surface that closes popovers on click.
pub fn click_catcher(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(Color::TRANSPARENT)),
        ..container::Style::default()
    }
}

/// Darkened full-screen veil behind the launcher and dialogs.
pub fn dim_backdrop(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(hex(
            0x000000,
            0.40 * opacity.clamp(0.0, 1.0),
        ))),
        ..container::Style::default()
    }
}

/// Lock screen / greeter background when no wallpaper is set: the base with
/// a breath of the accent towards one corner.
pub fn backdrop(_theme: &Theme) -> container::Style {
    let tint = |t| palette::alpha(lerp_color(BASE, accent(), t), 1.0);
    let gradient = gradient::Linear::new(Radians(2.4))
        .add_stop(0.0, BASE)
        .add_stop(0.6, tint(0.05))
        .add_stop(1.0, tint(0.16));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// Dark veil drawn over a wallpaper so text stays readable.
pub fn scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x000000, 0.48))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

// ---------------------------------------------------------------------------
// Buttons and rows
// ---------------------------------------------------------------------------

/// Transparent button that lights up on hover (icon buttons, menu rows).
pub fn ghost_button(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(state_fill(status, NOTHING))),
        text_color: if matches!(status, button::Status::Disabled) {
            TEXT_MUTED
        } else {
            TEXT
        },
        border: no_border(RADIUS_MD),
        ..button::Style::default()
    }
    .grouped()
}

/// Button that represents a destructive action (power off, log out).
pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = ghost_button(theme, status);
    style.text_color = gf(DANGER);
    let fill = match status {
        button::Status::Hovered => 0.14,
        button::Status::Pressed => 0.22,
        _ => return style,
    };
    style.background = Some(Background::Color(gf(palette::alpha(DANGER, fill))));
    style
}

/// Filled destructive button (the confirming click).
pub fn danger_filled(_theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.9,
        button::Status::Pressed => 0.8,
        _ => 1.0,
    };
    button::Style {
        background: Some(Background::Color(palette::alpha(DANGER, alpha))),
        text_color: readable_on(DANGER),
        border: no_border(RADIUS_MD),
        ..button::Style::default()
    }
    .grouped()
}

/// Style for a list row; `selected` rows get the accent tint.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = ghost_button(theme, status);
        if selected {
            let alpha = match status {
                button::Status::Hovered => 0.24,
                button::Status::Pressed => 0.28,
                _ => 0.18,
            };
            style.background = Some(Background::Color(gf(palette::alpha(accent(), alpha))));
        }
        style
    }
}

/// A selectable option card. Both states have a fill and a hairline, so a
/// pair of them looks like a pair; the chosen one has them in the accent.
pub fn choice_card(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = list_row(selected)(theme, status);
        let edge = if selected {
            palette::alpha(accent(), 0.30)
        } else {
            BORDER
        };
        let fill = match style.background {
            Some(Background::Color(fill)) if fill.a > 0.0 => fill,
            _ => gf(INTERACTIVE),
        };
        style.background = Some(Background::Color(fill));
        style.border = border(over(gf(edge), fill), RADIUS_MD);
        style
    }
}

/// Tonal button for an action beside a primary one: the accent as a tint
/// only (Apply next to Next).
pub fn tonal_button(theme: &Theme, status: button::Status) -> button::Style {
    let tint = match status {
        button::Status::Active => 0.18,
        button::Status::Hovered => 0.24,
        button::Status::Pressed => 0.28,
        button::Status::Disabled => return neutral_button(theme, status),
    };
    let fill = palette::alpha(accent(), tint);
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: TEXT,
        border: border(over(palette::alpha(accent(), 0.16), fill), RADIUS_MD),
        ..button::Style::default()
    }
    .grouped()
}

/// Filled accent button (primary action: Unlock, Log In, Connect).
/// Disabled it keeps a tint of the accent and a readable label, so it still
/// is the primary button and not weaker than a [`neutral_button`] beside it.
pub fn accent_button(_theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.9,
        button::Status::Pressed => 0.8,
        button::Status::Active => 1.0,
        button::Status::Disabled => {
            let fill = palette::alpha(accent(), 0.12);
            return button::Style {
                background: Some(Background::Color(fill)),
                text_color: TEXT_SECONDARY,
                border: border(over(palette::alpha(accent(), 0.16), fill), RADIUS_MD),
                ..button::Style::default()
            }
            .grouped();
        }
    };
    button::Style {
        background: Some(Background::Color(palette::alpha(accent(), alpha))),
        text_color: accent_on(),
        border: no_border(RADIUS_MD),
        ..button::Style::default()
    }
    .grouped()
}

/// Neutral filled button next to an [`accent_button`] (Cancel, Back).
pub fn neutral_button(_theme: &Theme, status: button::Status) -> button::Style {
    let disabled = matches!(status, button::Status::Disabled);
    let fill = if disabled {
        hex(0xffffff, 0.03)
    } else {
        state_fill(status, INTERACTIVE)
    };
    button::Style {
        background: Some(Background::Color(fill)),
        text_color: if disabled { TEXT_MUTED } else { TEXT },
        border: border(over(BORDER, fill), RADIUS_MD),
        ..button::Style::default()
    }
    .grouped()
}

/// Round icon button with a faint fill (media controls, submit arrow).
pub fn round_button(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(state_fill(status, INTERACTIVE))),
        text_color: TEXT,
        border: no_border(RADIUS_PILL),
        ..button::Style::default()
    }
    .grouped()
}

/// Round filled accent button (play, submit).
pub fn round_accent_button(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = accent_button(theme, status);
    style.border = no_border(RADIUS_PILL);
    style
}

/// A round colour swatch (accent presets); the chosen one gets a ring.
pub fn swatch(color: Color, selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (ring, width) = if selected {
            (TEXT, 2.0)
        } else if hovered {
            (palette::alpha(TEXT, 0.5), 2.0)
        } else {
            (BORDER, 1.0)
        };
        button::Style {
            background: Some(Background::Color(color)),
            text_color: readable_on(color),
            border: Border {
                color: ring,
                width,
                radius: Radius::from(RADIUS_PILL),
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
                radius: Radius::from(RADIUS_MD),
            },
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Tab or segment of a segmented control (`active` 0..1, a tween). Neutral:
/// the accent belongs to the selection below it.
pub fn tab_pill(active: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = active.clamp(0.0, 1.0);
        button::Style {
            background: Some(Background::Color(lerp_color(
                state_fill(status, NOTHING),
                PRESSED,
                a,
            ))),
            text_color: lerp_color(TEXT_SECONDARY, TEXT, a),
            border: no_border(RADIUS_PILL),
            ..button::Style::default()
        }
        .grouped()
    }
}

// ---------------------------------------------------------------------------
// Quick-toggle tiles
// ---------------------------------------------------------------------------

/// Quick-toggle tile without tweens; `active` ones are tinted.
pub fn tile(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        tile_fade(f32::from(active), f32::from(hovered))(theme, status)
    }
}

/// Quick-toggle tile. `active` (0 = off, 1 = on) blends in the accent tint,
/// `hover` (0..1) lightens it; both come from tweens, so changes cross-fade.
pub fn tile_fade(active: f32, hover: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = active.clamp(0.0, 1.0);
        let h = match status {
            button::Status::Disabled => 0.0,
            button::Status::Pressed => 1.0,
            _ => hover.clamp(0.0, 1.0),
        };
        let off = hover_mix(INTERACTIVE, h);
        let on = palette::alpha(accent(), 0.16 + 0.06 * h);
        let fill = lerp_color(off, on, a);
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: TEXT,
            border: border(
                over(lerp_color(BORDER, palette::alpha(accent(), 0.12), a), fill),
                concentric(RADIUS_XL, metrics::SPACE_1),
            ),
            ..button::Style::default()
        }
        .grouped()
    }
}

/// Round chip behind a tile's icon: filled with the accent when on.
pub fn tile_chip(active: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        container::Style {
            background: Some(Background::Color(lerp_color(
                HOVER,
                accent(),
                active.clamp(0.0, 1.0),
            ))),
            border: no_border(RADIUS_PILL),
            ..container::Style::default()
        }
        .grouped()
    }
}

/// Icon colour on a [`tile_chip`].
pub fn tile_icon(active: f32) -> Color {
    lerp_color(TEXT, accent_on(), active.clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Inputs and controls
// ---------------------------------------------------------------------------

/// Text field with its own fill and frame.
pub fn search_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let edge = match status {
        text_input::Status::Focused { .. } => accent(),
        text_input::Status::Hovered => BORDER_STRONG,
        _ => BORDER,
    };
    text_input::Style {
        background: Background::Color(INTERACTIVE),
        border: border(over(edge, INTERACTIVE), RADIUS_MD),
        icon: TEXT_SECONDARY,
        placeholder: TEXT_MUTED,
        value: TEXT,
        selection: palette::alpha(accent(), 0.35),
    }
    .grouped()
}

/// A text input without fill or frame of its own: the surface around it (a
/// [`field_frame`], the launcher's header) defines the look.
pub fn bare_input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    let mut style = search_input(theme, status);
    style.background = Background::Color(Color::TRANSPARENT);
    style.border = no_border(RADIUS_MD);
    style
}

/// Text field that turns red after a failed attempt (Wi-Fi password).
pub fn password_input(error: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        let mut style = search_input(theme, status);
        if error {
            style.border.color = gf(DANGER);
        }
        style
    }
}

/// Frame around a [`bare_input`]; `focus` (0..1, a tween) fades the hairline
/// into the accent, `error` turns it red.
pub fn field_frame(focus: f32, error: bool) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let edge = if error {
            DANGER
        } else {
            lerp_color(BORDER_STRONG, accent(), focus.clamp(0.0, 1.0))
        };
        filled(INTERACTIVE, edge, RADIUS_MD).grouped()
    }
}

/// Thin, unobtrusive scrollbar.
pub fn thin_scrollable(theme: &Theme, status: scrollable::Status) -> scrollable::Style {
    let mut style = scrollable::default(theme, status);
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(BORDER_STRONG),
            border: no_border(RADIUS_PILL),
        },
    };
    style.vertical_rail = rail;
    style.horizontal_rail = rail;
    style.container = container::Style::default();
    style.grouped()
}

/// Volume / brightness slider: a thick rounded track and a slim bar as the
/// handle, which is as tall as the slider widget.
pub fn slider(_theme: &Theme, status: iced_slider::Status) -> iced_slider::Style {
    slider_level(status, false)
}

/// [`slider`]; a `dimmed` one (muted) loses its accent.
pub fn slider_dimmed(dimmed: bool) -> impl Fn(&Theme, iced_slider::Status) -> iced_slider::Style {
    move |_, status| slider_level(status, dimmed)
}

fn slider_level(status: iced_slider::Status, dimmed: bool) -> iced_slider::Style {
    let rest = match status {
        iced_slider::Status::Active => INTERACTIVE,
        iced_slider::Status::Hovered | iced_slider::Status::Dragged => HOVER,
    };
    let level = if dimmed { TEXT_MUTED } else { accent() };
    iced_slider::Style {
        rail: iced_slider::Rail {
            backgrounds: (Background::Color(level), Background::Color(rest)),
            width: 12.0,
            border: no_border(6.0),
        },
        handle: iced_slider::Handle {
            shape: iced_slider::HandleShape::Rectangle {
                width: 4,
                border_radius: Radius::from(2.0),
            },
            background: Background::Color(if dimmed { TEXT_SECONDARY } else { TEXT }),
            border_width: 0.0,
            border_color: Color::TRANSPARENT,
        },
    }
    .grouped()
}

/// On/off switch.
pub fn toggler(_theme: &Theme, status: iced_toggler::Status) -> iced_toggler::Style {
    let (on, hovered, disabled) = match status {
        iced_toggler::Status::Active { is_toggled } => (is_toggled, false, false),
        iced_toggler::Status::Hovered { is_toggled } => (is_toggled, true, false),
        iced_toggler::Status::Disabled { is_toggled } => (is_toggled, false, true),
    };
    let track = match (on, hovered) {
        (true, false) => accent(),
        (true, true) => palette::alpha(accent(), 0.9),
        (false, false) => HOVER,
        (false, true) => PRESSED,
    };
    let dim = if disabled { 0.45 } else { 1.0 };
    iced_toggler::Style {
        background: Background::Color(fade(track, dim)),
        background_border_width: 1.0,
        background_border_color: if on { track } else { over(BORDER, track) },
        foreground: Background::Color(fade(if on { accent_on() } else { TEXT_SECONDARY }, dim)),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: Some(TEXT),
        border_radius: None,
        padding_ratio: 0.16,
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
        (true, true) => palette::alpha(accent(), 0.9),
        (false, false) => INTERACTIVE,
        (false, true) => HOVER,
    };
    iced_checkbox::Style {
        background: Background::Color(background),
        icon_color: accent_on(),
        border: border(
            if checked {
                background
            } else {
                over(BORDER_STRONG, background)
            },
            4.0,
        ),
        text_color: Some(TEXT),
    }
    .grouped()
}

/// Thin progress bar (OSD level, notification timeout).
pub fn progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(HOVER),
        bar: Background::Color(accent()),
        border: no_border(RADIUS_PILL),
    }
    .grouped()
}

/// Tint a monochrome SVG icon with `color`.
pub fn svg_tint(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
    move |_, _| svg::Style {
        color: Some(gf(color)),
    }
}

// ---------------------------------------------------------------------------
// Chips, badges and small marks
// ---------------------------------------------------------------------------

/// Small rounded chip for status read-outs (battery, layout, Caps Lock).
pub fn pill(_theme: &Theme) -> container::Style {
    filled(INTERACTIVE, BORDER, RADIUS_PILL).grouped()
}

/// Warning chip (Caps Lock on).
pub fn warning_pill(_theme: &Theme) -> container::Style {
    let mut style = filled(palette::alpha(WARNING, 0.12), NOTHING, RADIUS_PILL);
    style.text_color = Some(WARNING);
    style.grouped()
}

/// Mode / category badge in the accent tint.
pub fn badge(_theme: &Theme) -> container::Style {
    let mut style = filled(accent_soft(), NOTHING, RADIUS_PILL);
    style.text_color = Some(accent());
    style.grouped()
}

/// Keyboard-key chip (`Enter`, `Tab`, `Esc`): a raised cap with a hard
/// lower edge.
pub fn kbd(_theme: &Theme) -> container::Style {
    let mut style = filled(HOVER, BORDER_GLASS, RADIUS_SM);
    style.text_color = Some(TEXT);
    style.shadow = shadow(hex(0x000000, 0.40), 1.0, 0.0);
    style.grouped()
}

/// A small round status light (recording, pending updates).
pub fn status_dot(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        container::Style {
            background: Some(Background::Color(color)),
            border: no_border(RADIUS_PILL),
            ..container::Style::default()
        }
        .grouped()
    }
}

/// Rounded tile behind a dialog's or a row's leading icon, in the accent
/// tint.
pub fn icon_tile(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(accent_soft())),
        text_color: Some(accent()),
        border: no_border(RADIUS_MD),
        ..container::Style::default()
    }
    .grouped()
}

/// Placeholder avatar: the initial on a disc in the accent tint.
pub fn avatar_frame(size: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        // Opaque, so it looks the same on glass and on a wallpaper.
        let disc = palette::alpha(lerp_color(SURFACE, accent(), 0.22), 1.0);
        container::Style {
            background: Some(Background::Color(disc)),
            text_color: Some(accent()),
            border: no_border(size / 2.0),
            ..container::Style::default()
        }
        .grouped()
    }
}

// ---------------------------------------------------------------------------
// Lock screen / greeter
// ---------------------------------------------------------------------------

/// The centred login card of the lock screen and greeter.
pub fn login_card(theme: &Theme) -> container::Style {
    shell_card(theme)
}

/// Thin ring around the login avatar.
pub fn avatar_ring(_theme: &Theme) -> container::Style {
    container::Style {
        border: Border {
            color: accent(),
            width: 2.0,
            radius: Radius::from(RADIUS_PILL),
        },
        ..container::Style::default()
    }
    .grouped()
}

/// Status capsule directly on the wallpaper.
pub fn glass_pill(_theme: &Theme) -> container::Style {
    filled(surface_base(), BORDER, RADIUS_PILL).grouped()
}

/// Button directly on the wallpaper (the lock screen's power bar). `armed`
/// (0..1) tints it red while it waits for the confirming second click.
pub fn glass_button(armed: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let a = armed.clamp(0.0, 1.0);
        let base = surface_base();
        let rest = match status {
            button::Status::Hovered => lighten(base, HOVER.a),
            button::Status::Pressed => lighten(base, PRESSED.a),
            _ => base,
        };
        let fill = lerp_color(rest, lerp_color(base, DANGER, 0.25), a);
        button::Style {
            background: Some(Background::Color(fill)),
            text_color: lerp_color(TEXT, DANGER, a),
            border: border(
                over(lerp_color(BORDER, palette::alpha(DANGER, 0.6), a), fill),
                RADIUS_PILL,
            ),
            ..button::Style::default()
        }
        .grouped()
    }
}

/// `color` with `amount` of white mixed in, its alpha kept.
fn lighten(color: Color, amount: f32) -> Color {
    palette::alpha(lerp_color(color, Color::WHITE, amount), color.a)
}

/// Icon colour of a [`glass_button`].
pub fn glass_button_icon(armed: f32) -> Color {
    lerp_color(TEXT, DANGER, armed.clamp(0.0, 1.0))
}

// ---------------------------------------------------------------------------
// Panel
// ---------------------------------------------------------------------------

/// Panel module. `hover` (0..1) fades in the fill; `active` (0..1, a tween)
/// blends in the accent tint of a module whose popover is open.
/// `raised` ones have a fill at rest too.
pub fn capsule(
    raised: bool,
    hover: f32,
    active: f32,
) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let rest = if matches!(status, button::Status::Pressed) {
            PRESSED
        } else {
            hover_mix(if raised { INTERACTIVE } else { NOTHING }, hover)
        };
        button::Style {
            background: Some(Background::Color(lerp_color(
                rest,
                palette::alpha(accent(), 0.18 + 0.06 * hover.clamp(0.0, 1.0)),
                active.clamp(0.0, 1.0),
            ))),
            text_color: TEXT,
            border: no_border(RADIUS_PILL),
            ..button::Style::default()
        }
    }
}

/// Tray icon in the panel: a ghost button, tinted while its menu is open
/// (`open`, 0..1) or when the item asks for attention.
pub fn tray_icon(open: f32, attention: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let rest = if attention { accent_soft() } else { NOTHING };
        button::Style {
            background: Some(Background::Color(lerp_color(
                state_fill(status, rest),
                accent_soft(),
                open.clamp(0.0, 1.0),
            ))),
            text_color: TEXT,
            border: no_border(RADIUS_MD),
            ..button::Style::default()
        }
    }
}

/// The accent pill that glides over the active workspace slot.
pub fn workspace_indicator(_theme: &Theme) -> container::Style {
    status_dot(accent())(_theme)
}

// ---------------------------------------------------------------------------
// Launcher
// ---------------------------------------------------------------------------

/// The launcher's search field: a raised well with an accent rim and a soft
/// glow. It always has the keyboard focus, so there is no unfocused look.
pub fn launcher_search(_theme: &Theme) -> container::Style {
    let mut style = filled(
        INTERACTIVE,
        palette::alpha(accent(), 0.55),
        concentric(RADIUS_XL, metrics::SPACE_2),
    );
    style.shadow = shadow(palette::alpha(accent(), 0.30), 0.0, 8.0);
    style
}

/// Text of the [`launcher_search`] field.
pub fn launcher_input(theme: &Theme, status: text_input::Status) -> text_input::Style {
    text_input::Style {
        placeholder: palette::alpha(TEXT_SECONDARY, 0.85),
        ..bare_input(theme, status)
    }
}

/// Launcher result row: transparent, because the moving highlight beneath it
/// already follows the pointer.
pub fn result_row(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = ghost_button(theme, status);
    if !matches!(status, button::Status::Pressed) {
        style.background = None;
    }
    style
}

/// The sliding selection behind launcher rows: a tinted pill, strongest
/// where [`selection_edge`] marks it.
pub fn selection_highlight(_theme: &Theme) -> container::Style {
    let tint = |a| palette::alpha(accent(), a);
    container::Style {
        background: Some(blend(RIGHT, tint(0.30), tint(0.14))),
        border: border(
            over(INTERACTIVE, tint(0.24)),
            concentric(RADIUS_XL, metrics::SPACE_2),
        ),
        ..container::Style::default()
    }
}

/// The accent mark on the left of the selection.
pub fn selection_edge(theme: &Theme) -> container::Style {
    status_dot(accent())(theme)
}

/// Tile behind an app icon in the launcher.
pub fn app_tile(_theme: &Theme) -> container::Style {
    filled(INTERACTIVE, BORDER, TILE_RADIUS)
}

/// [`app_tile`] of an action drawn by us, tinted with its `color` unless
/// that is just the text colour.
pub fn action_tile(color: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        if color == TEXT {
            return app_tile(theme);
        }
        filled(
            palette::alpha(color, 0.16),
            palette::alpha(color, 0.12),
            TILE_RADIUS,
        )
    }
}

/// Between the row's corners and those of typical app icons.
const TILE_RADIUS: f32 = metrics::RADIUS_TILE;

/// The launcher's footer: a darker strip set into the bottom of the card,
/// inside its 1 px rim.
pub fn launcher_footer(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x000000, 0.16))),
        border: Border {
            radius: Radius::default().bottom(RADIUS_XL - 1.0),
            ..Border::default()
        },
        ..container::Style::default()
    }
}

// ---------------------------------------------------------------------------
// Dock
// ---------------------------------------------------------------------------

/// Tile behind the dock's "all apps" glyph, so it weighs as much as the app
/// icons beside it.
pub fn dock_launcher_tile(hover: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| filled(hover_mix(INTERACTIVE, hover), BORDER, RADIUS_MD)
}

/// Dock icon cell: hover fill and a short accent flash when `flash` > 0.
pub fn dock_cell(hover: f32, flash: f32) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let rest = if matches!(status, button::Status::Pressed) {
            PRESSED
        } else {
            hover_mix(NOTHING, hover)
        };
        button::Style {
            background: Some(Background::Color(lerp_color(
                rest,
                palette::alpha(accent(), 0.30),
                flash.clamp(0.0, 1.0),
            ))),
            text_color: TEXT,
            border: no_border(concentric(RADIUS_XL, metrics::SPACE_1)),
            ..button::Style::default()
        }
    }
}

/// Colour of the dock's "all apps" glyph for a `hover` of 0..1.
pub fn dock_launcher_glyph(hover: f32) -> Color {
    lerp_color(TEXT, accent(), hover.clamp(0.0, 1.0))
}

/// Running indicator: a dim dot for background apps that turns into the
/// accent as `focus` goes to 1.
pub fn dock_indicator(focus: f32) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let color = lerp_color(
            palette::alpha(TEXT_SECONDARY, 0.7),
            accent(),
            focus.clamp(0.0, 1.0),
        );
        status_dot(color)(theme)
    }
}

/// App-name bubble above a dock icon, faded by `opacity`.
pub fn dock_tooltip(opacity: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| {
        let mut style = filled(surface_elevated(), BORDER, RADIUS_SM);
        style.background = Some(Background::Color(fade(surface_elevated(), opacity)));
        style.border.color = fade(style.border.color, opacity);
        style.text_color = Some(fade(TEXT, opacity));
        style
    }
}

/// Text colour inside [`dock_tooltip`].
pub fn dock_tooltip_text(opacity: f32) -> Color {
    fade(TEXT, opacity)
}

// ---------------------------------------------------------------------------
// Notifications
// ---------------------------------------------------------------------------

/// Notification toast card; critical notifications get a red edge.
pub fn toast(critical: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = popover_card(theme);
        if critical {
            style.border.color = gf(over(palette::alpha(DANGER, 0.6), surface_elevated()));
        }
        style
    }
}

#[cfg(test)]
mod tests {
    use super::palette::{self, resolve, setting};
    use super::{
        LIFT_PANEL, contrast, glass_body, hex, legible_accent, metrics, over, readable_on,
    };
    use crate::config::Accent;

    fn colour_cube() -> impl Iterator<Item = u32> {
        let steps = || (0..=255u32).step_by(17);
        steps().flat_map(move |r| {
            steps().flat_map(move |g| steps().map(move |b| r << 16 | g << 8 | b))
        })
    }

    #[test]
    fn text_on_any_accent_is_readable() {
        // Wallpaper accents can be anything.
        for rgb in colour_cube() {
            let accent = hex(rgb, 1.0);
            let ratio = contrast(accent, readable_on(accent));
            assert!(ratio >= 4.5, "{rgb:06x}: {ratio}");
        }
    }

    #[test]
    fn any_accent_stands_out_on_the_surfaces() {
        for rgb in colour_cube() {
            let ratio = contrast(hex(legible_accent(rgb), 1.0), palette::SURFACE);
            assert!(ratio >= 4.4, "{rgb:06x}: {ratio}");
        }
        // Colours that already do are left alone.
        assert_eq!(legible_accent(0x8ab4f8), 0x8ab4f8);
    }

    #[test]
    fn presets_and_state_colours_are_legible() {
        for accent in Accent::ALL {
            let ratio = contrast(palette::accent_preset(accent), palette::SURFACE);
            assert!(ratio >= 4.5, "{accent:?}: {ratio}");
        }
        for c in [palette::DANGER, palette::SUCCESS, palette::WARNING] {
            assert!(contrast(c, palette::SURFACE) >= 4.5);
        }
        assert!(contrast(palette::TEXT, palette::SURFACE) >= 7.0);
        assert!(contrast(palette::TEXT_SECONDARY, palette::SURFACE) >= 4.5);
        assert!(contrast(palette::TEXT_MUTED, palette::SURFACE) >= 3.0);
    }

    #[test]
    fn only_auto_follows_the_wallpaper() {
        assert_eq!(resolve(setting(Accent::Auto), 0xa855f7), 0xa855f7);
        assert_eq!(resolve(setting(Accent::Sky), 0xa855f7), 0x38bdf8);
        assert_eq!(
            resolve(setting(Accent::Custom(0xf97316)), 0xa855f7),
            0xf97316
        );
    }

    #[test]
    fn hairlines_are_drawn_over_the_surface() {
        let surface = hex(0x121216, 0.78);
        let edge = over(palette::BORDER, surface);
        assert!(edge.a >= surface.a && edge.r > surface.r);
        assert_eq!(over(palette::DANGER, surface), palette::DANGER);
        assert_eq!(over(hex(0xffffff, 0.0), surface).a, surface.a);
    }

    #[test]
    fn panel_text_is_readable_over_a_white_wallpaper() {
        let alpha = crate::config::GLASS_OPACITY_DEFAULT;
        let (top, bottom) = glass_body(hex(0x121216, alpha), LIFT_PANEL);
        for glass in [top, bottom] {
            let shown = over(glass, iced::Color::WHITE);
            for text in [palette::TEXT, palette::TEXT_GLASS] {
                let ratio = contrast(over(text, shown), shown);
                assert!(ratio >= 4.5, "{ratio}");
            }
        }
    }

    #[test]
    fn inner_corners_are_concentric() {
        assert_eq!(metrics::concentric(18.0, 6.0), 12.0);
        assert_eq!(metrics::concentric(6.0, 8.0), 4.0);
    }
}
