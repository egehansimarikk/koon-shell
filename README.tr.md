[English](README.md) | [Türkçe](README.tr.md)

# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml/badge.svg)](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

Kōon OS için saf Rust ile yazılmış, modüler ve hafif bir Wayland masaüstü kabuğu.

Pencereleri [labwc](https://labwc.github.io/) (yüzen/floating Wayland compositor) yönetir. Panel, dock, uygulama başlatıcı, bildirim merkezi, kilit ekranı ve giriş ekranı ise `wlr-layer-shell` ve `ext-session-lock-v1` protokolleriyle çalışan bağımsız Rust programlarıdır ([iced](https://iced.rs) + [iced_layershell](https://github.com/waycrate/exwlshelleventloop) / iced_sessionlock). Hepsi ortak **Kōon Dark** temasını kullanır.

v0.1.1 ile birlikte kabuk dış masaüstü yardımcılarına ihtiyaç duymaz: mako yerine `koon-notify`, swaylock yerine `koon-lock`, SDDM/GDM yerine `koon-greeter` (greetd için) gelir.

```
┌──────────────────────────────────────────────────────────────────────┐
│ ◐  Firefox — Kōon OS        Çar 2 Ara  14:05     🔔2  🔊 45% 📶 Ev  ⏻ │ ← koon-panel
│                                              ╭──────────────────────╮ │
│                                              │ 👤 Egehan · Çarşamba  │ │ ← Hızlı Ayarlar
│  ╭──────────────────────╮                    │ [Wi-Fi ›][Bluetooth ›]│ │   (sistem alanına
│  │ 🔍 Search apps…       │ ← koon-launcher    │ [Rahatsız][Dengeli   ]│ │    tıklayın)
│  │ ▸ Firefox             │                    │ 🔊 ━━━━━━━━○──── 45%  │ │
│  │   Files               │                    │ 🎧 Çıkış: FiiO K3   › │ │
│  ╰──────────────────────╯                    │ ♫ Şarkı — Sanatçı ⏮⏯⏭ │ │
│                                              │ 🔋 82%          🔒 ⏻  │ │
│                                              ╰──────────────────────╯ │
│                      ╭─────────────────────╮                          │
│                      │ 🔊 ━━━━━━━━━━──── 60 │ ← OSD (ses/parlaklık)     │
│                      ╰─────────────────────╯                          │
│                  ╭─────────────────────────────────╮                  │
│                  │  📁  🌐  ⌨  📝  ▏ ⋮⋮⋮           │ ← koon-dock       │
│                  ╰──────────•──────────────────────╯                  │
└──────────────────────────────────────────────────────────────────────┘
```

## Yayımlanmamış değişiklikler (v0.1.1'den sonra)

- **Sistem tepsisi** (`koon-panel`). Panel artık oturumun `org.kde.StatusNotifierWatcher` servisi ve tepsi sunucusudur (host). StatusNotifierItem / AppIndicator kullanan arka plan uygulamalarının (Steam, Discord, Tailscale, VPN istemcileri…) ikonları bildirim zilinin solunda görünür. Sol tık uygulamayı etkinleştirir, orta tık ikincil eylemini çalıştırır, sağ tık uygulamanın menüsünü (DBusMenu) Kōon Dark cam efektli bir açılır pencerede gösterir. Bu adı başka bir watcher zaten almışsa panel ona host olarak bağlanır.
- **`koon-welcome`**: İlk girişte açılan, üç sayfalı karşılama penceresi:
  - **Dil ve Klavye:** Dil (`TR`/`EN`) ve klavye düzeni (`tr`/`us`) seçilir. Seçim `~/.config/koon/labwc/environment` dosyasına kaydedilir; klavye düzeni hemen değişir, dil bir sonraki girişte uygulanır.
  - **Kısayollar:** Klavye kısayolları rehberi.
  - **Sistem ve Sürücüler:** NVIDIA sürücüleri için tek tıkla Secure Boot (MOK) anahtarı kaydı (terminalde `ujust enroll-secure-boot-key` çalıştırır), ayrıca yazılım merkezi ve Flathub kısayolları.

  **Başlangıçta göster** işareti kaldırılana kadar `start-koon-desktop` onu her girişte açar. İşaret kaldırılınca `~/.config/koon/welcome-shown` dosyası oluşturulur. Pencereyi başlatıcıdan (**Welcome to Kōon**) yeniden açabilirsiniz.
- **Kilitli giriş ekranı.** `assets/greeter/labwc-greeter.xml`, giriş ekranında labwc'nin bütün varsayılan klavye ve fare kısayollarını devre dışı bırakır. Böylece giriş ekranından terminal (`Super+Enter`), kök menü veya pencere değiştirici açılamaz. greetd örneği artık `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter` komutunu çalıştırır.

## v0.1.1'deki yenilikler

- **`koon-notify`**: Yerel bildirim merkezi. D-Bus üzerinde `org.freedesktop.Notifications` sunucusu olarak çalışır. Bildirimleri sağ üst köşede baloncuk olarak gösterir: aynı anda en fazla üç tane, her birinde ikon, aksiyon butonları ve zaman aşımı çubuğu bulunur. Geçmiş çekmecesinde **Tümünü Temizle** ve **Rahatsız Etme** seçenekleri yer alır.
- **Hızlı Ayarlar** (`koon-panel`): Wi-Fi (ağ seçici dahil), Bluetooth (eşleşmiş cihazlar), Rahatsız Etme, güç profili, ses kaydırıcısı ve çıkış cihazı seçici, parlaklık kaydırıcısı, MPRIS2 medya kartı, pil durumu ve güç menüsü.
- **Mini OSD**: Ses veya parlaklık tuşlarına basıldığında dock'un üzerinde 1,5 saniye görünen gösterge.
- **`koon-lock`**: `ext-session-lock-v1` kilit ekranı. Gerçek kullanıcı şifresini PAM üzerinden doğrular. Caps Lock uyarısı, medya kontrolleri, pil durumu ve güç butonları içerir.
- **`koon-greeter`**: Aynı görsel dille tasarlanmış greetd giriş ekranı. Kullanıcı seçici, oturum seçici (varsayılan Kōon Desktop) ve klavye düzeni göstergesi içerir.
- **`koon-core`**: MPRIS2, ses çıkış cihazı, parlaklık, Wi-Fi, BlueZ, güç profili, PAM, kullanıcı hesabı ve oturum keşfi modülleri ile ortak widget'lar (kutucuklar, kaydırıcılar, saat başlığı, avatar, medya kartı) eklendi.
- Belgeler artık iki dilli: İngilizce `README.md` ve Türkçe `README.tr.md`.

## Bileşenler

| Crate | Tür | Görev |
|---|---|---|
| `koon-core` | kütüphane | Kōon Dark paleti, widget stilleri ve yeniden kullanılabilir widget'lar; sembolik ikonlar ve ikon teması çözümleme; `.desktop` ve Wayland oturumu ayrıştırma; süreç başlatma; `shell.toml` yapılandırması; Unix soket IPC; D-Bus (NetworkManager, UPower, logind, BlueZ, power-profiles-daemon, MPRIS2, bildirim merkezi, StatusNotifierItem sistem tepsisi); ses seviyesi ve çıkış cihazları; ekran parlaklığı; çalışma zamanında yüklenen PAM; kullanıcı hesapları ve avatarlar; `wlr-foreign-toplevel` pencere takibi; ilk kurulum (oturum dili ve klavyesi, karşılama bayrağı) |
| `koon-panel` | program | Üst kenara sabit, alan ayıran (exclusive zone) ince durum çubuğu. **Solda** Kōon logosu (başlatıcıyı açar) ve aktif pencere başlığı, **ortada** tarih ve saat, **sağda** sistem tepsisi ikonları (StatusNotifierItem; sağ tık uygulamanın menüsünü açar), bildirim zili (sayı, Rahatsız Etme) ve sistem alanı (ses, ağ, pil) bulunur. Sistem alanına tıklayınca **Hızlı Ayarlar** açılır, üzerinde fare tekerleğini çevirince ses değişir. Ses ve parlaklık **OSD**'sini de panel çizer |
| `koon-dock` | program | Alt kenarda ortalanmış, yuvarlak köşeli, yarı saydam dock. Sabitlenmiş uygulamaları ve sabitlenmemiş çalışan uygulamaları gösterir; çalışan uygulamalar için gösterge vardır. Tıklama davranışı: çalışmıyorsa başlatır, çalışıyorsa öne getirir, odaktaysa simge durumuna küçültür, birden fazla penceresi varsa aralarında geçiş yapar |
| `koon-launcher` | program | `Overlay` katmanında, klavyeyi tamamen alan hızlı başlatıcı. Yazdıkça filtreler (ad, açıklama, anahtar kelime, bulanık eşleşme). Açıkken tekrar çağrılırsa kapanır |
| `koon-notify` | program | Bildirim sunucusu (`org.freedesktop.Notifications`): baloncuklar, geçmiş çekmecesi, Rahatsız Etme |
| `koon-lock` | program | Oturum kilidi (`ext-session-lock-v1`), PAM ile doğrulama, her monitörde ayrı yüzey |
| `koon-greeter` | program | greetd giriş ekranı: kullanıcı seçici, oturum seçici, klavye düzeni göstergesi, güç menüsü |
| `koon-welcome` | program | İlk girişte açılan karşılama penceresi (katman yüzeyi değil, normal pencere): dil ve klavye düzeni, kısayol rehberi, Secure Boot anahtarı kaydı, yazılım merkezi kısayolları |

### Sistem entegrasyonu

| Bilgi | Kaynak |
|---|---|
| Ağ durumu, Wi-Fi aç/kapat, tarama, bağlanma | NetworkManager, sistem D-Bus'ı (değişikliklere polkit izin verir) |
| Bluetooth gücü, eşleşmiş cihazlar | BlueZ (`org.bluez`), sistem D-Bus'ı |
| Pil | UPower, sistem D-Bus'ı (`DisplayDevice`) |
| Güç profili | power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, yoksa `net.hadess.PowerProfiles`) |
| Askıya alma / yeniden başlatma / kapatma | systemd-logind (yetkiyi polkit verir) |
| Ses seviyesi, sessize alma, çıkış cihazları | PipeWire `wpctl`, yoksa PulseAudio `pactl`. PipeWire'ın standart bir D-Bus ses API'si olmadığı için bu kısım D-Bus kullanmaz |
| Parlaklık | `/sys/class/backlight`'tan okunur, logind `Session.SetBrightness` ile yazılır (yedek: `brightnessctl`). Arka ışığı olmayan makinelerde kaydırıcı gizlenir |
| Medya | MPRIS2 (`org.mpris.MediaPlayer2.*`), oturum D-Bus'ı |
| Bildirimler | `org.freedesktop.Notifications` adını `koon-notify` alır. Panel onunla `org.koon.NotificationCenter` arayüzü üzerinden konuşur |
| Sistem tepsisi | StatusNotifierItem: oturum D-Bus'ında `org.kde.StatusNotifierWatcher` adını `koon-panel` alır; menüler `com.canonical.dbusmenu` üzerinden okunur |
| Dil, klavye düzeni | `koon-welcome`, labwc'nin `environment` dosyasına `LANG` / `XKB_DEFAULT_LAYOUT` yazar ve `labwc --reconfigure` çalıştırır |
| Kilitleme | `koon-lock`: `ext-session-lock-v1` + `koon-lock` PAM servisi |
| Giriş | `koon-greeter` ↔ greetd (`$GREETD_SOCK`) |
| Aktif pencere, çalışan uygulamalar | Wayland `zwlr_foreign_toplevel_manager_v1` (labwc destekler) |
| Oturumu kapatma | `labwc --exit` |

