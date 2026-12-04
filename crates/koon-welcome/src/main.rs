//! koon-welcome: the first-login welcome window.
//!
//! Three pages, reachable through the tab bar or Back / Next:
//!
//! 1. **Language & Keyboard**: writes `LANG` and `XKB_DEFAULT_LAYOUT` to the
//!    labwc session environment file and asks labwc to reconfigure, which
//!    switches the keyboard layout at once (the language needs a new login).
//! 2. **Shortcuts**: the desktop's key bindings (from `assets/labwc/rc.xml`).
//! 3. **System & Drivers**: enrolls the Secure Boot (MOK) key used by the
//!    NVIDIA modules (`ujust enroll-secure-boot-key` in a terminal; the
//!    Kōon OS MOK password is `koonos`) and opens the software centre or
//!    Flathub.
//!
//! "Show at startup" maps to the absence of `~/.config/koon/welcome-shown`,
//! which `start-koon-desktop` checks at login. Unlike the shell components
//! this is a regular xdg window (app id `koon-welcome`), so it can be moved,
//! minimised and closed like any app.

mod strings;

use std::collections::HashMap;
use std::path::PathBuf;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::{Space, button, checkbox, column, container, row, scrollable, svg, text};
use iced::window;
use iced::{Alignment, Element, Font, Length, Size, Subscription, Task};
use koon_core::config::Config;
use koon_core::icons::{self, symbolic};
use koon_core::setup;
use koon_core::theme::{self, palette};
use koon_core::widgets::{LIGHT, SEMIBOLD};
use koon_core::{ipc, launch};

const IPC_NAME: &str = "welcome";
const APP_ID: &str = "koon-welcome";
const WIDTH: f32 = 820.0;
const HEIGHT: f32 = 600.0;
const SECURE_BOOT_COMMAND: &str = "ujust enroll-secure-boot-key";
const FLATHUB_URL: &str = "https://flathub.org";
/// Software centres tried in order for "Open software centre".
const SOFTWARE_CENTRES: &[&str] = &["bazaar", "gnome-software", "plasma-discover"];

fn main() -> iced::Result {
    koon_core::init_logging();

    // Single instance: a second launch just exits.
    if ipc::send(IPC_NAME, "ping").is_ok() {
        log::info!("koon-welcome is already open");
        return Ok(());
    }
    if let Err(err) = ipc::serve(IPC_NAME, |_| {}) {
        log::warn!("welcome IPC unavailable: {err}");
    }

    let result = iced::application(Welcome::new, Welcome::update, Welcome::view)
        .title(strings::WINDOW_TITLE)
        .theme(|_: &Welcome| theme::theme())
        .style(theme::window_surface)
        .subscription(Welcome::subscription)
        .window(window::Settings {
            size: Size::new(WIDTH, HEIGHT),
            min_size: Some(Size::new(680.0, 540.0)),
            position: window::Position::Centered,
            platform_specific: window::settings::PlatformSpecific {
                application_id: APP_ID.into(),
                ..Default::default()
            },
            ..Default::default()
        })
        .antialiasing(true)
        .run();
    ipc::cleanup(IPC_NAME);
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Welcome,
    Shortcuts,
    System,
}

impl Page {
    const ALL: [Page; 3] = [Page::Welcome, Page::Shortcuts, Page::System];

    fn index(self) -> usize {
        Page::ALL.iter().position(|p| *p == self).unwrap_or(0)
    }

