//! UI strings of koon-settings (English for now, like the rest of the
//! shell).

pub const WINDOW_TITLE: &str = "Kōon Settings";
pub const HEADING: &str = "Settings";

// Sidebar
pub const PAGE_APPEARANCE: &str = "Appearance";
pub const PAGE_PANEL: &str = "Panel & Notifications";
pub const PAGE_DOCK: &str = "Dock";
pub const PAGE_DISPLAY: &str = "Display & Input";
pub const PAGE_SHORTCUTS: &str = "Shortcuts";
pub const PAGE_NETWORK: &str = "Network & Bluetooth";
pub const PAGE_ABOUT: &str = "About";

// Save status
pub const SAVED: &str = "Saved — applied live";
pub const SAVE_FAILED: &str = "Could not save";

// Appearance
pub const WALLPAPER: &str = "Wallpaper";
pub const WALLPAPER_HINT: &str =
    "Images from /usr/share/backgrounds, /usr/share/wallpapers and ~/.local/share/wallpapers.";
pub const NO_WALLPAPERS: &str = "No wallpapers found in the usual folders.";
pub const CHOOSE_FILE: &str = "Choose file…";
pub const WALLPAPER_PATH: &str = "/path/to/image.jpg";
pub const SET: &str = "Set";
pub const ACCENT: &str = "Accent colour";
pub const ACCENT_AUTO: &str = "Wallpaper";
pub const ACCENT_SKY: &str = "Kōon Sky";
pub const ACCENT_INDIGO: &str = "Indigo";
pub const ACCENT_EMERALD: &str = "Emerald";
pub const ACCENT_ROSE: &str = "Rose";
pub const ACCENT_AMBER: &str = "Amber";
pub const GLASS: &str = "Glass opacity";
pub const GLASS_LABEL: &str = "Panel, dock & popovers";
pub const MOTION: &str = "Animations";
pub const MOTION_SMOOTH: &str = "Smooth";
pub const MOTION_SMOOTH_HINT: &str = "Tuned springs (default)";
pub const MOTION_FAST: &str = "Fast";
pub const MOTION_FAST_HINT: &str = "Snappier transitions";
pub const MOTION_REDUCED: &str = "Reduced motion";
pub const MOTION_REDUCED_HINT: &str = "Near-instant changes";

// Panel & notifications
pub const CLOCK: &str = "Clock";
pub const CLOCK_24H: &str = "24-hour clock";
pub const CLOCK_SECONDS: &str = "Show seconds";
pub const CLOCK_DATE: &str = "Show date";
pub const MODULES: &str = "Top bar modules";
pub const MODULE_WORKSPACES: &str = "Workspaces";
pub const MODULE_TRAY: &str = "System tray";
pub const MODULE_BATTERY: &str = "Battery percentage";
pub const MODULE_NETWORK: &str = "Network";
pub const MODULE_VOLUME: &str = "Volume";
pub const NOTIFICATIONS: &str = "Notifications";
pub const DND: &str = "Do Not Disturb";
pub const DND_HINT: &str =
    "Notifications go to the history drawer without a popup; critical ones still show.";
pub const NOTIFY_OFFLINE: &str = "koon-notify is not running";
pub const TOAST_DURATION: &str = "Popup duration";
pub const POSITION: &str = "Popup position";
pub const TOP_RIGHT: &str = "Top right";
pub const BOTTOM_RIGHT: &str = "Bottom right";

// Dock
pub const DOCK_LOOK: &str = "Look & behaviour";
pub const ICON_SIZE: &str = "Icon size";
pub const MAGNIFICATION: &str = "Wave magnification";
pub const INTELLI_HIDE: &str = "Intelli-hide";
pub const INTELLI_HIDE_HINT: &str = "Slides away while a window is maximised or fullscreen; touch the bottom edge to bring it back.";
pub const PINNED: &str = "Pinned apps";
pub const NO_PINS: &str = "Nothing pinned. Right-click an app in the dock to pin it.";
pub const NOT_INSTALLED: &str = "Not installed";

