//! Sound: devices, levels and the PipeWire buffer.

use koon_core::audio::{QUANTA, Sink, Volume};

use iced::widget::column;

use super::*;
use crate::system::{Level, SystemMessage as M};

pub fn view(app: &App) -> Element<'_, Message> {
    if !app.sound_loaded {
        return hint(strings::LOADING.get());
    }
    let s = &app.sound;
    column![
        device_card(
            strings::OUTPUT.get(),
            strings::NO_OUTPUT.get(),
            Level::Output,
            s.output,
            &s.sinks
        ),
        device_card(
            strings::INPUT.get(),
            strings::NO_INPUT.get(),
            Level::Input,
            s.input,
            &s.sources
        ),
        buffer(s.quantum),
    ]
    .spacing(16)
    .into()
}

fn device_card<'a>(
    title: &'a str,
    none: &'a str,
    level: Level,
    volume: Option<Volume>,
    devices: &'a [Sink],
) -> Element<'a, Message> {
    let mut col = column![].spacing(12);
    if let Some(v) = volume {
        col = col
            .push(level_slider(strings::SOUND_VOLUME.get(), level, v.percent))
            .push(widgets::switch_row(
                strings::MUTED.get(),
                v.muted,
                move |_| Message::System(M::Mute(level)),
            ));
    }
    if devices.is_empty() {
        col = col.push(hint(none));
    }
    for device in devices {
        col = col.push(choice(
            &device.name,
            "",
            device.default,
            Message::System(M::Device(level, device.key.clone())),
        ));
    }
    card(title, col)
}

fn buffer<'a>(quantum: Option<Option<u32>>) -> Element<'a, Message> {
    let Some(current) = quantum else {
        return card(strings::BUFFER.get(), hint(strings::NO_PIPEWIRE.get()));
    };
    let option = |title: String, text: strings::Text, value: Option<u32>| {
        choice(
            title,
            text.get(),
            current == value,
            Message::System(M::Quantum(value)),
        )
    };
    let mut col = column![
        hint(strings::BUFFER_HINT.get()),
        option(
            strings::BUFFER_AUTO.get().into(),
            strings::BUFFER_AUTO_HINT,
            None
        ),
    ]
    .spacing(6);
    for quantum in QUANTA {
        let text = match quantum {
            256 => strings::BUFFER_256,
            512 => strings::BUFFER_512,
            1024 => strings::BUFFER_1024,
            _ => strings::BUFFER_2048,
        };
        col = col.push(option(quantum.to_string(), text, Some(quantum)));
    }
    card(strings::BUFFER.get(), col)
}
