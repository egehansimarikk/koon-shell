//! Mini OSD: a small level indicator at the bottom centre (above the dock)
//! that appears for `[osd].timeout_ms` when volume or brightness changes.

use std::time::Duration;

use iced::widget::{row, text};
use iced::{Alignment, Element, Length, Task};
use iced_layershell::reexport::{Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings};
use koon_core::icons::{self, symbolic};
use koon_core::theme::palette;
use koon_core::widgets;

use crate::{Message, Panel};

const WIDTH: u32 = 280;
const HEIGHT: u32 = 52;
/// Gap above whatever reserves the bottom edge (the dock).
const BOTTOM_MARGIN: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OsdKind {
    Volume,
    Brightness,
}

impl Panel {
    pub(crate) fn show_osd(&mut self, kind: OsdKind, level: u8, muted: bool) -> Task<Message> {
        self.osd = Some((kind, level, muted));
        self.osd_generation += 1;
        let generation = self.osd_generation;
        let timeout = Duration::from_millis(self.config.osd.timeout_ms.max(300));
        let hide = Task::perform(tokio::time::sleep(timeout), move |_| {
            Message::OsdTimeout(generation)
        });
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

    pub(crate) fn osd_view(&self) -> Element<'_, Message> {
        let Some((kind, level, muted)) = self.osd else {
            return iced::widget::Space::new().into();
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
        let fraction = if muted { 0.0 } else { f32::from(level) / 100.0 };
        widgets::popover_card(
            row![
                icons::symbolic(icon, 18.0, color),
                widgets::progress(fraction, 6.0),
                text(format!("{level}"))
                    .size(13)
                    .color(palette::TEXT_SECONDARY)
                    .width(Length::Fixed(28.0))
                    .align_x(Alignment::End),
            ]
            .spacing(12)
            .align_y(Alignment::Center),
        )
        .padding([0, 16])
        .center_y(Length::Fill)
        .width(Length::Fill)
        .into()
    }
}