// Display & input
pub const DISPLAYS: &str = "Displays";
pub const DISPLAY_HINT: &str = "Applied now and saved for the next login and monitor changes.";
pub const DISPLAY_HINT_NO_KANSHI: &str =
    "Applied now and saved. Install kanshi to restore it after a reboot.";
pub const RESOLUTION: &str = "Resolution";
pub const REFRESH: &str = "Refresh rate";
pub const SCALE: &str = "Scale";
pub const APPLY: &str = "Apply";
pub const APPLYING: &str = "Applying…";
pub const LOADING: &str = "Loading…";
pub const DISABLED: &str = "Disabled";
pub const KEYBOARD: &str = "Keyboard layout";
pub const LAYOUT_TR: &str = "TR — Türkçe Q";
pub const LAYOUT_TR_HINT: &str = "tr";
pub const LAYOUT_US: &str = "US — English";
pub const LAYOUT_US_HINT: &str = "us";
pub const POINTER: &str = "Mouse & touchpad";
pub const NATURAL_SCROLL: &str = "Natural scrolling";
pub const POINTER_SPEED: &str = "Pointer speed";

// Network & Bluetooth
pub const WIFI: &str = "Wi-Fi";
pub const NO_WIFI: &str = "No Wi-Fi adapter";
pub const CONNECTED_TO: &str = "Connected to";
pub const NOT_CONNECTED: &str = "Not connected";
pub const NETWORKS: &str = "Networks";
pub const NO_NETWORKS: &str = "No networks found";
pub const SCAN: &str = "Scan";
pub const PASSWORD: &str = "Password";
pub const CONNECT: &str = "Connect";
pub const CONNECTING: &str = "Connecting…";
pub const BLUETOOTH: &str = "Bluetooth";
pub const NO_BLUETOOTH: &str = "No Bluetooth adapter";
pub const MY_DEVICES: &str = "My devices";
pub const NO_DEVICES: &str = "No paired devices";
pub const AVAILABLE: &str = "Available devices";
pub const SEARCHING: &str = "Searching…";
pub const SEARCH_DEVICES: &str = "Search for devices";
pub const CONNECTED: &str = "Connected";
pub const PAIRED: &str = "Paired";
pub const DISCONNECT: &str = "Disconnect";
pub const PAIR: &str = "Pair";
pub const FORGET: &str = "Forget";

// About
pub const OS_NAME: &str = "Kōon OS";
pub const HARDWARE: &str = "Hardware";
pub const OS: &str = "System";
pub const KERNEL: &str = "Kernel";
pub const HOSTNAME: &str = "Device name";
pub const CPU: &str = "Processor";
pub const GPU: &str = "Graphics";
pub const MEMORY: &str = "Memory";
pub const SECURE_BOOT: &str = "Secure Boot";
pub const SECURE_BOOT_BODY: &str = "To use the NVIDIA drivers with Secure Boot on, enroll the Kōon OS signing key \
     (MOK). Run the command, reboot, choose \"Enroll MOK\" in the blue screen and type the password.";
pub const MOK_PASSWORD_LABEL: &str = "Password";
pub const MOK_PASSWORD: &str = "koonos";
pub const ENROLL: &str = "Enroll key in terminal";
pub const NO_UJUST: &str = "ujust is not installed on this system.";
pub const PROJECT: &str = "Project & support";
pub const GITHUB: &str = "GitHub";
pub const KOFI: &str = "Ko-fi";
pub const KREOSUS: &str = "Kreosus";

// Shortcuts
pub const SHORTCUTS_HINT: &str = "Read from ~/.config/koon/wayfire/wayfire.ini. Rebinding a key rewrites that line; Wayfire applies it at once.";
pub const SHORTCUTS_EMPTY: &str = "No shortcuts found in wayfire.ini.";
pub const SHORTCUTS_KEY_HINT: &str =
    "Wayfire key, e.g. <super> <shift> KEY_T  (also <alt>, <ctrl>; alternatives with |)";
pub const ON_RELEASE: &str = "on key release";
pub const EDIT: &str = "Edit";
pub const CANCEL: &str = "Cancel";
pub const SAVE: &str = "Save";
