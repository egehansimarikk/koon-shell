//! Startup: apps started by the session's `autostart` script.

use iced::widget::column;

use super::*;
use crate::system::SystemMessage as M;

pub fn view(app: &App) -> Element<'_, Message> {
    let mut list = column![hint(strings::STARTUP_HINT.get())].spacing(metrics::SPACE_2);
    if app.startup.is_empty() {
        list = list.push(muted(strings::NO_STARTUP.get()));
    }
    for (i, entry) in app.startup.iter().enumerate() {
        let mut name =
            column![text(truncate(&entry.name, 40)).size(metrics::FONT_MD)].width(Length::Fill);
        if entry.command != entry.name {
            name = name.push(
                text(truncate(&entry.command, 70))
                    .size(metrics::FONT_XS)
                    .style(theme::text_color(palette::TEXT_MUTED)),
            );
        }
        let line = row![
            name,
            toggler(entry.enabled)
                .on_toggle(move |on| Message::System(M::StartupToggle(i, on)))
                .size(20)
                .style(theme::toggler),
            icon_button(symbolic::TRASH, Some(Message::System(M::StartupRemove(i)))),
        ]
        .spacing(metrics::SPACE_3)
        .align_y(Alignment::Center);
        list = list.push(
            container(line)
                .padding([metrics::SPACE_1, metrics::SPACE_3])
                .style(theme::section),
        );
    }

    let query = app.startup_query.trim();
    let mut add = column![
        text_input(strings::STARTUP_SEARCH.get(), &app.startup_query)
            .on_input(|q| Message::System(M::StartupQuery(q)))
            .padding(field_padding())
            .size(metrics::FONT_MD)
            .style(theme::password_input(false)),
    ]
    .spacing(metrics::SPACE_2);
    for entry in app.startup_matches() {
        add = add.push(add_row(
            truncate(&entry.name, 40),
            M::StartupAdd(entry.id.clone()),
        ));
    }
    if !query.is_empty() {
        add = add.push(add_row(
            format!(
                "{}: {}",
                strings::STARTUP_COMMAND.get(),
                truncate(query, 50)
            ),
            M::StartupAddCommand,
        ));
    }
    column![
        card(strings::PAGE_STARTUP.get(), list),
        card(strings::STARTUP_ADD.get(), add)
    ]
    .spacing(metrics::SPACE_4)
    .into()
}

fn add_row<'a>(label: String, message: M) -> Element<'a, Message> {
    row![
        text(label).size(metrics::FONT_MD).width(Length::Fill),
        small_button(strings::ADD.get(), Some(Message::System(message))),
    ]
    .spacing(metrics::SPACE_3)
    .align_y(Alignment::Center)
    .into()
}
