## Kōon Shell v0.1.12

- **New look.** One glass material for panel, dock and launcher (`glass_opacity` now defaults to 0.78), a redesigned launcher, and the same controls in the welcome window, Kōon Settings and the new built-in administrator prompt (`koon-polkit-agent`; `polkit-kde` is no longer needed).
- **Login:** a wrong password no longer blocks further attempts.
- **Crashes:** the lock screen, login screen, polkit agent and `swayidle` are started again, but never in a later session.
- **D-Bus:** a burst of signals or a frozen app no longer freezes the panel.
- **Monitors:** panel and dock come back after a monitor is unplugged or switched off.
- **Locking:** failures are reported, a locked account is named as such, and after 5 seconds `Esc` gives up a hanging password check without counting as a failed login.
- **Rollbacks:** updated Wayfire files keep working with an older image.

The [README](https://github.com/egehansimarikk/koon-shell/blob/v0.1.12/README.md#whats-new-in-v0112) has the full list.

### Updating an existing installation

An update never touches your own copies of these files. Until you change them everything keeps working, but the polkit agent, `swayidle` and the login screen are not restarted after a crash.

1. `~/.config/koon/wayfire/wayfire.ini`, under `[autostart]`: replace the `polkit =` line (keep your own if you start another agent).

   ```ini
   polkit = exec ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
   ```

2. `~/.config/koon/wayfire/autostart`: replace the line `swayidle -w \` with the one below; the lines after it stay the same.

   ```sh
   ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} swayidle -w \
   ```

3. `/etc/greetd/wayfire-greeter.ini`: copy the new file over it.

   ```sh
   sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
   ```

Then log out and back in; the login screen uses its new file the next time greetd starts it. The new files are in `/usr/share/koon-shell/wayfire/`. Both lines also work after rolling back to an older version.

### Türkçe özet

- **Yeni görünüm.** Panel, dock ve başlatıcı için tek cam yüzey (`glass_opacity` varsayılanı artık 0.78), yeniden tasarlanan başlatıcı; karşılama penceresi, Kōon Ayarları ve yeni yerleşik yönetici penceresinde (`koon-polkit-agent`; `polkit-kde` artık gerekmez) aynı denetimler.
- **Giriş:** yanlış parola sonraki denemeleri artık engellemez.
- **Çökmeler:** kilit ekranı, giriş ekranı, polkit aracısı ve `swayidle` yeniden başlatılır, ama sonraki bir oturumda asla.
- **D-Bus:** yoğun sinyaller veya donmuş bir uygulama artık paneli dondurmaz.
- **Monitörler:** monitör çıkarıldığında veya kapatıldığında panel ve dock geri gelir.
- **Kilitleme:** hatalar bildirilir, kilitli hesap açıkça belirtilir ve takılan bir parola denetiminden 5 saniye sonra `Esc` ile vazgeçmek başarısız giriş sayılmaz.
- **Geri alma:** güncellenen Wayfire dosyaları eski bir imajla da çalışır.

Tam liste [README.tr.md](https://github.com/egehansimarikk/koon-shell/blob/v0.1.12/README.tr.md) dosyasında.

#### Mevcut kurulumu güncelleme

Güncelleme bu dosyaların sizdeki kopyalarına dokunmaz. Siz değiştirene kadar her şey çalışmaya devam eder, ancak polkit aracısı, `swayidle` ve giriş ekranı çökünce yeniden başlatılmaz.

1. `~/.config/koon/wayfire/wayfire.ini`, `[autostart]` bölümü: `polkit =` satırını değiştirin (başka bir aracı başlatıyorsanız kendi satırınızı koruyun).

   ```ini
   polkit = exec ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
   ```

2. `~/.config/koon/wayfire/autostart`: `swayidle -w \` satırını aşağıdakiyle değiştirin; sonraki satırlar aynı kalır.

   ```sh
   ${KOON_SUPERVISOR:+"$KOON_SUPERVISOR" --supervise} swayidle -w \
   ```

3. `/etc/greetd/wayfire-greeter.ini`: yeni dosyayı üzerine kopyalayın.

   ```sh
   sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
   ```

Ardından oturumu kapatıp yeniden açın; giriş ekranı yeni dosyasını greetd onu bir sonraki başlatışında kullanır. Yeni dosyalar `/usr/share/koon-shell/wayfire/` içindedir. İki satır da eski bir sürüme geri dönüldüğünde çalışır.

### Install

Download `koon-shell-linux-x86_64.tar.gz` (verify with the `.sha256` file) and unpack it to `/`:

```sh
sudo tar -C / -xzf koon-shell-linux-x86_64.tar.gz
```
