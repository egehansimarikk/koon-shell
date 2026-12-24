## Kōon Shell v0.1.10

Include `polkit-kde` in the Kōon OS Fedora image. On Debian, Ubuntu or PikaOS, install `polkit-kde-agent-1`. At login, `koon-polkit-agent` checks for a running agent with `pgrep` (procps), then looks for KDE, LXQt, GNOME and MATE in that order. It checks `PATH` and distribution-specific directories for each agent. Look for `[koon-polkit]` in `$XDG_RUNTIME_DIR/koon-desktop.log` (or `$KOON_LOG`) for the selected executable or a warning.

**Existing installations** — In `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/wayfire.ini`, replace only the old `polkit = for a in ...` line under `[autostart]` with the line below. Keep any custom agent command instead if you already manage one. Log out and back in.

```ini
polkit = exec "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
```

### Türkçe özet

Kōon OS Fedora imajına `polkit-kde` paketini ekleyin. Debian, Ubuntu veya PikaOS üzerinde `polkit-kde-agent-1` paketini kurun. Oturum açıldığında `koon-polkit-agent`, önce `pgrep` (procps) ile çalışan bir aracı olup olmadığını denetler. Ardından sırasıyla KDE, LXQt, GNOME ve MATE aracılarını arar. Her biri için `PATH` ve dağıtıma özgü dizinleri kontrol eder. Seçilen programı veya uyarıları görmek için `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasında `[koon-polkit]` ifadesini arayın.

**Mevcut kurulumlar** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/wayfire.ini` dosyasının `[autostart]` bölümünde yalnızca eski `polkit = for a in ...` satırını aşağıdaki satırla değiştirin. Kendi aracınızı zaten başlatıyorsanız özel komutunuzu koruyun. Oturumu kapatıp yeniden açın.

```ini
polkit = exec "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
```

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
