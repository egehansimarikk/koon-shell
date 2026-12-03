## Kōon Shell v0.1.3

**Fluid motion, a redesigned launcher, Kōon Settings with live config reload, working Do Not Disturb and a refined Kōon Dark glass look.**

### Highlights

- **New `koon-settings` (Kōon Settings).** Sidebar with six pages; open it from the gear in the Quick Settings header, the launcher / dock (`koon-settings.desktop`) or `koon-settings --page <id>`.
  - Appearance: wallpaper (thumbnails, file chooser, path), accent presets (Kōon Sky, Indigo, Emerald, Rose, Amber), glass opacity 50–95 %, animation mode (Smooth / Fast / Reduced motion).
  - Panel & Notifications: 24/12 h, seconds, date, top-bar modules, Do Not Disturb, popup duration 3–10 s, popup corner (top / bottom right).
  - Dock: icon size 36–64 px, wave magnification, intelli-hide, reorder / remove pins.
  - Display & Input: per-monitor resolution / refresh / scale via `wlr-randr`, TR / US layout, natural scrolling, pointer speed.
  - Network & Bluetooth: Wi-Fi and Bluetooth switches, networks, devices, pairing.
  - About: version badge, hardware summary, Secure Boot MOK card (`koonos`), GitHub / Ko-fi / Kreosus.
- **Live config reload:** `shell.toml` is edited key by key (comments kept) and `org.koon.Shell.ReloadConfig` makes the panel, dock and notification centre apply changes without a new login (`koon-panel --ctl reload-config` too).
- **Do Not Disturb fixed end to end:** `koon-notify` always owns `org.koon.Notify` (`Get/Set/ToggleDoNotDisturb`, `DoNotDisturbChanged`). It queues for `org.freedesktop.Notifications` instead of quitting when another daemon holds it. The panel follows it live, so the tile shows On / Off instead of *Unavailable*. A struck-through bell on an accent glow marks DND in the bar, and the state survives logins (`~/.local/state/koon-shell/dnd-state.json`).
- **60–144 FPS animations, 0 % idle cost.** A shared animation engine (`koon_core::anim`) drives damped-spring physics (solved over the real frame delta, identical at 60 and 144 Hz) and a soft `cubic-bezier(0.22, 1, 0.36, 1)` curve; opening, closing and resizing land in about 280–360 ms. The frame subscription runs only while something moves and stops by itself afterwards.
  - Panel: animated workspace pills (`ext-workspace-v1`) and hover capsules.
  - Dock: a magnification wave that follows the pointer (1.24× / 1.12× / 1.04×) and springs back on leave, launch hop with an accent flash, smoothly stretching running indicators.
  - Launcher: scale + fade opening, quick fade-out on close, gliding selection highlight.
  - Notifications: toasts slide and fade in, slide out, and the stack closes gaps smoothly.
  - Lock screen & greeter: springy login card, glowing focus ring, gentle shake on a wrong password.
- **New `koon-launcher`:** Raycast-style glass layout; category tabs (`Tab` cycles them); fuzzy search over Name, GenericName, Keywords and Comment ranked by frecency (`~/.local/state/koon-shell/launcher-history.json`); live **calculator** (`128 * 4`, `15% of 240`; `Enter` copies with `wl-copy`); **`>` command runner** (directly or in the terminal); **system actions** (lock, log out, suspend, restart, shut down); click-outside / `Esc` to close; `Ctrl+N` / `Ctrl+P` navigation.
- **Kōon Dark glass:** `#0b0e17` base, `rgba(15, 20, 34, 0.82)` glass, 1 px `rgba(148, 163, 184, 0.16)` hairlines, sky `#38bdf8` and indigo `#6366f1` accents across all components, the labwc theme and the logo.
- **Panel:** right-hand modules in padded capsules; scroll on the volume capsule to change the volume; battery percentage with a charging icon.
- **Dock:** stronger glass edge with a top inner light line and layered shadow, a 1 px divider between pinned apps and other open windows, glowing focus light lines, an accent-lit "all apps" capsule, a gliding app-name bubble, a right-click menu (New Window, Pin / Unpin saved to `~/.config/koon-shell/dock-pins.json`, Close) and optional intelli-hide (`[dock] intelli_hide`).
- **`koon-welcome`:** the Secure Boot step now shows the Kōon OS MOK enrolment password, **`koonos`**.
- `.github/FUNDING.yml` for Ko-fi and Kreosus.

### Notes

- New binary: `koon-settings` (+ `/usr/share/applications/koon-settings.desktop`); it is pinned to the dock by default.
- New optional runtime dependencies: `wlr-randr` (monitors), `zenity` or `kdialog` (wallpaper file chooser), `pciutils` (GPU names).
- `koon-notify`'s control interface moved to the bus name `org.koon.Notify`; `org.koon.NotificationCenter` at the freedesktop path still works.
- New optional runtime dependency: `wl-clipboard` (calculator copy).
- Workspace pills need a compositor with `ext-workspace-v1` (labwc ≥ 0.9); they are hidden otherwise.
- No new build dependencies.

### Türkçe özet

Yeni **Kōon Ayarları** (`koon-settings`: görünüm, panel ve bildirimler, dock, ekran ve giriş, ağ ve Bluetooth, hakkında), oturumu yeniden başlatmadan canlı yapılandırma yenileme (`org.koon.Shell.ReloadConfig`), uçtan uca çalışan Rahatsız Etme (`org.koon.Notify`, canlı panel kutucuğu, üstü çizili zil, oturumlar arası kalıcılık), akıcı 60–144 FPS arayüz animasyonları (boşta %0 CPU/GPU), yenilenen `koon-launcher` (bulanık + frecency arama, hesap makinesi, kategori sekmeleri, `>` komut çalıştırıcı, hızlı sistem eylemleri), yenilenen Kōon Dark cam tasarım, panelde fare tekerleğiyle ses kontrolü ve pil yüzdesi, `koon-welcome`'da MOK şifresi düzeltmesi (**`koonos`**).

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
