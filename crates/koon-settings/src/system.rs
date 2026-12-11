//! State and updates of the Sound, Power and Startup pages and the night
//! light card.
//!
//! The snapshots are polled while their page is shown. A slider sends its
//! next value only after the previous one has been applied
//! ([`App::send_level`]), so dragging never piles up `wpctl` processes, and a
//! snapshot that was requested before a change of the user is dropped
//! ([`App::revision`]).

use iced::Task;
use koon_core::audio::{self, Sink, Volume};
use koon_core::autostart;
use koon_core::dbus::power_profiles::{self, PowerProfile, PowerProfiles};
use koon_core::desktop::{self, DesktopEntry};
use koon_core::night_light::{self, NightLight};
use koon_core::{brightness, launch, setup};

use crate::{App, Message, Status};

/// Matches listed under the startup search field.
const MAX_MATCHES: usize = 6;

#[derive(Debug, Clone, Default)]
pub struct Sound {
    pub output: Option<Volume>,
    pub input: Option<Volume>,
    pub sinks: Vec<Sink>,
    pub sources: Vec<Sink>,
    /// [`audio::quantum`]: `None` without PipeWire, `Some(None)` automatic.
    pub quantum: Option<Option<u32>>,
}

impl Sound {
    async fn fetch() -> Self {
        let (output, input, sinks, sources, quantum) = futures::join!(
            audio::get(),
            audio::get_input(),
            audio::sinks(),
            audio::sources(),
            audio::quantum(),
        );
        Self {
            output,
            input,
            sinks,
            sources,
            quantum,
        }
    }
}

#[derive(Debug, Clone, Default)]
pub struct Power {
    pub profiles: Option<PowerProfiles>,
    pub brightness: Option<u8>,
    /// Minutes until the screens go off; `None` = never.
    pub idle: Option<u32>,
}

impl Power {
    async fn fetch() -> Self {
        let (profiles, brightness, idle) = futures::join!(
            power_profiles::state(),
            brightness::get(),
            setup::idle_minutes(),
        );
        Self {
            profiles,
            brightness,
            idle,
        }
    }
}

/// The three levels set with a slider.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Output,
    Input,
    Brightness,
}

async fn apply_level(level: Level, percent: u8) -> Result<(), String> {
    match level {
        Level::Output => audio::set_volume(percent).await,
        Level::Input => audio::set_input_volume(percent).await,
        Level::Brightness => brightness::set(percent).await?,
    }
    Ok(())
}

#[derive(Debug, Clone)]
pub enum SystemMessage {
    SoundRefresh,
    Sound(u64, Box<Sound>),
    PowerRefresh,
    Power(u64, Box<Power>),
    Level(Level, u8),
    LevelSet(Level, u8, Result<(), String>),
    Mute(Level),
    /// Make a device the default: [`Level::Output`] or [`Level::Input`].
    Device(Level, String),
    Quantum(Option<u32>),
    SoundSet(Result<(), String>),
    Profile(PowerProfile),
    Idle(Option<u32>),
    PowerSet(Result<(), String>),

    NightLoaded(NightLight),
    /// Change the shown night light without applying it (slider drag).
    NightPreview(NightLight),
    Night(NightLight),
    NightApply,

    StartupLoaded(Vec<autostart::App>),
    StartupToggle(usize, bool),
    StartupRemove(usize),
    StartupQuery(String),
    /// Add an installed app by its desktop file id.
    StartupAdd(String),
    StartupAddCommand,
}

use SystemMessage as M;

fn perform<T: Send + 'static>(
    work: impl Future<Output = T> + Send + 'static,
    message: impl Fn(T) -> SystemMessage + Send + 'static,
) -> Task<Message> {
    Task::perform(work, move |out| Message::System(message(out)))
}

impl App {
    pub fn level(&self, level: Level) -> Option<u8> {
        match level {
            Level::Output => self.sound.output.map(|v| v.percent),
            Level::Input => self.sound.input.map(|v| v.percent),
            Level::Brightness => self.power.brightness,
        }
    }

    /// Apply the shown value of `level` unless an earlier one is still being
    /// applied; its completion sends the latest value.
    fn send_level(&mut self, level: Level) -> Task<Message> {
        let Some(percent) = self.level(level) else {
            return Task::none();
        };
        if self.levels_busy.contains(&level) {
            return Task::none();
        }
        self.levels_busy.push(level);
        perform(apply_level(level, percent), move |r| {
            M::LevelSet(level, percent, r)
        })
    }

    /// The apps matching the startup search field.
    pub fn startup_matches(&self) -> Vec<&DesktopEntry> {
        if self.startup_query.trim().is_empty() {
            return Vec::new();
        }
        desktop::search(&self.entries, &self.startup_query)
            .into_iter()
            .filter_map(|i| self.entries.get(i))
            .take(MAX_MATCHES)
            .collect()
    }

