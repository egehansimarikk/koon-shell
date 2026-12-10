//! UI strings of koon-welcome (English for now).

pub const WINDOW_TITLE: &str = "Welcome to Kōon";
pub const HEADING: &str = "Welcome to Kōon";
pub const SUBHEADING: &str = "A few things to set up and know before you start.";

pub const TAB_WELCOME: &str = "Language & Keyboard";
pub const TAB_SHORTCUTS: &str = "Shortcuts";
pub const TAB_SYSTEM: &str = "System & Drivers";

pub const SHOW_AT_STARTUP: &str = "Show at startup";
pub const BACK: &str = "Back";
pub const NEXT: &str = "Next";
pub const FINISH: &str = "Get started";

// Language & keyboard
pub const INTRO: &str = "Kōon is a lightweight Wayland desktop. Pick your language and keyboard \
                         layout; you can change them later in Kōon Settings.";
pub const LANGUAGE: &str = "Language";
pub const KEYBOARD: &str = "Keyboard layout";
pub const LANG_TR: &str = "Türkçe";
pub const LANG_TR_HINT: &str = "tr_TR.UTF-8";
pub const LANG_EN: &str = "English";
pub const LANG_EN_HINT: &str = "en_US.UTF-8";
pub const LAYOUT_TR: &str = "Turkish Q";
pub const LAYOUT_TR_HINT: &str = "tr";
pub const LAYOUT_US: &str = "English (US)";
pub const LAYOUT_US_HINT: &str = "us";
pub const APPLY: &str = "Apply";
pub const SAVING: &str = "Saving…";
pub const SAVED: &str = "Saved. The keyboard layout is active now; the language applies at your \
                         next login.";

// Shortcuts
pub const SHORTCUTS_INTRO: &str = "Super is the Windows / Command key.";
/// Keys (joined with "+") and what they do; mirrors assets/wayfire/wayfire.ini.
pub const SHORTCUTS: &[(&[&str], &str)] = &[
    (&["Super"], "App launcher (also Super+Space)"),
    (&["Super", "A"], "Quick Settings"),
    (&["Super", "N"], "Notifications"),
    (&["Super", "L"], "Lock screen"),
    (&["Super", "Enter"], "Terminal"),
    (&["Super", "E"], "Files"),
    (&["Super", "Q"], "Close window"),
    (&["Alt", "Tab"], "Switch windows"),
    (&["Super", "Tab"], "All workspaces at a glance"),
    (&["Super", "↑"], "Maximise window"),
    (&["Super", "← / →"], "Snap to left / right half"),
    (&["Super", "1…4"], "Switch workspace"),
    (&["Print"], "Screenshot of an area (Shift: full screen)"),
    (&["Super", "V"], "Clipboard history"),
    (&["Super", "Shift", "R"], "Save instant replay"),
    (&["Volume keys"], "Volume, with on-screen level"),
    (&["Brightness keys"], "Screen brightness"),
];

// System & drivers
pub const SECURE_BOOT: &str = "Secure Boot & NVIDIA drivers";
pub const SECURE_BOOT_BODY: &str = "With Secure Boot on, the NVIDIA kernel modules only load once \
                                    Kōon's signing key is enrolled. Run the command and enter the \
                                    Kōon OS MOK password koonos when it asks for one. Reboot, pick \
                                    \"Enroll MOK\" in the blue MOK manager, and enter koonos \
                                    again.";
/// Label of the chip that shows the MOK enrolment password.
pub const MOK_PASSWORD_LABEL: &str = "MOK password";
/// The fixed MOK enrolment password of the Kōon OS installation image.
pub const MOK_PASSWORD: &str = "koonos";
pub const ENROLL: &str = "Enroll key in a terminal";
pub const NO_UJUST: &str = "ujust is not available on this system.";
pub const APPS: &str = "Apps & browser";
pub const APPS_BODY: &str = "Install apps from Flathub with the software centre, or browse the \
                             catalogue in your web browser.";
pub const SOFTWARE_CENTRE: &str = "Open software centre";
pub const FLATHUB: &str = "Browse Flathub";
pub const PRESS_ENTER: &str = "Press Enter to close this window.";
