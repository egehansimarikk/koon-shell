//! Kōon Dark: the shared colour palette and widget styles.
//!
//! The palette is intentionally small: an anthracite base, translucent
//! "glass" surfaces and two soft accents. Keep `assets/labwc/themerc` in sync
//! when changing colours here so window decorations match the shell.

use iced::border::Radius;
use iced::widget::{
    button, checkbox as iced_checkbox, container, progress_bar, scrollable, slider as iced_slider,
    svg, text_input, toggler as iced_toggler,
};
use iced::{Background, Border, Color, Gradient, Radians, Shadow, Theme, Vector, gradient};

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
pub mod palette {
    use super::hex;
    use iced::Color;

    /// Deepest background (anthracite).
    pub const BASE: Color = hex(0x111217, 1.0);
    /// Opaque surface for cards and list rows.
    pub const SURFACE: Color = hex(0x1d1f27, 1.0);
    /// Hovered surface.
    pub const SURFACE_HOVER: Color = hex(0x2a2d3a, 0.85);
    /// Pressed / selected surface.
    pub const SURFACE_ACTIVE: Color = hex(0x343852, 0.95);
    /// Translucent glass used by panel, dock and launcher.
    pub const GLASS: Color = hex(0x14151b, 0.82);
    /// Slightly denser glass for overlays that sit above windows.
    pub const GLASS_STRONG: Color = hex(0x14151b, 0.92);
    /// Hairline borders on glass.
    pub const BORDER: Color = hex(0xffffff, 0.07);
    /// Borders of focused elements.
    pub const BORDER_STRONG: Color = hex(0xffffff, 0.14);

    pub const TEXT: Color = hex(0xe7e8f0, 1.0);
    pub const TEXT_MUTED: Color = hex(0x9ea1b3, 1.0);
    pub const TEXT_DIM: Color = hex(0x6b6f82, 1.0);

    /// Primary accent (soft lavender).
    pub const ACCENT: Color = hex(0x9d8cff, 1.0);
    /// Accent tint for selected backgrounds.
    pub const ACCENT_SOFT: Color = hex(0x9d8cff, 0.20);
    /// Secondary accent (soft teal).
    pub const TEAL: Color = hex(0x74d4c6, 1.0);

    pub const SUCCESS: Color = hex(0x86d4a1, 1.0);
    pub const WARNING: Color = hex(0xf0c674, 1.0);
    pub const DANGER: Color = hex(0xf2848a, 1.0);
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

/// The iced theme every Kōon component renders with.
pub fn theme() -> Theme {
    Theme::custom(
        "Kōon Dark",
        iced::theme::Palette {
            background: BASE,
            text: TEXT,
            primary: ACCENT,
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
        background: Some(Background::Color(GLASS)),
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
        background: Some(Background::Color(GLASS_STRONG)),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::from(metrics::RADIUS_LARGE),
        },
        shadow: soft_shadow(),
        ..container::Style::default()
    }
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
}

/// Button that represents a destructive action (power off, log out).
pub fn danger_button(theme: &Theme, status: button::Status) -> button::Style {
    let mut style = ghost_button(theme, status);
    style.text_color = DANGER;
    if matches!(status, button::Status::Hovered | button::Status::Pressed) {
        style.background = Some(Background::Color(hex(0xf2848a, 0.16)));
    }
    style
}

/// Style for a list row; `selected` rows get the accent tint.
pub fn list_row(selected: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let mut style = ghost_button(theme, status);
        if selected {
            style.background = Some(Background::Color(ACCENT_SOFT));
            style.border = Border {
                color: hex(0x9d8cff, 0.35),
                width: 1.0,
                radius: Radius::from(metrics::RADIUS),
            };
        }
        style
    }
}

/// Borderless search field that blends into a glass card.
pub fn search_input(_theme: &Theme, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => hex(0x9d8cff, 0.55),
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
        selection: hex(0x9d8cff, 0.35),
    }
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
    style
}

/// Tint a monochrome SVG icon with `color`.
pub fn svg_tint(color: Color) -> impl Fn(&Theme, svg::Status) -> svg::Style {
    move |_, _| svg::Style { color: Some(color) }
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
}

/// Warning chip (Caps Lock on).
pub fn warning_pill(theme: &Theme) -> container::Style {
    let mut style = pill(theme);
    style.background = Some(Background::Color(hex(0xf0c674, 0.14)));
    style.border.color = hex(0xf0c674, 0.35);
    style.text_color = Some(WARNING);
    style
}

/// Quick-toggle tile; `active` tiles are tinted with the accent.
pub fn tile(active: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |_, status| {
        let hovered = matches!(status, button::Status::Hovered | button::Status::Pressed);
        let (bg, border) = match (active, hovered) {
            (true, false) => (hex(0x9d8cff, 0.26), hex(0x9d8cff, 0.45)),
            (true, true) => (hex(0x9d8cff, 0.34), hex(0x9d8cff, 0.6)),
            (false, false) => (hex(0xffffff, 0.06), BORDER),
            (false, true) => (hex(0xffffff, 0.10), BORDER_STRONG),
        };
        button::Style {
            background: Some(Background::Color(bg)),
            text_color: TEXT,
            border: Border {
                color: border,
                width: 1.0,
                radius: Radius::from(metrics::RADIUS + 4.0),
            },
            ..button::Style::default()
        }
    }
}