    fn save_startup(&mut self) -> Task<Message> {
        Task::perform(autostart::write(self.startup.clone()), Message::Saved)
    }

    fn add_startup(&mut self, name: String, command: String) -> Task<Message> {
        self.startup_query.clear();
        if self.startup.iter().any(|a| a.command == command) {
            return Task::none();
        }
        self.startup.push(autostart::App {
            name,
            command,
            enabled: true,
        });
        self.save_startup()
    }

    pub fn update_system(&mut self, message: SystemMessage) -> Task<Message> {
        match message {
            // Sound
            M::SoundRefresh => {
                let revision = self.revision;
                perform(Sound::fetch(), move |s| M::Sound(revision, Box::new(s)))
            }
            M::Sound(revision, sound) => {
                if revision == self.revision && self.levels_busy.is_empty() {
                    self.sound = *sound;
                    self.sound_loaded = true;
                }
                Task::none()
            }
            M::Level(level, percent) => {
                self.revision += 1;
                match level {
                    Level::Output => {
                        if let Some(v) = &mut self.sound.output {
                            v.percent = percent;
                        }
                    }
                    Level::Input => {
                        if let Some(v) = &mut self.sound.input {
                            v.percent = percent;
                        }
                    }
                    Level::Brightness => self.power.brightness = Some(percent),
                }
                self.send_level(level)
            }
            M::LevelSet(level, percent, result) => {
                self.levels_busy.retain(|l| *l != level);
                if let Err(err) = result {
                    self.failed(err);
                    return Task::none();
                }
                if self.level(level) != Some(percent) {
                    return self.send_level(level);
                }
                Task::none()
            }
            M::Mute(level) => {
                self.revision += 1;
                let input = level == Level::Input;
                let volume = if input {
                    &mut self.sound.input
                } else {
                    &mut self.sound.output
                };
                if let Some(v) = volume {
                    v.muted = !v.muted;
                }
                perform(
                    async move {
                        if input {
                            audio::toggle_input_mute().await;
                        } else {
                            audio::toggle_mute().await;
                        }
                        Ok(())
                    },
                    M::SoundSet,
                )
            }
            M::Device(level, key) => {
                self.revision += 1;
                perform(
                    async move {
                        match level {
                            Level::Input => audio::set_default_source(&key).await,
                            _ => audio::set_default_sink(&key).await,
                        }
                    },
                    M::SoundSet,
                )
            }
            M::Quantum(quantum) => {
                self.revision += 1;
                self.sound.quantum = Some(quantum);
                perform(audio::set_quantum(quantum), M::SoundSet)
            }
            M::SoundSet(result) => {
                self.finished(result);
                self.update_system(M::SoundRefresh)
            }

            // Power
            M::PowerRefresh => {
                let revision = self.revision;
                perform(Power::fetch(), move |p| M::Power(revision, Box::new(p)))
            }
            M::Power(revision, power) => {
                if revision == self.revision && self.levels_busy.is_empty() {
                    self.power = *power;
                    self.power_loaded = true;
                }
                Task::none()
            }
            M::Profile(profile) => {
                self.revision += 1;
                if let Some(p) = &mut self.power.profiles {
                    p.active = profile;
                }
                perform(power_profiles::set(profile), M::PowerSet)
            }
            M::Idle(minutes) => {
                self.revision += 1;
                self.power.idle = minutes;
                perform(setup::set_idle_minutes(minutes), M::PowerSet)
            }
            M::PowerSet(result) => {
                self.finished(result);
                self.update_system(M::PowerRefresh)
            }

            // Night light
            M::NightLoaded(night) | M::NightPreview(night) => {
                self.night = night;
                Task::none()
            }
            M::Night(night) => {
                self.night = night;
                self.update_system(M::NightApply)
            }
            M::NightApply => Task::perform(night_light::apply(self.night), Message::Saved),

            // Startup
            M::StartupLoaded(apps) => {
                self.startup = apps;
                Task::none()
            }
            M::StartupToggle(i, on) => {
                let Some(app) = self.startup.get_mut(i) else {
                    return Task::none();
                };
                app.enabled = on;
                self.save_startup()
            }
            M::StartupRemove(i) => {
                if i >= self.startup.len() {
                    return Task::none();
                }
                self.startup.remove(i);
                self.save_startup()
            }
            M::StartupQuery(query) => {
                self.startup_query = query;
                Task::none()
            }
            M::StartupAdd(id) => {
                let Some(entry) = self.entry(&id) else {
                    return Task::none();
                };
                let name = entry.name.clone();
                let command = launch::entry_command(entry, &self.terminal);
                self.add_startup(name, command)
            }
            M::StartupAddCommand => {
                let command = self.startup_query.trim().to_string();
                if command.is_empty() {
                    return Task::none();
                }
                self.add_startup(command.clone(), command)
            }
        }
    }

    /// Show the result of a change in the status line.
    fn finished(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.status = Status::Saved,
            Err(err) => self.failed(err),
        }
    }
}
