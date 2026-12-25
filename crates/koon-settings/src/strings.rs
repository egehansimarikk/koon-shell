//! UI strings of koon-settings in English and Turkish.
//!
//! Every string is a [`Text`] with both languages; [`Text::get`] returns the
//! one in use. The language is the session's `LANG` ([`init`]) and can be
//! switched while the window is open ([`set_turkish`]).

use std::borrow::Cow;
use std::sync::atomic::{AtomicBool, Ordering};

use koon_core::setup;

static TURKISH: AtomicBool = AtomicBool::new(false);

/// A string in English and Turkish.
#[derive(Debug, Clone, Copy)]
pub struct Text(&'static str, &'static str);

impl Text {
    pub fn get(self) -> &'static str {
        if turkish() { self.1 } else { self.0 }
    }
}

pub fn turkish() -> bool {
    TURKISH.load(Ordering::Relaxed)
}

pub fn set_turkish(on: bool) {
    TURKISH.store(on, Ordering::Relaxed);
}

/// Pick the language: `LANG` of the session's `environment` file (what Kōon
/// Settings and koon-welcome write), else the process locale.
pub fn init() {
    let saved = std::fs::read_to_string(setup::environment_path())
        .ok()
        .and_then(|env| setup::parse_environment(&env).remove(setup::LANG));
    let locale = saved.filter(|l| !l.is_empty()).or_else(|| {
        ["LC_ALL", "LC_MESSAGES", "LANG"]
            .iter()
            .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
    });
    set_turkish(locale.is_some_and(|l| l.starts_with("tr")));
}

macro_rules! strings {
    ($($name:ident: $en:literal, $tr:literal;)*) => {
        $(pub const $name: Text = Text($en, $tr);)*
        #[cfg(test)]
        const ALL: &[(&str, Text)] = &[$((stringify!($name), $name)),*];
    };
}