## Gereksinimler

### Derleme

- Rust **1.88+** (2024 edition). Kurulum: `rustup`
- `pkg-config` ve **libxkbcommon** geliştirme dosyaları

**v0.1.1 yeni bir derleme bağımlılığı getirmez.** PAM, Wayland, xkbcommon ve EGL/Vulkan gibi çalışma zamanında `libpam.so.0`'dan yüklenir (`koon_core::pam`). Bu yüzden `libpam0g-dev`, `pam-devel` veya libclang gerekmez ve tüm programlar yalnızca `libc`'ye bağlanır. GTK veya Qt de gerekmez.

| Dağıtım | Komut |
|---|---|
| PikaOS / Debian / Ubuntu | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev` |
| Fedora / Kōon OS (Atomic) | `sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf libxkbcommon wayland` |

### Çalışma zamanı

| Paket | Neden | Zorunlu mu? |
|---|---|---|
| `labwc` (≥ 0.8) | compositor; giriş ekranını da çalıştırır | evet |
| PAM (`libpam0g` / `pam`) | `koon-lock` şifre doğrulaması (her dağıtımda kurulu gelir) | evet |
| Mesa (Vulkan veya GL) | GPU ile çizim. Yoksa yazılım çiziciye (tiny-skia) düşer | önerilir |
| `wireplumber` (`wpctl`) veya `pulseaudio-utils` (`pactl`) | ses seviyesi ve çıkış cihazları | önerilir |
| NetworkManager, UPower, systemd-logind | ağ, pil, güç menüsü, parlaklık | önerilir |
| `bluez`, `power-profiles-daemon` | Bluetooth ve güç modu kutucukları (yoksa gizlenir ya da "Unavailable" görünür) | isteğe bağlı |
| `greetd` | giriş ekranı (`koon-greeter`) | isteğe bağlı |
| `swayidle` | 10 dakika boşta kalınca ve askıya almadan önce kilitleme (`koon-lock`'u çalıştırır) | isteğe bağlı |
| `swaybg` | duvar kâğıdı | isteğe bağlı |
| `foot` (veya `TERMINAL` değişkeni) | terminal kısayolu ve `Terminal=true` uygulamalar | isteğe bağlı |
| `grim`, `slurp` | ekran görüntüsü | isteğe bağlı |
| `brightnessctl` | logind izin vermezse parlaklık için yedek | isteğe bağlı |
| `ujust` (Universal Blue tabanlı imajlar) | `koon-welcome` içinde Secure Boot anahtarı kaydı (yoksa buton devre dışıdır) | isteğe bağlı |
| `bazaar`, `gnome-software` veya `plasma-discover` | `koon-welcome` içindeki **Open software centre** butonu (yoksa yalnızca Flathub bağlantısı görünür) | isteğe bağlı |
| Papirus / Adwaita / Breeze ikon teması | uygulama ikonları (`hicolor` ve `pixmaps` yedek olarak kullanılır) | önerilir |

`mako`, `swaylock` ve SDDM artık gerekli değildir.

## Derleme

```sh
git clone https://github.com/egehansimarikk/koon-shell.git
cd koon-shell
cargo build --release      # target/release/koon-{panel,dock,launcher,notify,lock,greeter,welcome}
cargo test --workspace
```

## Yerel test

### 1. labwc'yi mevcut oturumda pencere olarak açma (önerilen)

Zaten bir Wayland oturumundaysanız (GNOME, KDE, Sway…) labwc **iç içe (nested)** bir pencere olarak açılır. Oturum betiği kaynak klasöründen çalıştırıldığını kendisi algılar:

```sh
cargo build                                  # veya --release
./assets/session/start-koon-desktop
```

Kaynak klasöründen çalıştırıldığında betik şunları yapar:

- `target/release` ve `target/debug` içindeki programları `PATH`'in başına ekler.
- `assets/labwc/` dosyalarından geçici bir labwc yapılandırması üretir: `$XDG_RUNTIME_DIR/koon-dev/labwc`. Kendi `~/.config` klasörünüze dokunmaz.
- labwc'yi başlatır ve onun içinde `koon-panel`, `koon-dock` ve `koon-notify`'ı çalıştırır. Bu programlar çökerse yeniden başlatılır.
- `~/.config/koon/welcome-shown` yoksa `koon-welcome`'u açar. Dil ve klavye ayarları geçici yapılandırmaya yazılır.
- Günlükleri `$XDG_RUNTIME_DIR/koon-desktop.log` dosyasına yazar.

İç içe pencerede `Super` tuşunu host compositor yakalayabilir. Bu durumda `Alt+Space` kullanın. Çıkmak için Hızlı Ayarlar → güç menüsünden **Log Out** seçin ya da pencereyi kapatın.

### 2. Tek bir bileşeni çalıştırma

`wlr-layer-shell` destekleyen her compositor'de (labwc, Sway, Hyprland, Wayfire, KDE Plasma) bileşenleri tek tek çalıştırabilirsiniz:

```sh
RUST_LOG=debug cargo run -p koon-launcher
cargo run -p koon-panel -- --output DP-1     # paneli belirli bir monitöre sabitle
cargo run -p koon-dock
cargo run -p koon-notify                     # önce mako/dunst'ı kapatın
notify-send -u critical "Merhaba" "koon-notify'dan"
cargo run -p koon-greeter                    # greetd olmadan demo modu; Esc ile çıkılır
cargo run -p koon-welcome                    # karşılama penceresi (normal pencere, her compositor'de)
```

> **`koon-lock`'a dikkat:** Oturumunuzu gerçekten kilitler ve yalnızca gerçek şifrenizle açılır. İlk denemeyi iç içe labwc içinde yapın (`Super+L`).

> GNOME (Mutter) `wlr-layer-shell` ve `ext-session-lock-v1` desteklemez. GNOME altında 1. yöntemi kullanın.

### 3. Gerçek oturum olarak

```sh
cargo build --release
sudo scripts/install.sh --prefix /usr
```

Oturumu kapatın. Giriş ekranında oturum listesinden **Kōon Desktop**'u seçin. Kaldırmak için: `sudo scripts/install.sh --prefix /usr --uninstall`.

### 4. Kōon giriş ekranı (greetd)

```sh
sudo apt install greetd            # Fedora: sudo dnf install greetd
sudo cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
sudo cp /usr/share/koon/labwc-greeter.xml /etc/greetd/labwc-greeter.xml
# dosyadaki `user` değerini dağıtımınızın greeter hesabına göre ayarlayın, sonra:
sudo systemctl disable sddm gdm 2>/dev/null; sudo systemctl enable greetd
```

greetd, `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter` komutunu çalıştırır. Bu labwc yapılandırması kilitlidir: giriş ekranında labwc'nin varsayılan kısayollarının (terminal, kök menü, pencere değiştirici…) hiçbiri çalışmaz. Başarılı girişten sonra giriş ekranı labwc'yi kapatır ve greetd seçilen oturumu başlatır. Giriş ekranının kendine ait bir kullanıcı yapılandırması olmadığı için `[greeter]` ayarlarını `/etc/xdg/koon/shell.toml` dosyasından okur.

## Kurulum düzeni

`scripts/install.sh` dosyaları şu yerlere kurar (`--prefix /usr` ile):

```
/usr/bin/{koon-panel,koon-dock,koon-launcher,koon-notify,koon-lock,koon-greeter,koon-welcome}
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-desktop.desktop
/usr/share/koon-shell/labwc/{rc.xml,autostart,environment,menu.xml,themerc}
/usr/share/koon-shell/shell.toml
/usr/share/koon-shell/greeter/greetd.toml
/usr/share/koon/labwc-greeter.xml          # giriş ekranı kiosk yapılandırması; /etc/greetd/ altına kopyalayın
/usr/share/applications/koon-welcome.desktop
/usr/share/themes/Koon-Dark/labwc/themerc
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/{README.md,README.tr.md}
/etc/pam.d/koon-lock                       # --sysconfdir, varsayılan /etc
```

İlk girişte `start-koon-desktop`, `/usr/share/koon-shell/labwc/` içeriğini `~/.config/koon/labwc/` klasörüne kopyalar. `themerc` dosyası orada `themerc-override` adını alır. Sonraki girişlerde kullanıcının kopyası kullanılır. Varsayılanlara dönmek için bu klasörü silmeniz yeterlidir.

## Yapılandırma

### Kabuk: `~/.config/koon/shell.toml`

Tüm anahtarlar isteğe bağlıdır. Açıklamalı örnek dosya: [`assets/config/shell.toml`](assets/config/shell.toml).

```toml
terminal = "foot"
lock_command = "koon-lock"

