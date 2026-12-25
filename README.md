[English](README.md) | [Türkçe](README.tr.md)

# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml/badge.svg)](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

A modular, lightweight Wayland desktop shell for Kōon OS, written in pure Rust.

[Wayfire](https://wayfire.org/), a fully animated floating Wayland compositor, manages the windows (zoom open/close, squeezimize, Kawase blur, expo, cube and a 3D window switcher). Everything you see around them is a separate Rust program built on the `wlr-layer-shell` and `ext-session-lock-v1` protocols with [iced](https://iced.rs), [iced_layershell](https://github.com/waycrate/exwlshelleventloop) and iced_sessionlock: the panel, dock, launcher, notification centre, lock screen and login screen. They all share the **Kōon Dark** theme.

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

## What's new in v0.1.12

A new look for the whole shell, and a session that recovers when one of its parts fails. If you already use Kōon Shell, see [Updating an existing installation](#updating-an-existing-installation).

- **Kōon's own administrator prompt.** `koon-polkit-agent` is now a polkit authentication agent with a Kōon dialog: what will run, which program asked and who authorises it, a password field with show/hide, Enter/Esc, clear errors, one-time codes and fingerprint hints. `polkit-kde` and `procps` are no longer needed; remove `polkit-kde` from the image so only one agent is installed. The `polkit =` line of an existing `wayfire.ini` keeps working. To keep another agent, set `KOON_POLKIT_AGENT=/path/to/agent` in `~/.config/koon/wayfire/environment`.
- Avatars from AccountsService (files without an extension) are shown again.
- New home directories get their `~/Desktop`, `~/Downloads`… folders at login (`xdg-user-dirs-update`).
- **New look.** Neutral dark surfaces, one accent, thin hairlines, shorter animations and the Inter font (Cantarell or Noto Sans when Inter isn't installed; the choice is logged). Text on the accent is always readable, and an accent too dark to see is lightened.
- **More appearance settings** in `shell.toml`: `accent` also takes any `#rrggbb`, `blur = false` turns only the compositor blur off (surfaces then turn nearly opaque), `font` picks the UI font. The default `glass_opacity` is now 0.78, and `auto` without a wallpaper colour is `#8ab4f8` instead of `#38bdf8`. Your own values keep working.
- The wallpaper accent is followed through file-change events; every component used to check the file every 2 seconds.
- **Redrawn dock.** 42 px icons in a 54 px bar with an 8 px gap below it (it reserves 62 px, so maximized windows end above it), a dot for running apps and an accent bar for the focused one, a calmer hover wave and a single short launch hop. Middle click opens a new window. The dock no longer redraws when a window merely changes its title, which was its CPU use on an otherwise idle desktop, and clicks beside the card reach the window behind it. `icon_size` defaults to 42 (was 44).
- **Redrawn top bar and Quick Settings.** Network, volume and battery share one capsule that opens Quick Settings; the Wi-Fi icon shows the signal strength and the battery icon its charge, while names and numbers are in Quick Settings. The power button moved there too. Every target in the bar is 28 px high, buttons in Quick Settings are 36 px. The volume / brightness OSD is smaller, fades and glides to the new level.
- **The panel no longer polls.** Clock, volume, network and battery are followed as events (`timerfd`, `pactl subscribe`, NetworkManager and UPower signals). It used to redraw every second and start `wpctl` every 3 seconds. `status_interval_secs` only matters without `pactl`.
- **Less blur in Wayfire.** `wayfire.ini` blurs only behind the panel, dock and launcher, and no window animation is longer than 240 ms. An existing `~/.config/koon/wayfire/wayfire.ini` keeps its values; to follow, set `blur_by_default = app_id is "koon-panel" | app_id is "koon-dock" | app_id is "koon-launcher"` under `[blur]`.
- **One glass for panel, dock and launcher.** All three share a lightly accent-tinted surface that is lit from above, with a bright top edge and, on the dock and launcher, a soft shadow. The launcher has a larger search field with a soft accent glow, results grouped under headings (Frequent, All apps, Actions), icon tiles, and a footer with the keys.
- **Launcher and notifications redrawn.** The launcher is 600×480 by default (was 720×540; `[launcher]` still sets it) and sits 28 % from the top. A result is only selected by the mouse once the pointer moves. Notification popups are 340 px wide and as tall as their text, 12 px below the panel; the timeout bar is gone, so a waiting popup no longer redraws ten times a second. The drawer is as tall as its content.
- **One password form.** Lock screen, login screen and the authentication dialog share the same 420 px card, password field and status line (error, Caps Lock, questions from PAM). The clock is 64 px. The lock screen follows clock, battery, network and media players as events instead of polling every second.
- **Kōon Settings:** a switch for the blur, a field for your own accent colour, 36 px controls, and switches that react to a click anywhere in their row. Appearance, panel and dock changes reach the running shell at once; changes made in quick succession no longer overwrite each other. Accent, glass and animations come first on the Appearance page, and wallpaper previews no longer move the page while they load.
- **Welcome window** in the same text sizes, spacing and controls as Kōon Settings. Workspace dots in the panel have a 28×28 px click target each and light up under the pointer.
- **A wrong password no longer blocks the login screen.** greetd keeps a failed login until it is cancelled, so every further attempt answered "a session is already being configured". `koon-greeter` now cancels it after each error, and when it reconnects.
- **What guards the session is restarted after a crash.** The lock screen runs in a child process that `koon-lock` replaces if it dies while the session is locked; before, the screen stayed locked with nothing to unlock it. The login screen, `koon-polkit-agent` and `swayidle` are started again too (`start-koon-desktop --supervise PROGRAM`), and no component is given up after five crashes any more. A program from an old session is not restarted in the next one, and your Wayfire files still start a normal session after an image rollback.
- **A burst of D-Bus signals no longer freezes the panel.** One busy or frozen app (a tray icon that changes hundreds of times, a media player that stops answering) could block every D-Bus call of the panel for good: network, battery, Bluetooth, tray. Signals are now read independently of the queries they cause, and a service that does not answer within 10 seconds counts as failed (5 minutes where you may have to enter a password first).
- **Panel and dock come back after a monitor is unplugged.** They used to stay away until the next login when the monitor they were on was switched off or disconnected, even once it returned. Now they reappear within a few seconds on a monitor that is left.
- **Locking no longer fails silently.** If the screen cannot be locked, a critical notification says so, whether you used `Super+L`, Quick Settings, the launcher or idle locking. `koon-lock --wait-locked` also locks right after an unlock, which used to time out. The lock screen shows what PAM waits for (a finger on the reader, say), and after 5 seconds `Esc` gives up a check that hangs so you can enter the password again; the password check runs in a process of its own that is ended then, so it does not count as a failed login (`pam_faillock`). After too many wrong passwords it says that the account is locked. On Fedora with fingerprint login, `pam_service = "password-auth"` under `[lock]` skips the reader.

### Updating an existing installation

An update never touches your own copies of these files. Until you change them everything keeps working, but the polkit agent, `swayidle` and the login screen are not restarted after a crash.

1. `~/.config/koon/wayfire/wayfire.ini`, under `[autostart]`: replace the `polkit =` line (keep your own if you start another agent).

   ```ini
   polkit = exec ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
   ```

2. `~/.config/koon/wayfire/autostart`: replace the line `swayidle -w \` with the one below; the lines after it stay the same.

   ```sh
   ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} swayidle -w \
   ```

3. `/etc/greetd/wayfire-greeter.ini`: copy the new file over it.

   ```sh
   sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
   ```

Then log out and back in; the login screen uses its new file the next time greetd starts it. The new files are in `/usr/share/koon-shell/wayfire/`. Both lines also work after rolling back to an older version.

## What's new in v0.1.11

Kōon now ships `koon-portals.conf`. Browser screen sharing and screenshots use wlr. GTK handles Flatpak file dialogs and settings by default.

On Fedora/Kōon OS and Debian/Ubuntu, install the required session packages `xdg-desktop-portal`, `xdg-desktop-portal-wlr` and `xdg-desktop-portal-gtk`, then log out and back in. If a backend appears missing, startup continues and logs a warning to `$XDG_RUNTIME_DIR/koon-desktop.log` (or `$KOON_LOG`).

## What's new in v0.1.10

Include `polkit-kde` in the Kōon OS Fedora image. On Debian, Ubuntu or PikaOS, install `polkit-kde-agent-1`. At login, `koon-polkit-agent` checks for a running agent with `pgrep` (procps), then looks for KDE, LXQt, GNOME and MATE in that order. It checks `PATH` and distribution-specific directories for each agent. Look for `[koon-polkit]` in `$XDG_RUNTIME_DIR/koon-desktop.log` (or `$KOON_LOG`) for the selected executable or a warning.

**Existing installations** — In `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/wayfire.ini`, replace only the old `polkit = for a in ...` line under `[autostart]` with the line below. Keep any custom agent command instead if you already manage one. Log out and back in.

```ini
polkit = exec "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
```

## What's new in v0.1.9

Install **`swayidle` with logind support** for automatic locking. After ten minutes idle, before suspend and on `loginctl lock-session`, `swayidle -w` runs `koon-lock --wait-locked`. It returns success only after compositor confirmation. Failure or a four-second timeout is logged and returns a nonzero status. Logind can still suspend when its delay expires. Manual `koon-lock` stays in the foreground until unlock.

**Upgrade from v0.1.8** — In `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/autostart`, replace only the block from `# Idle handling` through its closing `fi` with the block from `# Idle locking` through `fi` in `/usr/share/koon-shell/wayfire/autostart` (adjust the install prefix if needed). Keep your other entries and any custom timeout. Log out and back in.

## What's new in v0.1.8

- **Complete Kōon Settings:** eleven pages in English and Turkish (`--page network|display|sound|power|input|appearance|panel|dock|startup|shortcuts|about`). New: sound, power, night light, touchpad, dark / light app style, startup apps, connection details and forgetting a Wi-Fi network.
- **TuneD power profiles:** the three profiles also work on old laptops without `/sys/firmware/acpi/platform_profile` (`throughput-performance`, `balanced`, `powersave`).
- **PipeWire buffer for old hardware:** 1024 (balanced) and 2048 samples next to 256, 512 and automatic. Applied at once and kept after a restart.
- **Performance / old hardware mode:** one switch on the Appearance page turns blur and window animations off and cuts fades to 1 ms. Switching it off restores your own values.
- **Monitor settings in `wayfire.ini`:** resolution and scale are saved in `[output:NAME]`, without `kanshi`. [Remove the `kanshi` line](#monitor-layout) from an existing `autostart`.
- **Less memory:** the Appearance page no longer keeps the memory of decoded full-size wallpapers.
- **Fixed:** the session did not start under a Turkish locale (`tr_TR`).

## What's new in v0.1.7: Wayfire

- **Wayfire replaces labwc.** The session starts `wayfire -c ~/.config/koon/wayfire/wayfire.ini`, and every labwc file is gone (`rc.xml`, `menu.xml`, `themerc`, the labwc greeter config). The new `assets/wayfire/wayfire.ini` loads only plugins that ship with the `wayfire` package. It sets zoom open/close and squeezimize minimize animations (200 ms, 300 ms at startup), Kawase blur behind windows and the Kōon panel, dock, popovers and launcher (2 iterations, offset 4), 250 ms workspace (`vswitch`) and `expo` transitions, and title bars in the Kōon palette. When the optional `pixdecor` and `winshadows` plugins are installed, the first login switches to them for rounded corners and window shadows.
- **Shortcuts are Wayfire bindings:** tap `Super` for the launcher, `Super+Tab` shows every workspace (`expo`), `Super+W` shows every window (`scale`), `Alt+Tab` opens the 3D switcher, and `Super+Ctrl+←/→` switches workspaces. The **Shortcuts** page of Kōon Settings lists and rebinds the `[command]` bindings and the plugin activators of `wayfire.ini`. Wayfire watches the file, so changes apply at once without a reload command. Pointer settings and the keyboard layout go to `[input]` the same way.
- **Session:** the desktop entry is now `koon-shell.desktop` (session id `koon-shell`). Log Out sends SIGTERM to Wayfire (`$KOON_WAYFIRE_PID`). The greeter runs in a kiosk Wayfire (`wayfire-greeter.ini`: only `autostart`, no bindings). Your old `~/.config/koon/labwc/environment` (language, wallpaper) is carried over on the first Wayfire login.
- **Animations:** the launcher card and Quick Settings slide in over 130 ms (ease-out) at full opacity, so there is no ghosting. They close instantly and release keyboard and pointer focus at once. The launcher's selection highlight glides between rows. The dock keeps its hover magnification and launch bounce.
- **Light mode:** under software rendering (llvmpipe/softpipe, `LIBGL_ALWAYS_SOFTWARE`, no GPU render node) or with the `power-saver` profile, the shell runs its animations on the fast reduced-motion clock and skips the dock's wave and bounce. The panel also switches Wayfire's blur and window animations off, and restores your values afterwards.
- **Known gap:** Wayfire 0.11 has no `ext-workspace-v1`, so the workspace pills stay hidden.

## What's new in v0.1.6

- **Launcher daemon:** `koon-launcher --daemon` (started by the autostart) stays resident and hidden with the `.desktop` entries and icons cached, so `Super` only shows the card. It re-reads the application directories only when they change; `SIGUSR1` toggles it too.
- **Kitty and Nautilus defaults:** `Super+Enter` opens `kitty` and `Super+E` opens `nautilus`. A Kōon-coloured `kitty.conf` (JetBrains Mono Nerd Font, 92 % opacity, accent cursor and selection) is copied to `~/.config/kitty/` on first login when you have none.
- **Koon-Dark window theme:** `#0b0e17` title bar and a `#38bdf8` active window border.
- **Screenshots, clipboard and night light:** `Print` selects a region and opens it in `satty` (`grim` + `slurp`) when koon-apps is not installed; `Super+V` falls back to a `cliphist` picker (fuzzel / wofi / bemenu); the autostart runs `cliphist store` and `wlsunset`.
- **Hybrid graphics:** the session renders on the boot GPU (integrated `i915` / `amdgpu`) unless `WLR_DRM_DEVICES` is set.
- **Panel:** unchanged status readings no longer trigger a redraw.

## What's new in v0.1.5

- **Idle power-off:** after 15 minutes idle `swayidle` switches the outputs off with `wlopm` (any input wakes them); the screen locks after 10.
- **Low-battery alert:** a critical notification once when the battery drops below 15 % (re-armed when charging or above 20 %).
- **Shortcuts page** in Kōon Settings: the `rc.xml` keybinds as a readable table, in-place rebinding with validity and conflict checks, then `labwc --reconfigure`.
- **Output sample rate** (`48 kHz`, `192 kHz`…) in the Quick Settings **Output** row.

## What's new in v0.1.4

- **[koon-apps](#koon-apps-integration) integration:** panel badges for performance, audio, updates and instant replay, and a wallpaper accent across the shell (new default `accent = "auto"`).
- **New shortcuts:** `Print` is a region screenshot and `Shift+Print` full screen, `Super+V` opens clipboard history, `Super+Shift+R` saves the replay; reloading labwc moved to `Super+Ctrl+R`.
- **[Monitor layout](#monitor-layout) persists:** the Display page saves it as `kanshi` profiles.

## What's new in v0.1.3

- **New `koon-settings` app (Kōon Settings).** A Kōon Dark glass window with a sidebar of seven pages, opened from the **gear** in the Quick Settings header, from the launcher or dock (`koon-settings.desktop`), or with `koon-settings --page <appearance|panel|dock|display|shortcuts|network|about>`. A second start brings the open window to the front.
  - **Appearance:** wallpaper thumbnails from `/usr/share/backgrounds`, `/usr/share/wallpapers` and `~/.local/share/wallpapers`, a file chooser (`zenity` / `kdialog`) or a typed path. The wallpaper changes at once (`swaybg`) and is saved as `KOON_WALLPAPER`. Also accent colour presets (Kōon Sky `#38bdf8`, Indigo, Emerald, Rose, Amber), glass opacity (50–95 %) and the animation mode (Smooth, Fast, Reduced motion).
  - **Panel & Notifications:** 24/12-hour clock, seconds, date, top-bar module switches (workspaces, tray, battery percentage, network, volume), Do Not Disturb, popup duration (3–10 s) and popup corner (top right / bottom right).
  - **Dock:** icon size (36–64 px), wave magnification, intelli-hide, and the pinned apps (move up / down, remove).
  - **Shortcuts:** the `<keybind>` entries of labwc's `rc.xml` as a readable table (`Super + Shift + 1` → action); **Edit** rebinds a key in place (comments and everything else stay verbatim) and runs `labwc --reconfigure`.
  - **Display & Input:** resolution, refresh rate and scale per monitor through `wlr-randr` (for the running session), keyboard layout (TR / US), natural scrolling and pointer speed (labwc `rc.xml`).
  - **Network & Bluetooth:** Wi-Fi on/off, current connection, network list with password prompt; Bluetooth on/off, paired devices (connect / disconnect / forget) and a 30 s device search with pairing.
  - **About:** Kōon OS and `koon-shell` version, hardware summary (OS, kernel, CPU, GPU, memory), the Secure Boot MOK card (password `koonos`, one click runs `ujust enroll-secure-boot-key` in a terminal) and GitHub / Ko-fi / Kreosus links.
- **Live config reload.** Settings are written to `~/.config/koon/shell.toml` key by key (your comments stay), then the signal `org.koon.Shell.ReloadConfig` is broadcast on the session bus. The running panel, dock and notification centre apply the change at once, with no new login. To apply a hand edit, run `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig` or `koon-panel --ctl reload-config`.
- **Do Not Disturb works end to end.**
  - `koon-notify` now always owns its own bus name **`org.koon.Notify`** (`/org/koon/Notify`). It has `GetDoNotDisturb`, `SetDoNotDisturb`, `ToggleDoNotDisturb` and the signal `DoNotDisturbChanged`.
  - If another daemon (plasmashell, mako…) holds `org.freedesktop.Notifications`, koon-notify no longer quits: Do Not Disturb and the drawer keep working, and it takes over notifications as soon as the other daemon leaves.
  - The panel follows the service live (name-owner changes plus signals), so the Quick Settings tile shows On / Off instead of *Unavailable*. This also holds when koon-notify starts later or restarts.
  - With Do Not Disturb on, the bar shows a struck-through bell on a soft accent glow. New notifications go only to the drawer; critical ones still pop up.
  - The state is remembered across logins in `~/.local/state/koon-shell/dnd-state.json`.
  - The session script starts koon-notify before the panel.
- **Fluid 60–144 FPS animations everywhere.** A new shared engine (`koon_core::anim`) moves values with **damped spring physics** (stiffness/damping, solved in closed form over the real frame delta) and a soft `cubic-bezier(0.22, 1, 0.36, 1)` curve, with opening, closing and resizing landing in about 280–360 ms. Motion is identical on 60 Hz and 144 Hz displays (and survives dropped frames), retargeting mid-flight keeps the momentum, and nothing assumes a fixed 16 ms step. The frame subscription only runs while a value is still moving and stops on its own afterwards, so an idle shell uses **0 % CPU/GPU** for animation.
  - **Panel:** new workspace pills (`ext-workspace-v1`); a single accent pill glides from slot to slot (spring on its x offset and width) when you switch workspaces. The right-hand capsules fade in a fill, a brighter edge and a soft glow on hover over 240 ms.
  - **Dock:** a magnification wave follows the pointer: the icon under it grows to 1.24× and lifts 6 px, its neighbours to 1.12× and 1.04×, and everything springs back to 1.0× when the pointer leaves; icons hop with an accent flash when an app is launched, and the running indicator stretches smoothly from dots into a wide accent pill for the focused app.
  - **Launcher:** the backdrop dims while the card scales (0.94 → 1.0), rises 14 px and fades in on one ~300 ms spring; it closes with a quicker spring, and the selection highlight follows the arrow keys on a stiff, buttery spring.
  - **Notifications:** toasts slide in from the right edge while fading in and slide out when dismissed or expired, on ~320 ms springs, and the cards below close the gap smoothly.
  - **Lock screen & greeter:** the login card springs in (~310 ms), the password field's focus ring fades in, and a wrong password shakes the card briefly.
- **Redesigned lock screen (`koon-lock`).**
  - The wallpaper (or the Kōon gradient) sits under a soft dark veil, with a faint sky `#38bdf8` / indigo `#6366f1` light that slowly breathes behind the centre (redrawn 10 times a second, not every frame, so a locked screen stays cheap).
  - A large, light, slightly tracked clock (80 px) with the date in soft grey at the top; glass capsules with a bright edge for battery, keyboard layout and network in the top-right corner.
  - The ringed avatar (your picture, or your initial on a sky-to-indigo badge), your name and the password field sit on a centred `rgba(15, 20, 34, 0.78)` glass card with a 1 px bright edge and a deep soft shadow. The field has a show/hide eye button, the submit arrow turns into a spinner while PAM checks, the Caps Lock warning sits right below, and a wrong password still shakes the card.
  - A small glass power bar at the bottom: **Suspend**, **Restart** and **Power Off**. The first click turns the button red and asks "Click again to …"; only a second click within 4 s acts (`Esc` cancels).
  - The greeter shares the new password field (eye button, spinner) and the ambient light.
- **Bluetooth discovery and pairing in Quick Settings.**
  - Opening the Bluetooth view starts a BlueZ scan (`StartDiscovery`) when the adapter is on; it stops after 30 s, on Back and when Quick Settings closes (`StopDiscovery`). The header has a **Scan** button that spins while scanning and starts a new round.
  - **My Devices:** paired devices; click to connect or disconnect, the battery level (`org.bluez.Battery1`) shows next to connected ones, and the ⋮ button offers **Forget** (`RemoveDevice`).
  - **Available Devices:** newly discovered devices with a real name (anonymous beacons that only have an address are hidden), strongest signal first. One click shows *Pairing…* / *Connecting…* while it runs `Pair()`, sets `Trusted = true` and calls `Connect()`; the device then moves up to My Devices. Errors appear as a short line under the list.
  - Device icons follow BlueZ's `Icon` hint: headset, headphones, mouse, keyboard, gamepad, phone.
  - Devices that need a PIN or passkey confirmation can't be paired from the panel yet (there is no pairing agent); use `bluetoothctl` for those.
- **Redesigned `koon-launcher`.**
  - Raycast-style glass layout: a large search field with an accent focus ring, a mode badge and a clear button; result cards with icon, bold name, a dim description and a category / `Enter` badge; a status bar with keyboard hints.
  - Category tabs (**All, Frequent, Internet, Development, Multimedia, System**); `Tab` / `Shift+Tab` cycle them.
  - Fuzzy search over `Name`, `GenericName`, `Keywords` and `Comment`, ranked by **frecency** (launch count × recency, stored in `~/.local/state/koon-shell/launcher-history.json`). With an empty search, the apps you open most come first.
  - **Calculator:** type `128 * 4`, `(1920 - 40) / 2` or `15% of 240` for a live result card; `Enter` copies it with `wl-copy`.
  - **Command runner:** `> htop`, `> btop`, `> ujust update` run a command directly or in the terminal (which stays open until you press Enter).
  - **System actions:** Lock Screen (`koon-lock`), Log Out, Suspend, Restart and Shut Down straight from the results.
  - Clicking the dimmed backdrop or pressing `Esc` closes it with an animation; `↑`/`↓`, `Ctrl+N`/`Ctrl+P` and `PageUp`/`PageDown` move the selection.
- **Refined Kōon Dark glass.** Every component now shares a `#0b0e17` base, `rgba(15, 20, 34, 0.82)` glass, 1 px `rgba(148, 163, 184, 0.16)` hairlines and the sky `#38bdf8` / indigo `#6366f1` accents (the labwc `themerc` and the logo follow).
- **Panel:** the tray, bell, volume, network, battery and power modules sit in one rounded group of padded capsules. Scrolling over the volume capsule changes the volume; the battery capsule shows the percentage and a charging icon.
- **Dock:** a clearly visible glass edge and a 1 px divider between pinned apps and other open windows.
  - **Glass depth:** a 1 px inner light line along the top edge, as if lit from above, and a layered soft shadow (tight contact shadow plus a wide ambient one).
  - **Running indicators:** background apps show a dim 6×3 px bar; the focused app a rounded 14×3 px accent light line with a soft glow.
  - **"All apps" capsule:** the 9-dot launcher button sits in its own rounded glass capsule that lights up in the accent colour on hover.
  - **Name bubble:** hovering an icon shows the app's name in a dark glass bubble above it; it fades in and rises on a spring and glides sideways to the next icon as the pointer moves along the dock.
  - **Right-click menu:** *New Window*, *Pin to Dock* / *Unpin from Dock* and *Close* (closes the app's windows). Pins are saved to `~/.config/koon-shell/dock-pins.json`; once that file exists it replaces `[dock].pinned`.
  - **Intelli-hide** (`[dock] intelli_hide = true`): the dock slides off the screen while the focused window is maximised or fullscreen and slides back when the pointer touches the bottom 2 px of the screen below the dock. Wayland does not tell clients where windows are, so "maximised or fullscreen" stands for "covers the dock".
- **`koon-welcome`:** the Secure Boot step now states the real MOK enrolment password of the Kōon OS image, **`koonos`**, instead of asking you to choose one.
- `.github/FUNDING.yml` (Ko-fi and Kreosus).

## What's new in v0.1.2

- **System tray** in `koon-panel`. The panel is now the session's `org.kde.StatusNotifierWatcher` and tray host, so background apps that use StatusNotifierItem / AppIndicator (Steam, Discord, Tailscale, VPN clients…) show their icon to the left of the notification bell. Left click activates the app, middle click runs its secondary action, and right click opens the app's menu (DBusMenu) in a Kōon Dark glass popover. If another watcher already owns the name, the panel joins it as a host instead.
- **`koon-welcome`**, a first-login welcome window with three pages:
  - **Language & Keyboard:** pick the language (`TR`/`EN`) and keyboard layout (`tr`/`us`). They are saved to `~/.config/koon/labwc/environment`; the layout switches at once and the language applies at your next login.
  - **Shortcuts:** a guide to the keyboard shortcuts.
  - **System & Drivers:** one-click Secure Boot (MOK) key enrolment for the NVIDIA drivers (runs `ujust enroll-secure-boot-key` in a terminal; the MOK password of the Kōon OS image is **`koonos`**), plus shortcuts to the software centre and Flathub.

  `start-koon-desktop` opens it at every login until you untick **Show at startup**, which creates `~/.config/koon/welcome-shown`. You can reopen it from the launcher (**Welcome to Kōon**).
- **Locked-down login screen.** `assets/greeter/labwc-greeter.xml` replaces all of labwc's default key and mouse bindings on the greeter, so nobody can open a terminal (`Super+Enter`), the root menu or the window switcher from the login screen. The greetd example now runs `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter`.

## What's new in v0.1.1

- **`koon-notify`**, a native notification centre. It serves `org.freedesktop.Notifications` over D-Bus, shows toast popups in the top-right corner (at most three at a time, each with an icon, actions and a timeout bar), and keeps a history drawer with **Clear All** and **Do Not Disturb**.
- **Quick Settings** in `koon-panel`: Wi-Fi (network picker included), Bluetooth (paired devices), Do Not Disturb, power profile, a volume slider with an output-device picker, a brightness slider, a media card for MPRIS2 players, battery status, and a power menu. It springs open out of the panel's top-right corner and closes with the reverse animation; tiles cross-fade between on and off, glow on hover and dip when pressed, the output list and power menu unfold, and the sliders glide (mouse wheel works on them too). Tray menus and the notification drawer open and close the same way.
- **Mini OSD**: a volume and brightness indicator above the dock, shown for 1.5 s whenever a media key is pressed.
- **`koon-lock`**: an `ext-session-lock-v1` lock screen that checks your real password through PAM. It shows a Caps Lock warning, media controls, battery status and power buttons.
- **`koon-greeter`**: a greetd login screen in the same visual style. It has a user picker, a session picker (Kōon Desktop is the default) and a keyboard-layout indicator.
- **`koon-core`** gains MPRIS2, output-device, brightness, Wi-Fi, BlueZ, power-profile, PAM, account and session-discovery modules, plus shared widgets (tiles, sliders, clock header, avatar, media card).
- Documentation is now bilingual: `README.md` in English and `README.tr.md` in Turkish.

## Components

| Crate | Kind | Purpose |
|---|---|---|
| `koon-core` | library | Kōon Dark palette (runtime accent, glass opacity, motion mode), widget styles and reusable widgets; symbolic icons and icon-theme lookup; `.desktop` and Wayland-session parsing; process launching; `shell.toml` (loading and comment-preserving edits); Unix-socket IPC; D-Bus (NetworkManager, UPower, logind, BlueZ, power-profiles-daemon, MPRIS2, notification centre, StatusNotifierItem tray, live config reload); volume and output devices; backlight; monitors (`wlr-randr`); system information; runtime-loaded PAM; user accounts and avatars; `wlr-foreign-toplevel` window tracking; session setup (language, keyboard, wallpaper, pointer, welcome flag); Wayfire (`wayfire.ini` editing, shortcuts, log out) and light mode |
| `koon-panel` | binary | Top status bar with an exclusive zone. **Left:** logo (opens the launcher), animated workspace pills and active window title. **Centre:** date and clock. **Right:** system tray icons (StatusNotifierItem; right click opens the app's menu), the notification bell (count, DND) and one capsule with network, volume (scroll to change it) and battery, which opens **Quick Settings**. It also draws the volume and brightness **OSD** |
| `koon-dock` | binary | Centred, rounded glass dock on the bottom edge. Shows pinned apps, a divider, then running apps that aren't pinned, with animated running indicators. Icons magnify in a wave that follows the pointer, show a floating name bubble and hop on launch; middle click opens a new window and right click offers New Window, Pin / Unpin and Close. Optional intelli-hide. Clicking an app launches it, focuses it, minimises it, or cycles through its windows |
| `koon-launcher` | binary | Full-screen overlay launcher with category tabs, fuzzy + frecency search, a calculator (`Enter` copies), a `>` command runner and system actions (lock, log out, suspend, restart, shut down). Running it again closes it. `koon-launcher --daemon` (started by the autostart) keeps it resident and hidden with the `.desktop` entries and icons cached, so `Super` only shows the card; it re-reads the application directories only when they change. `SIGUSR1` toggles it too |
| `koon-notify` | binary | Notification daemon (`org.freedesktop.Notifications`) with sliding toast popups (top-right or bottom-right), a history drawer and Do Not Disturb, controlled over `org.koon.Notify` |
| `koon-lock` | binary | Session lock screen (`ext-session-lock-v1`) with PAM authentication, one surface per monitor: clock, glass login card, status capsules, media card and a power bar that asks for a second click |
| `koon-greeter` | binary | greetd login screen with user picker, session picker, layout indicator and power menu |
| `koon-polkit-agent` | binary (daemon) | polkit authentication agent: the administrator password dialog |
| `koon-welcome` | binary | First-login welcome window (a regular window, not a layer surface): language and keyboard layout, shortcut guide, Secure Boot key enrolment, software-centre shortcuts |
| `koon-settings` | binary | Kōon Settings (a regular window): network & Bluetooth, display & night light, sound, power, mouse & keyboard, appearance, panel & notifications, dock, startup, shortcuts, about. English and Turkish; changes apply live |

### System integration

| Feature | Source |
|---|---|
| Network status, Wi-Fi on/off, scanning, connecting | NetworkManager over the system bus (polkit authorises changes) |
| Bluetooth power, discovery, pairing, paired devices, device battery | BlueZ (`org.bluez`) over the system bus |
| Battery | UPower (`DisplayDevice`) |
| Power profile | power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, falling back to `net.hadess.PowerProfiles`), else TuneD (`com.redhat.tuned`, then `tuned-adm`) |
| Suspend, restart, shut down | systemd-logind (polkit) |
| Volume, mute, output devices | PipeWire `wpctl`, falling back to PulseAudio `pactl`. PipeWire has no standard D-Bus volume API, so this part doesn't use D-Bus. The panel follows changes with `pactl subscribe` |
| Sound buffer | `pw-metadata` sets PipeWire's quantum now; `~/.config/pipewire/pipewire.conf.d/99-koon-quantum.conf` keeps it |
| Night light | `wlsunset`, started from `nightlight` in `[autostart]` of `wayfire.ini` |
| Startup apps | a marked section at the end of `~/.config/koon/wayfire/autostart`; your own lines stay |
| App style (dark / light) | `gsettings` (`org.gnome.desktop.interface`) |
| Brightness | Read from `/sys/class/backlight`, written through logind `Session.SetBrightness`, with `brightnessctl` as fallback. The slider is hidden on machines without a backlight |
| Media | MPRIS2 (`org.mpris.MediaPlayer2.*`) over the session bus |
| Notifications | `koon-notify` owns `org.koon.Notify` (always) and `org.freedesktop.Notifications` (or waits in the queue for it). The panel and koon-settings use `org.koon.Notify` for Do Not Disturb, the count and the drawer |
| Live config reload | `org.koon.Shell.ReloadConfig` signal on the session bus (sent by `koon-settings`), followed by the panel, dock, launcher and notification centre |
| Wallpaper | `koon-settings` writes `KOON_WALLPAPER` to the session's `environment` file and restarts `swaybg` |
| Monitors | `wlr-randr` (wlr-output-management) applies changes; `[output:NAME]` in `wayfire.ini` keeps them |
| Pointer and touchpad speed, natural scrolling, tap-to-click | `koon-settings` edits `[input]` of `wayfire.ini` (Wayfire applies it at once) |
| System tray | StatusNotifierItem: `koon-panel` owns `org.kde.StatusNotifierWatcher` on the session bus; menus come from `com.canonical.dbusmenu` |
| Language, keyboard layout | `koon-welcome` (language and layout) and `koon-settings` (layout) write `LANG` / `XKB_DEFAULT_LAYOUT` to the session's `environment` file and the layout to `[input] xkb_layout` of `wayfire.ini` (live) |
| Screen lock | `koon-lock`: `ext-session-lock-v1` + PAM service `koon-lock` |
| Login | `koon-greeter` ↔ greetd over `$GREETD_SOCK` |
| Active window, running apps | `zwlr_foreign_toplevel_manager_v1` (Wayfire's `foreign-toplevel` plugin) |
| Workspace pills | `ext_workspace_manager_v1`; hidden when the compositor lacks it (Wayfire 0.11 does) |
| Launcher history | `~/.local/state/koon-shell/launcher-history.json` (`$XDG_STATE_HOME`) |
| Log out | SIGTERM to Wayfire (`$KOON_WAYFIRE_PID`) |
| Light mode | software rendering or the `power-saver` profile: faster shell animations, no dock wave, Wayfire blur and window animations off |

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
| `wayfire` (≥ 0.9) | compositor; it also hosts the greeter | yes |
| `xdg-desktop-portal`, `xdg-desktop-portal-wlr`, `xdg-desktop-portal-gtk` | Desktop portals, screen sharing, screenshots and file dialogs | required |
| `pixdecor`, `wayfire-plugin-winshadows` | rounded window corners and shadows (used when installed) | optional |
| PAM (`libpam0g` / `pam`) | `koon-lock` password check (present on every distribution) | yes |
| Mesa (Vulkan or GL) | GPU rendering. Without it, the software renderer (tiny-skia) is used | recommended |
| `wireplumber` (`wpctl`) and `pulseaudio-utils` (`pactl`) | volume and output devices; `pactl` reports changes, without it the panel reads the volume every 3 s | recommended |
| NetworkManager, UPower, systemd-logind | network, battery, power menu, brightness | recommended |
| `bluez` | Bluetooth (hidden or shown as unavailable without it) | optional |
| `tuned` or `power-profiles-daemon` | power profiles; `tuned` also covers machines without `platform_profile` | optional |
| `pipewire` tools (`pw-metadata`) | sound buffer size in `koon-settings` | optional |
| `gsettings` (glib) and the GNOME desktop schemas | dark / light app style in `koon-settings` | optional |
| `greetd` | login screen (`koon-greeter`) | optional |
| `swayidle` | Idle, pre-suspend and logind locking via `koon-lock --wait-locked` | required for automatic locking |
| `polkit` | administrator prompts (`koon-polkit-agent`) | recommended |
| `xdg-user-dirs` | standard folders in a new home directory | recommended |
| `swaybg` | wallpaper | optional |
| Inter, JetBrains Mono | the shell's fonts (Debian `fonts-inter`, `fonts-jetbrains-mono`; Fedora `rsms-inter-fonts`, `jetbrains-mono-fonts`); without them Cantarell, Noto Sans or DejaVu is used |
| `kitty` (or set `TERMINAL`) | terminal shortcut (`Super+Enter`), `Terminal=true` apps and the bundled Kōon colour config (`assets/kitty/kitty.conf`, copied to `~/.config/kitty/` on first login when missing; JetBrains Mono Nerd Font) | optional |
| `nautilus` | file manager shortcut (`Super+E`; falls back to `xdg-open ~`) | optional |
| `grim`, `slurp`, `satty` | `Print`: select a region, then annotate it in satty (without satty the region is saved to `~/Pictures/Screenshots`) | optional |
| `cliphist`, `wl-clipboard`, and `fuzzel`, `wofi` or `bemenu` | clipboard history on `Super+V` when koon-clip is not installed (autostart runs `wl-paste --watch cliphist store`) | optional |
| `wlsunset` | night light, set up in `koon-settings` (default location via `KOON_LATITUDE` / `KOON_LONGITUDE`, default 37.7 / 29.1) | optional |
| [koon-apps](https://github.com/egehansimarikk/koon-apps) | screenshots, clipboard history, replay, panel badges, wallpaper accent ([details](#koon-apps-integration)) | optional |
| `wl-clipboard` (`wl-copy`) | copying calculator results in the launcher | optional |
| `brightnessctl` | brightness fallback if logind refuses | optional |
| `ujust` (Universal Blue based images) | Secure Boot key enrolment in `koon-welcome` and `koon-settings` (the button is disabled without it) | optional |
| `wlr-randr` | monitor resolution, refresh rate and scale in `koon-settings` | optional |
| `zenity` or `kdialog` | **Choose file…** for the wallpaper in `koon-settings` (a path can always be typed) | optional |
| `pciutils` (`lspci`) | graphics card names on the About page (falls back to the vendor) | optional |
| `bazaar`, `gnome-software` or `plasma-discover` | **Open software centre** in `koon-welcome` (otherwise only the Flathub link is shown) | optional |
| Papirus / Adwaita / Breeze icon theme | app icons: the GTK icon theme (`gtk-icon-theme-name`) and the themes it inherits are searched first, `hicolor` and `pixmaps` are fallbacks | recommended |

`mako`, `swaylock` and SDDM are no longer needed.

## Building

```sh
git clone https://github.com/egehansimarikk/koon-shell.git
cd koon-shell
cargo build --release      # target/release/koon-{panel,dock,launcher,notify,lock,greeter,welcome}
cargo test --workspace
```

## Trying it out

### 1. Nested Wayfire window (recommended)

Inside an existing Wayland session (GNOME, KDE, Sway…), Wayfire opens as a **nested** window. The session script notices it is running from a source checkout:

```sh
cargo build            # or --release
./assets/session/start-koon-desktop
```

From a checkout, the script:

- puts `target/release` and `target/debug` first on `PATH`;
- generates a throwaway Wayfire config from `assets/wayfire/` in `$XDG_RUNTIME_DIR/koon-dev/wayfire`, so your `~/.config` is never touched;
- starts Wayfire, whose `[autostart]` runs and supervises `koon-panel`, `koon-dock` and `koon-notify` inside it (restarting them if they crash);
- opens `koon-welcome` unless `~/.config/koon/welcome-shown` exists. Its language and keyboard settings go to the throwaway config;
- logs to `$XDG_RUNTIME_DIR/koon-desktop.log`.

The host compositor may capture `Super` in a nested window. Use `Alt+Space` for the launcher in that case. To leave, choose **Log Out** in Quick Settings → power menu, or close the window.

### 2. Single components

Each component runs on any compositor with `wlr-layer-shell` (Wayfire, Sway, Hyprland, labwc, KDE Plasma):

```sh
RUST_LOG=debug cargo run -p koon-launcher
cargo run -p koon-panel -- --output DP-1   # pin the panel to one monitor
cargo run -p koon-dock
cargo run -p koon-notify                   # stop mako/dunst first
notify-send -u critical "Hello" "from koon-notify"
cargo run -p koon-greeter                  # demo mode without greetd; Esc quits
cargo run -p koon-polkit-agent -- --demo   # sample administrator prompt; the password is `koon`
cargo run -p koon-welcome                  # welcome window (a normal window, any compositor)
cargo run -p koon-settings -- --page dock  # settings (a normal window, any compositor)
```

> **Careful with `koon-lock`:** it really locks your session, and you unlock it with your real password. Try it inside a nested Wayfire first (`Super+L`).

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
sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
# set `user` in that file to your distribution's greeter account, then:
sudo systemctl disable sddm gdm 2>/dev/null; sudo systemctl enable greetd
```

greetd runs `wayfire -c /etc/greetd/wayfire-greeter.ini` (with `KOON_WAYFIRE_PID` set), whose `[autostart]` starts `koon-greeter`. That config loads only the `autostart` plugin, so no shortcut (terminal, window switcher, expo…) works on the login screen. After a successful login the greeter ends Wayfire and greetd starts the chosen session. The greeter has no user config of its own, so it reads `[greeter]` from `/etc/xdg/koon/shell.toml`.

## Install layout

With `--prefix /usr`, `scripts/install.sh` installs:

```
/usr/bin/{koon-panel,koon-dock,koon-launcher,koon-notify,koon-lock,koon-greeter,koon-polkit-agent,koon-welcome,koon-settings}
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-shell.desktop
/usr/share/xdg-desktop-portal/koon-portals.conf
/usr/share/koon-shell/wayfire/{wayfire.ini,autostart,environment}
/usr/share/koon-shell/shell.toml
/usr/share/koon-shell/greeter/greetd.toml
/usr/share/koon/wayfire-greeter.ini        # greeter kiosk config; copy to /etc/greetd/
/usr/share/applications/{koon-welcome,koon-settings}.desktop
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/{README.md,README.tr.md}
/etc/pam.d/koon-lock                       # --sysconfdir, default /etc
```

On first login, `start-koon-desktop` copies `/usr/share/koon-shell/wayfire/` to `~/.config/koon/wayfire/` (switching to `pixdecor` / `winshadows` when they are installed, and keeping the old labwc `environment`). Later logins use your copy. Delete that folder to return to the defaults.

## koon-apps integration

The shell works with the [koon-apps](https://github.com/egehansimarikk/koon-apps) suite. Everything here is optional: without the apps nothing is shown and no errors are logged.

| Service | What the shell shows | Click opens |
|---|---|---|
| `org.koon.Perf` | power profile and GPU mode badge in the bar (warning colour while a restart is pending) and a *Graphics* row in Quick Settings | `koon-perf` |
| `org.koon.Audio` | volume and mute follow it, `EQ` tag while the equalizer is on; Quick Settings has *Advanced audio settings* | `koon-audio` |
| `org.koon.Hub` | sky-blue badge with the number of pending updates | `koon-hub` |
| `org.koon.Capture` | red dot while the instant replay buffer records | `koon-capture` |
| `org.koon.Wall` | wallpaper accent across the shell with `accent = "auto"` (also read from `~/.config/koon/theme.json`) | |

`koon-perf`, `koon-audio` and `koon-hub` serve D-Bus only while their window is open, so their badges appear then (the last update count stays after `koon-hub` closes). The GPU mode is switched in `koon-perf`; the shell only displays it.

Wayfire does not run XDG autostart, so the session's `autostart` starts `koon-clip --daemon` and `koon-wall --restore` when they are installed. A wallpaper saved by `koon-wall` replaces the one chosen in Kōon Settings at login; window decorations keep the sky accent and the lock screen keeps `KOON_WALLPAPER`.

**Upgrading:** `~/.config/koon/wayfire/wayfire.ini` and `autostart` are copied only on first login. Merge the new lines from `/usr/share/koon-shell/wayfire/` into your copies. An existing `accent = "sky"` stays sky; set `accent = "auto"` to follow the wallpaper.

## Monitor layout

**Apply** on the Display page changes the monitor at once with `wlr-randr`, then saves `mode` and `scale` to its `[output:NAME]` section in `~/.config/koon/wayfire/wayfire.ini`. Wayfire reads that section at login and when the monitor is plugged in, so no extra daemon is needed. Other options there (`position`, `transform`, `vrr`) stay as you wrote them.

**Upgrading from `kanshi`:** remove the `kanshi` line from your `~/.config/koon/wayfire/autostart`, otherwise an old profile can override the saved mode at login. Then press **Apply** once.

## Configuration

### Shell: `~/.config/koon/shell.toml`

Every key is optional. The annotated example is [`assets/config/shell.toml`](assets/config/shell.toml). **Kōon Settings** edits this file for you and the shell applies changes live; after a hand edit run `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig`.

```toml
terminal = "kitty"
lock_command = "koon-lock"

[appearance]
accent = "auto"                 # auto (wallpaper), sky, indigo, emerald, rose, amber, "#rrggbb"
glass_opacity = 0.78            # 0.50 – 0.95
blur = true                     # compositor blur; off = nearly opaque surfaces
font = ""                       # UI font; empty = Inter
motion = "smooth"               # smooth, fast, reduced
performance_mode = false        # old hardware: no blur, no window animations

[panel]
clock_format = "%H:%M"
date_format = "%a %e %b"        # localised via $LC_TIME / $LANG
show_date = true
show_workspaces = true          # top-bar modules
show_tray = true
show_battery_percent = true
show_network = true
show_volume = true
status_interval_secs = 3        # volume refresh, only used without pactl

[dock]
# "a|b": pin the first installed alternative (one browser, whichever exists)
pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop|org.mozilla.firefox.desktop|chromium.desktop", "kitty.desktop"]
icon_size = 42
exclusive = true
intelli_hide = false            # hide while a maximised/fullscreen window is focused
magnification = true            # the pointer wave

[launcher]
width = 600
height = 480
max_results = 50

[notify]
default_timeout_ms = 5000       # when the app doesn't choose
max_visible = 3                 # popups at once
history_limit = 100
do_not_disturb = false          # first start only; then ~/.local/state/koon-shell/dnd-state.json
position = "top-right"          # or "bottom-right"

[osd]
timeout_ms = 1500
step = 5                        # % per volume/brightness key press

[lock]
pam_service = "koon-lock"       # /etc/pam.d/koon-lock, falls back to "login"
wallpaper = ""                  # empty: $KOON_WALLPAPER, then a gradient
clock_format = "%H:%M"
date_format = "%A, %e %B"

[greeter]                       # read from /etc/xdg/koon/shell.toml
default_session = "koon-shell"
wallpaper = ""
```

Environment variables: `KOON_ICON_THEME` (icon theme; overrides the GTK one), `KOON_WALLPAPER`, `TERMINAL`, `RUST_LOG`. You can put them in `~/.config/koon/wayfire/environment` (read at login).

### Keyboard shortcuts (`wayfire.ini`)

| Shortcut | Action |
|---|---|
| `Super` (on release), `Alt+Space`, `Super+Space` | Toggle the launcher |
| `Super+A` | Toggle Quick Settings |
| `Super+N` | Toggle the notification drawer |
| `Super+L` | Lock the screen (`koon-lock`) |
| `Super+Enter` | Terminal (`kitty`, or `$TERMINAL`) |
| `Super+E` | File manager (`nautilus`; home folder via `xdg-open` without it) |
| `Super+Q` | Close window |
| `Super+↑` / `Super+↓` | Maximise / restore |
| `Super+←` / `Super+→` | Snap left / right |
| `Super+F` / `Super+H` / `Super+D` | Fullscreen / minimise / show the desktop |
| `Super+1…4`, `Super+Shift+1…4` | Go to workspace / move window there |
| `Super+Ctrl+←/→` (`+Shift`: with the window) | Previous / next workspace |
| `Alt+Tab` | 3D window switcher (`switcher`); `Alt+Esc` quick switch |
| `Super+Tab` | All workspaces (`expo`) |
| `Super+W` / `Super+Shift+W` | Windows of this workspace / of all workspaces (`scale`) |
| `Super`+drag / `Super`+right-drag | Move / resize a window |
| `Ctrl+Alt`+drag | Rotate the workspace cube |
| Volume and brightness keys | `koon-panel --ctl …`: changes the level and shows the OSD |
| Mic mute key | `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle` |
| `Print` / `Shift+Print` | Region / full-screen screenshot (`koon-capture`; without it `Print` is `grim -g "$(slurp)" - \| satty -f -`) |
| `Super+V` | Clipboard history (`koon-clip --toggle`; without it a `cliphist` picker in fuzzel / wofi / bemenu) |
| `Super+Shift+R` | Save the instant replay (`koon-capture --save-replay`; the replay buffer must be running) |

### Panel remote control

`koon-panel --ctl <command>` sends a command to the running panel. If no panel is running, volume and brightness commands are applied directly.

| Command | Effect |
|---|---|
| `volume-up`, `volume-down`, `volume-mute` | Change volume and show the OSD |
| `brightness-up`, `brightness-down` | Change brightness and show the OSD |
| `quick-settings` | Toggle Quick Settings |
| `notifications` | Toggle the `koon-notify` history drawer |
| `reload-config` | Re-read `shell.toml` (koon-settings also broadcasts this over D-Bus) |

Do Not Disturb from a script: `busctl --user call org.koon.Notify /org/koon/Notify org.koon.Notify ToggleDoNotDisturb`.

## Kōon OS integration

Pushing a `v*` tag runs [`release.yml`](.github/workflows/release.yml). It tests the code, builds all nine binaries, stages them with `scripts/install.sh`, and uploads `koon-shell-linux-x86_64.tar.gz` (plus a `.sha256`) to the GitHub Release. The archive contains `usr/` and `etc/pam.d/koon-lock` and can be unpacked directly onto `/`.

To release:

```sh
# Cargo.toml → [workspace.package] version = "0.1.12"
git tag v0.1.12
git push origin v0.1.12
```

In the Kōon OS image's `recipe.yml` (BlueBuild):

```yaml
modules:
  - type: dnf            # or your image's package module (rpm-ostree, …)
    install:
      packages:
        - wayfire
        - xdg-desktop-portal
        - xdg-desktop-portal-wlr
        - xdg-desktop-portal-gtk
        - greetd
        - swaybg
        - swayidle
        - polkit
        - xdg-user-dirs
        - kitty
        - nautilus
        - wireplumber
        - NetworkManager
        - upower
        - bluez
        - tuned
        - tuned-ppd
        - papirus-icon-theme

  - type: script
    snippets:
      # Pin a tag instead of "latest" for reproducible images:
      #   .../releases/download/v0.1.12/koon-shell-linux-x86_64.tar.gz
      - >-
        curl -fsSL -o /tmp/koon-shell.tar.gz
        https://github.com/egehansimarikk/koon-shell/releases/latest/download/koon-shell-linux-x86_64.tar.gz
        && tar -xzf /tmp/koon-shell.tar.gz -C /
        && rm /tmp/koon-shell.tar.gz
      # Kōon login screen (adjust `user` to the image's greeter account)
      - cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
      - cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini

  - type: systemd
    system:
      enabled:
        - greetd.service
```

After this, **Kōon Desktop** appears as a session (`/usr/share/wayland-sessions/koon-shell.desktop`) and greetd shows the Kōon login screen. To set system-wide defaults (including `[greeter]`), add `/etc/xdg/koon/shell.toml` to the image. It is read before `/usr/share/koon-shell/shell.toml`.

> Release binaries are built on `ubuntu-24.04` (glibc 2.39). The target image needs at least that glibc version, which current Fedora-based images meet.

## Project structure

```
koon-shell/
├── Cargo.toml                    # workspace, shared dependencies, release profile
├── crates/
│   ├── koon-core/src/
│   │   ├── anim.rs               # tweens, easing, frame subscription, Transform widget
│   │   ├── theme.rs              # Kōon Dark palette + iced styles
│   │   ├── widgets.rs            # tiles, sliders, clock header, avatar, media card, password field
│   │   ├── icons.rs              # symbolic SVGs, icon-theme lookup
│   │   ├── desktop.rs            # .desktop discovery/parsing/fuzzy search
│   │   ├── history.rs            # launcher frecency history
│   │   ├── calc.rs               # launcher calculator
│   │   ├── sessions.rs           # /usr/share/wayland-sessions
│   │   ├── launch.rs             # process spawning
│   │   ├── config.rs             # shell.toml (load + comment-preserving edits)
│   │   ├── state.rs              # Do Not Disturb across logins
│   │   ├── display.rs            # monitors via wlr-randr
│   │   ├── sysinfo.rs            # OS / CPU / GPU / memory summary
│   │   ├── ipc.rs                # Unix-socket IPC
│   │   ├── audio.rs              # volume + output devices (wpctl / pactl)
│   │   ├── brightness.rs         # backlight (sysfs + logind)
│   │   ├── pam.rs                # runtime-loaded Linux-PAM
│   │   ├── users.rs              # accounts, avatars
│   │   ├── keyboard.rs           # Caps Lock, keyboard layout
│   │   ├── locale.rs             # localised dates
│   │   ├── toplevel.rs           # wlr-foreign-toplevel tracking
│   │   ├── workspace.rs          # ext-workspace-v1 tracking
│   │   ├── setup.rs              # session environment, wallpaper, pointer, welcome flag
│   │   ├── wayfire.rs            # wayfire.ini editing, log out, light effects
│   │   ├── keybinds.rs           # wayfire.ini shortcuts (list, rebind)
│   │   ├── perf.rs               # light mode (software rendering, power-saver, performance mode)
│   │   ├── night_light.rs        # wlsunset settings in wayfire.ini
│   │   ├── autostart.rs          # startup apps in the autostart script
│   │   └── dbus/{network,battery,session,bluetooth,power_profiles,mpris,notify_center,shell,tray}.rs
│   ├── koon-panel/src/{main,quick_settings,tray,osd,ctl}.rs
│   ├── koon-dock/src/{main,layout}.rs
│   ├── koon-launcher/src/main.rs
│   ├── koon-notify/src/{main,server,notification}.rs
│   ├── koon-lock/src/main.rs
│   ├── koon-greeter/src/{main,greetd}.rs
│   ├── koon-polkit-agent/src/{main,agent,helper,request}.rs
│   ├── koon-welcome/src/{main,strings}.rs
│   └── koon-settings/src/{main,pages,strings,system}.rs, pages/{sound,power,startup}.rs
├── assets/
│   ├── session/{start-koon-desktop,koon-shell.desktop,koon-welcome.desktop}
│   ├── portals/koon-portals.conf
│   ├── applications/koon-settings.desktop
│   ├── wayfire/{wayfire.ini,autostart,environment}
│   ├── greeter/{greetd.toml,wayfire-greeter.ini}
│   ├── pam/koon-lock
│   ├── config/shell.toml
│   └── icons/koon-logo.svg
├── scripts/install.sh
└── .github/{FUNDING.yml,release-notes.md,workflows/{ci.yml,release.yml}}
```

## Known limitations and roadmap

- The panel and dock open only on the **active monitor** (pin with `koon-panel --output <name>`). Multi-monitor support is planned.
- The lock screen and greeter draw the wallpaper under a dark scrim (session-lock and greeter surfaces get no compositor blur).
- Wayfire 0.11 lacks `ext-workspace-v1`, so the panel's workspace pills are hidden in the Kōon session. The core `decoration` plugin has no rounded corners; install `pixdecor` for them.
- Notification and album art only load from local files. Images from `http(s)` URLs show a placeholder.
- The greeter shows the keyboard layout but can't switch it yet. Set the layout with `XKB_DEFAULT_LAYOUT` or `localectl`.
- The tray menu opens in the top-right corner, not under its icon, and submenus are shown inline (indented). XEmbed tray icons (old X11 apps) aren't supported.
- UI text is in English (Kōon Settings is also in Turkish), and dates follow the system locale.
- Bluetooth pairing has no PIN prompt yet: only devices that pair without a code work.
- Kōon Settings changes resolution, refresh rate and scale. Position, rotation and on/off have no controls yet; set them in `[output:NAME]` of `wayfire.ini`.
- While another notification daemon holds `org.freedesktop.Notifications` (e.g. plasmashell when testing nested in KDE), that daemon still shows the popups; koon-notify takes over when it leaves.
- `Cargo.toml` temporarily pins `winit-core`/`winit-common`. `CLAUDE.md` explains why and when the pin can go.

## License

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell is free software: you can redistribute it and/or modify it under the terms of the **GNU General Public License v3.0** or (at your option) any later version (`GPL-3.0-or-later`). See [LICENSE](LICENSE) for the full text.

`koon-greeter` links `greetd_ipc` (GPL-3.0-only), so distributed `koon-greeter` binaries are covered by GPL-3.0.