strings! {
    WINDOW_TITLE: "Kōon Settings", "Kōon Ayarları";
    HEADING: "Settings", "Ayarlar";

    // Sidebar
    PAGE_NETWORK: "Network & Bluetooth", "Ağ ve Bluetooth";
    PAGE_DISPLAY: "Display & Night light", "Ekran ve Gece Işığı";
    PAGE_SOUND: "Sound", "Ses";
    PAGE_POWER: "Power", "Güç";
    PAGE_INPUT: "Mouse & Keyboard", "Fare ve Klavye";
    PAGE_APPEARANCE: "Appearance", "Görünüm";
    PAGE_PANEL: "Panel & Notifications", "Panel ve Bildirimler";
    PAGE_DOCK: "Dock", "Dock";
    PAGE_STARTUP: "Startup apps", "Başlangıç";
    PAGE_SHORTCUTS: "Shortcuts", "Kısayollar";
    PAGE_ABOUT: "About", "Sistem Hakkında";

    // Save status
    SAVED: "Saved — applied live", "Kaydedildi ve uygulandı";
    SAVE_FAILED: "Something went wrong", "Bir sorun oluştu";
    LOADING: "Loading…", "Yükleniyor…";
    APPLY: "Apply", "Uygula";
    APPLYING: "Applying…", "Uygulanıyor…";
    ADD: "Add", "Ekle";
    EDIT: "Edit", "Düzenle";
    CANCEL: "Cancel", "Vazgeç";
    SAVE: "Save", "Kaydet";

    // Appearance
    PERFORMANCE: "Performance / old hardware mode", "Performans / Eski Donanım Modu";
    PERFORMANCE_HINT: "Turns off blur and window animations in Wayfire and decorative motion in the shell. Your own animation settings come back when you switch it off.", "Wayfire'daki bulanıklık ve pencere animasyonlarını, kabuktaki süs animasyonlarını kapatır. Kapattığınızda kendi animasyon ayarlarınız geri gelir.";
    PERFORMANCE_AUTO: "Currently on by itself (power saver profile or software rendering).", "Şu anda kendiliğinden açık (güç tasarrufu profili veya yazılımsal çizim).";
    WALLPAPER: "Wallpaper", "Duvar kâğıdı";
    WALLPAPER_HINT: "Images from /usr/share/wallpapers, /usr/share/backgrounds and ~/.local/share/wallpapers.", "/usr/share/wallpapers, /usr/share/backgrounds ve ~/.local/share/wallpapers klasörlerindeki görseller.";
    NO_WALLPAPERS: "No wallpapers found in the usual folders.", "Bilinen klasörlerde duvar kâğıdı bulunamadı.";
    CHOOSE_FILE: "Choose file…", "Dosya seç…";
    WALLPAPER_PATH: "/path/to/image.jpg", "/görselin/yolu.jpg";
    NOT_AN_IMAGE: "not a PNG or JPEG image", "PNG veya JPEG görseli değil";
    SET: "Set", "Ayarla";
    THEME: "App style", "Uygulama teması";
    THEME_DARK: "Dark", "Koyu";
    THEME_LIGHT: "Light", "Açık";
    THEME_HINT: "For GTK, Qt and web apps. The Kōon shell itself stays dark.", "GTK, Qt ve web uygulamaları için. Kōon kabuğu koyu kalır.";
    NO_GSETTINGS: "gsettings (glib) or its desktop schema is not installed.", "gsettings (glib) veya masaüstü şeması kurulu değil.";
    ACCENT: "Accent colour", "Vurgu rengi";
    ACCENT_AUTO: "Wallpaper", "Duvar kâğıdı";
    ACCENT_SKY: "Kōon Sky", "Kōon Gök";
    ACCENT_INDIGO: "Indigo", "Çivit";
    ACCENT_CUSTOM: "Custom", "Özel";
    ACCENT_EMERALD: "Emerald", "Zümrüt";
    ACCENT_ROSE: "Rose", "Gül";
    ACCENT_AMBER: "Amber", "Kehribar";
    ACCENT_CUSTOM_LABEL: "Own colour (#rrggbb)", "Kendi renginiz (#rrggbb)";
    GLASS: "Glass", "Cam";
    BLUR: "Blur behind panel, dock and launcher", "Panel, dock ve başlatıcının arkasını bulanıklaştır";
    BLUR_HINT: "Without blur these surfaces turn nearly opaque and need less of the graphics card.", "Bulanıklık olmadan bu yüzeyler neredeyse opak olur ve ekran kartını daha az yorar.";
    GLASS_LABEL: "Opacity", "Opaklık";
    MOTION: "Animations", "Animasyonlar";
    MOTION_SMOOTH: "Smooth", "Akıcı";
    MOTION_SMOOTH_HINT: "Tuned springs (default)", "Yaylı geçişler (varsayılan)";
    MOTION_FAST: "Fast", "Hızlı";
    MOTION_FAST_HINT: "Snappier transitions", "Daha kısa geçişler";
    MOTION_REDUCED: "Reduced motion", "Azaltılmış";
    MOTION_REDUCED_HINT: "Near-instant changes", "Neredeyse anında";
    LANGUAGE: "Language", "Dil";
    LANGUAGE_HINT: "This window changes at once, everything else at the next login.", "Bu pencere hemen, diğer her şey bir sonraki oturumda değişir.";

    // Panel & notifications
    CLOCK: "Clock", "Saat";
    CLOCK_24H: "24-hour clock", "24 saat biçimi";
    CLOCK_SECONDS: "Show seconds", "Saniyeyi göster";
    CLOCK_DATE: "Show date", "Tarihi göster";
    MODULES: "Top bar modules", "Üst çubuk modülleri";
    MODULE_WORKSPACES: "Workspaces", "Çalışma alanları";
    MODULE_TRAY: "System tray", "Sistem tepsisi";
    MODULE_BATTERY: "Battery percentage", "Pil yüzdesi";
    MODULE_NETWORK: "Network", "Ağ";
    MODULE_VOLUME: "Volume", "Ses düzeyi";
    NOTIFICATIONS: "Notifications", "Bildirimler";
    DND: "Do Not Disturb", "Rahatsız Etme";
    DND_HINT: "Notifications go to the history drawer without a popup; critical ones still show.", "Bildirimler açılır pencere göstermeden geçmişe düşer; kritik olanlar yine görünür.";
    NOTIFY_OFFLINE: "koon-notify is not running", "koon-notify çalışmıyor";
    TOAST_DURATION: "Popup duration", "Gösterim süresi";
    POSITION: "Popup position", "Konum";
    TOP_RIGHT: "Top right", "Sağ üst";
    BOTTOM_RIGHT: "Bottom right", "Sağ alt";

    // Dock
    DOCK_LOOK: "Look & behaviour", "Görünüm ve davranış";
    ICON_SIZE: "Icon size", "Simge boyutu";
    MAGNIFICATION: "Wave magnification", "Dalga büyütmesi";
    INTELLI_HIDE: "Intelli-hide", "Akıllı gizleme";
    INTELLI_HIDE_HINT: "Slides away while a window is maximised or fullscreen; touch the bottom edge to bring it back.", "Pencere ekranı kapladığında gizlenir; alt kenara dokununca geri gelir.";
    PINNED: "Pinned apps", "Sabitlenen uygulamalar";
    NO_PINS: "Nothing pinned. Right-click an app in the dock to pin it.", "Sabitlenen uygulama yok. Dock'ta bir uygulamaya sağ tıklayıp sabitleyin.";
    NOT_INSTALLED: "Not installed", "Kurulu değil";

    // Display
    DISPLAYS: "Displays", "Ekranlar";
    DISPLAY_HINT: "Applied now and kept in wayfire.ini.", "Hemen uygulanır ve wayfire.ini dosyasında saklanır.";
    RESOLUTION: "Resolution", "Çözünürlük";
    REFRESH: "Refresh rate", "Yenileme hızı";
    SCALE: "Scale", "Ölçek";
    DISABLED: "Disabled", "Kapalı";
    NIGHT_LIGHT: "Night light", "Gece ışığı";
    NIGHT_TEMPERATURE: "Colour temperature", "Renk sıcaklığı";
    NIGHT_SUNSET: "Sunset to sunrise", "Gün batımından doğumuna";
    NIGHT_SUNSET_HINT: "KOON_LATITUDE / KOON_LONGITUDE", "KOON_LATITUDE / KOON_LONGITUDE";
    NIGHT_ALL_DAY: "All day", "Tüm gün";
    NIGHT_ALL_DAY_HINT: "Warm colours right now", "Sıcak renkler hemen";
    NO_WLSUNSET: "Install wlsunset to use the night light.", "Gece ışığı için wlsunset kurun.";

    // Sound
    OUTPUT: "Output", "Çıkış";
    INPUT: "Input", "Giriş";
    SOUND_VOLUME: "Volume", "Ses düzeyi";
    MUTED: "Mute", "Sessiz";
    NO_OUTPUT: "No output device", "Çıkış aygıtı yok";
    NO_INPUT: "No input device", "Giriş aygıtı yok";
    BUFFER: "Audio buffer (PipeWire)", "Ses tamponu (PipeWire)";
    BUFFER_HINT: "Choose a larger buffer if audio stutters while a browser is open. Applied at once and kept after a restart.", "Tarayıcı açıkken ses kesiliyorsa daha büyük bir tampon seçin. Hemen uygulanır, yeniden başlatınca da korunur.";
    BUFFER_AUTO: "Automatic", "Otomatik";
    BUFFER_AUTO_HINT: "PipeWire decides", "PipeWire belirler";
    BUFFER_256: "Lowest latency", "En düşük gecikme";
    BUFFER_512: "Low latency", "Düşük gecikme";
    BUFFER_1024: "Balanced", "Dengeli";
    BUFFER_2048: "Old hardware / no dropouts", "Eski donanım / kesintisiz";
    NO_PIPEWIRE: "PipeWire (pw-metadata) is not reachable.", "PipeWire'a (pw-metadata) ulaşılamıyor.";

    // Power
    PROFILE: "Power profile", "Güç profili";
    PROFILE_SAVER: "Power saver", "Güç tasarrufu";
    PROFILE_BALANCED: "Balanced", "Dengeli";
    PROFILE_PERFORMANCE: "Performance", "Performans";
    PROFILE_ACTIVE: "Active TuneD profile:", "Etkin TuneD profili:";
    NO_PROFILES: "Neither TuneD nor power-profiles-daemon is running. To start TuneD: sudo systemctl enable --now tuned", "TuneD veya power-profiles-daemon çalışmıyor. TuneD'yi başlatmak için: sudo systemctl enable --now tuned";
    BRIGHTNESS: "Screen brightness", "Ekran parlaklığı";
    NO_BACKLIGHT: "This screen's brightness can't be controlled.", "Bu ekranın parlaklığı ayarlanamıyor.";
    IDLE: "Turn the screen off after", "Ekranı kapatma süresi";
    IDLE_HINT: "Without keyboard or pointer input.", "Klavye veya fare kullanılmadığında.";
    NEVER: "Never", "Hiçbir zaman";
    MINUTES: "min", "dk";

    // Input
    KEYBOARD: "Keyboard layout", "Klavye düzeni";
    LAYOUT_TR: "TR — Türkçe Q", "TR — Türkçe Q";
    LAYOUT_US: "US — English", "US — İngilizce";
    MOUSE: "Mouse", "Fare";
    TOUCHPAD: "Touchpad", "Dokunmatik yüzey";
    NATURAL_SCROLL: "Natural scrolling", "Doğal kaydırma";
    POINTER_SPEED: "Pointer speed", "İmleç hızı";
    TAP_TO_CLICK: "Tap to click", "Dokunarak tıklama";

    // Network & Bluetooth
    WIFI: "Wi-Fi", "Wi-Fi";
    ENABLE_WIFI: "Enable Wi-Fi", "Wi-Fi'yi etkinleştir";
    NO_WIFI: "No Wi-Fi adapter", "Wi-Fi bağdaştırıcısı yok";
    CONNECTED_TO: "Connected to", "Bağlı:";
    NOT_CONNECTED: "Not connected", "Bağlı değil";
    NETWORKS: "Networks", "Ağlar";
    NO_NETWORKS: "No networks found", "Ağ bulunamadı";
    SCAN: "Scan", "Tara";
    PASSWORD: "Password", "Parola";
    CONNECT: "Connect", "Bağlan";
    CONNECTING: "Connecting…", "Bağlanıyor…";
    CONNECTIONS: "Connections", "Bağlantılar";
    NO_LINKS: "No network adapter (or NetworkManager is not running).", "Ağ bağdaştırıcısı yok (veya NetworkManager çalışmıyor).";
    ETHERNET: "Ethernet", "Ethernet";
    GATEWAY: "Gateway", "Ağ geçidi";
    BLUETOOTH: "Bluetooth", "Bluetooth";
    NO_BLUETOOTH: "No Bluetooth adapter", "Bluetooth bağdaştırıcısı yok";
    MY_DEVICES: "My devices", "Aygıtlarım";
    NO_DEVICES: "No paired devices", "Eşleşmiş aygıt yok";
    AVAILABLE: "Available devices", "Yakındaki aygıtlar";
    SEARCHING: "Searching…", "Aranıyor…";
    SEARCH_DEVICES: "Search for devices", "Aygıt ara";
    CONNECTED: "Connected", "Bağlı";
    PAIRED: "Paired", "Eşleşmiş";
    DISCONNECT: "Disconnect", "Bağlantıyı kes";
    PAIR: "Pair", "Eşleştir";
    FORGET: "Forget", "Unut";

    // Startup
    STARTUP_HINT: "Started at login from ~/.config/koon/wayfire/autostart. The script's own lines stay as they are.", "Oturum açılınca ~/.config/koon/wayfire/autostart üzerinden başlar. Betiğin kendi satırlarına dokunulmaz.";
    NO_STARTUP: "No apps added yet.", "Henüz uygulama eklenmedi.";
    STARTUP_ADD: "Add an app", "Uygulama ekle";
    STARTUP_SEARCH: "Search apps or type a command", "Uygulama arayın veya komut yazın";
    STARTUP_COMMAND: "Run as a command", "Komut olarak çalıştır";

    // Shortcuts
    SHORTCUTS_HINT: "Read from ~/.config/koon/wayfire/wayfire.ini. Rebinding a key rewrites that line; Wayfire applies it at once.", "~/.config/koon/wayfire/wayfire.ini dosyasından okunur. Tuşu değiştirince o satır yeniden yazılır; Wayfire hemen uygular.";
    SHORTCUTS_EMPTY: "No shortcuts found in wayfire.ini.", "wayfire.ini içinde kısayol bulunamadı.";
    SHORTCUTS_KEY_HINT: "Wayfire key, e.g. <super> <shift> KEY_T  (also <alt>, <ctrl>; alternatives with |)", "Wayfire tuşu, ör. <super> <shift> KEY_T  (ayrıca <alt>, <ctrl>; seçenekler | ile)";
    ON_RELEASE: "on key release", "tuş bırakılınca";

    // About
    HARDWARE: "Hardware", "Donanım";
    SOFTWARE: "Software", "Yazılım";
    OS: "System", "Sistem";
    IMAGE_VERSION: "Image version", "İmaj sürümü";
    KERNEL: "Kernel", "Çekirdek";
    HOSTNAME: "Device name", "Aygıt adı";
    CPU: "Processor", "İşlemci";
    THREADS: "threads", "iş parçacığı";
    GPU: "Graphics", "Ekran kartı";
    MEMORY: "Memory", "Bellek";
    SECURE_BOOT: "Secure Boot", "Secure Boot";
    SECURE_BOOT_BODY: "To use the NVIDIA drivers with Secure Boot on, enroll the Kōon OS signing key (MOK). Run the command, reboot, choose \"Enroll MOK\" in the blue screen and type the password.", "NVIDIA sürücülerini Secure Boot açıkken kullanmak için Kōon OS imza anahtarını (MOK) kaydedin. Komutu çalıştırın, yeniden başlatın, mavi ekranda \"Enroll MOK\" seçip parolayı yazın.";
    ENROLL: "Enroll key in terminal", "Anahtarı terminalde kaydet";
    NO_UJUST: "ujust is not installed on this system.", "Bu sistemde ujust kurulu değil.";
    PROJECT: "Project & support", "Proje ve destek";
}

