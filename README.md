# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml/badge.svg)](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

Kōon OS için saf Rust ile yazılmış, modüler ve hafif bir Wayland masaüstü kabuğu.

Pencereleri [labwc](https://labwc.github.io/) (yüzen/floating Wayland compositor) yönetir. Panel, dock ve uygulama başlatıcı ise `wlr-layer-shell` protokolüyle çalışan bağımsız Rust programlarıdır ([iced](https://iced.rs) + [iced_layershell](https://github.com/waycrate/exwlshelleventloop)). Hepsi ortak **Kōon Dark** temasını kullanır.

```
┌──────────────────────────────────────────────────────────────────────┐
│ ◐  Firefox — Kōon OS         Çar 2 Ara  14:05       🔊 45%  📶 Ev  ⏻ │  ← koon-panel
│                                                                      │
│                    ┌──────────────────────────────┐                  │
│                    │ 🔍 Search applications…      │                  │  ← koon-launcher
│                    │ ▸ Firefox                    │                  │    (Super / Alt+Space)
│                    │   Files                      │                  │
│                    └──────────────────────────────┘                  │
│                                                                      │
│                  ╭─────────────────────────────────╮                 │
│                  │  📁  🌐  ⌨  📝  ▏ ⋮⋮⋮           │                 │  ← koon-dock
│                  ╰──────────•───────────────────────╯                 │
└──────────────────────────────────────────────────────────────────────┘
```

## Bileşenler

| Crate | Tür | Görev |
|---|---|---|
| `koon-core` | kütüphane | Kōon Dark paleti ve widget stilleri, sembolik ikonlar ve ikon teması çözümleme, `.desktop` ayrıştırma ve arama, süreç başlatma, `shell.toml` yapılandırması, Unix soket IPC, D-Bus (NetworkManager, UPower, logind), ses seviyesi, `wlr-foreign-toplevel` pencere takibi |
| `koon-panel` | program | Üst kenara sabit, alan ayıran (exclusive zone) ince durum çubuğu. **Solda** Kōon logosu (başlatıcıyı açar) ve aktif pencere başlığı, **ortada** tarih ve saat, **sağda** ses (tıkla: sessize al, tekerlek: seviye), ağ/Wi-Fi, pil ve güç/oturum menüsü |
| `koon-dock` | program | Alt kenarda ortalanmış, yuvarlak köşeli, yarı saydam dock. Sabitlenmiş uygulamalar ve sabitlenmemiş çalışan uygulamalar; çalışan uygulamalar için gösterge. Tıklama davranışı: çalışmıyorsa başlatır, çalışıyorsa öne getirir, odaktaysa simge durumuna küçültür, birden fazla penceresi varsa aralarında geçiş yapar |
| `koon-launcher` | program | `Overlay` katmanında, klavyeyi tamamen alan hızlı başlatıcı. Yazdıkça filtreler (ad, açıklama, anahtar kelime, bulanık eşleşme); ↑/↓ veya Tab ile seçim, Enter ile çalıştırma, Esc ile kapatma. Açıkken tekrar çağrılırsa kapanır (tek kısayolla aç/kapa) |

### Sistem entegrasyonu

| Bilgi | Kaynak |
|---|---|
| Ağ / Wi-Fi | NetworkManager, sistem D-Bus'ı (`PrimaryConnection`, erişim noktası sinyal gücü) |
| Pil | UPower, sistem D-Bus'ı (`DisplayDevice`) |
| Askıya alma / yeniden başlatma / kapatma | systemd-logind, sistem D-Bus'ı (yetkiyi polkit verir) |
| Ses seviyesi | PipeWire `wpctl`, yoksa PulseAudio `pactl`. PipeWire'ın standart bir D-Bus ses API'si olmadığı için bu kısım D-Bus kullanmaz |
| Aktif pencere, çalışan uygulamalar | Wayland `zwlr_foreign_toplevel_manager_v1` (labwc destekler) |
| Kilitleme | `lock_command` (varsayılan `swaylock`) |
| Oturumu kapatma | `labwc --exit` |

## Gereksinimler

### Derleme

- Rust **1.88+** (2024 edition). Kurulum: `rustup`
- `pkg-config` ve **libxkbcommon** geliştirme dosyaları

Programlar derleme sırasında yalnızca `libc`'ye bağlanır. Wayland, xkbcommon ve EGL/Vulkan kütüphaneleri çalışırken `dlopen` ile yüklenir. GTK veya Qt gerekmez.

| Dağıtım | Komut |
|---|---|
| PikaOS / Debian / Ubuntu | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev` |
| Fedora / Kōon OS (Atomic) | `sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf libxkbcommon wayland` |

### Çalışma zamanı

| Paket | Neden | Zorunlu mu? |
|---|---|---|
| `labwc` (≥ 0.8) | compositor | evet |
| Mesa (Vulkan veya GL) | GPU ile çizim. Yoksa yazılım çiziciye (tiny-skia) düşer | önerilir |
| `wireplumber` (`wpctl`) veya `pulseaudio-utils` (`pactl`) | ses göstergesi | önerilir |
| NetworkManager, UPower, systemd-logind | ağ, pil, güç menüsü | önerilir |
| `swaybg`, `swaylock`, `swayidle`, `mako` | duvar kâğıdı, kilit, boşta kilitleme, bildirimler (`autostart`) | isteğe bağlı |
| `foot` (veya `TERMINAL` değişkeni) | terminal kısayolu ve `Terminal=true` uygulamalar | isteğe bağlı |
| `grim`, `slurp`, `brightnessctl` | ekran görüntüsü ve parlaklık tuşları | isteğe bağlı |
| Papirus / Adwaita / Breeze ikon teması | uygulama ikonları (`hicolor` ve `pixmaps` yedek olarak kullanılır) | önerilir |

## Derleme

```sh
git clone https://github.com/egehansimarikk/koon-shell.git
cd koon-shell
cargo build --release           # target/release/{koon-panel,koon-dock,koon-launcher}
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
- labwc'yi başlatır ve onun içinde `koon-panel` ile `koon-dock`'u çalıştırır. Bu iki program çökerse yeniden başlatılır.
- Günlükleri `$XDG_RUNTIME_DIR/koon-desktop.log` dosyasına yazar.

İç içe pencerede `Super` tuşunu host compositor yakalayabilir. Bu durumda `Alt+Space` kullanın. Pencereyi kapatmak için panelin güç menüsünden **Log Out** seçin ya da pencereyi kapatın.

### 2. Tek bir bileşeni çalıştırma

`wlr-layer-shell` destekleyen her compositor'de (labwc, Sway, Hyprland, Wayfire, KDE Plasma) bileşenleri tek tek çalıştırabilirsiniz:

```sh
RUST_LOG=debug cargo run -p koon-launcher
cargo run -p koon-panel -- --output DP-1     # paneli belirli bir monitöre sabitle
cargo run -p koon-dock
```

> GNOME (Mutter) `wlr-layer-shell` desteklemez. GNOME altında 1. yöntemi kullanın.

### 3. Gerçek oturum olarak

```sh
cargo build --release
sudo scripts/install.sh --prefix /usr
```

Oturumu kapatın. Giriş ekranında (SDDM, GDM, greetd…) oturum listesinden **Kōon Desktop**'u seçin. Kaldırmak için: `sudo scripts/install.sh --prefix /usr --uninstall`.

## Kurulum düzeni

`scripts/install.sh` dosyaları şu yerlere kurar (`--prefix /usr` ile):

```
/usr/bin/koon-panel
/usr/bin/koon-dock
/usr/bin/koon-launcher
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-desktop.desktop
/usr/share/koon-shell/labwc/{rc.xml,autostart,environment,menu.xml,themerc}
/usr/share/koon-shell/shell.toml
/usr/share/themes/Koon-Dark/labwc/themerc
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/README.md
```

İlk girişte `start-koon-desktop`, `/usr/share/koon-shell/labwc/` içeriğini `~/.config/koon/labwc/` klasörüne kopyalar. `themerc` dosyası orada `themerc-override` adını alır. Sonraki girişlerde kullanıcının kopyası kullanılır. Varsayılanlara dönmek için bu klasörü silmeniz yeterlidir.

## Yapılandırma

### Kabuk: `~/.config/koon/shell.toml`

Tüm anahtarlar isteğe bağlıdır. Açıklamalı örnek dosya: [`assets/config/shell.toml`](assets/config/shell.toml).

```toml
terminal = "foot"
lock_command = "swaylock -f -c 111217"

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
```

Ortam değişkenleri: `KOON_ICON_THEME` (ikon teması), `KOON_WALLPAPER` (duvar kâğıdı yolu), `TERMINAL`, `RUST_LOG`. Bu değişkenleri `~/.config/koon/labwc/environment` dosyasına yazabilirsiniz.

### Kısayollar (`rc.xml`)

| Kısayol | İşlev |
|---|---|
| `Super` (bırakınca), `Alt+Space`, `Super+Space` | Kōon başlatıcıyı aç/kapat |
| `Super+Enter` | Terminal |
| `Super+E` | Ev klasörü |
| `Super+L` | Ekranı kilitle |
| `Super+Q` | Pencereyi kapat |
| `Super+↑` / `Super+↓` | Büyüt / simge durumuna küçült |
| `Super+←` / `Super+→` | Pencereyi sola / sağa yasla |
| `Super+F` | Tam ekran |
| `Super+1…4`, `Super+Shift+1…4` | Çalışma alanına git / pencereyi oraya taşı |
| `Alt+Tab` | Pencere değiştirici (labwc varsayılanı) |
| `Alt+Shift+Space` | Pencere menüsü |
| Ses, mikrofon ve parlaklık tuşları | `wpctl` / `brightnessctl` |
| `Print` / `Shift+Print` | Tam ekran / seçili alan görüntüsü → `~/Pictures/Screenshots` |
| `Super+Shift+R` | labwc yapılandırmasını yeniden yükle |

## Kōon OS entegrasyonu

`v*` biçiminde bir etiket gönderildiğinde [`release.yml`](.github/workflows/release.yml) workflow'u testleri çalıştırır, release derlemesini alır ve `koon-shell-linux-x86_64.tar.gz` arşivini (yanında `.sha256` ile) GitHub Release'e yükler. Arşiv bir `usr/` ağacı içerir, yani doğrudan `/` dizinine açılabilir.

Yeni sürüm yayınlamak için:

```sh
# Cargo.toml → [workspace.package] version = "0.2.0"
git tag v0.2.0
git push origin v0.2.0
```

Kōon OS imajının `recipe.yml` dosyasında (BlueBuild) kullanım:

```yaml
modules:
  - type: dnf            # veya imajınızın paket modülü (rpm-ostree vb.)
    install:
      packages:
        - labwc
        - swaybg
        - swaylock
        - swayidle
        - mako
        - foot
        - wireplumber
        - NetworkManager
        - upower
        - papirus-icon-theme

  - type: script
    snippets:
      # Tekrarlanabilir imajlar için "latest" yerine sabit bir etiket kullanın:
      #   .../releases/download/v0.1.0/koon-shell-linux-x86_64.tar.gz
      - >-
        curl -fsSL -o /tmp/koon-shell.tar.gz
        https://github.com/egehansimarikk/koon-shell/releases/latest/download/koon-shell-linux-x86_64.tar.gz
        && tar -xzf /tmp/koon-shell.tar.gz -C /
        && rm /tmp/koon-shell.tar.gz
```

Bu adımlardan sonra giriş ekranında **Kōon Desktop** oturumu görünür (`/usr/share/wayland-sessions/koon-desktop.desktop`). Sistem genelinde varsayılan kabuk ayarı vermek için `/etc/xdg/koon/shell.toml` dosyasını imaja ekleyebilirsiniz. Bu dosya `/usr/share/koon-shell/shell.toml`'dan önce okunur.

> Release programları `ubuntu-24.04` (glibc 2.39) üzerinde derlenir. Hedef imajın glibc sürümü en az bu kadar olmalıdır. Güncel Fedora tabanlı imajlar bu koşulu karşılar.

## Proje yapısı

```
koon-shell/
├── Cargo.toml                    # workspace, ortak bağımlılıklar, release profili
├── crates/
│   ├── koon-core/src/
│   │   ├── theme.rs              # Kōon Dark paleti + iced stilleri
│   │   ├── icons.rs              # sembolik SVG'ler, ikon teması araması
│   │   ├── desktop.rs            # .desktop keşfi/ayrıştırma/arama
│   │   ├── launch.rs             # süreç başlatma
│   │   ├── config.rs             # shell.toml
│   │   ├── ipc.rs                # Unix soket IPC
│   │   ├── audio.rs              # wpctl / pactl
│   │   ├── toplevel.rs           # wlr-foreign-toplevel takibi
│   │   └── dbus/{network,battery,session}.rs
│   ├── koon-panel/src/main.rs
│   ├── koon-dock/src/main.rs
│   └── koon-launcher/src/main.rs
├── assets/
│   ├── session/{start-koon-desktop,koon-desktop.desktop}
│   ├── labwc/{rc.xml,autostart,environment,menu.xml,themerc}
│   ├── config/shell.toml
│   └── icons/koon-logo.svg
├── scripts/install.sh
└── .github/workflows/{ci.yml,release.yml}
```

## Bilinen sınırlamalar ve yol haritası

- Panel ve dock şimdilik yalnızca **etkin monitörde** açılır. Belirli bir monitör için `koon-panel --output <ad>` kullanılabilir. Çoklu monitör desteği (`iced_layershell` daemon modu) planlanıyor.
- Sistem tepsisi (StatusNotifierItem), bildirim merkezi, Wi-Fi ağ seçici ve ses kaydırıcısı açılır menüsü henüz yok.
- Arayüz metinleri İngilizce. Tarih biçimi sistem diline göre yerelleştirilir.
- `Cargo.toml` dosyasında `winit-core`/`winit-common` için geçici bir sürüm sabitlemesi var. Nedeni ve kaldırılma koşulu `CLAUDE.md` dosyasında açıklanıyor.

## Lisans

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell özgür bir yazılımdır: **GNU General Public License v3.0** ya da (tercihinize bağlı olarak) daha sonraki bir sürümünün koşulları altında dağıtabilir ve/veya değiştirebilirsiniz (`GPL-3.0-or-later`). Tam metin için [LICENSE](LICENSE) dosyasına bakın.