/// Filled accent button (primary action: Unlock, Log In, Connect).
pub fn accent_button(_theme: &Theme, status: button::Status) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.9,
        button::Status::Pressed => 0.75,
        button::Status::Disabled => 0.35,
        button::Status::Active => 1.0,
    };
    button::Style {
        background: Some(Background::Color(hex(0x9d8cff, alpha))),
        text_color: BASE,
        border: Border {
            radius: Radius::from(metrics::RADIUS),
            ..Border::default()
        },
        ..button::Style::default()
    }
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
}

/// Volume / brightness slider.
pub fn slider(_theme: &Theme, status: iced_slider::Status) -> iced_slider::Style {
    let handle = match status {
        iced_slider::Status::Hovered | iced_slider::Status::Dragged => TEXT,
        iced_slider::Status::Active => hex(0xe7e8f0, 0.92),
    };
    iced_slider::Style {
        rail: iced_slider::Rail {
            backgrounds: (
                Background::Color(ACCENT),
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
            border_color: ACCENT,
        },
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
        background: Background::Color(if on { ACCENT } else { hex(0xffffff, 0.16) }),
        background_border_width: 0.0,
        background_border_color: Color::TRANSPARENT,
        foreground: Background::Color(if on { BASE } else { TEXT }),
        foreground_border_width: 0.0,
        foreground_border_color: Color::TRANSPARENT,
        text_color: Some(TEXT),
        border_radius: None,
        padding_ratio: 0.12,
    }
}

/// Check box in the accent colour.
pub fn checkbox(_theme: &Theme, status: iced_checkbox::Status) -> iced_checkbox::Style {
    let (checked, hovered) = match status {
        iced_checkbox::Status::Active { is_checked } => (is_checked, false),
        iced_checkbox::Status::Hovered { is_checked } => (is_checked, true),
        iced_checkbox::Status::Disabled { is_checked } => (is_checked, false),
    };
    let background = match (checked, hovered) {
        (true, false) => ACCENT,
        (true, true) => hex(0x9d8cff, 0.85),
        (false, false) => hex(0xffffff, 0.06),
        (false, true) => hex(0xffffff, 0.12),
    };
    iced_checkbox::Style {
        background: Background::Color(background),
        icon_color: BASE,
        border: Border {
            color: if checked { ACCENT } else { BORDER_STRONG },
            width: 1.0,
            radius: Radius::from(5.0),
        },
        text_color: Some(TEXT),
    }
}

/// One-pixel hairline between menu groups (use on a 1 px tall container).
pub fn divider(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(BORDER_STRONG)),
        ..container::Style::default()
    }
}

/// Thin progress bar (OSD level, notification timeout).
pub fn progress(_theme: &Theme) -> progress_bar::Style {
    progress_bar::Style {
        background: Background::Color(hex(0xffffff, 0.10)),
        bar: Background::Color(ACCENT),
        border: Border {
            radius: Radius::from(999.0),
            ..Border::default()
        },
    }
}

/// Large password field of the lock screen and greeter; `error` paints the
/// border red after a failed attempt.
pub fn password_input(error: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        let mut style = search_input(theme, status);
        style.background = Background::Color(hex(0xffffff, 0.07));
        style.border.radius = Radius::from(metrics::RADIUS + 4.0);
        if error {
            style.border.color = DANGER;
            style.border.width = 1.5;
        }
        style
    }
}

/// Notification toast card; critical notifications get a red edge.
pub fn toast(critical: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let mut style = glass_card(theme);
        style.border.radius = Radius::from(metrics::RADIUS + 6.0);
        if critical {
            style.border.color = hex(0xf2848a, 0.6);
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
/// anthracite-to-indigo gradient.
pub fn backdrop(_theme: &Theme) -> container::Style {
    let gradient = gradient::Linear::new(Radians(2.4))
        .add_stop(0.0, BASE)
        .add_stop(0.6, hex(0x171826, 1.0))
        .add_stop(1.0, hex(0x231f3d, 1.0));
    container::Style {
        background: Some(Background::Gradient(Gradient::Linear(gradient))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// Dark veil drawn over a wallpaper so text stays readable.
pub fn scrim(_theme: &Theme) -> container::Style {
    container::Style {
        background: Some(Background::Color(hex(0x0b0c10, 0.55))),
        text_color: Some(TEXT),
        ..container::Style::default()
    }
}

/// Circular frame for placeholder avatars of `size` pixels.
pub fn avatar_frame(size: f32) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(Background::Color(SURFACE_ACTIVE)),
        text_color: Some(TEXT),
        border: Border {
            color: BORDER_STRONG,
            width: 1.0,
            radius: Radius::from(size / 2.0),
        },
        ..container::Style::default()
    }
}
