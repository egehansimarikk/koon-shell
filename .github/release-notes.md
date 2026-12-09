## Kōon Shell v0.1.5

**The screen powers off when idle, a low battery warns you, shortcuts are editable in Settings and Quick Settings shows the output sample rate.**

### Highlights

- **Idle power-off (DPMS):** `swayidle` locks with `koon-lock` after 10 minutes and, after 15, switches the outputs off with `wlopm`; any input wakes them. Skipped when `wlopm` is not installed.
- **Low-battery alert:** a critical desktop notification when the battery drops below 15 % while discharging. Sent once; it re-arms when charging or above 20 %.
- **Shortcuts page in Kōon Settings:** the `<keybind>` entries of `rc.xml` as a readable table (`Super + Shift + 1` → action). *Edit* rebinds a key in place, rejects invalid or duplicate keys, leaves comments and the rest of the file untouched and runs `labwc --reconfigure`. Also `koon-settings --page shortcuts`.
- **Output sample rate:** the Quick Settings *Output* row shows the default device's rate (`48 kHz`, `44.1 kHz`, `192 kHz`…).

### Notes

- **Upgrading:** `~/.config/koon/labwc/` is only seeded on first login. Merge the new idle block of `autostart` from `/usr/share/koon-shell/labwc/` into your copy to get the 15-minute screen-off.
- New optional runtime dependency: `wlopm`.
- No new build dependencies.

### Türkçe özet

10 dakikada kilit, **15 dakikada `wlopm` ile ekran kapatma** (herhangi bir giriş uyandırır), pil %15'in altına düşünce **kritik bildirim** (şarjda ya da %20 üstünde yeniden devreye girer), Kōon Ayarları'nda **Kısayollar sayfası** (`rc.xml` kısayollarını listeler, geçerlilik ve çakışma denetimiyle yerinde değiştirir, `labwc --reconfigure` çalıştırır) ve Hızlı Ayarlar'da **çıkış örnekleme hızı** (`48 kHz`, `192 kHz`…). Mevcut kurulumlarda yeni `autostart` boşta bloğunu `~/.config/koon/labwc/` altındaki kopyanıza ekleyin. Yeni isteğe bağlı bağımlılık: `wlopm`.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
