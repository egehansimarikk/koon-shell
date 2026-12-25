# koon-shell — notes for Claude Code sessions

Repo: https://github.com/egehansimarikk/koon-shell · License: GNU GPL v3.0
(`GPL-3.0-or-later`) · Package metadata lives in `[workspace.package]` of the
root `Cargo.toml`; crates inherit it with `<field>.workspace = true`.

Pure-Rust Wayland desktop shell for Kōon OS, currently **v0.1.11**. **Wayfire**
is the compositor (floating windows, animated; `assets/wayfire/wayfire.ini`); our components are `wlr-layer-shell`
clients built with **iced 0.14 + iced_layershell 0.19**, except `koon-lock`
(`ext-session-lock-v1` via **iced_sessionlock 0.19**), `koon-welcome` and
`koon-settings` (regular xdg windows via plain `iced::application`, app ids
`koon-welcome` / `koon-settings`). No external desktop
helpers: `koon-notify` replaces mako, `koon-lock` swaylock, `koon-greeter`
(greetd) SDDM/GDM, `koon-polkit-agent` polkit-kde.

## Layout

```
crates/koon-core      lib: theme + widgets, anim (tweens, frames(), Transform
                      widget), icons, .desktop/session parsing + fuzzy search,
                      launcher history (frecency) + calc,
                      launching, config (+ `save_patch`, toml_edit), IPC,
                      D-Bus (NetworkManager/UPower/logind/BlueZ/power-profiles/
                      MPRIS2/notify centre (`org.koon.Notify`)/koon-apps
                      services (`dbus::apps`)/wallpaper accent (`accent`)/SNI tray
                      watcher+host/`shell` reload signal), audio + sinks,
                      brightness, PAM (dlopen), users, keyboard, toplevels,
                      workspaces (ext-workspace-v1), dock pins (`dock_pins`,
                      ~/.config/koon-shell/dock-pins.json), `state` (DND in
                      ~/.local/state/koon-shell/dnd-state.json), `display`
                      (wlr-randr + `[output:NAME]` in wayfire.ini), `sysinfo`,
                      `setup` (session env file, wallpaper, wayfire.ini [input], welcome flag),
                      `wayfire` (config dir, ini editor, log out, light
                      effects), `keybinds` (wayfire.ini shortcuts),
                      `autostart` (startup apps in the autostart script),
                      `night_light` (wlsunset, `[autostart] nightlight`),
                      `perf` (light mode: software rendering/power-saver/
                      `[appearance].performance_mode`)
crates/koon-panel     bin (daemon): top bar (+ system tray strip) + Quick
                      Settings / tray-menu popovers + click catcher + OSD
                      surfaces; `--ctl <cmd>` IPC client
crates/koon-dock      bin: bottom floating dock (Bottom anchor, resizes itself;
                      oversized surface + input region for bubble/menu/hide)
crates/koon-launcher  bin: Overlay launcher, exclusive keyboard, toggles via IPC
crates/koon-notify    bin (daemon, Background start): org.freedesktop.Notifications
                      server + org.koon.NotificationCenter; toasts + drawer
crates/koon-lock      bin: ext-session-lock-v1 lock screen, PAM auth
crates/koon-greeter   bin: greetd greeter (full-screen Overlay layer surface)
crates/koon-polkit-agent  bin (daemon, Background start): polkit authentication
                      agent (`agent` D-Bus, `helper` = polkit-agent-helper-1
                      conversation, `request` model); modal Overlay dialog.
                      `--demo` (password `koon`), `--process PID`
crates/koon-welcome   bin: first-login welcome window (language/keyboard,
                      shortcuts, Secure Boot MOK enrolment, app store)
crates/koon-settings  bin: Kōon Settings (sidebar, eleven pages, TR/EN
                      `strings::Text`; `--page <id>`; sound/power/night/
                      startup state in `system.rs`;
                      single instance via IPC socket `settings`)
assets/session/       start-koon-desktop (session script), koon-shell.desktop,
                      koon-welcome.desktop
assets/applications/  koon-settings.desktop
assets/wayfire/       wayfire.ini, autostart (sh, run from [autostart]),
                      environment (KEY=value, loaded by the session script)
assets/config/        shell.toml (documented default user config)
assets/greeter/       greetd.toml example, wayfire-greeter.ini (kiosk: only the
                      autostart plugin; greetd runs `sh -c 'KOON_WAYFIRE_PID=$$
                      exec wayfire -c /etc/greetd/wayfire-greeter.ini'`)
