# Kōon Shell Design System (`DESIGN.md`)

Single source of truth for Kōon Shell visual language, layout tokens, motion, and compositor performance budgets across `koon-panel`, `koon-dock`, `koon-launcher`, `koon-notify`, `koon-lock`, `koon-polkit-agent`, `koon-settings`, and `koon-welcome`.

## 1. Visual Direction
- **Aesthetic:** Dark, translucent Material You 3 surface language — matching Kōon apps (Neiro, Kōon DSP, Prism, Kōon Disk).
- **Hierarchy by elevation, not heavy borders:** Separate panels, popovers, and cards using subtle surface luminance shifts and 1px inner hairlines (`border-subtle`), never thick opaque frames or harsh drop shadows.
- **Calm density:** High legibility at 1080p 100% scaling without oversized mobile-style padding.

## 2. Color Tokens (Dark Default)
All colors MUST come from semantic tokens. No hardcoded hex values inside component logic.

| Token | Value | Usage |
| :--- | :--- | :--- |
| `surface-base` | `rgba(18, 18, 22, 0.78)` | Panel, dock, launcher, and modal backdrops |
| `surface-elevated` | `rgba(28, 29, 36, 0.86)` | Popovers, menus, notification cards, dialog containers |
| `surface-interactive` | `rgba(255, 255, 255, 0.06)` | Default button/row fill, inactive chips |
| `surface-hover` | `rgba(255, 255, 255, 0.11)` | Hover state for interactive items |
| `surface-pressed` | `rgba(255, 255, 255, 0.16)` | Active/pressed feedback |
| `border-subtle` | `rgba(255, 255, 255, 0.09)` | 1px inner hairline on surfaces and cards |
| `border-glass` | `rgba(255, 255, 255, 0.13)` | Rim of glass surfaces (panel edge, dock, launcher, popovers) |
| `edge-light` | `rgba(255, 255, 255, 0.40)` | 1px lit line along the top of a floating glass surface, faded out towards the corners |
| `border-strong` | `rgba(255, 255, 255, 0.18)` | Focused input, selected item ring |
| `text-primary` | `#F4F5F8` | Primary labels, clock, headings |
| `text-secondary` | `#B0B6C6` | Secondary metadata, inactive icons, hints |
| `text-glass` | `rgba(244, 245, 248, 0.82)` | Secondary text right on the panel's glass or on a tinted selection (4.5:1 even over a white wallpaper) |
| `text-muted` | `#747B8E` | Disabled states, timestamps |
| `accent-primary` | `dynamic` (fallback: `#8AB4F8` or user preset) | Resolved at runtime: wallpaper palette ->        `shell.toml` user accent -> fallback |
| `accent-on-primary` | `auto` (contrast >= 4.5:1) | Text/icon color drawn on top of `accent-primary` |
| `accent-danger` | `#F28B82` | Destructive actions, critical battery, auth error |
| `accent-success` | `#81C995` | Connected, charging, verification passed |
| `accent-warning` | `#FDD663` | Warnings, thermal/power alerts |

*Rule:* Accent tokens should stay overridable by the user's wallpaper/theme engine later, so components must not assume blue directly.

### Glass material
Panel, dock, launcher, lock card and popovers are made of the same material (`theme::glass`, `widgets::glass`):
- **Body:** `surface-base` / `surface-elevated` with 5% of the accent mixed in, lit from above: a vertical gradient that is 7% lighter at the top (3% on the panel, which has text there). Only the colour changes, never the opacity.
- **Rim:** 1px `border-glass`; floating cards add the `edge-light` line on top.
- **Shadow** (surfaces with room around the card, none in light mode): launcher `0 16px 48px` at 55%, dock `0 4px 16px` at 36%.
- **One accent moment per surface:** in the launcher that is the search field's glow and the selected row. Tabs, tiles and keycaps stay neutral.

## 3. Typography
- **UI Font:** `Inter` (fallback: `Cantarell`, `Noto Sans`, sans-serif)
- **Mono Font:** `JetBrains Mono` (fallback: monospace) — numeric metrics, PIDs, clock if monospace option enabled
- **Scale:**
  - `text-xs`: `11px` / line-height `14px` / weight `500` (badges, compact tooltips)
  - `text-sm`: `12px` / line-height `16px` / weight `500` (panel items, captions)
  - `text-md`: `13px` / line-height `18px` / weight `400–500` (body, settings rows, notifications)
  - `text-lg`: `15px` / line-height `20px` / weight `600` (section titles, dialog headers)
  - `text-xl`: `20px` / line-height `26px` / weight `600` (launcher header, welcome title)
  - `text-display`: `48–64px` / weight `600` (lock screen clock)
- **Numbers:** Use `tabular-nums` for clocks, percentages, timers, and system monitors so text never jitters when values change.

