---
name: ui-design-gate
description: Enforce Kōon Shell's DESIGN.md rules, dynamic accent tokens, spacing/radius consistency, blur/animation budgets, and layer-shell exclusive-zone math on every UI change. Use whenever modifying koon-panel, koon-dock, koon-launcher, koon-notify, koon-lock, koon-polkit-agent, koon-settings, koon-welcome, or UI styles/themes.
---

# UI Design Gate (`koon-shell`)

Before completing any UI, layout, styling, or compositor appearance change in `koon-shell`, run through every gate below. Do not skip checks even for "small tweaks."

## 1. Read Source of Truth First
- Read `DESIGN.md` at the repository root before writing UI code.
- Stay strictly within **one component per task** unless the user explicitly asks for a cross-component refactor.

## 2. Color & Dynamic Theming Gate
- **No hardcoded hex colors inside component logic** (e.g., do not bake `#8AB4F8` or fixed blues into widgets).
- Use semantic tokens only (`surface-base`, `surface-elevated`, `surface-interactive`, `surface-hover`, `surface-pressed`, `border-subtle`, `border-strong`, `text-primary`, `text-secondary`, `text-muted`, `accent-primary`, `accent-on-primary`, `accent-danger`, `accent-success`, `accent-warning`).
- Ensure `accent-primary` resolves dynamically in this order:
  1. Wallpaper-extracted palette (when enabled)
  2. User preset / custom value from `shell.toml`
  3. Neutral fallback token
- Ensure text/icon contrast on top of `accent-primary` uses `accent-on-primary` (target >= 4.5:1).
- If blur is disabled or unavailable, surfaces must stay legible with the opaque fallback color.

## 3. Spacing, Typography & Radius Gate
- Use the **4px spacing grid** (`4`, `8`, `12`, `16`, `20`, `24`).
- Use `tabular-nums` for clocks, percentages, timers, and numeric telemetry so labels do not jitter.
- Apply concentric corner radii (`inner_radius = outer_radius - padding`, min `4px`).
- Enforce minimum click targets: `28px × 28px` in `koon-panel`, `36px × 36px` in settings/dialogs.

## 4. Layer-Shell & `exclusive-zone` Gate
- Whenever changing `koon-panel` or `koon-dock` height, icon size, padding, or screen-edge margin:
  - Recalculate and explicitly update Wayland layer-shell `exclusive-zone`.
  - Formula: `exclusive-zone = visual_height + edge_margin` (unless auto-hide is explicitly enabled for maximized windows).
  - Never allow `koon-dock` to overlap maximized browser text, scrollbars, or status bars by default.

## 5. Blur & Motion Budget Gate
- Kawase blur is allowed **only** on major shell surfaces (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-lock`).
- `blur_passes` must be `2` (max `3` on desktop; never `4+`). No stacked blur inside blurred surfaces. No blur on transient tooltips or fast-scrolling lists.
- Everyday UI animations must be `<= 300ms` (micro: `100–140ms`, popovers: `150–180ms`, launcher/lock/notify: `180–220ms`, window/workspace: `200–240ms`).
- Animate `opacity` and `transform` only. Never animate `blur_radius` or layout geometry per frame. No idle pulsing/breathing loops.

## 6. Performance & Visual Verification Output
- Verify no polling loops faster than `1s` (CPU/network) or `15s` (battery/disk) were introduced; pause timers when hidden or locked.
- Report a short summary at the end:
  1. Which `DESIGN.md` tokens/rules were used or changed.
  2. Exact pixel values changed (especially heights, margins, and `exclusive-zone`).
  3. Any rule intentionally bypassed and why.
  4. Prompt the user to verify visually with a screenshot (e.g., via `grim`) against a maximized browser window.