assets/pam/           koon-lock PAM service (installed to /etc/pam.d)
scripts/install.sh    the only place that defines the install layout (CI uses it)
```

## Commands

```sh
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings   # CI enforces this
cargo fmt --all                                         # CI checks formatting
cargo test --workspace                                  # unit tests live in koon-core
cargo build --release
./assets/session/start-koon-desktop                     # nested Wayfire test session
RUST_LOG=debug ./target/debug/koon-launcher             # one component, in any wlroots session
./target/debug/koon-greeter                             # demo mode without greetd (Esc quits)
./target/debug/koon-panel --ctl volume-up               # talk to the running panel
./target/debug/koon-settings --page dock                # settings (any compositor)
busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig   # live reload
```

Build deps: `pkg-config` + libxkbcommon dev headers (SCTK's build script needs
them). Wayland, xkbcommon, EGL/Vulkan **and libpam** are `dlopen`ed at
runtime; binaries only link libc. Do **not** add the `pam`/`pam-sys` crates:
they need `libpam0g-dev`/`pam-devel` + libclang (bindgen) and pull in the
unmaintained `users` crate. `koon_core::pam` binds the few functions needed.

## Design System & Quality Gates

- **UI & Appearance (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-polkit-agent`, `koon-settings`, `koon-welcome`, themes/styles):**
  - Read `DESIGN.md` before making changes and follow `skills/ui-design-gate/SKILL.md`.
  - Keep changes scoped to **one component per task** unless explicitly asked otherwise.
  - Use semantic tokens from `koon_core::theme` only (no hardcoded hex colors inside binary crates; `accent-primary` must stay dynamic: wallpaper palette → `shell.toml` → fallback).
  - Respect the 4px spacing grid, `<= 300ms` motion budget, blur limits (`kawase`, max 2–3 passes, no stacked blur), and explicit layer-shell `exclusive-zone` math (`visual_height + edge_margin`).
  - End UI tasks with exact pixel changes and ask for a screenshot check against a maximized browser window.

- **Session, Wayfire & Packaging (`wayfire.ini`, `autostart`, `environment`, `start-koon-desktop`, `koon-shell.desktop`, `koon-polkit-agent`, `koon-lock`, `etc/pam.d/koon-lock`, `greetd.toml`, `koon-portals.conf`):**
  - Run the checks in `skills/wayland-session-audit/SKILL.md` across the entire startup chain before finishing.
  - Never fix one startup file in isolation without verifying paths, `PATH`, `koon-polkit-agent` single-launch wiring, `xdg-user-dirs-update`, `XDG_CURRENT_DESKTOP=Koon`, and `etc/pam.d/koon-lock`.
  - Avoid recommending `~/.local` hybrid overrides for immutable `bootc` targets; prefer full release-tarball integration at image build time.
  - Include the real-hardware verification checklist (`command -v`, `echo "$XDG_CURRENT_DESKTOP"`, `pgrep -af "polkit|koon-"`, `pkexec true`, `loginctl lock-session`).
- **Performance, Animations & Compositor Effects (`koon-panel`, `koon-dock`, `koon-notify`, `koon-launcher`, `koon-lock`, `koon-core::anim`, `koon-core::dbus`, `koon-core::perf`, `assets/wayfire/wayfire.ini`):**
  - Follow `skills/shell-perf-guard/SKILL.md`: stop `anim::frames` when idle, prefer D-Bus streams over polling (`>= 1s` CPU/network, `>= 15s` battery/disk), never block `update()`, avoid per-frame `SizeChange`, and keep `kawase` blur at 2–3 passes max.
  - Run `cargo check --workspace` and `cargo clippy --workspace --all-targets -- -D warnings`, then report timers added/removed, idle frame behavior, and the `pidstat` idle CPU check.