    fn label(self) -> &'static str {
        match self {
            Page::Welcome => strings::TAB_WELCOME,
            Page::Shortcuts => strings::TAB_SHORTCUTS,
            Page::System => strings::TAB_SYSTEM,
        }
    }

    fn icon(self) -> &'static [u8] {
        match self {
            Page::Welcome => symbolic::KEYBOARD,
            Page::Shortcuts => symbolic::APPS,
            Page::System => symbolic::SETTINGS,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Language {
    Turkish,
    English,
}

impl Language {
    fn locale(self) -> &'static str {
        match self {
            Language::Turkish => strings::LANG_TR_HINT,
            Language::English => strings::LANG_EN_HINT,
        }
    }

    fn from_locale(value: &str) -> Self {
        if value.starts_with("tr") {
            Language::Turkish
        } else {
            Language::English
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Layout {
    Turkish,
    Us,
}

impl Layout {
    fn xkb(self) -> &'static str {
        match self {
            Layout::Turkish => strings::LAYOUT_TR_HINT,
            Layout::Us => strings::LAYOUT_US_HINT,
        }
    }

    /// The first layout of a comma-separated `XKB_DEFAULT_LAYOUT`.
    fn from_xkb(value: &str) -> Option<Self> {
        match value.split(',').next().map(str::trim) {
            Some("tr") => Some(Layout::Turkish),
            Some("us") => Some(Layout::Us),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    /// The wallpaper accent changed ([`koon_core::accent`]).
    WallAccent(u32),
    Page(Page),
    Next,
    Back,
    EnvLoaded(HashMap<String, String>),
    Language(Language),
    Layout(Layout),
    Apply,
    Applied(Result<PathBuf, String>),
    ShowAtStartup(bool),
    StartupSaved(Result<(), String>),
    EnrollKey,
    OpenSoftwareCentre,
    OpenFlathub,
    Close,
}

/// Outcome line under the language form.
enum SaveState {
    Idle,
    Saving,
    Saved(PathBuf),
    Failed(String),
}

struct Welcome {
    page: Page,
    language: Language,
    layout: Layout,
    save: SaveState,
    show_at_startup: bool,
    terminal: String,
    has_ujust: bool,
    software_centre: Option<&'static str>,
    /// Last launch error on the System page.
    system_error: Option<String>,
}

impl Welcome {
    fn new() -> (Self, Task<Message>) {
        let language = Language::from_locale(&std::env::var("LANG").unwrap_or_default());
        let layout = std::env::var("XKB_DEFAULT_LAYOUT")
            .ok()
            .and_then(|v| Layout::from_xkb(&v))
            .unwrap_or(match language {
                Language::Turkish => Layout::Turkish,
                Language::English => Layout::Us,
            });
        let welcome = Welcome {
            page: Page::Welcome,
            language,
            layout,
            save: SaveState::Idle,
            show_at_startup: setup::welcome_at_startup(),
            terminal: {
                let config = Config::load();
                theme::apply(&config.appearance);
                koon_core::accent::init();
                config.terminal
            },
            has_ujust: launch::find_in_path("ujust").is_some(),
            software_centre: SOFTWARE_CENTRES
                .iter()
                .copied()
                .find(|c| launch::find_in_path(c).is_some()),
            system_error: None,
        };
        (
            welcome,
            Task::perform(setup::read_environment(), Message::EnvLoaded),
        )
    }

    fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed {
                key: Key::Named(Named::Escape),
                ..
            } => Some(Message::Close),
            _ => None,
        });
        Subscription::batch([
            keys,
            Subscription::run(koon_core::accent::stream).map(Message::WallAccent),
        ])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::WallAccent(rgb) => theme::set_wall_accent(rgb),
            Message::Page(page) => self.page = page,
            Message::Next => match Page::ALL.get(self.page.index() + 1) {
                Some(page) => self.page = *page,
                None => return iced::exit(),
            },
            Message::Back => {
                if let Some(i) = self.page.index().checked_sub(1) {
                    self.page = Page::ALL[i];
                }
            }
            Message::EnvLoaded(env) => {
                // The session file wins over the inherited environment.
                if let Some(lang) = env.get(setup::LANG) {
                    self.language = Language::from_locale(lang);
                }
                if let Some(layout) = env.get(setup::XKB_LAYOUT).and_then(|v| Layout::from_xkb(v)) {
                    self.layout = layout;
                }
            }
            Message::Language(language) => {
                self.language = language;
                self.save = SaveState::Idle;
            }
            Message::Layout(layout) => {
                self.layout = layout;
                self.save = SaveState::Idle;
            }
            Message::Apply => {
                self.save = SaveState::Saving;
                let vars = vec![
                    (setup::LANG.to_string(), self.language.locale().to_string()),
                    (setup::XKB_LAYOUT.to_string(), self.layout.xkb().to_string()),
                ];
                return Task::perform(setup::write_environment(vars), Message::Applied);
            }
            Message::Applied(Ok(path)) => {
                if let Err(err) = setup::reconfigure_labwc() {
                    log::warn!("labwc --reconfigure failed: {err}");
                }
                self.save = SaveState::Saved(path);
            }
            Message::Applied(Err(err)) => {
                log::warn!("cannot write the session environment: {err}");
                self.save = SaveState::Failed(err);
            }
            Message::ShowAtStartup(show) => {
                self.show_at_startup = show;
                return Task::perform(setup::set_welcome_at_startup(show), Message::StartupSaved);
            }
            Message::StartupSaved(result) => {
                if let Err(err) = result {
                    log::warn!("cannot update the welcome flag: {err}");
                    self.show_at_startup = setup::welcome_at_startup();
                }
            }
            Message::EnrollKey => {
                // Keep the terminal open so the user can read the result.
                let script = format!(
                    "{SECURE_BOOT_COMMAND}; echo; echo '{}'; read -r _",
                    strings::PRESS_ENTER
                );
                let cmd = format!("{} -e sh -c \"{script}\"", self.terminal);
                self.run(&cmd);
            }
            Message::OpenSoftwareCentre => {
                if let Some(app) = self.software_centre {
                    self.run(app);
                }
            }
            Message::OpenFlathub => self.run(&format!("xdg-open {FLATHUB_URL}")),
            Message::Close => return iced::exit(),
        }
        Task::none()
    }

    /// Start a detached command; failures show on the System page.
    fn run(&mut self, cmdline: &str) {
        log::info!("running {cmdline}");
        self.system_error = launch::spawn_shell(cmdline, None)
            .err()
            .map(|e| e.to_string());
    }

    // -----------------------------------------------------------------------
    // Views
    // -----------------------------------------------------------------------

    fn view(&self) -> Element<'_, Message> {
        let page = match self.page {
            Page::Welcome => self.welcome_page(),
            Page::Shortcuts => shortcuts_page(),
            Page::System => self.system_page(),
        };
        let card = container(page)
            .padding(22)
            .width(Length::Fill)
            .height(Length::Fill)
            .style(theme::section);

        column![header(), self.tabs(), card, self.footer()]
            .spacing(18)
            .padding(28)
            .into()
    }

    fn tabs(&self) -> Element<'_, Message> {
        let tabs = Page::ALL.into_iter().map(|page| {
            let selected = page == self.page;
            let color = if selected {
                palette::TEXT
            } else {
                palette::TEXT_MUTED
            };
            button(
                row![
                    icons::symbolic(page.icon(), 16.0, color),
                    text(page.label()).color(color)
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            )
            .padding([8, 14])
            .style(theme::list_row(selected))
            .on_press(Message::Page(page))
            .into()
        });
        row(tabs).spacing(6).into()
    }

    fn footer(&self) -> Element<'_, Message> {
        let last = self.page.index() + 1 == Page::ALL.len();
        let back = button(text(strings::BACK))
            .padding([8, 16])
            .style(theme::ghost_button)
            .on_press_maybe((self.page.index() > 0).then_some(Message::Back));
        let next = button(text(if last { strings::FINISH } else { strings::NEXT }).font(SEMIBOLD))
            .padding([8, 18])
            .style(theme::accent_button)
            .on_press(Message::Next);
        row![
            checkbox(self.show_at_startup)
                .label(strings::SHOW_AT_STARTUP)
                .style(theme::checkbox)
                .on_toggle(Message::ShowAtStartup),
            Space::new().width(Length::Fill),
            back,
            next,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    fn welcome_page(&self) -> Element<'_, Message> {
        let languages = row![
            choice(
                strings::LANG_TR,
                strings::LANG_TR_HINT,
                self.language == Language::Turkish,
                Message::Language(Language::Turkish),
            ),
            choice(
                strings::LANG_EN,
                strings::LANG_EN_HINT,
                self.language == Language::English,
                Message::Language(Language::English),
            ),
        ]
        .spacing(10);
        let layouts = row![
            choice(
                strings::LAYOUT_TR,
                strings::LAYOUT_TR_HINT,
                self.layout == Layout::Turkish,
                Message::Layout(Layout::Turkish),
            ),
            choice(
                strings::LAYOUT_US,
                strings::LAYOUT_US_HINT,
                self.layout == Layout::Us,
                Message::Layout(Layout::Us),
            ),
        ]
        .spacing(10);

        let saving = matches!(self.save, SaveState::Saving);
        let apply = button(
            text(if saving {
                strings::SAVING
            } else {
                strings::APPLY
            })
            .font(SEMIBOLD),
        )
        .padding([8, 18])
        .style(theme::accent_button)
        .on_press_maybe((!saving).then_some(Message::Apply));
        let status: Element<'_, Message> = match &self.save {
            SaveState::Saved(path) => column![
                text(strings::SAVED).color(palette::SUCCESS),
                text(path.display().to_string())
                    .size(12)
                    .color(palette::TEXT_DIM),
            ]
            .spacing(2)
            .into(),
            SaveState::Failed(err) => text(err.as_str()).color(palette::DANGER).into(),
            SaveState::Idle | SaveState::Saving => Space::new().into(),
        };

        scrollable(
            column![
                text(strings::INTRO).color(palette::TEXT_MUTED),
                label(strings::LANGUAGE),
                languages,
                label(strings::KEYBOARD),
                layouts,
                row![apply, status].spacing(14).align_y(Alignment::Center),
            ]
            .spacing(12),
        )
        .style(theme::thin_scrollable)
        .into()
    }

    fn system_page(&self) -> Element<'_, Message> {
        let enroll = button(text(strings::ENROLL).font(SEMIBOLD))
            .padding([8, 18])
            .style(theme::accent_button)
            .on_press_maybe(self.has_ujust.then_some(Message::EnrollKey));
        let mut secure_boot = column![
            row![
                icons::symbolic(symbolic::LOCK, 20.0, palette::accent()),
                text(strings::SECURE_BOOT).size(16).font(SEMIBOLD),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(strings::SECURE_BOOT_BODY).color(palette::TEXT_MUTED),
            row![
                container(text(SECURE_BOOT_COMMAND).font(Font::MONOSPACE).size(13))
                    .padding([4, 10])
                    .style(theme::pill),
                container(
                    row![
                        text(strings::MOK_PASSWORD_LABEL).size(12),
                        text(strings::MOK_PASSWORD)
                            .font(Font::MONOSPACE)
                            .size(13)
                            .color(palette::accent()),
                    ]
                    .spacing(6)
                    .align_y(Alignment::Center),
                )
                .padding([4, 10])
                .style(theme::badge),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
            enroll,
        ]
        .spacing(10);
        if !self.has_ujust {
            secure_boot = secure_boot.push(text(strings::NO_UJUST).color(palette::TEXT_DIM));
        }

        let mut app_buttons = row![].spacing(8);
        if self.software_centre.is_some() {
            app_buttons = app_buttons.push(
                button(text(strings::SOFTWARE_CENTRE).font(SEMIBOLD))
                    .padding([8, 18])
                    .style(theme::accent_button)
                    .on_press(Message::OpenSoftwareCentre),
            );
        }
        app_buttons = app_buttons.push(
            button(text(strings::FLATHUB))
                .padding([8, 18])
                .style(theme::tile(false))
                .on_press(Message::OpenFlathub),
        );
        let apps = column![
            row![
                icons::symbolic(symbolic::APPS, 20.0, palette::INDIGO),
                text(strings::APPS).size(16).font(SEMIBOLD),
            ]
            .spacing(10)
            .align_y(Alignment::Center),
            text(strings::APPS_BODY).color(palette::TEXT_MUTED),
            app_buttons,
        ]
        .spacing(10);

        let mut page = column![secure_boot, divider(), apps].spacing(18);
        if let Some(err) = &self.system_error {
            page = page.push(text(err.as_str()).color(palette::DANGER));
        }
        scrollable(page).style(theme::thin_scrollable).into()
    }
}

