## Kōon Shell v0.1.11

Kōon now ships `koon-portals.conf`. Browser screen sharing and screenshots use wlr. GTK handles Flatpak file dialogs and settings by default.

On Fedora/Kōon OS and Debian/Ubuntu, install the required session packages `xdg-desktop-portal`, `xdg-desktop-portal-wlr` and `xdg-desktop-portal-gtk`, then log out and back in. If a backend appears missing, startup continues and logs a warning to `$XDG_RUNTIME_DIR/koon-desktop.log` (or `$KOON_LOG`).

### Türkçe özet

Kōon artık `koon-portals.conf` dosyasını kuruyor. Tarayıcıda ekran paylaşımı ve ekran görüntüsü alma işlemleri için wlr kullanılıyor. Flatpak uygulamalarındaki dosya seçimi ve ayarlar için varsayılan arka uç GTK.

Fedora/Kōon OS ve Debian/Ubuntu üzerinde oturum için gerekli `xdg-desktop-portal`, `xdg-desktop-portal-wlr` ve `xdg-desktop-portal-gtk` paketlerini kurun, ardından oturumu kapatıp yeniden açın. Bir arka uç bulunamazsa oturum açılışı devam eder ve `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasına uyarı yazılır.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
