# koon-shell — notes for Claude Code sessions

Repo: https://github.com/egehansimarikk/koon-shell · License: GNU GPL v3.0
(`GPL-3.0-or-later`) · Package metadata lives in `[workspace.package]` of the
root `Cargo.toml`; crates inherit it with `<field>.workspace = true`.

Pure-Rust Wayland desktop shell for Kōon OS, currently **v0.1.1**. `labwc` is
the compositor (floating windows); our components are `wlr-layer-shell`
clients built with **iced 0.14 + iced_layershell 0.19**, except `koon-lock`
(`ext-session-lock-v1` via **iced_sessionlock 0.19**). No external desktop
helpers: `koon-notify` replaces mako, `koon-lock` swaylock, `koon-greeter`
(greetd) SDDM/GDM.

## Layout

```
crates/koon-core      lib: theme + widgets, icons, .desktop/session parsing,
                      launching, config, IPC, D-Bus (NetworkManager/UPower/
                      logind/BlueZ/power-profiles/MPRIS2/notify centre), audio
                      + sinks, brightness, PAM (dlopen), users, keyboard, toplevels
crates/koon-panel     bin (daemon): top bar + Quick Settings popover + click
                      catcher + OSD surfaces; `--ctl <cmd>` IPC client
crates/koon-dock      bin: bottom floating dock (Bottom anchor, resizes itself)
crates/koon-launcher  bin: Overlay launcher, exclusive keyboard, toggles via IPC
crates/koon-notify    bin (daemon, Background start): org.freedesktop.Notifications
                      server + org.koon.NotificationCenter; toasts + drawer
crates/koon-lock      bin: ext-session-lock-v1 lock screen, PAM auth
crates/koon-greeter   bin: greetd greeter (full-screen Overlay layer surface)
assets/session/       start-koon-desktop (session script), koon-desktop.desktop
assets/labwc/         rc.xml, autostart, environment, menu.xml, themerc
assets/config/        shell.toml (documented default user config)
assets/greeter/       greetd.toml example (`labwc -s koon-greeter`)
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
./assets/session/start-koon-desktop                     # nested labwc test session
RUST_LOG=debug ./target/debug/koon-launcher             # one component, in any wlroots session
./target/debug/koon-greeter                             # demo mode without greetd (Esc quits)
./target/debug/koon-panel --ctl volume-up               # talk to the running panel
```

Build deps: `pkg-config` + libxkbcommon dev headers (SCTK's build script needs
them). Wayland, xkbcommon, EGL/Vulkan **and libpam** are `dlopen`ed at
runtime; binaries only link libc. Do **not** add the `pam`/`pam-sys` crates:
they need `libpam0g-dev`/`pam-devel` + libclang (bindgen) and pull in the
unmaintained `users` crate. `koon_core::pam` binds the few functions needed.

## Rules

- **Colours and widget styles come from `koon_core::theme` only.** Never
  hard-code a colour in a binary crate. If you change the palette, update
  `assets/labwc/themerc` too (its header lists the mapping). Reusable UI
  pieces (tiles, sliders, clock header, avatar, media card, password field,
  backdrop) live in `koon_core::widgets`; lock screen and greeter must share
  them so they look identical.
- Shared logic (anything two components could use, or anything that touches
  the system) goes in `koon-core`; binaries stay thin UI shells. Exception:
  the greetd client stays in `koon-greeter` because `greetd_ipc` is
  GPL-3.0-only and must not leak into every binary.
- Never block `update()`: system queries are `async` (tokio — iced is built
  with the `tokio` feature) and go through `Task::perform`. Blocking work
  (PAM, greetd socket) runs in `tokio::task::spawn_blocking`. The only sync
  spawn is `launch::spawn_shell`, which returns immediately.
- Launch processes via `koon_core::launch` (detached, no zombies).
- Messages for iced_layershell need `#[to_layer_message]` **above**
  `#[derive(Debug, Clone)]`; resize with `Task::done(Message::SizeChange(..))`.
  Multi-surface components (panel, notify) use `build_pattern::daemon` with
  `#[to_layer_message(multi)]`: open surfaces with `Message::NewLayerShell`,
  close with `Message::RemoveWindow(id)`, track ids and clear them on
  `window::close_events()`. Popovers use exclusive zone 0 so the compositor
  keeps them clear of the panel/dock.
- Self-sizing surfaces (Quick Settings, toast stack) give every row a fixed
  height and compute the surface height from the same constants; keep the
  view and the height function in sync.
- koon-lock: `#[to_session_message]`; unlock only via `Task::done(Message::UnLock)`
  after a successful PAM check. Never unlock on errors.
- D-Bus: zbus **5** (kept at one major version with the rest of the tree);
  use `dbus::system_bus` / `dbus::session_bus` and the uncached
  `dbus::proxy` / `property` / `set_property` helpers rather than new
  connections.
- Volume uses `wpctl`/`pactl` because PipeWire has no standard D-Bus volume API.
- UI strings are English for now; keep them in one place per component
  (a `strings` module).
- Rust edition 2024, MSRV 1.88 (let-chains, `as_chunks`).
- **Docs are bilingual:** `README.md` (English) and `README.tr.md` (Turkish)
  must describe the same features; update both together, and keep the
  `[English](README.md) | [Türkçe](README.tr.md)` switcher at the top of each.

## Gotchas

- `Cargo.toml` pins `winit-core`/`winit-common` to `=0.31.0-beta.2`:
  `iced_exdevtools 0.19.1` doesn't compile against beta.4. Remove the pins
  (and the `use … as _` lines in `koon-core/src/lib.rs`) once
  iced_layershell releases a fix. Commit `Cargo.lock`; CI builds `--locked`.
- `ipc` sockets are `$XDG_RUNTIME_DIR/koon-<name>-<WAYLAND_DISPLAY>.sock`, so
  nested test sessions don't collide with the real one.
- The panel/dock/notify are started by `start-koon-desktop --components`
  (labwc `-s`), not by labwc's `autostart`; don't add them there.
- `koon-notify` exits with status 0 if another daemon owns
  `org.freedesktop.Notifications`, so the supervisor doesn't restart it.
- Media keys call `koon-panel --ctl …` (IPC socket `panel`); without a
  running panel the command is executed directly (no OSD).
- `koon-lock` is single-instance via the IPC socket `lock`; it stays in the
  foreground until unlocked, so swayidle backgrounds it (`'koon-lock &'`).
  Test it in a nested labwc: it really locks your session.
- The PAM file is installed to `--sysconfdir` (default `/etc`), independent
  of `--prefix`, and the release tarball contains `usr/` **and** `etc/`.
- From a source checkout the session script uses `target/{release,debug}`
  binaries and a throwaway config in `$XDG_RUNTIME_DIR/koon-dev/labwc`.

## Releasing

Push a `vX.Y.Z` tag → `.github/workflows/release.yml` builds, stages with
`scripts/install.sh --prefix /usr --destdir dist/root`, checks that all six
binaries (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`,
`koon-lock`, `koon-greeter`) are there, and uploads
`koon-shell-linux-x86_64.tar.gz` (`usr/` + `etc/pam.d/koon-lock`) to the
GitHub Release. CI runs the same staging on every push. Bump
`workspace.package.version` in the root `Cargo.toml` first. If you add a
binary, update `binaries=(…)` in `install.sh` and `BINARIES` in both
workflows.
