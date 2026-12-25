---
name: shell-perf-guard
description: Catch unnecessary polling, idle redraws, frame subscription leaks, expensive Wayfire blur, blocking calls on iced's update thread, and surface-resize thrashing in koon-shell. Use whenever modifying koon-panel, koon-dock, koon-notify, koon-launcher, koon-lock, koon-core::anim, koon-core::dbus, koon-core::perf, or assets/wayfire/wayfire.ini.
---

# Shell Performance Guard (`koon-shell`)

Keep idle CPU near 0 % and frame pacing smooth on both NVIDIA/high-DPI laptops and older hardware. Audit every change to resident daemons (`koon-panel`, `koon-dock`, `koon-notify`), overlays (`koon-launcher`, `koon-lock`), animations, D-Bus watchers, and Wayfire effects against the checks below.

## 1. Frame Subscription & Idle Redraw Gate (`koon_core::anim`)
- **`anim::frames` must stop when idle:** Verify `anim::frames(any_tween_animating, Message::Frame)` receives a boolean that returns `false` once all tweens settle. Never leave an unconditional `window::frames()` or `time::every` driving animations.
- **Real frame deltas only:** Springs must integrate the actual elapsed delta from `Message::Frame(Instant)`. Never assume a fixed 60 Hz step.
- **No decorative idle loops:** Do not introduce continuous pulsing, breathing, spinning, or shimmer animations on resident surfaces (`koon-panel`, `koon-dock`, `koon-notify`).
- **Light mode compliance:** Check `anim::light()` for decorative motion so `[appearance].performance_mode` skips non-essential animations without breaking functional transitions (closing animations must still settle through frames so surfaces are removed cleanly).
- **Draw-time transforms only:** Animate `opacity`, `scale`, and `translate` via `anim::transform` / `anim::opacity`. Never animate layout padding, margins, font sizes, or `blur_radius` per frame.

## 2. Polling & Event-Driven D-Bus Gate
- **Prefer streams/signals over polling:**
  - Notifications & DND: use `dbus::notify_center::stream` (`NameOwnerChanged` + signals), never poll `Get`/`Count`.
  - System tray (SNI): use `dbus::tray::stream` on the shared `org.kde.StatusNotifierWatcher` / host connection.
  - Config reloads: subscribe to `dbus::shell::reload_stream` instead of watching or re-reading `shell.toml` on a timer.
  - Accent / light mode: subscribe to `accent::stream` and `perf::stream`.
- **When polling is unavoidable (e.g., `wpctl`/sysinfo/battery):**
  - Network/CPU telemetry: `>= 1s` interval.
  - Battery/disk/thermal: `>= 15s` interval.
  - Pause timers when the popover/drawer is closed, hidden, or the session is locked (`koon-lock`).
- **No connection leaks:** Reuse `dbus::system_bus()` / `dbus::session_bus()` and the uncached `dbus::proxy` / `property` / `set_property` helpers instead of opening new D-Bus connections per refresh.
- **BlueZ discovery hygiene:** Every `bluetooth::start_discovery` must have a matching `stop_discovery` on scan timeout, Back navigation, and Quick Settings close.

## 3. Non-Blocking `update()` Gate
- **Never block iced's `update()`:** No synchronous filesystem walks, subprocess waits, PAM calls, or D-Bus round-trips inside `update()` or `view()`.
- Route async I/O through `Task::perform` (tokio).
- Route blocking work (PAM, greetd socket, `config::save_patch`, `wayfire::edit`) through `tokio::task::spawn_blocking`.
- Only `launch::spawn_shell` is allowed synchronously because it detaches and returns immediately.

## 4. Surface Resizing & Input Region Gate
- **No per-frame `SizeChange`:**
  - `koon-panel` Quick Settings must grow its surface immediately and shrink only *after* the card's height spring (`anim::clip_height`) has settled.
  - Self-sizing surfaces (Quick Settings, tray menu, toast stack) must keep row height constants synchronized between `view()` and the height calculator.
- **Dock geometry discipline:** `koon-dock` uses an oversized surface with `Message::SetInputRegion`. Keep `Dock::input_region` tight (card only, full surface only while the context menu is open, 2 px reveal strip while intelli-hidden) so invisible surface areas do not intercept pointer events or trigger needless hover redraws.
- **Overlays close cleanly:** Full-screen/overlay surfaces (`koon-launcher`, Quick Settings) use `anim::Entrance` (opaque slide) and release focus immediately on close rather than fading out across the whole screen.

## 5. Wayfire Blur & Compositor Effects Gate (`assets/wayfire/wayfire.ini`)
- **Blur budget:** `kawase` blur only on major shell surfaces (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-lock`).
  - `blur_passes`: `2` (max `3`; never `4+`).
  - Never blur transient tooltips or rapidly scrolling lists.
  - Never stack blur inside an already blurred full-screen surface.
- **Light mode sync:** Verify `perf::sync_compositor` / `wayfire::set_light_effects` saves and restores the user's blur/animate values via `koon_core::wayfire` (in-place `flock`-locked edit, never rename over `wayfire.ini`).
- **Keep `wayfire.ini` edits minimal:** Every edit causes Wayfire to re-apply output configuration. Do not write `wayfire.ini` inside tight loops or on every slider tick.

## 6. Required Verification Output
After finishing a change touching any audited area, run:
```sh
cargo check --workspace
cargo clippy --workspace --all-targets -- -D warnings
```
And report:
1. **Polling / D-Bus:** any timers added or removed, and their exact intervals.
2. **Frames & Animations:** confirm `anim::frames` goes `false` when idle and no layout/`blur_radius` is animated.
3. **Blocking / Surface Resizes:** confirm no blocking calls in `update()` and no per-frame `SizeChange`.
4. **Live check command for real hardware:**
   ```sh
   pidstat -u 1 5 -C "koon-panel|koon-dock|koon-notify|koon-launcher"
   ```
   (or `top -b -n 2 -d 1 | grep koon-` if `sysstat` is not installed) to confirm idle CPU stays ~0–1 %.
