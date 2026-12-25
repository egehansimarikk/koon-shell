//! Mini OSD: a small level indicator at the bottom centre (above the dock)
//! that appears for `[osd].timeout_ms` when volume or brightness changes.
//! It fades in and out, and its bar glides to a new level.

use std::time::{Duration, Instant};

use iced::widget::{Space, container, row};
use iced::{Alignment, Element, Length, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use koon_core::anim::{self, Easing, Tween, spring};
use koon_core::icons::{self, symbolic};
use koon_core::theme::{metrics, palette};
use koon_core::widgets::{self, MEDIUM};

use crate::{ICON_SIZE, Message, Panel};

const WIDTH: u32 = 240;
const HEIGHT: u32 = 44;
/// Gap above whatever reserves the bottom edge (the dock).
const BOTTOM_MARGIN: i32 = 16;
const BAR_HEIGHT: f32 = 4.0;
/// Room for `100`.
const LABEL_WIDTH: f32 = 28.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    Brightness,
}

/// Opacity and drawn level of the OSD.
#[derive(Debug)]
pub struct OsdAnim {
    shown: Tween,
    level: Tween,
}

impl Default for OsdAnim {
    fn default() -> Self {
        Self {
            shown: Tween::new(0.0, anim::QUICK, Easing::Smooth),
            level: Tween::spring(0.0, spring::FOLLOW),
        }
    }
}

impl OsdAnim {
    pub fn is_animating(&self) -> bool {
        self.shown.is_animating() || self.level.is_animating()
    }

    /// Start fading out; [`Panel::osd_frame`] then removes the surface.
    pub fn hide(&mut self) {
        self.shown.set(0.0);
    }

    fn is_hidden(&self) -> bool {
        self.shown.target() == 0.0 && !self.shown.is_animating()
    }
}

impl Panel {
    pub(crate) fn show_osd(&mut self, kind: OsdKind, level: u8, muted: bool) -> Task<Message> {
        let same_kind = self.osd.is_some_and(|(shown, ..)| shown == kind);
        self.osd = Some((kind, level, muted));
        self.osd_generation += 1;
        let generation = self.osd_generation;
        let timeout = Duration::from_millis(self.config.osd.timeout_ms.max(300));
        let hide = Task::perform(tokio::time::sleep(timeout), move |_| {
            Message::OsdTimeout(generation)
        });
        let fraction = if muted { 0.0 } else { f32::from(level) / 100.0 };
        if self.osd_surface.is_some() && same_kind {
            self.osd_anim.level.set(fraction);
        } else {
            self.osd_anim.level.snap(fraction);
        }
        self.osd_anim.shown.set(1.0);
        if self.osd_surface.is_some() {
            return hide;
        }
        let id = iced::window::Id::unique();
        self.osd_surface = Some(id);
        // Exclusive zone 0: the compositor keeps it clear of the dock's
        // reserved area, so it floats just above the dock.
        let open = Task::done(Message::NewLayerShell {
            settings: NewLayerShellSettings {
                size: Some((WIDTH, HEIGHT)),
                layer: Layer::Overlay,
                anchor: Anchor::Bottom,
                exclusive_zone: None,
                margin: Some((0, 0, BOTTOM_MARGIN, 0)),
                keyboard_interactivity: KeyboardInteractivity::None,
                events_transparent: true,
                namespace: Some("koon-osd".into()),
                ..Default::default()
            },
            id,
        });
        Task::batch([open, hide])
    }

    pub(crate) fn osd_frame(&mut self, now: Instant) -> Task<Message> {
        self.osd_anim.shown.tick(now);
        self.osd_anim.level.tick(now);
        if self.osd_anim.is_hidden()
            && let Some(id) = self.osd_surface.take()
        {
            self.osd = None;
            return self.remove_surface(id);
        }
        Task::none()
    }

    pub(crate) fn osd_view(&self) -> Element<'_, Message> {
        let Some((kind, level, muted)) = self.osd else {
            return Space::new().into();
        };
        let icon = match (kind, muted) {
            (OsdKind::Volume, true) => symbolic::VOLUME_MUTED,
            (OsdKind::Volume, false) => symbolic::VOLUME,
            (OsdKind::Brightness, _) => symbolic::SUN,
        };
        let color = if muted {
            palette::TEXT_MUTED
        } else {
            palette::TEXT
        };
        let label = widgets::tabular(
            &level.to_string(),
            metrics::FONT_MD,
            MEDIUM,
            palette::TEXT_SECONDARY,
        );
        let card = widgets::popover_card(
            row![
                icons::symbolic(icon, ICON_SIZE, color),
                widgets::progress(self.osd_anim.level.value(), BAR_HEIGHT),
                container(label)
                    .width(Length::Fixed(LABEL_WIDTH))
                    .align_x(Alignment::End),
            ]
            .spacing(metrics::SPACE_3)
            .align_y(Alignment::Center),
        )
        .padding([0.0, metrics::SPACE_4])
        .center_y(Length::Fill)
        .width(Length::Fill);
        anim::opacity(card, self.osd_anim.shown.value()).into()
    }
}