- **Image Builds, Version Pins & Channels (`recipes/`, `Containerfile*`, `build_files/`, `.github/workflows/build.yml`, `promote-stable.yml`, `build-iso.yml`):**
  - Follow `skills/bootc-testing-only/SKILL.md`: target **only** `:testing` (e.g., `ghcr.io/egehansimarikk/koon-os-shell:testing`) and leave other editions untouched unless the change is explicitly shared.
  - Never promote to `:stable`/`:latest` or modify/trigger `promote-stable.yml` or `build-iso.yml` without explicit approval.
  - Integrate prebuilt archives cleanly at image build time (never suggest `~/.local` hybrid overrides for immutable `bootc` systems) and run syntax/workflow checks before finishing.
  - End tasks with the diff summary, channel safety confirmation, and `sudo bootc switch ghcr.io/egehansimarikk/koon-os-shell:testing` / `sudo bootc status` commands.

## Rules

- **Colours and widget styles come from `koon_core::theme` only.** Never
  hard-code a colour in a binary crate (accent presets live in
  `palette::accent_preset`). The names follow `DESIGN.md`: `surface_base()`
  for the blurred shell surfaces, `surface_elevated()` for popovers, toasts
  and dialogs, `INTERACTIVE`/`HOVER`/`PRESSED`, `BORDER`, `TEXT` /
  `TEXT_SECONDARY` / `TEXT_MUTED`, `accent()` and `accent_on()` for what is
  drawn on it; spacing, radii and font sizes are in `theme::metrics`. The
  accent, opacity and blur are user settings: call the functions at draw
  time, never cache them. If you change the palette, update the colours in
  `assets/wayfire/wayfire.ini` and `assets/kitty/kitty.conf` too.
- Large shell surfaces are one material: `theme::shell_card` / `panel_bar` /
  `popover_card` (tinted, lit gradient) and `widgets::glass(card, shadow)`
  for floating cards (lit top edge + shadow). iced draws no shadow for a
  gradient fill, hence the separate quad. Check changes over a colourful
  *and* a near-white wallpaper.