// The same in both languages.
pub const LANG_TR: &str = "Türkçe";
pub const LANG_EN: &str = "English";
pub const OS_NAME: &str = "Kōon OS";
pub const DNS: &str = "DNS";
pub const MAC: &str = "MAC";
pub const IP: &str = "IP";
pub const MOK_PASSWORD: &str = "koonos";
pub const GITHUB: &str = "GitHub";
pub const KOFI: &str = "Ko-fi";
pub const KREOSUS: &str = "Kreosus";

/// Turkish for the shortcut descriptions of [`koon_core::keybinds`].
const ACTIONS: [(&str, &str); 46] = [
    ("Open the launcher", "Başlatıcıyı aç"),
    ("Lock the screen", "Ekranı kilitle"),
    ("Toggle Quick Settings", "Hızlı Ayarlar'ı aç/kapat"),
    (
        "Toggle the notification drawer",
        "Bildirim çekmecesini aç/kapat",
    ),
    ("Volume up", "Sesi artır"),
    ("Volume down", "Sesi azalt"),
    ("Mute / unmute", "Sesi kapat/aç"),
    ("Mute / unmute the microphone", "Mikrofonu kapat/aç"),
    ("Brightness up", "Parlaklığı artır"),
    ("Brightness down", "Parlaklığı azalt"),
    ("Open a terminal", "Terminal aç"),
    ("Open the file manager", "Dosya yöneticisini aç"),
    ("Save the instant replay", "Anlık tekrarı kaydet"),
    ("Take a screenshot", "Ekran görüntüsü al"),
    (
        "Screenshot of the whole screen",
        "Tüm ekranın görüntüsünü al",
    ),
    ("Clipboard history", "Pano geçmişi"),
    ("Close the window", "Pencereyi kapat"),
    ("Switch windows", "Pencereler arasında geç"),
    (
        "Switch windows (backwards)",
        "Pencereler arasında geç (geri)",
    ),
    ("Quick window switch", "Hızlı pencere geçişi"),
    ("Show all workspaces", "Tüm çalışma alanlarını göster"),
    (
        "Show the windows of this workspace",
        "Bu çalışma alanının pencerelerini göster",
    ),
    ("Show all windows", "Tüm pencereleri göster"),
    ("Snap to the left half", "Sol yarıya yasla"),
    ("Snap to the right half", "Sağ yarıya yasla"),
    ("Maximize", "Ekranı kapla"),
    ("Restore the window size", "Pencere boyutunu geri al"),
    ("Toggle fullscreen", "Tam ekranı aç/kapat"),
    ("Toggle maximize", "Ekranı kaplamayı aç/kapat"),
    ("Minimize", "Simge durumuna küçült"),
    ("Toggle always on top", "Her zaman üstte tut"),
    ("Show the desktop", "Masaüstünü göster"),
    ("Previous workspace", "Önceki çalışma alanı"),
    ("Next workspace", "Sonraki çalışma alanı"),
    (
        "Move the window to the previous workspace",
        "Pencereyi önceki çalışma alanına taşı",
    ),
    (
        "Move the window to the next workspace",
        "Pencereyi sonraki çalışma alanına taşı",
    ),
    ("Go to workspace 1", "1. çalışma alanına git"),
    ("Go to workspace 2", "2. çalışma alanına git"),
    ("Go to workspace 3", "3. çalışma alanına git"),
    ("Go to workspace 4", "4. çalışma alanına git"),
    (
        "Send the window to workspace 1",
        "Pencereyi 1. çalışma alanına gönder",
    ),
    (
        "Send the window to workspace 2",
        "Pencereyi 2. çalışma alanına gönder",
    ),
    (
        "Send the window to workspace 3",
        "Pencereyi 3. çalışma alanına gönder",
    ),
    (
        "Send the window to workspace 4",
        "Pencereyi 4. çalışma alanına gönder",
    ),
    ("Focus the next monitor", "Sonraki monitöre geç"),
    ("Invert colours", "Renkleri ters çevir"),
];