fn header<'a>() -> Element<'a, Message> {
    let logo = svg(svg::Handle::from_memory(symbolic::LOGO))
        .width(Length::Fixed(44.0))
        .height(Length::Fixed(44.0));
    row![
        logo,
        column![
            text(strings::HEADING).size(26).font(LIGHT),
            text(strings::SUBHEADING).color(palette::TEXT_MUTED),
        ]
        .spacing(2),
    ]
    .spacing(14)
    .align_y(Alignment::Center)
    .into()
}

fn label<'a>(s: &'a str) -> Element<'a, Message> {
    text(s)
        .size(12)
        .font(SEMIBOLD)
        .color(palette::TEXT_DIM)
        .into()
}

fn divider<'a>() -> Element<'a, Message> {
    container(Space::new())
        .width(Length::Fill)
        .height(Length::Fixed(1.0))
        .style(theme::divider)
        .into()
}

/// A selectable option card: title, technical value, check mark if chosen.
fn choice<'a>(
    title: &'a str,
    hint: &'a str,
    selected: bool,
    on_press: Message,
) -> Element<'a, Message> {
    let mark: Element<'a, Message> = if selected {
        icons::symbolic(symbolic::CHECK, 16.0, palette::accent())
    } else {
        Space::new().width(Length::Fixed(16.0)).into()
    };
    button(
        row![
            column![
                text(title).font(SEMIBOLD),
                text(hint).size(12).color(palette::TEXT_DIM),
            ]
            .spacing(2)
            .width(Length::Fill),
            mark,
        ]
        .align_y(Alignment::Center),
    )
    .padding([10, 14])
    .width(Length::Fill)
    .style(theme::list_row(selected))
    .on_press(on_press)
    .into()
}

