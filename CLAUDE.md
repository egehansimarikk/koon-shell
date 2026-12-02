# koon-shell — notes for Claude Code sessions

Repo: https://github.com/egehansimarikk/koon-shell · License: GNU GPL v3.0
(`GPL-3.0-or-later`) · Package metadata lives in `[workspace.package]` of the
root `Cargo.toml`; crates inherit it with `<field>.workspace = true`.

Pure-Rust Wayland desktop shell for Kōon OS. `labwc` is the compositor
(floating windows); our components are `wlr-layer-shell` clients built with
**iced 0.14 + iced_layershell 0.19**.

## Layout

```
crates/koon-core      lib: theme, icons, .desktop parsing, launching, config,
                      IPC, D-Bus (NetworkManager/UPower/logind), audio, toplevels
crates/koon-panel     bin: top bar (Top anchor, exclusive zone = PANEL_HEIGHT)
crates/koon-dock      bin: bottom floating dock (Bottom anchor, resizes itself)
crates/koon-launcher  bin: Overlay launcher, exclusive keyboard, toggles via IPC
assets/session/       start-koon-desktop (session script), koon-desktop.desktop
assets/labwc/         rc.xml, autostart, environment, menu.xml, themerc
assets/config/        shell.toml (documented default user config)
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
```

Build deps: `pkg-config` + libxkbcommon dev headers (SCTK's build script needs
them). Wayland, xkbcommon, EGL/Vulkan are `dlopen`ed at runtime; binaries only
link libc.

## Rules

- **Colours and widget styles come from `koon_core::theme` only.** Never
  hard-code a colour in a binary crate. If you change the palette, update
  `assets/labwc/themerc` too (its header lists the mapping).
- Shared logic (anything two components could use, or anything that touches
  the system) goes in `koon-core`; binaries stay thin UI shells.
- Never block `update()`: system queries are `async` (tokio — iced is built
  with the `tokio` feature) and go through `Task::perform`. The only sync
  spawn is `launch::spawn_shell`, which returns immediately.
- Launch processes via `koon_core::launch` (detached, no zombies).
- Messages for iced_layershell need `#[to_layer_message]` **above**
  `#[derive(Debug, Clone)]`; resize with `Task::done(Message::SizeChange(..))`.
- D-Bus: zbus **5** (kept at one major version with the rest of the tree);
  use `dbus::property` / `dbus::system_bus` rather than new connections.
- Volume uses `wpctl`/`pactl` because PipeWire has no standard D-Bus volume API.
- UI strings are English for now; keep them in one place per component.
- Rust edition 2024, MSRV 1.88 (let-chains, `as_chunks`).

## Gotchas

- `Cargo.toml` pins `winit-core`/`winit-common` to `=0.31.0-beta.2`:
  `iced_exdevtools 0.19.1` doesn't compile against beta.4. Remove the pins
  (and the `use … as _` lines in `koon-core/src/lib.rs`) once
  iced_layershell releases a fix. Commit `Cargo.lock`; CI builds `--locked`.
- `ipc` sockets are `$XDG_RUNTIME_DIR/koon-<name>-<WAYLAND_DISPLAY>.sock`, so
  nested test sessions don't collide with the real one.
- The panel/dock are started by `start-koon-desktop --components` (labwc
  `-s`), not by labwc's `autostart`; don't add them there.
- From a source checkout the session script uses `target/{release,debug}`
  binaries and a throwaway config in `$XDG_RUNTIME_DIR/koon-dev/labwc`.

## Releasing

Push a `vX.Y.Z` tag → `.github/workflows/release.yml` builds, stages with
`scripts/install.sh --prefix /usr --destdir dist/root`, and uploads
`koon-shell-linux-x86_64.tar.gz` (a `usr/` tree) to the GitHub Release.
Bump `workspace.package.version` in the root `Cargo.toml` first.