[panel]
clock_format = "%H:%M"
date_format = "%a %e %b"        # $LC_TIME / $LANG diline göre yerelleştirilir
status_interval_secs = 3

[dock]
pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop", "foot.desktop"]
icon_size = 44
exclusive = true                # büyütülmüş pencereler dock'un üstüne taşmaz

[launcher]
width = 640
height = 460
max_results = 50

[notify]
default_timeout_ms = 5000       # uygulama süre belirtmezse
max_visible = 3                 # aynı anda gösterilen baloncuk
history_limit = 100
do_not_disturb = false

[osd]
timeout_ms = 1500
step = 5                        # ses/parlaklık tuşu başına %

[lock]
pam_service = "koon-lock"       # /etc/pam.d/koon-lock, yoksa "login"
wallpaper = ""                  # boşsa $KOON_WALLPAPER, o da yoksa gradyan
clock_format = "%H:%M"
date_format = "%A, %e %B"

[greeter]                       # /etc/xdg/koon/shell.toml'dan okunur
default_session = "koon-desktop"
wallpaper = ""
```

Ortam değişkenleri: `KOON_ICON_THEME` (ikon teması), `KOON_WALLPAPER` (duvar kâğıdı yolu), `TERMINAL`, `RUST_LOG`. Bu değişkenleri `~/.config/koon/labwc/environment` dosyasına yazabilirsiniz.

### Kısayollar (`rc.xml`)

| Kısayol | İşlev |
|---|---|
| `Super` (bırakınca), `Alt+Space`, `Super+Space` | Kōon başlatıcıyı aç/kapat |
| `Super+A` | Hızlı Ayarlar'ı aç/kapat |
| `Super+N` | Bildirim çekmecesini aç/kapat |
| `Super+L` | Ekranı kilitle (`koon-lock`) |
| `Super+Enter` | Terminal |
| `Super+E` | Ev klasörü |
| `Super+Q` | Pencereyi kapat |
| `Super+↑` / `Super+↓` | Büyüt / simge durumuna küçült |
| `Super+←` / `Super+→` | Pencereyi sola / sağa yasla |
| `Super+F` | Tam ekran |
| `Super+1…4`, `Super+Shift+1…4` | Çalışma alanına git / pencereyi oraya taşı |
| `Alt+Tab` | Pencere değiştirici (labwc varsayılanı) |
| `Alt+Shift+Space` | Pencere menüsü |
| Ses ve parlaklık tuşları | `koon-panel --ctl …`: seviyeyi değiştirir, OSD gösterir |
| Mikrofon tuşu | `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle` |
| `Print` / `Shift+Print` | Tam ekran / seçili alan görüntüsü → `~/Pictures/Screenshots` |
| `Super+Shift+R` | labwc yapılandırmasını yeniden yükle |

### Panel uzaktan kontrolü

`koon-panel --ctl <komut>` komutu çalışan panele iletir. Panel çalışmıyorsa ses ve parlaklık komutları doğrudan uygulanır.

| Komut | Etki |
|---|---|
| `volume-up`, `volume-down`, `volume-mute` | Sesi değiştir, OSD göster |
| `brightness-up`, `brightness-down` | Parlaklığı değiştir, OSD göster |
| `quick-settings` | Hızlı Ayarlar'ı aç/kapat |
| `notifications` | `koon-notify` geçmiş çekmecesini aç/kapat |

## Kōon OS entegrasyonu

`v*` biçiminde bir etiket gönderildiğinde [`release.yml`](.github/workflows/release.yml) workflow'u testleri çalıştırır, yedi programın release derlemesini alır, `scripts/install.sh` ile hazırlar ve `koon-shell-linux-x86_64.tar.gz` arşivini (yanında `.sha256` ile) GitHub Release'e yükler. Arşiv `usr/` ağacını ve `etc/pam.d/koon-lock` dosyasını içerir, yani doğrudan `/` dizinine açılabilir.

Yeni sürüm yayınlamak için:

```sh
# Cargo.toml → [workspace.package] version = "0.1.1"
git tag v0.1.1
git push origin v0.1.1
```

Kōon OS imajının `recipe.yml` dosyasında (BlueBuild) kullanım:

```yaml
modules:
  - type: dnf            # veya imajınızın paket modülü (rpm-ostree vb.)
    install:
      packages:
        - labwc
        - greetd
        - swaybg
        - swayidle
        - foot
        - wireplumber
        - NetworkManager
        - upower
        - bluez
        - power-profiles-daemon
        - papirus-icon-theme

  - type: script
    snippets:
      # Tekrarlanabilir imajlar için "latest" yerine sabit bir etiket kullanın:
      #   .../releases/download/v0.1.1/koon-shell-linux-x86_64.tar.gz
      - >-
        curl -fsSL -o /tmp/koon-shell.tar.gz
        https://github.com/egehansimarikk/koon-shell/releases/latest/download/koon-shell-linux-x86_64.tar.gz
        && tar -xzf /tmp/koon-shell.tar.gz -C /
        && rm /tmp/koon-shell.tar.gz
      # Kōon giriş ekranı (`user` değerini imajın greeter hesabına göre ayarlayın)
      - cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
      - cp /usr/share/koon/labwc-greeter.xml /etc/greetd/labwc-greeter.xml

  - type: systemd
    system:
      enabled:
        - greetd.service
