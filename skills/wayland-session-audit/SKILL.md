---
name: wayland-session-audit
description: Audit Kōon Shell session startup, Wayfire config, environment variables, Polkit agent wiring, XDG portals, PAM lock screen, and desktop entry consistency as one unit. Use whenever touching wayfire.ini, autostart, environment, start-koon-desktop, koon-shell.desktop, koon-polkit-agent, koon-lock, greetd.toml, or packaging/tarball layouts.
---

# Wayland Session Audit (`koon-shell`)

Session regressions happen when one startup file is changed without checking the rest of the chain. Audit **all** related files together before finishing.

## 1. Files to Inspect Together
Always cross-check the complete chain:
- `usr/share/wayland-sessions/koon-shell.desktop`
- `usr/bin/start-koon-desktop`
- `usr/share/koon-shell/wayfire/wayfire.ini`
- `usr/share/koon-shell/wayfire/environment`
- `usr/share/koon-shell/wayfire/autostart`
- `usr/share/xdg-desktop-portal/koon-portals.conf`
- `etc/pam.d/koon-lock`
- `usr/share/koon-shell/greeter/greetd.toml` (when greeter/login flow is touched)

## 2. Path & Binary Consistency Check
- Check for hardcoded `/usr/bin/...` paths across `.desktop`, `autostart`, `wayfire.ini`, and `start-koon-desktop`.
- Verify `koon-shell.desktop` `Exec=` invokes the intended `start-koon-desktop` cleanly (no stray dummy wrappers or stale paths).
- Ensure `environment` follows `KEY=value` format with no quotes and no `export` keywords (if parsed directly by `start-koon-desktop`).
- Ensure every binary referenced in `autostart` or `wayfire.ini` (`koon-panel`, `koon-dock`, `koon-notify`, `koon-launcher`, `koon-lock`, `koon-polkit-agent`) exists in the packaged `usr/bin/` tree with executable permissions (`+x`).

## 3. Polkit, Lock & Portal Wiring Check
- **Polkit:** Confirm `koon-polkit-agent` is started in exactly one place (either via `start-koon-desktop` with `KOON_POLKIT_AGENT` or via `wayfire.ini` `[autostart]`) — never missing and never duplicated.
- **Lock screen:** Confirm `etc/pam.d/koon-lock` is present in the release tarball/package and matches the service name used by `koon-lock`. Confirm idle/suspend lock hooks (`before-sleep`, `lock`, timeout) reference valid `koon-lock` flags.
- **XDG Desktop & Portals:** Confirm `XDG_CURRENT_DESKTOP=Koon` is exported consistently and matches `koon-portals.conf`.
- **User dirs:** Confirm `xdg-user-dirs-update` is accounted for at session start on clean home directories (without overwriting existing user-customized `user-dirs.dirs`).

## 4. Packaging & Clean-User Safety
- Flag any risk of **hybrid installs** (e.g., if scripts expect `/usr/bin` binaries alongside `~/.local` overrides) and remind that `bootc` / immutable targets should integrate the full release tarball at image build time.
- Do not leave dead/commented conflicting autostart entries that could silently break login.
- If a required dependency (plugin, font, `polkit`, `swayidle`, etc.) is missing, log a clear stderr warning instead of failing silently into a login loop.

## 5. Required Audit Summary
End every session-related task with a concise checklist covering:
- **Changed files** and why each was touched
- **Entry point & PATH** status
- **Polkit / Lock / PAM / Portal** status
- **Post-login verification commands** for real hardware:
  - `command -v koon-polkit-agent koon-lock start-koon-desktop`
  - `echo "$XDG_CURRENT_DESKTOP"`
  - `pgrep -af "polkit|koon-"`
  - `pkexec true`
  - `loginctl lock-session`
