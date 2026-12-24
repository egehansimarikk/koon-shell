//! The dock's geometry (`DESIGN.md` § 4), without any widgets.
//!
//! The view is built from these numbers and so are the layer surface's
//! size, exclusive zone and input region; keep them the only source.
//!
//! ```text
//! card height    = 6 + icon + 6      (54 px for 42 px icons)
//! exclusive zone = card height + 8   (62 px)
//! ```
//!
//! A cell is 3 px larger than its icon on every side, which gives hover
//! fills and click targets some room; the card's own padding is what is left
//! of the 6 × 8 px around the icons.

use koon_core::theme::metrics;

/// Space between an icon and the card's edge.
const PAD_Y: f32 = 6.0;
const PAD_X: f32 = metrics::SPACE_2;
/// How far a cell reaches beyond its icon.
pub const CELL_PAD: f32 = 3.0;
/// Padding of the card around the cells.
pub const CARD_PAD_X: f32 = PAD_X - CELL_PAD;
pub const CARD_PAD_Y: f32 = PAD_Y - CELL_PAD;
/// Gap between two cells (icons are 8 px apart).
pub const CELL_GAP: f32 = metrics::SPACE_2 - 2.0 * CELL_PAD;
/// Width of a divider with its breathing room.
pub const DIVIDER: f32 = 9.0;
/// Gap between the card and the screen edge (inside the surface).
pub const BOTTOM_GAP: f32 = metrics::DOCK_MARGIN as f32;
/// Transparent room left and right of the card for the name bubbles of the
/// outer icons.
const SIDE_ROOM: f32 = 64.0;
/// Closest the menu gets to the surface's side edges.
pub const EDGE: f32 = 4.0;

/// Name bubble: height and gap above the card.
pub const TIP_HEIGHT: f32 = 28.0;
pub const TIP_GAP: f32 = 12.0;
/// Context menu.
pub const MENU_WIDTH: f32 = 200.0;
pub const MENU_ROW: f32 = 32.0;
pub const MENU_PADDING: f32 = metrics::SPACE_1;
pub const MENU_GAP: f32 = metrics::SPACE_2;
const MENU_MAX_ROWS: usize = 3;

/// Pointer strip at the screen edge that brings a hidden dock back.
const REVEAL_STRIP: f32 = 2.0;

pub fn menu_height(rows: usize) -> f32 {
    2.0 * MENU_PADDING + rows as f32 * MENU_ROW
}

/// What takes pointer input right now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Input {
    /// The card; with intelli-hide also the gap below it, so a dock that
    /// was just revealed from the screen edge stays under the pointer.
    Card { gap: bool },
    /// The menu is open: the whole surface, so a click beside it closes it.
    Surface,
    /// Slid away: only the strip at the screen edge.
    Strip,
}

/// A rectangle in surface coordinates (x, y, width, height).
pub type Region = (i32, i32, i32, i32);

/// Icon size and slot counts; everything else follows.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    pub icon: f32,
    /// Slots before the divider (0 = no pinned apps, no divider).
    pub pinned: usize,
    /// All slots, the "all apps" button not included.
    pub slots: usize,
}

impl Layout {
    pub fn cell(&self) -> f32 {
        self.icon + 2.0 * CELL_PAD
    }

    /// Position of the divider between pinned and other running apps.
    pub fn split(&self) -> Option<usize> {
        (self.pinned > 0 && self.slots > self.pinned).then_some(self.pinned)
    }

    /// Left edge of slot `pos` inside the card; `slots` is the "all apps"
    /// button.
    fn slot_x(&self, pos: usize) -> f32 {
        let pitch = self.cell() + CELL_GAP;
        let mut dividers = 0.0;
        if self.split().is_some_and(|at| pos >= at) {
            dividers += 1.0;
        }
        if pos >= self.slots && self.slots > 0 {
            dividers += 1.0;
        }
        CARD_PAD_X + pos as f32 * pitch + dividers * (DIVIDER + CELL_GAP)
    }

    /// Horizontal centre of slot `pos` inside the card.
    pub fn center(&self, pos: usize) -> f32 {
        self.slot_x(pos) + self.cell() / 2.0
    }

