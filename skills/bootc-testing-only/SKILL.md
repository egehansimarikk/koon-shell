---
name: bootc-testing-only
description: Guard Kōon OS bootc image builds so changes target only the :testing channel and never promote to :stable, :latest, or ISO builds prematurely. Use whenever modifying koon-os recipes, Containerfiles, build scripts, component version pins (koon-shell, koon-kernel), or .github/workflows/build.yml, promote-stable.yml, and build-iso.yml.
---

# Bootc Testing-Only Guard (`koon-os`)

`koon-os` uses a two-channel image-based model (`testing` and `stable`, with `:latest` aliased to `:stable`). All unverified changes, new component releases, and experimental fixes must land on `:testing` first and be verified on real hardware via `bootc switch`.

## 1. Hard Channel Boundaries
- **Allowed target:** `ghcr.io/egehansimarikk/koon-os-<edition>:testing` (e.g., `koon-os-shell:testing`).
- **Forbidden without explicit user approval:**
  - Promoting, re-tagging, or pushing `:stable` or `:latest`.
  - Modifying or triggering `.github/workflows/promote-stable.yml`.
  - Modifying or triggering `.github/workflows/build-iso.yml` (ISOs are built from `stable` only).
- **Edition isolation:** When testing a single edition (e.g., `koon-os-shell`), leave the other editions (`kde`, `gnome`, `cosmic`) untouched unless the change is explicitly shared (e.g., `koon-kernel`).

## 2. Clean Image Integration (No Hybrid Overrides)
- Integrate prebuilt release archives (such as `koon-shell-linux-x86_64.tar.gz`) cleanly at image build time into the full `usr/` and `etc/` layout (e.g., `/usr/bin/*`, `/usr/share/wayland-sessions/`, `/usr/share/koon-shell/`, `/etc/pam.d/koon-lock`).
- Support explicit version pinning (build arg / variable such as `KOON_SHELL_VERSION` or `KERNEL_VERSION`) when updating components so rollbacks and reproducible builds stay straightforward.
- Do **not** recommend `~/.local` hybrid overrides on immutable `bootc` systems as a substitute for a `:testing` image build.
- Verify critical runtime pieces are present in the recipe:
  - Executable permissions (`+x`) on binaries in `/usr/bin/`.
  - Matching `.desktop` session `Exec=` paths.
  - Required system helpers/packages (e.g., `xdg-user-dirs` for clean home directories, PAM files in `/etc/pam.d/`).

## 3. Workflow & Pre-Push Verification
Before finishing any `koon-os` change:
1. Confirm `.github/workflows/build.yml` pushes only the `:testing` tag for the intended edition(s) and does not touch `:stable` or `:latest`.
2. Check that `promote-stable.yml` and `build-iso.yml` were not modified or dispatched.
3. Run available syntax/YAML/shell validation checks on modified scripts and workflows (e.g., `bash -n`, `actionlint` if installed).

## 4. Required Real-Hardware Verification Output
End every task with:
1. **Exact diff summary:** which recipes, workflows, or version pins changed.
2. **Channel safety confirmation:** explicitly state that `:stable`, `:latest`, `promote-stable.yml`, and `build-iso.yml` were untouched.
3. **Switch & check commands** for real hardware:
   ```sh
   sudo bootc switch ghcr.io/egehansimarikk/koon-os-shell:testing
   sudo bootc status
   ```
   (Remind the user to keep any prior `~/.local` or `~/.config/koon/wayfire` test artifacts cleared so they do not shadow the new image, and that `sudo bootc rollback` restores the previous booted image if needed.)
