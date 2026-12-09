#!/usr/bin/env bash
# Install the Kōon shell into a prefix. Used for local installs and by the
# release workflow to stage the tarball, so the layout is defined only here.
#
#   scripts/install.sh                         # /usr/local, needs sudo
#   sudo scripts/install.sh --prefix /usr
#   scripts/install.sh --prefix /usr --destdir dist/root   # packaging
#
# Options:
#   --prefix DIR      installation prefix            (default: /usr/local)
#   --sysconfdir DIR  system config dir for pam.d    (default: /etc)
#   --destdir DIR     staging root prepended to all paths (default: none)
#   --bin-dir DIR     where the built binaries are   (default: target/release)
#   --uninstall       remove previously installed files

set -euo pipefail

repo="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
prefix=/usr/local
sysconfdir=/etc
destdir=""
bin_dir="$repo/target/release"
uninstall=0

while (( $# )); do
    case "$1" in
        --prefix) prefix="$2"; shift 2 ;;
        --sysconfdir) sysconfdir="$2"; shift 2 ;;
        --destdir) destdir="$2"; shift 2 ;;
        --bin-dir) bin_dir="$(cd "$2" && pwd)"; shift 2 ;;
        --uninstall) uninstall=1; shift ;;
        -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
        *) echo "unknown option: $1" >&2; exit 2 ;;
    esac
done

root="${destdir%/}$prefix"
etc_root="${destdir%/}$sysconfdir"
binaries=(koon-panel koon-dock koon-launcher koon-notify koon-lock koon-greeter koon-welcome koon-settings)

# source → destination (relative to $root), and mode
manifest=(
    "assets/session/start-koon-desktop|bin/start-koon-desktop|755"
    "assets/session/koon-desktop.desktop|share/wayland-sessions/koon-desktop.desktop|644"
    "assets/labwc/rc.xml|share/koon-shell/labwc/rc.xml|644"
    "assets/labwc/autostart|share/koon-shell/labwc/autostart|644"
    "assets/labwc/environment|share/koon-shell/labwc/environment|644"
    "assets/labwc/menu.xml|share/koon-shell/labwc/menu.xml|644"
    "assets/labwc/themerc|share/koon-shell/labwc/themerc|644"
    "assets/labwc/themerc|share/themes/Koon-Dark/labwc/themerc|644"
    "assets/config/shell.toml|share/koon-shell/shell.toml|644"
    "assets/kitty/kitty.conf|share/koon-shell/kitty/kitty.conf|644"
    "assets/greeter/greetd.toml|share/koon-shell/greeter/greetd.toml|644"
    "assets/greeter/labwc-greeter.xml|share/koon/labwc-greeter.xml|644"
    "assets/session/koon-welcome.desktop|share/applications/koon-welcome.desktop|644"
    "assets/applications/koon-settings.desktop|share/applications/koon-settings.desktop|644"
    "assets/icons/koon-logo.svg|share/icons/hicolor/scalable/apps/koon-logo.svg|644"
    "LICENSE|share/licenses/koon-shell/LICENSE|644"
    "README.md|share/doc/koon-shell/README.md|644"
    "README.tr.md|share/doc/koon-shell/README.tr.md|644"
)

# source → destination (relative to $etc_root), and mode. PAM only reads
# /etc/pam.d, so this ignores --prefix.
etc_manifest=(
    "assets/pam/koon-lock|pam.d/koon-lock|644"
)

if (( uninstall )); then
    for b in "${binaries[@]}"; do rm -fv "$root/bin/$b"; done
    for line in "${manifest[@]}"; do
        IFS='|' read -r _ dst _ <<<"$line"
        rm -fv "$root/$dst"
    done
    for line in "${etc_manifest[@]}"; do
        IFS='|' read -r _ dst _ <<<"$line"
        rm -fv "$etc_root/$dst"
    done
    rmdir --ignore-fail-on-non-empty \
        "$root/share/koon-shell/labwc" "$root/share/koon-shell/greeter" "$root/share/koon-shell" \
        "$root/share/koon" \
        "$root/share/themes/Koon-Dark/labwc" "$root/share/themes/Koon-Dark" \
        "$root/share/licenses/koon-shell" "$root/share/doc/koon-shell" 2>/dev/null || true
    exit 0
fi

for b in "${binaries[@]}"; do
    if [[ ! -x "$bin_dir/$b" ]]; then
        echo "missing $bin_dir/$b — run 'cargo build --release' first" >&2
        exit 1
    fi
done

for b in "${binaries[@]}"; do
    install -Dm755 "$bin_dir/$b" "$root/bin/$b"
done
for line in "${manifest[@]}"; do
    IFS='|' read -r src dst mode <<<"$line"
    install -Dm"$mode" "$repo/$src" "$root/$dst"
done
for line in "${etc_manifest[@]}"; do
    IFS='|' read -r src dst mode <<<"$line"
    install -Dm"$mode" "$repo/$src" "$etc_root/$dst"
done

echo "Kōon shell installed to $root (PAM service in $etc_root/pam.d)"