    /// Distance between the centres of two neighbours.
    pub fn pitch(&self) -> f32 {
        self.cell() + CELL_GAP
    }

    pub fn card_width(&self) -> f32 {
        self.slot_x(self.slots) + self.cell() + CARD_PAD_X
    }

    pub fn card_height(&self) -> f32 {
        self.icon + 2.0 * PAD_Y
    }

    /// Size of the layer surface: the card and the room above and beside it
    /// that bubbles and the menu need.
    pub fn surface(&self) -> (f32, f32) {
        let above = (menu_height(MENU_MAX_ROWS) + MENU_GAP).max(TIP_HEIGHT + TIP_GAP) + EDGE;
        (
            (self.card_width() + 2.0 * SIDE_ROOM)
                .max(MENU_WIDTH + 2.0 * EDGE)
                .ceil(),
            (above + self.card_height() + BOTTOM_GAP).ceil(),
        )
    }

    pub fn card_x(&self) -> f32 {
        (self.surface().0 - self.card_width()) / 2.0
    }

    /// Height of everything from the card's top edge down to the screen
    /// edge; also what maximised windows must stay clear of.
    pub fn exclusive_zone(&self) -> f32 {
        self.card_height() + BOTTOM_GAP
    }

    pub fn region(&self, input: Input) -> Region {
        let (width, height) = self.surface();
        let top = height - self.exclusive_zone();
        let (x, y, w, h) = match input {
            Input::Surface => (0.0, 0.0, width, height),
            Input::Strip => (0.0, height - REVEAL_STRIP, width, REVEAL_STRIP),
            Input::Card { gap } => {
                let gap = if gap { BOTTOM_GAP } else { 0.0 };
                (
                    self.card_x(),
                    top,
                    self.card_width(),
                    self.card_height() + gap,
                )
            }
        };
        (
            x.floor() as i32,
            y.floor() as i32,
            w.ceil() as i32,
            h.ceil() as i32,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEFAULT: Layout = Layout {
        icon: 42.0,
        pinned: 4,
        slots: 6,
    };

    #[test]
    fn default_dock_matches_the_design() {
        assert_eq!(DEFAULT.card_height(), 54.0);
        assert_eq!(DEFAULT.exclusive_zone(), 62.0);
        // Icons are 8 px from the card's sides and from each other.
        assert_eq!(DEFAULT.center(0) - DEFAULT.icon / 2.0, 8.0);
        assert_eq!(DEFAULT.pitch() - DEFAULT.icon, 8.0);
        assert_eq!(DEFAULT.card_width() - DEFAULT.center(6), 8.0 + 21.0);
    }

    #[test]
    fn dividers_shift_the_slots_behind_them() {
        let pitch = DEFAULT.pitch();
        assert_eq!(DEFAULT.center(3) - DEFAULT.center(2), pitch);
        assert_eq!(
            DEFAULT.center(4) - DEFAULT.center(3),
            pitch + DIVIDER + CELL_GAP
        );
        // Only pinned apps: a single divider, before "all apps".
        let pinned = Layout {
            slots: 4,
            ..DEFAULT
        };
        assert_eq!(pinned.split(), None);
        assert_eq!(
            pinned.center(4) - pinned.center(3),
            pitch + DIVIDER + CELL_GAP
        );
        // Nothing at all: just the "all apps" button.
        let empty = Layout {
            icon: 42.0,
            pinned: 0,
            slots: 0,
        };
        assert_eq!(empty.card_width(), 42.0 + 16.0);
    }

    #[test]
    fn only_the_card_takes_input() {
        let (width, height) = DEFAULT.surface();
        let (x, y, w, h) = DEFAULT.region(Input::Card { gap: false });
        assert_eq!((w, h), (DEFAULT.card_width() as i32, 54));
        assert_eq!(y + h, height as i32 - 8);
        assert_eq!(x, DEFAULT.card_x().floor() as i32);
        let (.., with_gap) = DEFAULT.region(Input::Card { gap: true });
        assert_eq!(with_gap, 62);
        assert_eq!(
            DEFAULT.region(Input::Strip),
            (0, height as i32 - 2, width as i32, 2)
        );
        assert_eq!(
            DEFAULT.region(Input::Surface),
            (0, 0, width as i32, height as i32)
        );
    }
}