/// A shortcut description in the current language.
pub fn action(english: &str) -> Cow<'_, str> {
    if !turkish() {
        return english.into();
    }
    match ACTIONS.iter().find(|(en, _)| *en == english) {
        Some((_, tr)) => (*tr).into(),
        None => english.into(),
    }
}

/// The common errors of `koon_core` in the current language; anything else
/// (messages of other programs) is shown as it is.
pub fn error(english: &str) -> Cow<'_, str> {
    if !turkish() {
        return english.into();
    }
    if let Some(program) = english.strip_suffix(" is not installed") {
        return format!("{program} kurulu değil").into();
    }
    if let Some(why) = english.strip_prefix("Applied, but not saved: ") {
        return format!("Uygulandı ama kaydedilemedi: {why}").into();
    }
    if let Some(key) = english.strip_suffix(" is already used by another shortcut") {
        return format!("{key} başka bir kısayolda kullanılıyor").into();
    }
    match english {
        "that shortcut no longer exists" => "bu kısayol artık yok".into(),
        "could not connect (wrong password?)" => "bağlanılamadı (parola yanlış olabilir)".into(),
        "the connection timed out" => "bağlantı zaman aşımına uğradı".into(),
        "a password is required" => "parola gerekli".into(),
        _ => english.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_string_has_both_languages() {
        for (name, text) in ALL {
            assert!(!text.0.is_empty() && !text.1.is_empty(), "{name}");
        }
    }

    #[test]
    fn every_listed_shortcut_is_translated() {
        let ini = include_str!("../../../assets/wayfire/wayfire.ini");
        let shipped = koon_core::keybinds::parse(ini);
        let plugins = koon_core::keybinds::PLUGIN_BINDINGS.map(|(_, _, text)| text);
        for text in shipped.iter().map(|k| k.action.as_str()).chain(plugins) {
            assert!(ACTIONS.iter().any(|(en, _)| *en == text), "{text}");
        }
    }
}