fn shortcuts_page<'a>() -> Element<'a, Message> {
    let half = strings::SHORTCUTS.len().div_ceil(2);
    let column_of = |items: &'a [(&'a [&'a str], &'a str)]| {
        column(items.iter().map(|(keys, what)| shortcut_row(keys, what)))
            .spacing(8)
            .width(Length::Fill)
    };
    let (left, right) = strings::SHORTCUTS.split_at(half);
    scrollable(
        column![
            text(strings::SHORTCUTS_INTRO).color(palette::TEXT_MUTED),
            row![column_of(left), column_of(right)].spacing(16),
        ]
        .spacing(14),
    )
    .style(theme::thin_scrollable)
    .into()
}

fn shortcut_row<'a>(keys: &'a [&'a str], what: &'a str) -> Element<'a, Message> {
    let mut caps = row![].spacing(4).align_y(Alignment::Center);
    for (i, key) in keys.iter().enumerate() {
        if i > 0 {
            caps = caps.push(text("+").size(12).color(palette::TEXT_DIM));
        }
        caps = caps.push(
            container(text(*key).size(12).font(SEMIBOLD))
                .padding([3, 9])
                .style(theme::pill),
        );
    }
    row![
        container(caps).width(Length::Fixed(170.0)),
        text(what).color(palette::TEXT_MUTED),
    ]
    .spacing(10)
    .align_y(Alignment::Center)
    .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_language_and_layout() {
        assert_eq!(Language::from_locale("tr_TR.UTF-8"), Language::Turkish);
        assert_eq!(Language::from_locale("C.UTF-8"), Language::English);
        assert_eq!(Layout::from_xkb("tr,us"), Some(Layout::Turkish));
        assert_eq!(Layout::from_xkb(" us"), Some(Layout::Us));
        assert_eq!(Layout::from_xkb("de"), None);
    }

    #[test]
    fn pages_are_ordered() {
        assert_eq!(Page::Welcome.index(), 0);
        assert_eq!(Page::System.index(), Page::ALL.len() - 1);
    }
}