```

Bu adımlardan sonra **Kōon Desktop** oturum olarak görünür (`/usr/share/wayland-sessions/koon-desktop.desktop`) ve greetd Kōon giriş ekranını açar. Sistem genelinde varsayılan kabuk ayarı (`[greeter]` dahil) vermek için `/etc/xdg/koon/shell.toml` dosyasını imaja ekleyebilirsiniz. Bu dosya `/usr/share/koon-shell/shell.toml`'dan önce okunur.

> Release programları `ubuntu-24.04` (glibc 2.39) üzerinde derlenir. Hedef imajın glibc sürümü en az bu kadar olmalıdır. Güncel Fedora tabanlı imajlar bu koşulu karşılar.

## Proje yapısı

```
koon-shell/
├── Cargo.toml                    # workspace, ortak bağımlılıklar, release profili
├── crates/
│   ├── koon-core/src/
│   │   ├── theme.rs              # Kōon Dark paleti + iced stilleri
│   │   ├── widgets.rs            # kutucuk, kaydırıcı, saat başlığı, avatar, medya kartı, şifre alanı
│   │   ├── icons.rs              # sembolik SVG'ler, ikon teması araması
│   │   ├── desktop.rs            # .desktop keşfi/ayrıştırma/arama
│   │   ├── sessions.rs           # /usr/share/wayland-sessions
│   │   ├── launch.rs             # süreç başlatma
│   │   ├── config.rs             # shell.toml
│   │   ├── ipc.rs                # Unix soket IPC
│   │   ├── audio.rs              # ses seviyesi + çıkış cihazları (wpctl / pactl)
│   │   ├── brightness.rs         # arka ışık (sysfs + logind)
│   │   ├── pam.rs                # çalışma zamanında yüklenen Linux-PAM
│   │   ├── users.rs              # hesaplar, avatarlar
│   │   ├── keyboard.rs           # Caps Lock, klavye düzeni
│   │   ├── locale.rs             # yerelleştirilmiş tarih
│   │   ├── toplevel.rs           # wlr-foreign-toplevel takibi
│   │   ├── setup.rs              # ilk kurulum: oturum ortamı, karşılama bayrağı
│   │   └── dbus/{network,battery,session,bluetooth,power_profiles,mpris,notify_center,tray}.rs
│   ├── koon-panel/src/{main,quick_settings,tray,osd,ctl}.rs
│   ├── koon-dock/src/main.rs
│   ├── koon-launcher/src/main.rs
│   ├── koon-notify/src/{main,server,notification}.rs
│   ├── koon-lock/src/main.rs
│   ├── koon-greeter/src/{main,greetd}.rs
│   └── koon-welcome/src/{main,strings}.rs
├── assets/
│   ├── session/{start-koon-desktop,koon-desktop.desktop,koon-welcome.desktop}
│   ├── labwc/{rc.xml,autostart,environment,menu.xml,themerc}
│   ├── greeter/{greetd.toml,labwc-greeter.xml}
│   ├── pam/koon-lock
│   ├── config/shell.toml
│   └── icons/koon-logo.svg
├── scripts/install.sh
└── .github/workflows/{ci.yml,release.yml}
```

## Bilinen sınırlamalar ve yol haritası

- Panel ve dock şimdilik yalnızca **etkin monitörde** açılır. Belirli bir monitör için `koon-panel --output <ad>` kullanılabilir. Çoklu monitör desteği planlanıyor.
- Kilit ve giriş ekranı duvar kâğıdını koyu bir katmanın altında gösterir. Gerçek bulanıklaştırma (blur) henüz yok.
- Bildirim ve albüm görselleri yalnızca yerel dosyalardan yüklenir. `http(s)` adresli görsellerin yerine yer tutucu gösterilir.
- Giriş ekranı klavye düzenini gösterir ama henüz değiştiremez. Düzeni `XKB_DEFAULT_LAYOUT` veya `localectl` ile ayarlayın.
- Tepsi menüsü ikonun altında değil, sağ üst köşede açılır; alt menüler iç içe (girintili) gösterilir. XEmbed tepsi ikonları (eski X11 uygulamaları) desteklenmez.
- Arayüz metinleri İngilizce. Tarih biçimi sistem diline göre yerelleştirilir.
- `Cargo.toml` dosyasında `winit-core`/`winit-common` için geçici bir sürüm sabitlemesi var. Nedeni ve kaldırılma koşulu `CLAUDE.md` dosyasında açıklanıyor.

## Lisans

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell özgür bir yazılımdır: **GNU General Public License v3.0** ya da (tercihinize bağlı olarak) daha sonraki bir sürümünün koşulları altında dağıtabilir ve/veya değiştirebilirsiniz (`GPL-3.0-or-later`). Tam metin için [LICENSE](LICENSE) dosyasına bakın.

`koon-greeter`, `greetd_ipc` (GPL-3.0-only) kütüphanesine bağlandığı için dağıtılan `koon-greeter` programları GPL-3.0 kapsamındadır.