- Text uses `Font::DEFAULT` / `widgets::{MEDIUM, SEMIBOLD}` /
  `Font::MONOSPACE`; `koon_core::fonts` (called by `theme::apply`) maps them
  to Inter and JetBrains Mono. Numbers that change in place go through
  `widgets::tabular` (iced can't enable `tnum`).
- **Live config:** every component calls `theme::apply(&config.appearance)`
  after `Config::load()`. Long-running ones (panel, dock, notify) also
  subscribe to `dbus::shell::reload_stream` and on `ReloadConfig` reload
  `Config`, re-apply the theme and re-sync surfaces (the dock re-sends its
  exclusive zone, including 0). Writers (`koon-settings`) use
  `config::save_patch` (edits keys in place, rejects results that don't
  parse) in `spawn_blocking`, then `dbus::shell::emit_reload`. New config
  keys need `#[serde(default)]`-compatible defaults and an entry in
  `assets/config/shell.toml` (a test parses it). Reusable UI
  pieces (tiles, sliders, clock header, avatar, media card, password field,
  backdrop) live in `koon_core::widgets`; lock screen and greeter must share
  them so they look identical.
- Shared logic (anything two components could use, or anything that touches
  the system) goes in `koon-core`; binaries stay thin UI shells. Exception:
  the greetd client stays in `koon-greeter` because `greetd_ipc` is
  GPL-3.0-only and must not leak into every binary.
- Never block `update()`: system queries are `async` (tokio — iced is built
  with the `tokio` feature) and go through `Task::perform`. Blocking work
  (greetd socket) runs in `tokio::task::spawn_blocking`. The only sync
  spawn is `launch::spawn_shell`, which returns immediately.
- Launch processes via `koon_core::launch` (detached, no zombies).
- Messages for iced_layershell need `#[to_layer_message]` **above**
  `#[derive(Debug, Clone)]`; resize with `Task::done(Message::SizeChange(..))`.
  Multi-surface components (panel, notify) use `build_pattern::daemon` with
  `#[to_layer_message(multi)]`: open surfaces with `Message::NewLayerShell`,
  close with `Message::RemoveWindow(id)`, track ids and clear them on
  `window::close_events()`. Popovers use exclusive zone 0 so the compositor
  keeps them clear of the panel/dock. In the panel, Quick Settings and the
  tray menu share one click catcher and only one of them is open at a time:
  each `close_*` removes the catcher only if the other popover is closed.
- Animations use `koon_core::anim` (the user's `[appearance].motion` scales
  animation time globally via `anim::set_motion`; reduced motion is a fast
  clock, not a skip, so closing animations still end through frames):
  keep a `Tween` per animated property
  (`Tween::spring(v, anim::spring::…)` for motion, timed `Easing::Smooth`
  for fades/colours; springs integrate the real frame delta, never assume
  a fixed step),
  tick it on `Message::Frame(Instant)` and subscribe with
  `anim::frames(any_tween_animating, Message::Frame)` so the frame
  subscription stops when everything has settled (0 % idle CPU). Scale /
  translate with `anim::transform` (draw-time only, layout unchanged; scale
  origin via `.origin(x, y)`); fade by passing an opacity into a
  `anim::fade`, or fade a whole subtree with
  `anim::opacity(content, o)`. Inside such a group colours must come from
  group-aware theme styles: use `.style(theme::text_color(c))`, not
  `text(..).color(c)`; images need an explicit `.opacity(o)`
  (`widgets::avatar_faded`, `media_card_faded`, `IconHandle::view_faded`).
  A theme style that builds on another passes only the colours it adds
  through `anim::group_fade`, so nothing is faded twice.
- Popovers (Quick Settings, tray menu, notification drawer) open and close
  with `anim::Popover`: `close_*` moves the surface id to a `*_closing`
  field and starts the exit spring; the `Frame` handler removes the surface
  once `is_closed()`; re-opening while closing reuses that surface. The
  catcher goes at once on close. `anim::press` (pressed micro-scale) runs
  its own spring inside the widget and requests redraws itself, because a
  button captures the press before any `mouse_area` around it sees it.
  `anim::reveal` unfolds a sub-panel (its gap included, so a folded one
  takes no space); `anim::clip_height` shows the top of fully laid-out
  content (the Quick Settings card's height spring).
- Self-sizing surfaces (Quick Settings, tray menu, toast stack) give every
  row a fixed height and compute the surface height from the same constants;
  keep the view and the height function in sync. Quick Settings grows its
  surface at once and shrinks it only after the card's height spring has
  settled, so it never resizes per frame.
- Toasts are as tall as their text: `widgets::fit_lines` cuts and measures it
  once when a notification arrives (never in `view`). The stack's layout is
  static; cards move with `anim::transform`. Each expiring toast has one
  `tokio::time::sleep`, no tick.
- The launcher selects the row under the pointer only after the pointer has
  moved (`Launcher::pointing`), so rows that appear or scroll beneath a
  resting pointer don't steal the selection.
- The dock's layer surface is larger than its card (room for the name
  bubble and context menu; margin 0, the bottom gap is inside the
  surface). `Dock::input_region` (`Message::SetInputRegion`) must cover
  only what is interactive: the card, the whole surface while the menu is
  open, the 2 px reveal strip while intelli-hidden. All its numbers (card
  54 px, exclusive zone 62 px at the default 42 px icons) come from
  `koon-dock/src/layout.rs`, which has tests; the view uses the same ones.
- Window lists: a component that shows no titles uses
  `toplevel::states_stream`, one that shows only the focused window
  `toplevel::active_stream`. Plain `toplevel::stream` reports every title
  change, and each report is a redraw.
- Status sources are streams that yield only when what is shown changes:
  `clock::stream(Precision::of(format))` (timerfd), `audio::stream`
  (`pactl subscribe`, polls only without it), `dbus::network::stream` and
  `dbus::battery::stream` (both on `dbus::watch`), `dbus::mpris::stream`
  (on `dbus::follow`). Don't add a timer for any of these. Volume parsing needs untranslated output: spawn through
  `audio::command`.
- Bar items are `Panel::capsule`s, `metrics::TARGET_PANEL` (28 px) high;
  Quick Settings buttons are `metrics::TARGET` (36 px).
- Password UX is shared by koon-lock, koon-greeter and koon-polkit-agent:
  `widgets::password_entry` / `password_field`, `auth_status` (fixed height:
  error, Caps Lock, info) and `metrics::DIALOG_WIDTH`. Lock and greeter also
  share `login_card`, `system_pills` and `session_screen`. Caps Lock is read
  with `keyboard::caps_lock` at start and on the key, never on a timer.
- koon-settings and koon-welcome: controls are `metrics::TARGET` high
  (`widgets::sized_button`, `accent_button`, `choice`; `switch` and
  `field_padding` in the settings' `pages.rs`). Content that loads late must
  reserve its space, so nothing moves under the pointer.
- koon-lock: `#[to_session_message]`; unlock only via `Task::done(Message::UnLock)`
  after a successful PAM check. Never unlock on errors, nor on the result of
  a check that was given up (`Lock::attempt`). `pam::check` runs PAM in a
  process of its own (`koon-lock --check SERVICE USER`, `pam::serve`) and kills
  it when the check is given up: a module can block for long, and a check that
  carries on counts as a failed login with `pam_faillock`. Escape gives a check up only after `SLOW`,
  else it would skip PAM's delay after wrong passwords.
- Whoever fails to lock says so with `session::alert_not_locked`; koon-lock
  does it for itself.
- D-Bus: zbus **5** (kept at one major version with the rest of the tree);
  use `dbus::system_bus` / `dbus::session_bus` and the uncached
  `dbus::proxy` / `property` / `set_property` helpers rather than new
  connections. A `MessageStream` that isn't polled while its consumer awaits a
  reply blocks the whole connection: go through `dbus::follow` or
  `dbus::drain`. Calls time out after 10 s; ones that may wait for polkit or a
  device use `dbus::patient_system_bus` (5 min).
- Volume uses `wpctl`/`pactl` because PipeWire has no standard D-Bus volume API.
- Power profiles: `dbus::power_profiles` merges power-profiles-daemon and
  TuneD. With TuneD running all three profiles are always offered (old
  laptops have no `platform_profile`); never D-Bus-activate PPD next to it.
- UI strings are English for now (koon-settings: `Text(en, tr)`, both required); keep them in one place per component
  (a `strings` module).
- Rust edition 2024, MSRV 1.88 (let-chains, `as_chunks`).
- **Docs are bilingual:** `README.md` (English) and `README.tr.md` (Turkish)
  must describe the same features; update both together, and keep the
  `[English](README.md) | [Türkçe](README.tr.md)` switcher at the top of each.

## Gotchas

- Every edit of `wayfire.ini` makes Wayfire re-apply its output config, which
  drops changes made only with `wlr-randr`. `display::apply` therefore also
  writes `mode` / `scale` to `[output:NAME]`; no kanshi. swayidle only locks
  (`koon-lock`); the screen-off time is `[idle] dpms_timeout`.
- koon-apps (separate repo) is optional. `dbus::apps` keeps its own thin
  clients (no `koon-ipc` dependency); a service exists only while its app
  runs, `org.koon.Perf` has no setters, and koon-audio/koon-perf publish a
  placeholder before their first query (empty sink name / GPU `Unknown`).
- Accent: `[appearance].accent = "auto"` follows `accent::stream` (koon-wall
  signal + inotify on `theme.json`); presets and `#rrggbb` pin. Every UI component calls
  `accent::init()` next to `theme::apply` and subscribes to it.
- Wayfire runs no XDG autostart; `assets/wayfire/autostart` starts what
  koon-apps would register there.
- Wayfire watches `wayfire.ini` and applies edits itself: there is no
  reconfigure command. Edit it only through `koon_core::wayfire` (`set` /
  `update` / `edit`, flock-locked and in place, never rename over it or the file watch is lost).
  Validate plugin and option names against
  `/usr/share/wayfire/metadata/*.xml`; `keybinds::tests::shipped_config_is_valid`
  checks every shipped binding. Colours are RGBA floats (`#` starts a comment).
- Light mode (`perf::stream`): every UI component subscribes and calls
  `anim::set_light`. The panel and koon-settings call
  `perf::sync_compositor` (`wayfire::set_effects`), which saves the user's
  blur/animate values in the state dir and restores them;
  `[appearance].blur = false` switches only the blur off.
  Use `anim::light()` to skip decorative motion, not functional transitions.
- Full-screen/overlay surfaces (launcher, Quick Settings) never fade: they
  open with `anim::Entrance` (180 ms opaque slide) and close instantly in
  the same update, so nothing translucent ghosts and focus is released.
- `Cargo.toml` pins `winit-core`/`winit-common` to `=0.31.0-beta.2`:
  `iced_exdevtools 0.19.1` doesn't compile against beta.4. Remove the pins
  (and the `use … as _` lines in `koon-core/src/lib.rs`) once
  iced_layershell releases a fix. Commit `Cargo.lock`; CI builds `--locked`.
- `ipc` sockets are `$XDG_RUNTIME_DIR/koon-<name>-<WAYLAND_DISPLAY>.sock`, so
  nested test sessions don't collide with the real one.
- The panel/dock/notify are started by `start-koon-desktop --components`
  (the `shell` entry of wayfire.ini's `[autostart]`), not by
  `assets/wayfire/autostart`; don't add them there.
- The panel owns `org.kde.StatusNotifierWatcher` (`dbus::tray::stream`). If
  another process holds the name it runs as a host of that watcher and
  takes over when it leaves. Smoke-test SNI changes on a private bus:
  `dbus-run-session -- <binary>` with a fake item registering itself.
- `wayfire-greeter.ini` loads only `autostart`: bindings belong to plugins,
  so no plugin = no shortcut on the login screen. Don't add plugins there.
- `start-koon-desktop` exports `KOON_WAYFIRE_CONFIG_DIR` (the config in
  use), `KOON_WAYFIRE_PID` (it execs into Wayfire; Log Out and the greeter
  SIGTERM it) and `KOON_SESSION_SCRIPT`; `koon_core::setup` writes
  `LANG`/`XKB_DEFAULT_LAYOUT` to the `environment` file there and the layout
  to `[input]`, so a source-checkout session edits its throwaway copy.
- Wayfire 0.11 has no `ext-workspace-v1`: the workspace pills stay hidden.
  Rounded corners/shadows need the optional `pixdecor`/`winshadows`
  plugins; the session script switches to them when seeding the config. It opens `koon-welcome`
  (unsupervised) unless `~/.config/koon/welcome-shown` exists.
- BlueZ discovery is per D-Bus client and the panel's system-bus
  connection lives forever, so every `bluetooth::start_discovery` needs a
  matching `stop_discovery` (Quick Settings stops it after `SCAN_WINDOW`,
  on Back and on close). Pairing has no agent yet: Just Works devices only.
- `koon-notify` always owns `org.koon.Notify` (`/org/koon/Notify`, iface
  `org.koon.Notify`: Get/Set/ToggleDoNotDisturb, `DoNotDisturbChanged`,
  `Count` with PropertiesChanged, ToggleDrawer, ClearAll) and requests
  `org.freedesktop.Notifications` with ReplaceExisting **queued**: next to
  another daemon (plasmashell in a nested KDE test) it keeps running and
  takes over when that one leaves. It exits (status 0, not restarted) only
  if a second koon-notify already owns `org.koon.Notify`. The legacy
  `org.koon.NotificationCenter` iface stays at the freedesktop path. Clients
  (`dbus::notify_center`) never talk to the freedesktop name, so they can't
  D-Bus-activate another daemon; the panel follows it with
  `notify_center::stream` (NameOwnerChanged + signals), not polling. DND
  persists in `state::dnd_path()`; `[notify].do_not_disturb` is only the
  first-start default.
- `koon-polkit-agent` is started only by the `polkit` entry of wayfire.ini's
  `[autostart]` (`$KOON_POLKIT_AGENT`, resolved by the session script),
  through `$KOON_SUPERVISOR --supervise` (the session script; unset in older
  ones, which must not be passed options they don't know: the user's Wayfire
  files outlive an image rollback), like swayidle in `autostart`: exit 0 ends
  the supervision, anything else is restarted with a growing pause and never
  given up. The agent exits non-zero when it can't serve.
  polkitd allows one agent per session: a second one logs a warning and exits
  0. It never checks a password itself: that is `polkit-agent-helper-1`
  (systemd socket, else setuid). Events carry the conversation number, so a
  late `SUCCESS` of an old one can't authorise anything. Test the UI with
  `--demo`, the D-Bus side with a mock authority on a private bus
  (`DBUS_SYSTEM_BUS_ADDRESS`).
- Avatars go through `widgets::avatar*` (decoded by content); never
  `image::Handle::from_path`, AccountsService icons have no extension.
- `autostart` and the PipeWire quantum file: `koon_core::autostart` rewrites
  only its marked section at the end of the script; `audio::set_quantum`
  owns `pipewire.conf.d/99-koon-quantum.conf` and removes it on Automatic.
- `[blur] blur_by_default` in `wayfire.ini` names the surfaces to blur by
  layer-shell namespace (`koon-panel`, `koon-dock`, `koon-launcher`). A new
  large translucent surface needs its namespace there; popovers use
  `surface_elevated()` and no blur.
- The session script runs under the user's locale: use `[[:alpha:]]`, not
  `[A-Z]` (in `tr_TR` that range misses `I`, and `set -e` ends the session).
- Media keys call `koon-panel --ctl …` (IPC socket `panel`); without a
  running panel the command is executed directly (no OSD).
- When the output of a layer surface goes away, `run()` returns `Ok`. The
  panel and dock then end with `outputs::surface_lost()` (waits for an
  output, exits non-zero), so the supervisor starts them again. Try it in a
  nested Wayfire: `[output:NAME] mode = off` in its `wayfire.ini`.
- `koon-lock` runs the lock screen as a child (`koon-lock --locker`,
  `supervise.rs`) that reports requested/refused/locked/unlocked on its
  stdout (hook in `vendor/sessionlockev`) and is replaced if it dies once it
  has requested the lock: Wayfire may have locked before it heard. Test
  crashes with SIGABRT/SIGKILL: Rust's handler swallows a first `kill -SEGV`.
- `crates/koon-core/tests/session_scripts.rs` runs the shipped session files
  with stand-in programs; extend it when you change one.
- greetd keeps a failed login session until `CancelSession`, whatever the
  `greetd_ipc` docs say.
- `koon-lock` is single-instance via the IPC socket `lock`; it stays in the
  foreground until unlocked, so swayidle backgrounds it (`'koon-lock &'`).
  Test it in a nested Wayfire: it really locks your session.
- The PAM file is installed to `--sysconfdir` (default `/etc`), independent
  of `--prefix`, and the release tarball contains `usr/` **and** `etc/`.
- From a source checkout the session script uses `target/{release,debug}`
  binaries and a throwaway config in `$XDG_RUNTIME_DIR/koon-dev/wayfire`.

## Releasing

Push a `vX.Y.Z` tag → `.github/workflows/release.yml` builds, stages with
`scripts/install.sh --prefix /usr --destdir dist/root`, checks that all nine
binaries (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`,
`koon-lock`, `koon-greeter`, `koon-polkit-agent`, `koon-welcome`,
`koon-settings`) and
`usr/share/koon/wayfire-greeter.ini` are there, and uploads
`koon-shell-linux-x86_64.tar.gz` (`usr/` + `etc/pam.d/koon-lock`) to the
GitHub Release. CI runs the same staging on every push. Bump
`workspace.package.version` in the root `Cargo.toml` first. If you add a
binary, update `binaries=(…)` in `install.sh`, `BINARIES` in both
workflows, and the logging filter in `koon_core::init_logging`.