## 4. Spacing & Layout Grid (4px Base)
- **Scale:** `4px` (`space-1`), `8px` (`space-2`), `12px` (`space-3`), `16px` (`space-4`), `20px` (`space-5`), `24px` (`space-6`).
- **Outer Screen Margins:**
  - Top panel margin: `0px` (edge-docked) or `6px` (floating mode); pick ONE default per profile.
  - Dock floating gap from bottom edge: `8px`.
- **Component Heights & Exclusive Zones:**
  - `koon-panel`: height `34px`, Wayland layer-shell `exclusive-zone = 34` (plus top margin if floating).
  - `koon-dock`: icon size `42px`, container padding `6px 8px` (`54px` visual height). `exclusive-zone` **MUST** equal `visual_height + bottom_margin` (or explicitly use auto-hide when windows maximize — never overlap maximized window text/scrollbars by default).
  - `koon-launcher`: width `600px`, max height `480px`, centered vertically at ~28% from top. Search field `52px` with `text-xl` input, rows `48px` with `36px` icon tiles, section headings `24px`, footer strip `36px`. Everything sits `8px` inside the card, so inner corners are `radius-md` (18 = 10 + 8). Backdrop dim: 26%.
  - `koon-notify`: card width `340px`, gap between cards `8px`, top-right offset `12px` below panel.
  - `koon-polkit-agent`: dialog width `420px`, modal centered.
- **Touch/Click Targets:** Minimum interactive area `28px × 28px` in the panel and `36px × 36px` in settings/dialogs.

## 5. Corner Radius (Concentric Rule)
Inner radius = `outer_radius - padding` (minimum `4px`).

- `radius-sm`: `6px` — small chips, tooltips, inline buttons
- `radius-tile`: `8px` — tiles behind app icons
- `radius-md`: `10px` — list rows, inputs, icon hover backgrounds
- `radius-lg`: `14px` — popovers, notification cards, dialog inner cards
- `radius-xl`: `18px` — `koon-dock`, `koon-launcher`, `koon-polkit-agent` outer shell
- `radius-pill`: `9999px` — active workspace indicator, switches, primary pill buttons

## 6. Blur & Transparency (Performance-First)
Wayfire blur on high-DPI or NVIDIA setups is a frequent source of frame drops. Keep it disciplined:

- **Default:** `kawase` blur only on **large shell surfaces** (`koon-panel`, `koon-dock`, `koon-launcher`, `koon-lock`).
- **Budget:**
  - `blur_passes`: `2` (max `3` on desktop; never `4+`)
  - `blur_offset`: `3.0` to `4.0`
  - **Disable blur** on small transient tooltips and high-frequency scrolling lists.
- **Low-Power / Safe Fallback:** If blur is disabled in settings or running under software rendering, surfaces must remain readable using opaque fallback (`rgba(20, 20, 24, 0.94)`).
- **No stacked blur:** Never render a blurred popover inside an already blurred full-screen surface.

## 7. Motion & Animation Rules
Short, snappy, and interruptible. Animations must never block input.

- **Easing:**
  - Enter/Expand: `cubic-bezier(0.2, 0.0, 0.0, 1.0)` (fast out, gentle settle)
  - Exit/Collapse: `cubic-bezier(0.3, 0.0, 0.8, 0.15)` (quick exit)
  - Spring-like micro-feedback (dock hover, active dot): damped spring equivalent, settle ≤ `180ms`
- **Durations:**
  - Micro hover/press/focus: `100ms – 140ms`
  - Popover / tooltip / menu open: `150ms – 180ms`
  - Launcher / lock fade-in / notification slide: `180ms – 220ms`
  - Window minimize/workspace switch (Wayfire): `200ms – 240ms`
- **Forbidden:** Animations longer than `300ms` for everyday UI, continuous idle pulsing/breathing animations, and animating `blur_radius` or layout geometry every frame. Animate `opacity` and `transform` (scale/translate) whenever possible.

## 8. Performance Rules for Shell Components
- **Zero idle polling:** No tight loops refreshing system stats faster than `1s` (network/CPU) or `15s` (battery/disk). Pause timers when the widget is hidden or screen is locked.
- **Dirty-only redraws:** Shell bars and docks must only redraw when state actually changes (clock minute/second tick, window focus event, audio volume event).
- **Process budget:** Keep each resident layer-shell daemon lean; do not spin up a webview/Electron process for any shell component.

## 9. Guardrails for AI Coding Agents
1. **Before editing UI:** Read this file first and reuse existing semantic tokens.
2. **One component per task:** Do not refactor `koon-panel`, `koon-dock`, and `wayfire.ini` in the same PR unless explicitly requested.
3. **Always verify visually:** After modifying layout, padding, or `exclusive-zone`, state exact pixel values changed and ask for a screenshot check against a maximized browser window.
4. **No silent fallbacks:** If a Wayfire plugin/effect or font is missing, fail visibly in logs with a readable message instead of degrading into unstyled boxes.
