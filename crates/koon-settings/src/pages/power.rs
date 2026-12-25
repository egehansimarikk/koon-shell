//! Power: profile, brightness and the screen-off timeout.

use koon_core::dbus::power_profiles::PowerProfile;

use iced::widget::column;

use super::*;
use crate::system::{Level, SystemMessage as M};

/// Screen-off timeouts offered, in minutes.
const IDLE_MINUTES: [u32; 6] = [1, 5, 10, 15, 30, 60];

pub fn view(app: &App) -> Element<'_, Message> {
    if !app.power_loaded {
        return hint(strings::LOADING.get());
    }
    column![profiles(app), brightness(app), idle(app)]
        .spacing(metrics::SPACE_4)
        .into()
}

fn profiles(app: &App) -> Element<'_, Message> {
    let Some(state) = &app.power.profiles else {
        return card(strings::PROFILE.get(), hint(strings::NO_PROFILES.get()));
    };
    let options = PowerProfile::ALL
        .into_iter()
        .filter(|p| state.available.contains(p))
        .map(|p| {
            let title = match p {
                PowerProfile::PowerSaver => strings::PROFILE_SAVER,
                PowerProfile::Balanced => strings::PROFILE_BALANCED,
                PowerProfile::Performance => strings::PROFILE_PERFORMANCE,
            };
            choice(
                title.get(),
                p.id(),
                state.active == p,
                Message::System(M::Profile(p)),
            )
        });
    let mut col = column![row(options).spacing(metrics::SPACE_3)].spacing(metrics::SPACE_3);
    if let Some(tuned) = state.tuned.as_deref().filter(|t| !t.is_empty()) {
        col = col.push(hint(format!("{} {tuned}", strings::PROFILE_ACTIVE.get())));
    }
    card(strings::PROFILE.get(), col)
}

fn brightness(app: &App) -> Element<'_, Message> {
    let body = match app.power.brightness {
        Some(percent) => level_slider(strings::BRIGHTNESS.get(), Level::Brightness, percent),
        None => hint(strings::NO_BACKLIGHT.get()),
    };
    card(strings::BRIGHTNESS.get(), body)
}

fn idle(app: &App) -> Element<'_, Message> {
    let current = app.power.idle;
    let mut options = IDLE_MINUTES.to_vec();
    // A value set by hand in wayfire.ini is shown too.
    if let Some(minutes) = current
        && !options.contains(&minutes)
    {
        options.push(minutes);
        options.sort_unstable();
    }
    let chips = options
        .into_iter()
        .map(|m| (format!("{m} {}", strings::MINUTES.get()), Some(m)))
        .chain([(strings::NEVER.get().to_string(), None)])
        .map(|(label, value)| chip(label, current == value, Message::System(M::Idle(value))));
    card(
        strings::IDLE.get(),
        column![
            hint(strings::IDLE_HINT.get()),
            row(chips)
                .spacing(metrics::SPACE_2)
                .wrap()
                .vertical_spacing(metrics::SPACE_2)
        ]
        .spacing(metrics::SPACE_3),
    )
}
