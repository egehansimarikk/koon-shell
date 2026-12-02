//! Kōon Dark: the shared colour palette and widget styles.
//!
//! The palette is intentionally small: an anthracite base, translucent
//! "glass" surfaces and two soft accents. Keep `assets/labwc/themerc` in sync
//! when changing colours here so window decorations match the shell.

use iced::border::Radius;
use iced::widget::{button, container, scrollable, svg, text_input};
use iced::{Background, Border, Color, Shadow, Theme, Vector};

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
