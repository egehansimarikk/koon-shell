## Kōon Shell v0.1.4

**Works with the [koon-apps](https://github.com/egehansimarikk/koon-apps) suite, follows your wallpaper's accent colour and remembers your monitor layout.**

### Highlights

- **koon-apps integration** (optional; nothing changes without the apps):
  - Panel: power profile / GPU mode badge, pending update badge, instant replay recording dot and an `EQ` tag.
  - Quick Settings: *Graphics* and *Advanced audio settings* rows.
  - Session autostart runs `koon-clip --daemon` and `koon-wall --restore`.
- **Wallpaper accent:** the new default `accent = "auto"` follows `koon-wall` live across the shell; the five presets still pin a colour.
- **Persistent display layout:** *Apply* in Kōon Settings also saves it to `~/.config/kanshi/config` (your own profiles are kept) and reloads or starts `kanshi`.
- **Fixed:** applying a mode to virtual or nested monitors without a refresh rate.

### Notes

- **Shortcuts changed:** `Print` is now a region screenshot and `Shift+Print` full screen; `Super+V` clipboard history; `Super+Shift+R` saves the replay; reloading labwc moved to `Super+Ctrl+R`.
- **Upgrading:** `~/.config/koon/labwc/` is only seeded on first login. Merge the new `rc.xml` and `autostart` lines from `/usr/share/koon-shell/labwc/` into your copies.
- An existing `accent = "sky"` stays sky until you set `"auto"`.
- `koon-perf`, `koon-audio` and `koon-hub` publish state only while their window is open.
- New optional runtime dependencies: `kanshi`, koon-apps.
- No new build dependencies.

### Türkçe özet

**koon-apps** entegrasyonu (panelde performans / güncelleme / tekrar kaydı rozetleri ve `EQ` etiketi, yeni kısayollar), duvar kâğıdını izleyen vurgu rengi (`accent = "auto"`) ve `kanshi` ile kalıcı monitör düzeni. Kısayollar değişti: `Print` seçili alan, `Shift+Print` tam ekran, labwc yeniden yükleme `Super+Ctrl+R`. Mevcut kurulumlarda yeni `rc.xml` ve `autostart` satırlarını `~/.config/koon/labwc/` altındaki kopyalarınıza ekleyin.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
