[English](README.md) | [Türkçe](README.tr.md)

# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml/badge.svg)](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

A modular, lightweight Wayland desktop shell for Kōon OS, written in pure Rust.

[labwc](https://labwc.github.io/), a floating Wayland compositor, manages the windows. Everything you see around them is a separate Rust program built on the `wlr-layer-shell` and `ext-session-lock-v1` protocols with [iced](https://iced.rs), [iced_layershell](https://github.com/waycrate/exwlshelleventloop) and iced_sessionlock: the panel, dock, launcher, notification centre, lock screen and login screen. They all share the **Kōon Dark** theme.

Since v0.1.1 the shell has no external desktop helpers: `koon-notify` replaces mako, `koon-lock` replaces swaylock, and `koon-greeter` (for greetd) replaces SDDM/GDM.

```
┌──────────────────────────────────────────────────────────────────────┐
│ ◐  Firefox — Kōon OS        Wed 2 Dec  14:05     🔔2  🔊 45% 📶 Home ⏻ │ ← koon-panel
│                                              ╭──────────────────────╮ │
│                                              │ 👤 Egehan · Wednesday │ │ ← Quick Settings
│  ╭──────────────────────╮                    │ [Wi-Fi ›][Bluetooth ›]│ │   (click the
│  │ 🔍 Search apps…       │ ← koon-launcher    │ [Do Not ][Balanced   ]│ │    system area)
│  │ ▸ Firefox             │                    │ 🔊 ━━━━━━━━○──── 45%  │ │
│  │   Files               │                    │ 🎧 Output: FiiO K3  › │ │
│  ╰──────────────────────╯                    │ ♫ Song — Artist ⏮⏯⏭  │ │
│                                              │ 🔋 82%          🔒 ⏻  │ │
│                                              ╰──────────────────────╯ │
│                      ╭─────────────────────╮                          │
│                      │ 🔊 ━━━━━━━━━━──── 60 │ ← OSD (volume/brightness) │
│                      ╰─────────────────────╯                          │
│                  ╭─────────────────────────────────╮                  │
│                  │  📁  🌐  ⌨  📝  ▏ ⋮⋮⋮           │ ← koon-dock       │
│                  ╰──────────•──────────────────────╯                  │
└──────────────────────────────────────────────────────────────────────┘
```

## Unreleased (since v0.1.1)

- **System tray** in `koon-panel`. The panel is now the session's `org.kde.StatusNotifierWatcher` and tray host, so background apps that use StatusNotifierItem / AppIndicator (Steam, Discord, Tailscale, VPN clients…) show their icon to the left of the notification bell. Left click activates the app, middle click runs its secondary action, and right click opens the app's menu (DBusMenu) in a Kōon Dark glass popover. If another watcher already owns the name, the panel joins it as a host instead.
- **`koon-welcome`**, a first-login welcome window with three pages:
  - **Language & Keyboard:** pick the language (`TR`/`EN`) and keyboard layout (`tr`/`us`). They are saved to `~/.config/koon/labwc/environment`; the layout switches at once and the language applies at your next login.
  - **Shortcuts:** a guide to the keyboard shortcuts.
  - **System & Drivers:** one-click Secure Boot (MOK) key enrolment for the NVIDIA drivers (runs `ujust enroll-secure-boot-key` in a terminal), plus shortcuts to the software centre and Flathub.

  `start-koon-desktop` opens it at every login until you untick **Show at startup**, which creates `~/.config/koon/welcome-shown`. You can reopen it from the launcher (**Welcome to Kōon**).
- **Locked-down login screen.** `assets/greeter/labwc-greeter.xml` replaces all of labwc's default key and mouse bindings on the greeter, so nobody can open a terminal (`Super+Enter`), the root menu or the window switcher from the login screen. The greetd example now runs `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter`.

## What's new in v0.1.1

- **`koon-notify`**, a native notification centre. It serves `org.freedesktop.Notifications` over D-Bus, shows toast popups in the top-right corner (at most three at a time, each with an icon, actions and a timeout bar), and keeps a history drawer with **Clear All** and **Do Not Disturb**.
- **Quick Settings** in `koon-panel`: Wi-Fi (network picker included), Bluetooth (paired devices), Do Not Disturb, power profile, a volume slider with an output-device picker, a brightness slider, a media card for MPRIS2 players, battery status, and a power menu.
- **Mini OSD**: a volume and brightness indicator above the dock, shown for 1.5 s whenever a media key is pressed.
- **`koon-lock`**: an `ext-session-lock-v1` lock screen that checks your real password through PAM. It shows a Caps Lock warning, media controls, battery status and power buttons.
- **`koon-greeter`**: a greetd login screen in the same visual style. It has a user picker, a session picker (Kōon Desktop is the default) and a keyboard-layout indicator.
- **`koon-core`** gains MPRIS2, output-device, brightness, Wi-Fi, BlueZ, power-profile, PAM, account and session-discovery modules, plus shared widgets (tiles, sliders, clock header, avatar, media card).
- Documentation is now bilingual: `README.md` in English and `README.tr.md` in Turkish.

## Components

| Crate | Kind | Purpose |
|---|---|---|
| `koon-core` | library | Kōon Dark palette, widget styles and reusable widgets; symbolic icons and icon-theme lookup; `.desktop` and Wayland-session parsing; process launching; `shell.toml`; Unix-socket IPC; D-Bus (NetworkManager, UPower, logind, BlueZ, power-profiles-daemon, MPRIS2, notification centre, StatusNotifierItem tray); volume and output devices; backlight; runtime-loaded PAM; user accounts and avatars; `wlr-foreign-toplevel` window tracking; first-run setup (session language and keyboard, welcome flag) |
| `koon-panel` | binary | Top status bar with an exclusive zone. **Left:** logo (opens the launcher) and active window title. **Centre:** date and clock. **Right:** system tray icons (StatusNotifierItem; right click opens the app's menu), the notification bell (count, DND) and the system area (volume, network, battery). Clicking the system area opens **Quick Settings**; scrolling over it changes the volume. It also draws the volume and brightness **OSD** |
| `koon-dock` | binary | Centred, rounded, translucent dock on the bottom edge. Shows pinned apps plus running apps that aren't pinned, with running indicators. Clicking an app launches it, focuses it, minimises it, or cycles through its windows |
| `koon-launcher` | binary | Keyboard-driven launcher on the `Overlay` layer with fuzzy search over names, descriptions and keywords. Running it again closes it |
| `koon-notify` | binary | Notification daemon (`org.freedesktop.Notifications`) with toast popups, a history drawer and Do Not Disturb |
| `koon-lock` | binary | Session lock screen (`ext-session-lock-v1`) with PAM authentication, one surface per monitor |
| `koon-greeter` | binary | greetd login screen with user picker, session picker, layout indicator and power menu |
| `koon-welcome` | binary | First-login welcome window (a regular window, not a layer surface): language and keyboard layout, shortcut guide, Secure Boot key enrolment, software-centre shortcuts |

### System integration

| Feature | Source |
|---|---|
| Network status, Wi-Fi on/off, scanning, connecting | NetworkManager over the system bus (polkit authorises changes) |
| Bluetooth power, paired devices | BlueZ (`org.bluez`) over the system bus |
| Battery | UPower (`DisplayDevice`) |
| Power profile | power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, falling back to `net.hadess.PowerProfiles`) |
| Suspend, restart, shut down | systemd-logind (polkit) |
| Volume, mute, output devices | PipeWire `wpctl`, falling back to PulseAudio `pactl`. PipeWire has no standard D-Bus volume API, so this part doesn't use D-Bus |
| Brightness | Read from `/sys/class/backlight`, written through logind `Session.SetBrightness`, with `brightnessctl` as fallback. The slider is hidden on machines without a backlight |
| Media | MPRIS2 (`org.mpris.MediaPlayer2.*`) over the session bus |
| Notifications | `koon-notify` owns `org.freedesktop.Notifications`; the panel talks to it through `org.koon.NotificationCenter` |
| System tray | StatusNotifierItem: `koon-panel` owns `org.kde.StatusNotifierWatcher` on the session bus; menus come from `com.canonical.dbusmenu` |
| Language, keyboard layout | `koon-welcome` writes `LANG` / `XKB_DEFAULT_LAYOUT` to labwc's `environment` file and runs `labwc --reconfigure` |
| Screen lock | `koon-lock`: `ext-session-lock-v1` + PAM service `koon-lock` |
| Login | `koon-greeter` ↔ greetd over `$GREETD_SOCK` |
| Active window, running apps | `zwlr_foreign_toplevel_manager_v1` (supported by labwc) |
| Log out | `labwc --exit` |

## Requirements

### Build

- Rust **1.88+** (edition 2024), e.g. via `rustup`
- `pkg-config` and the **libxkbcommon** development files

**v0.1.1 adds no new build dependencies.** PAM is loaded at runtime from `libpam.so.0` (in `koon_core::pam`), the same way Wayland, xkbcommon and EGL/Vulkan are. You don't need `libpam0g-dev`, `pam-devel` or libclang, and every binary links only against `libc`. GTK and Qt aren't needed either.

| Distribution | Command |
|---|---|
| PikaOS / Debian / Ubuntu | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev` |
| Fedora / Kōon OS (Atomic) | `sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf libxkbcommon wayland` |

### Runtime

| Package | Used for | Needed? |
|---|---|---|
| `labwc` (≥ 0.8) | compositor; it also hosts the greeter | yes |
| PAM (`libpam0g` / `pam`) | `koon-lock` password check (present on every distribution) | yes |
| Mesa (Vulkan or GL) | GPU rendering. Without it, the software renderer (tiny-skia) is used | recommended |
| `wireplumber` (`wpctl`) or `pulseaudio-utils` (`pactl`) | volume and output devices | recommended |
| NetworkManager, UPower, systemd-logind | network, battery, power menu, brightness | recommended |
| `bluez`, `power-profiles-daemon` | Bluetooth and power-mode tiles (hidden or shown as unavailable without them) | optional |
| `greetd` | login screen (`koon-greeter`) | optional |
| `swayidle` | lock after 10 minutes idle and before suspend (runs `koon-lock`) | optional |
| `swaybg` | wallpaper | optional |
| `foot` (or set `TERMINAL`) | terminal shortcut and `Terminal=true` apps | optional |
| `grim`, `slurp` | screenshots | optional |
| `brightnessctl` | brightness fallback if logind refuses | optional |
| `ujust` (Universal Blue based images) | Secure Boot key enrolment in `koon-welcome` (the button is disabled without it) | optional |
| `bazaar`, `gnome-software` or `plasma-discover` | **Open software centre** in `koon-welcome` (otherwise only the Flathub link is shown) | optional |
| Papirus / Adwaita / Breeze icon theme | app icons (`hicolor` and `pixmaps` are used as fallbacks) | recommended |

`mako`, `swaylock` and SDDM are no longer needed.

## Building

```sh
git clone https://github.com/egehansimarikk/koon-shell.git
cd koon-shell
cargo build --release      # target/release/koon-{panel,dock,launcher,notify,lock,greeter,welcome}
cargo test --workspace
```

## Trying it out

### 1. Nested labwc window (recommended)

Inside an existing Wayland session (GNOME, KDE, Sway…), labwc opens as a **nested** window. The session script notices it is running from a source checkout:

```sh
cargo build            # or --release
./assets/session/start-koon-desktop
```

From a checkout, the script:

- puts `target/release` and `target/debug` first on `PATH`;
- generates a throwaway labwc config from `assets/labwc/` in `$XDG_RUNTIME_DIR/koon-dev/labwc`, so your `~/.config` is never touched;
- starts labwc, then runs and supervises `koon-panel`, `koon-dock` and `koon-notify` inside it (restarting them if they crash);
- opens `koon-welcome` unless `~/.config/koon/welcome-shown` exists. Its language and keyboard settings go to the throwaway config;
- logs to `$XDG_RUNTIME_DIR/koon-desktop.log`.

The host compositor may capture `Super` in a nested window. Use `Alt+Space` for the launcher in that case. To leave, choose **Log Out** in Quick Settings → power menu, or close the window.

### 2. Single components

Each component runs on any compositor with `wlr-layer-shell` (labwc, Sway, Hyprland, Wayfire, KDE Plasma):

```sh
RUST_LOG=debug cargo run -p koon-launcher
cargo run -p koon-panel -- --output DP-1   # pin the panel to one monitor
cargo run -p koon-dock
cargo run -p koon-notify                   # stop mako/dunst first
notify-send -u critical "Hello" "from koon-notify"
cargo run -p koon-greeter                  # demo mode without greetd; Esc quits
cargo run -p koon-welcome                  # welcome window (a normal window, any compositor)
```

> **Careful with `koon-lock`:** it really locks your session, and you unlock it with your real password. Try it inside a nested labwc first (`Super+L`).

> GNOME (Mutter) supports neither `wlr-layer-shell` nor `ext-session-lock-v1`. Use method 1 there.

### 3. As your real session

```sh
cargo build --release
sudo scripts/install.sh --prefix /usr
```

Log out and pick **Kōon Desktop** on your login screen. To uninstall: `sudo scripts/install.sh --prefix /usr --uninstall`.

### 4. Kōon login screen (greetd)

```sh
sudo apt install greetd            # Fedora: sudo dnf install greetd
sudo cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
sudo cp /usr/share/koon/labwc-greeter.xml /etc/greetd/labwc-greeter.xml
# set `user` in that file to your distribution's greeter account, then:
sudo systemctl disable sddm gdm 2>/dev/null; sudo systemctl enable greetd
```

greetd runs `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter`. That labwc config is locked down: none of labwc's default shortcuts (terminal, root menu, window switcher…) work on the login screen. After a successful login the greeter ends labwc and greetd starts the chosen session. The greeter has no user config of its own, so it reads `[greeter]` from `/etc/xdg/koon/shell.toml`.

## Install layout

With `--prefix /usr`, `scripts/install.sh` installs:

```
/usr/bin/{koon-panel,koon-dock,koon-launcher,koon-notify,koon-lock,koon-greeter,koon-welcome}
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-desktop.desktop
/usr/share/koon-shell/labwc/{rc.xml,autostart,environment,menu.xml,themerc}
/usr/share/koon-shell/shell.toml
/usr/share/koon-shell/greeter/greetd.toml
/usr/share/koon/labwc-greeter.xml          # greeter kiosk config; copy to /etc/greetd/
/usr/share/applications/koon-welcome.desktop
/usr/share/themes/Koon-Dark/labwc/themerc
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/{README.md,README.tr.md}
/etc/pam.d/koon-lock                       # --sysconfdir, default /etc
```

On first login, `start-koon-desktop` copies `/usr/share/koon-shell/labwc/` to `~/.config/koon/labwc/`, renaming `themerc` to `themerc-override`. Later logins use your copy. Delete that folder to return to the defaults.

## Configuration

### Shell: `~/.config/koon/shell.toml`

Every key is optional. The annotated example is [`assets/config/shell.toml`](assets/config/shell.toml).

```toml
terminal = "foot"
lock_command = "koon-lock"

[panel]
clock_format = "%H:%M"
date_format = "%a %e %b"        # localised via $LC_TIME / $LANG
status_interval_secs = 3

[dock]
pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop", "foot.desktop"]
icon_size = 44
exclusive = true

[launcher]
width = 640
height = 460
max_results = 50

[notify]
default_timeout_ms = 5000       # when the app doesn't choose
max_visible = 3                 # popups at once
history_limit = 100
do_not_disturb = false

[osd]
timeout_ms = 1500
step = 5                        # % per volume/brightness key press

[lock]
pam_service = "koon-lock"       # /etc/pam.d/koon-lock, falls back to "login"
wallpaper = ""                  # empty: $KOON_WALLPAPER, then a gradient
clock_format = "%H:%M"
date_format = "%A, %e %B"

[greeter]                       # read from /etc/xdg/koon/shell.toml
default_session = "koon-desktop"
wallpaper = ""
```

Environment variables: `KOON_ICON_THEME`, `KOON_WALLPAPER`, `TERMINAL`, `RUST_LOG`. You can put them in `~/.config/koon/labwc/environment`.

### Keyboard shortcuts (`rc.xml`)

| Shortcut | Action |
|---|---|
| `Super` (on release), `Alt+Space`, `Super+Space` | Toggle the launcher |
| `Super+A` | Toggle Quick Settings |
| `Super+N` | Toggle the notification drawer |
| `Super+L` | Lock the screen (`koon-lock`) |
| `Super+Enter` | Terminal |
| `Super+E` | Home folder |
| `Super+Q` | Close window |
| `Super+↑` / `Super+↓` | Maximise / minimise |
| `Super+←` / `Super+→` | Snap left / right |
| `Super+F` | Fullscreen |
| `Super+1…4`, `Super+Shift+1…4` | Go to workspace / move window there |
| `Alt+Tab` | Window switcher (labwc default) |
| `Alt+Shift+Space` | Window menu |
| Volume and brightness keys | `koon-panel --ctl …`: changes the level and shows the OSD |
| Mic mute key | `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle` |
| `Print` / `Shift+Print` | Full-screen / region screenshot → `~/Pictures/Screenshots` |
| `Super+Shift+R` | Reload the labwc config |

### Panel remote control

`koon-panel --ctl <command>` sends a command to the running panel. If no panel is running, volume and brightness commands are applied directly.

| Command | Effect |
|---|---|
| `volume-up`, `volume-down`, `volume-mute` | Change volume and show the OSD |
| `brightness-up`, `brightness-down` | Change brightness and show the OSD |
| `quick-settings` | Toggle Quick Settings |
| `notifications` | Toggle the `koon-notify` history drawer |

## Kōon OS integration

Pushing a `v*` tag runs [`release.yml`](.github/workflows/release.yml). It tests the code, builds all seven binaries, stages them with `scripts/install.sh`, and uploads `koon-shell-linux-x86_64.tar.gz` (plus a `.sha256`) to the GitHub Release. The archive contains `usr/` and `etc/pam.d/koon-lock` and can be unpacked directly onto `/`.

To release:

```sh
# Cargo.toml → [workspace.package] version = "0.1.1"
git tag v0.1.1
git push origin v0.1.1
```

In the Kōon OS image's `recipe.yml` (BlueBuild):

```yaml
modules:
  - type: dnf            # or your image's package module (rpm-ostree, …)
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
      # Pin a tag instead of "latest" for reproducible images:
      #   .../releases/download/v0.1.1/koon-shell-linux-x86_64.tar.gz
      - >-
        curl -fsSL -o /tmp/koon-shell.tar.gz
        https://github.com/egehansimarikk/koon-shell/releases/latest/download/koon-shell-linux-x86_64.tar.gz
        && tar -xzf /tmp/koon-shell.tar.gz -C /
        && rm /tmp/koon-shell.tar.gz
      # Kōon login screen (adjust `user` to the image's greeter account)
      - cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
      - cp /usr/share/koon/labwc-greeter.xml /etc/greetd/labwc-greeter.xml

  - type: systemd
    system:
      enabled:
        - greetd.service
```

After this, **Kōon Desktop** appears as a session (`/usr/share/wayland-sessions/koon-desktop.desktop`) and greetd shows the Kōon login screen. To set system-wide defaults (including `[greeter]`), add `/etc/xdg/koon/shell.toml` to the image. It is read before `/usr/share/koon-shell/shell.toml`.

> Release binaries are built on `ubuntu-24.04` (glibc 2.39). The target image needs at least that glibc version, which current Fedora-based images meet.

## Project structure

```
koon-shell/
├── Cargo.toml                    # workspace, shared dependencies, release profile
├── crates/
│   ├── koon-core/src/
│   │   ├── theme.rs              # Kōon Dark palette + iced styles
│   │   ├── widgets.rs            # tiles, sliders, clock header, avatar, media card, password field
│   │   ├── icons.rs              # symbolic SVGs, icon-theme lookup
│   │   ├── desktop.rs            # .desktop discovery/parsing/search
│   │   ├── sessions.rs           # /usr/share/wayland-sessions
│   │   ├── launch.rs             # process spawning
│   │   ├── config.rs             # shell.toml
│   │   ├── ipc.rs                # Unix-socket IPC
│   │   ├── audio.rs              # volume + output devices (wpctl / pactl)
│   │   ├── brightness.rs         # backlight (sysfs + logind)
│   │   ├── pam.rs                # runtime-loaded Linux-PAM
│   │   ├── users.rs              # accounts, avatars
│   │   ├── keyboard.rs           # Caps Lock, keyboard layout
│   │   ├── locale.rs             # localised dates
│   │   ├── toplevel.rs           # wlr-foreign-toplevel tracking
│   │   ├── setup.rs              # first-run setup: session environment, welcome flag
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

## Known limitations and roadmap

- The panel and dock open only on the **active monitor** (pin with `koon-panel --output <name>`). Multi-monitor support is planned.
- The lock screen and greeter draw the wallpaper under a dark scrim. There's no real blur yet.
- Notification and album art only load from local files. Images from `http(s)` URLs show a placeholder.
- The greeter shows the keyboard layout but can't switch it yet. Set the layout with `XKB_DEFAULT_LAYOUT` or `localectl`.
- The tray menu opens in the top-right corner, not under its icon, and submenus are shown inline (indented). XEmbed tray icons (old X11 apps) aren't supported.
- UI text is in English, and dates follow the system locale.
- `Cargo.toml` temporarily pins `winit-core`/`winit-common`. `CLAUDE.md` explains why and when the pin can go.

## License

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License v3.0** or (at your option) any later version (`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full text.

`koon-greeter` links `greetd_ipc` (GPL-3.0-only), so distributed `koon-greeter` binaries are covered by GPL-3.0.
