## Kōon Shell v0.1.8

**Kōon Settings is complete, and the shell runs better on old hardware.**

### Highlights

- **Complete Kōon Settings:** eleven pages in English and Turkish: network and Bluetooth, display and night light, sound, power, mouse and keyboard, appearance, panel, dock, startup apps, shortcuts and about.
- **TuneD power profiles:** the three profiles also work on old laptops without `/sys/firmware/acpi/platform_profile` (`throughput-performance`, `balanced`, `powersave`).
- **PipeWire buffer for old hardware:** 1024 (balanced) and 2048 samples next to 256, 512 and automatic. Applied at once and kept after a restart.
- **Performance / old hardware mode:** one switch turns blur and window animations off and cuts fades to 1 ms. Switching it off restores your own values.
- **Monitor settings in `wayfire.ini`:** resolution and scale are saved in `[output:NAME]`. Before, a change could be lost when another setting was saved.
- **Less memory:** the Appearance page no longer keeps the memory of decoded full-size wallpapers.
- **Fixed:** the session did not start under a Turkish locale (`tr_TR`).

### Notes

- **Upgrading:** `~/.config/koon/wayfire/autostart` is only copied on first login. Remove the `kanshi` line from your copy, otherwise an old profile can override the saved monitor mode. Then press **Apply** once on the Display page.
- `kanshi` is no longer used. New optional dependencies: `tuned`, `pw-metadata` (PipeWire tools) and `gsettings` (glib).
- Bluetooth devices that need a PIN can't be paired yet.
- No new build dependencies.

### Türkçe özet

**Kōon Ayarları tamamlandı ve kabuk eski donanımda daha iyi çalışıyor.**

- **Eksiksiz Kōon Ayarları:** Türkçe ve İngilizce on bir sayfa: ağ ve Bluetooth, ekran ve gece ışığı, ses, güç, fare ve klavye, görünüm, panel, dock, başlangıç uygulamaları, kısayollar ve hakkında.
- **TuneD güç profilleri:** üç profil, `/sys/firmware/acpi/platform_profile` olmayan eski dizüstülerde de çalışır.
- **Eski donanım için PipeWire tamponu:** otomatik, 256 ve 512'nin yanında 1024 (dengeli) ve 2048 örnek. Hemen uygulanır ve kalıcıdır.
- **Performans / Eski Donanım Modu:** tek anahtar blur'u ve pencere animasyonlarını kapatır. Kapatınca kendi değerleriniz geri gelir.
- **Monitör ayarları `wayfire.ini` içinde:** çözünürlük ve ölçek `[output:AD]` bölümüne kaydedilir. Önceden başka bir ayar kaydedilince kaybolabiliyordu.
- **Daha az bellek:** Görünüm sayfası, çözülen tam boy duvar kâğıtlarının belleğini artık tutmaz.
- **Düzeltildi:** oturum Türkçe yerel ayarda (`tr_TR`) başlamıyordu.

**Yükseltme:** `~/.config/koon/wayfire/autostart` dosyanızdaki `kanshi` satırını silin ve Ekran sayfasında bir kez **Uygula**'ya basın. PIN isteyen Bluetooth aygıtları henüz eşleştirilemiyor.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
