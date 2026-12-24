## Kōon Shell v0.1.9

Install **`swayidle` with logind support** for automatic locking. After ten minutes idle, before suspend and on `loginctl lock-session`, `swayidle -w` runs `koon-lock --wait-locked`. It returns success only after compositor confirmation. Failure or a four-second timeout is logged and returns a nonzero status. Logind can still suspend when its delay expires. Manual `koon-lock` stays in the foreground until unlock.

**Upgrade from v0.1.8** — In `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/autostart`, replace only the block from `# Idle handling` through its closing `fi` with the block from `# Idle locking` through `fi` in `/usr/share/koon-shell/wayfire/autostart` (adjust the install prefix if needed). Keep your other entries and any custom timeout. Log out and back in.

### Türkçe özet

Otomatik kilitleme için **logind destekli `swayidle`** kurun. On dakika işlem yapılmadığında, askıya almadan önce ve `loginctl lock-session` çağrıldığında `swayidle -w`, `koon-lock --wait-locked` komutunu çalıştırır. Komut yalnızca Wayfire kilidi onayladığında başarılı olur. Hata veya dört saniyelik zaman aşımı günlüğe kaydedilir ve komut sıfırdan farklı bir kodla çıkar. Logind bekleme süresi dolduğunda sistemi yine de askıya alabilir. Elle çalıştırılan `koon-lock`, kilit açılana kadar ön planda kalır.

**v0.1.8’den yükseltme** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/autostart` dosyasında yalnızca `# Idle handling` ile başlayıp `fi` ile biten bölümü, `/usr/share/koon-shell/wayfire/autostart` dosyasındaki `# Idle locking` ile başlayıp `fi` ile biten bölümle değiştirin (kurulum dizininiz farklıysa yolu uyarlayın). Diğer girdilerinizi ve özel zaman aşımı ayarınızı koruyun. Oturumu kapatıp yeniden açın.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
