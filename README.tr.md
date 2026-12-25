[English](README.md) | [Türkçe](README.tr.md)

# Kōon Shell

[![License: GPL v3](https://img.shields.io/badge/License-GPLv3-blue.svg)](https://www.gnu.org/licenses/gpl-3.0)
[![CI](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml/badge.svg)](https://github.com/egehansimarikk/koon-shell/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/egehansimarikk/koon-shell)](https://github.com/egehansimarikk/koon-shell/releases)

Kōon OS için saf Rust ile yazılmış, modüler ve hafif bir Wayland masaüstü kabuğu.

Pencereleri tam animasyonlu, yüzen (floating) bir Wayland compositor olan [Wayfire](https://wayfire.org/) yönetir (zoom açılış/kapanış, squeezimize, Kawase blur, expo, küp ve 3B pencere değiştirici). Panel, dock, uygulama başlatıcı, bildirim merkezi, kilit ekranı ve giriş ekranı ise `wlr-layer-shell` ve `ext-session-lock-v1` protokolleriyle çalışan bağımsız Rust programlarıdır ([iced](https://iced.rs) + [iced_layershell](https://github.com/waycrate/exwlshelleventloop) / iced_sessionlock). Hepsi ortak **Kōon Dark** temasını kullanır.

v0.1.1 ile birlikte kabuk dış masaüstü yardımcılarına ihtiyaç duymaz: mako yerine `koon-notify`, swaylock yerine `koon-lock`, SDDM/GDM yerine `koon-greeter` (greetd için) gelir.

```
┌──────────────────────────────────────────────────────────────────────┐
│ ◐  Firefox — Kōon OS        Çar 2 Ara  14:05     🔔2  🔊 45% 📶 Ev  ⏻ │ ← koon-panel
│                                              ╭──────────────────────╮ │
│                                              │ 👤 Egehan · Çarşamba  │ │ ← Hızlı Ayarlar
│  ╭──────────────────────╮                    │ [Wi-Fi ›][Bluetooth ›]│ │   (sistem alanına
│  │ 🔍 Search apps…       │ ← koon-launcher    │ [Rahatsız][Dengeli   ]│ │    tıklayın)
│  │ ▸ Firefox             │                    │ 🔊 ━━━━━━━━○──── 45%  │ │
│  │   Files               │                    │ 🎧 Çıkış: FiiO K3   › │ │
│  ╰──────────────────────╯                    │ ♫ Şarkı — Sanatçı ⏮⏯⏭ │ │
│                                              │ 🔋 82%          🔒 ⏻  │ │
│                                              ╰──────────────────────╯ │
│                      ╭─────────────────────╮                          │
│                      │ 🔊 ━━━━━━━━━━──── 60 │ ← OSD (ses/parlaklık)     │
│                      ╰─────────────────────╯                          │
│                  ╭─────────────────────────────────╮                  │
│                  │  📁  🌐  ⌨  📝  ▏ ⋮⋮⋮           │ ← koon-dock       │
│                  ╰──────────•──────────────────────╯                  │
└──────────────────────────────────────────────────────────────────────┘
```

## v0.1.12’deki yenilikler

Kabuğun tamamı için yeni bir görünüm ve bir parçası aksadığında kendini toparlayan bir oturum. Kōon Shell’i zaten kullanıyorsanız [Mevcut kurulumu güncelleme](#mevcut-kurulumu-güncelleme) bölümüne bakın.

- **Kōon'un kendi yönetici penceresi.** `koon-polkit-agent` artık Kōon tasarımlı bir polkit kimlik doğrulama aracısı: ne çalışacağını, hangi programın istediğini ve kimin onayladığını gösterir; parola alanında göster/gizle düğmesi, Enter/Esc desteği, açık hata iletileri, tek kullanımlık kod ve parmak izi yönlendirmeleri vardır. `polkit-kde` ve `procps` artık gerekmez; yalnızca tek aracı kurulu olsun diye `polkit-kde` paketini imajdan çıkarın. Var olan `wayfire.ini` içindeki `polkit =` satırı çalışmaya devam eder. Başka bir aracı kullanmak için `~/.config/koon/wayfire/environment` dosyasına `KOON_POLKIT_AGENT=/aracı/yolu` yazın.
- AccountsService profil resimleri (uzantısı olmayan dosyalar) yeniden görünür.
- Yeni ev dizinlerinde `~/Masaüstü`, `~/İndirilenler`… klasörleri oturum açılırken oluşturulur (`xdg-user-dirs-update`).
- **Yeni görünüm.** Nötr koyu yüzeyler, tek vurgu rengi, ince kenar çizgileri, daha kısa animasyonlar ve Inter yazı tipi (Inter kurulu değilse Cantarell ya da Noto Sans; seçim günlüğe yazılır). Vurgu renginin üzerindeki yazı her zaman okunur, görünmeyecek kadar koyu bir vurgu rengi açılır.
- `shell.toml` içinde **yeni görünüm ayarları**: `accent` artık her `#rrggbb` değerini kabul eder, `blur = false` yalnızca bulanıklığı kapatır (yüzeyler neredeyse opak olur), `font` arayüz yazı tipini seçer. Varsayılan `glass_opacity` 0.78 oldu; duvar kâğıdı rengi yokken `auto`, `#38bdf8` yerine `#8ab4f8` kullanır. Kendi değerleriniz geçerliliğini korur.
- Duvar kâğıdı vurgusu dosya değişikliği olaylarıyla izlenir; önceden her bileşen dosyayı 2 saniyede bir denetliyordu.
- **Yeniden çizilen dock.** 54 px'lik çubukta 42 px simgeler ve altında 8 px boşluk (62 px yer ayırır, ekranı kaplayan pencereler dock'un üstünde biter); çalışan uygulamalar için nokta, odaktaki için vurgu renginde çizgi, daha sakin bir fare dalgası ve tek kısa başlatma sıçraması. Orta tık yeni pencere açar. Dock artık yalnızca başlığı değişen pencereler için yeniden çizilmez (boştaki masaüstünde işlemci kullanımının nedeni buydu) ve kartın yanındaki tıklamalar arkadaki pencereye ulaşır. `icon_size` varsayılanı 42 oldu (önceden 44).
- **Yeniden çizilen üst çubuk ve Hızlı Ayarlar.** Ağ, ses ve pil, Hızlı Ayarlar'ı açan tek bir kapsülde toplandı; Wi-Fi simgesi sinyal gücünü, pil simgesi doluluğu gösterir, adlar ve sayılar Hızlı Ayarlar'dadır. Güç düğmesi de oraya taşındı. Çubuktaki her hedef 28 px, Hızlı Ayarlar'daki düğmeler 36 px yüksekliğindedir. Ses / parlaklık OSD'si küçüldü, yumuşakça belirip kaybolur ve yeni seviyeye kayar.
- **Panel artık yoklama yapmaz.** Saat, ses, ağ ve pil olaylarla izlenir (`timerfd`, `pactl subscribe`, NetworkManager ve UPower sinyalleri). Önceden her saniye yeniden çizilir ve 3 saniyede bir `wpctl` başlatırdı. `status_interval_secs` yalnızca `pactl` yokken geçerlidir.
- **Wayfire'da daha az bulanıklık.** `wayfire.ini` yalnızca panelin, dock'un ve başlatıcının arkasını bulanıklaştırır; hiçbir pencere animasyonu 240 ms'den uzun değildir. Var olan `~/.config/koon/wayfire/wayfire.ini` kendi değerlerini korur; uymak için `[blur]` altında `blur_by_default = app_id is "koon-panel" | app_id is "koon-dock" | app_id is "koon-launcher"` yazın.
- **Panel, dock ve başlatıcı için tek cam.** Üçü de vurgu rengiyle hafifçe renklendirilmiş, yukarıdan aydınlanan aynı yüzeyi kullanır: üst kenarı parlaktır, dock ve başlatıcıda yumuşak bir gölge de vardır. Başlatıcıda vurgu renginde hafifçe parlayan daha büyük bir arama kutusu, başlıklar altında gruplanan sonuçlar (Frequent, All apps, Actions), simge karoları ve tuşları gösteren bir alt şerit var.
- **Başlatıcı ve bildirimler yeniden çizildi.** Başlatıcı varsayılan olarak 600×480 (önceden 720×540; `[launcher]` ile hâlâ ayarlanır) ve ekranın üstünden %28 aşağıdadır. Bir sonuç, fareyle ancak işaretçi hareket edince seçilir. Bildirim baloncukları 340 px genişliğinde, metinleri kadar yüksek ve panelin 12 px altındadır; süre çubuğu kaldırıldı, bekleyen baloncuk artık saniyede on kez yeniden çizilmez. Çekmece içeriği kadar yüksektir.
- **Tek parola formu.** Kilit ekranı, giriş ekranı ve kimlik doğrulama penceresi aynı 420 px kartı, parola alanını ve durum satırını (hata, Caps Lock, PAM soruları) kullanır. Saat 64 px'tir. Kilit ekranı saati, pili, ağı ve medya oynatıcılarını her saniye yoklamak yerine olaylarla izler.
- **Kōon Ayarları:** bulanıklık için bir anahtar, kendi vurgu renginiz için bir alan, 36 px denetimler ve satırın herhangi bir yerine tıklayınca değişen anahtarlar. Görünüm, panel ve dock değişiklikleri çalışan kabuğa anında yansır; art arda yapılan değişiklikler artık birbirini ezmez. Görünüm sayfasında vurgu rengi, cam ve animasyonlar başta gelir; duvar kâğıdı önizlemeleri yüklenirken sayfa artık kaymaz.
- **Karşılama penceresi** Kōon Ayarları ile aynı yazı boyutlarını, boşlukları ve denetimleri kullanır. Paneldeki çalışma alanı noktalarının her biri 28×28 px tıklama alanına sahiptir ve işaretçi üzerindeyken belirginleşir.
- **Yanlış parola artık giriş ekranını kilitlemez.** greetd başarısız girişi iptal edilene kadar tutar; bu yüzden sonraki her deneme "a session is already being configured" yanıtını alıyordu. `koon-greeter` artık her hatadan sonra ve yeniden bağlandığında bu girişi iptal ediyor.
- **Oturumu koruyan parçalar çökünce yeniden başlatılır.** Kilit ekranı bir alt süreçte çalışır; oturum kilitliyken ölürse `koon-lock` yenisini başlatır. Önceden ekran kilitli kalıyor, kilidi açacak bir şey olmuyordu. Giriş ekranı, `koon-polkit-agent` ve `swayidle` da yeniden başlatılır (`start-koon-desktop --supervise PROGRAM`) ve artık hiçbir bileşenden beş çökmeden sonra vazgeçilmez. Eski oturumdan kalan bir program sonraki oturumda yeniden başlatılmaz; imaj geri alındığında da Wayfire dosyalarınız normal bir oturum başlatmaya devam eder.
- **Yoğun D-Bus sinyalleri artık paneli dondurmaz.** Tek bir yoğun veya donmuş uygulama (yüzlerce kez değişen bir tepsi simgesi, yanıt vermeyen bir medya oynatıcı) panelin tüm D-Bus çağrılarını kalıcı olarak durdurabiliyordu: ağ, pil, Bluetooth, tepsi. Sinyaller artık yol açtıkları sorgulardan bağımsız okunur; 10 saniye içinde yanıt vermeyen hizmet başarısız sayılır (önce parola girmeniz gerekebilecek işlemlerde 5 dakika).
- **Monitör çıkarıldığında panel ve dock geri gelir.** Bulundukları monitör kapatılınca veya çıkarılınca, monitör geri gelse bile bir sonraki oturuma kadar kayboluyorlardı. Artık birkaç saniye içinde kalan bir monitörde yeniden görünüyorlar.
- **Kilitleme artık sessizce başarısız olmaz.** Ekran kilitlenemezse, `Super+L`, Hızlı Ayarlar, başlatıcı veya boşta kilitleme fark etmeksizin kritik bir bildirim bunu söyler. `koon-lock --wait-locked` kilit açıldıktan hemen sonra da kilitler; önceden zaman aşımına uğruyordu. Kilit ekranı PAM'in neyi beklediğini gösterir (örneğin okuyucuda parmak) ve takılan bir denetimden 5 saniye sonra `Esc` ile vazgeçip parolayı yeniden girebilirsiniz; parola denetimi ayrı bir süreçte çalışır ve o anda sonlandırılır, bu yüzden başarısız giriş sayılmaz (`pam_faillock`). Çok fazla yanlış paroladan sonra hesabın kilitli olduğunu söyler. Parmak iziyle giriş açık Fedora'da `[lock]` altındaki `pam_service = "password-auth"` okuyucuyu atlar.

### Mevcut kurulumu güncelleme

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

## v0.1.11’deki yenilikler

Kōon artık `koon-portals.conf` dosyasını kuruyor. Tarayıcıda ekran paylaşımı ve ekran görüntüsü alma işlemleri için wlr kullanılıyor. Flatpak uygulamalarındaki dosya seçimi ve ayarlar için varsayılan arka uç GTK.

Fedora/Kōon OS ve Debian/Ubuntu üzerinde oturum için gerekli `xdg-desktop-portal`, `xdg-desktop-portal-wlr` ve `xdg-desktop-portal-gtk` paketlerini kurun, ardından oturumu kapatıp yeniden açın. Bir arka uç bulunamazsa oturum açılışı devam eder ve `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasına uyarı yazılır.

## v0.1.10’daki yenilikler

Kōon OS Fedora imajına `polkit-kde` paketini ekleyin. Debian, Ubuntu veya PikaOS üzerinde `polkit-kde-agent-1` paketini kurun. Oturum açıldığında `koon-polkit-agent`, önce `pgrep` (procps) ile çalışan bir aracı olup olmadığını denetler. Ardından sırasıyla KDE, LXQt, GNOME ve MATE aracılarını arar. Her biri için `PATH` ve dağıtıma özgü dizinleri kontrol eder. Seçilen programı veya uyarıları görmek için `$XDG_RUNTIME_DIR/koon-desktop.log` (veya `$KOON_LOG`) dosyasında `[koon-polkit]` ifadesini arayın.

**Mevcut kurulumlar** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/wayfire.ini` dosyasının `[autostart]` bölümünde yalnızca eski `polkit = for a in ...` satırını aşağıdaki satırla değiştirin. Kendi aracınızı zaten başlatıyorsanız özel komutunuzu koruyun. Oturumu kapatıp yeniden açın.

```ini
polkit = exec "${KOON_POLKIT_AGENT:-koon-polkit-agent}"
```

## v0.1.9’daki yenilikler

Otomatik kilitleme için **logind destekli `swayidle`** kurun. On dakika işlem yapılmadığında, askıya almadan önce ve `loginctl lock-session` çağrıldığında `swayidle -w`, `koon-lock --wait-locked` komutunu çalıştırır. Komut yalnızca Wayfire kilidi onayladığında başarılı olur. Hata veya dört saniyelik zaman aşımı günlüğe kaydedilir ve komut sıfırdan farklı bir kodla çıkar. Logind bekleme süresi dolduğunda sistemi yine de askıya alabilir. Elle çalıştırılan `koon-lock`, kilit açılana kadar ön planda kalır.

**v0.1.8’den yükseltme** — `${XDG_CONFIG_HOME:-$HOME/.config}/koon/wayfire/autostart` dosyasında yalnızca `# Idle handling` ile başlayıp `fi` ile biten bölümü, `/usr/share/koon-shell/wayfire/autostart` dosyasındaki `# Idle locking` ile başlayıp `fi` ile biten bölümle değiştirin (kurulum dizininiz farklıysa yolu uyarlayın). Diğer girdilerinizi ve özel zaman aşımı ayarınızı koruyun. Oturumu kapatıp yeniden açın.

## v0.1.8'deki yenilikler

- **Eksiksiz Kōon Ayarları:** Türkçe ve İngilizce on bir sayfa (`--page network|display|sound|power|input|appearance|panel|dock|startup|shortcuts|about`). Yeni gelenler: ses, güç, gece ışığı, dokunmatik yüzey, koyu / açık uygulama stili, başlangıç uygulamaları, bağlantı ayrıntıları ve Wi-Fi ağını unutma.
- **TuneD güç profilleri:** üç profil, `/sys/firmware/acpi/platform_profile` olmayan eski dizüstülerde de çalışır (`throughput-performance`, `balanced`, `powersave`).
- **Eski donanım için PipeWire tamponu:** otomatik, 256 ve 512'nin yanında 1024 (dengeli) ve 2048 örnek. Hemen uygulanır ve yeniden başlatınca korunur.
- **Performans / Eski Donanım Modu:** Görünüm sayfasındaki tek anahtar blur'u ve pencere animasyonlarını kapatır, solmaları 1 ms'ye indirir. Kapatınca kendi değerleriniz geri gelir.
- **Monitör ayarları `wayfire.ini` içinde:** çözünürlük ve ölçek, `kanshi` olmadan `[output:AD]` bölümüne kaydedilir. Mevcut `autostart` dosyanızdaki [`kanshi` satırını silin](#monitör-düzeni).
- **Daha az bellek:** Görünüm sayfası, çözülen tam boy duvar kâğıtlarının belleğini artık tutmaz.
- **Düzeltildi:** oturum Türkçe yerel ayarda (`tr_TR`) başlamıyordu.

## v0.1.7'deki yenilikler: Wayfire

- **labwc'nin yerini Wayfire aldı.** Oturum `wayfire -c ~/.config/koon/wayfire/wayfire.ini` ile başlar ve labwc'ye ait tüm dosyalar kaldırıldı (`rc.xml`, `menu.xml`, `themerc`, labwc giriş ekranı yapılandırması). Yeni `assets/wayfire/wayfire.ini` yalnızca `wayfire` paketiyle gelen eklentileri yükler. Zoom açılış/kapanış ve squeezimize küçültme animasyonlarını (200 ms, açılışta 300 ms), pencerelerin ve Kōon panel, dock, açılır pencereler ve başlatıcının arkasında Kawase blur'u (2 tur, ofset 4), 250 ms'lik çalışma alanı (`vswitch`) ve `expo` geçişlerini ve Kōon paletindeki başlık çubuklarını ayarlar. İsteğe bağlı `pixdecor` ve `winshadows` eklentileri kuruluysa ilk girişte yuvarlak köşeler ve pencere gölgeleri için bunlara geçilir.
- **Kısayollar artık Wayfire bağlamaları:** başlatıcı için `Super`'e dokunun. `Super+Tab` tüm çalışma alanlarını (`expo`), `Super+W` tüm pencereleri (`scale`) gösterir, `Alt+Tab` 3B değiştiriciyi açar, `Super+Ctrl+←/→` çalışma alanını değiştirir. Kōon Ayarları'nın **Kısayollar** sayfası `wayfire.ini` içindeki `[command]` bağlamalarını ve eklenti tetikleyicilerini listeler ve yeniden atar. Wayfire dosyayı izlediği için değişiklikler yeniden yükleme komutu olmadan hemen uygulanır. Fare ayarları ve klavye düzeni de aynı yolla `[input]` bölümüne yazılır.
- **Oturum:** masaüstü girdisi artık `koon-shell.desktop` (oturum kimliği `koon-shell`). Oturumu Kapat, Wayfire'a SIGTERM gönderir (`$KOON_WAYFIRE_PID`). Giriş ekranı kiosk modunda bir Wayfire içinde çalışır (`wayfire-greeter.ini`: yalnızca `autostart`, kısayol yok). Eski `~/.config/koon/labwc/environment` dosyanız (dil, duvar kâğıdı) ilk Wayfire girişinde taşınır.
- **Animasyonlar:** başlatıcı kartı ve Hızlı Ayarlar 130 ms'de (ease-out) tam opaklıkta kayarak açılır, bu yüzden hayalet görüntü (ghosting) oluşmaz. Anında kapanırlar ve klavye ile fare odağını hemen bırakırlar. Başlatıcıdaki seçim vurgusu satırlar arasında kayar. Dock'un üzerine gelince büyüme ve açılışta zıplama animasyonları korunur.
- **Hafif mod:** yazılımsal çizimde (llvmpipe/softpipe, `LIBGL_ALWAYS_SOFTWARE`, GPU render düğümü yok) veya `power-saver` profilinde kabuk animasyonlarını hızlı (azaltılmış hareket) saatle oynatır ve dock'un dalga ile zıplama efektlerini atlar. Panel ayrıca Wayfire'ın blur'unu ve pencere animasyonlarını kapatır, sonra sizin değerlerinizi geri yükler.
- **Bilinen eksik:** Wayfire 0.11'de `ext-workspace-v1` yok; bu yüzden çalışma alanı hapları gizli kalır.

## v0.1.6'daki yenilikler

- **Başlatıcı daemon'u:** `koon-launcher --daemon` (autostart başlatır) `.desktop` kayıtları ve simgeler önbellekte, gizli olarak bellekte kalır; `Super` yalnızca kartı gösterir. Uygulama dizinleri yalnızca değişince yeniden okunur; `SIGUSR1` de aç/kapat yapar.
- **Kitty ve Nautilus varsayılanları:** `Super+Enter` `kitty`, `Super+E` `nautilus` açar. Kōon renklerinde bir `kitty.conf` (JetBrains Mono Nerd Font, %92 opaklık, vurgu renginde imleç ve seçim) yoksa ilk girişte `~/.config/kitty/` altına kopyalanır.
- **Koon-Dark pencere teması:** `#0b0e17` başlık çubuğu ve `#38bdf8` aktif pencere kenarlığı.
- **Ekran görüntüsü, pano ve gece ışığı:** koon-apps kurulu değilse `Print` alanı seçip `satty`'de açar (`grim` + `slurp`); `Super+V` `cliphist` seçicisine (fuzzel / wofi / bemenu) döner; autostart `cliphist store` ve `wlsunset` çalıştırır.
- **Hibrit grafik:** `WLR_DRM_DEVICES` tanımlı değilse oturum açılış GPU'sunda (tümleşik `i915` / `amdgpu`) çizim yapar.
- **Panel:** değişmeyen durum okumaları artık yeniden çizim tetiklemez.

## v0.1.5'teki yenilikler

- **Boşta ekran kapatma:** 15 dakika boşta kalınca `swayidle`, `wlopm` ile ekranları kapatır (herhangi bir giriş uyandırır); ekran 10 dakikada kilitlenir.
- **Düşük pil uyarısı:** pil %15'in altına düşünce bir kez kritik bildirim (şarjda ya da %20 üstünde yeniden devreye girer).
- Kōon Ayarları'nda **Kısayollar sayfası:** `rc.xml` kısayolları okunur tabloda; geçerlilik ve çakışma denetimiyle yerinde tuş değiştirme, ardından `labwc --reconfigure`.
- Hızlı Ayarlar **Çıkış** satırında **örnekleme hızı** (`48 kHz`, `192 kHz`…).

## v0.1.4'teki yenilikler

- **[koon-apps](#koon-apps-entegrasyonu) entegrasyonu:** performans, ses, güncelleme ve anlık tekrar için panel rozetleri; tüm kabukta duvar kâğıdı vurgu rengi (yeni varsayılan `accent = "auto"`).
- **Yeni kısayollar:** `Print` seçili alan, `Shift+Print` tam ekran görüntüsü alır; `Super+V` pano geçmişini açar, `Super+Shift+R` tekrarı kaydeder; labwc'yi yeniden yükleme `Super+Ctrl+R` oldu.
- **[Monitör düzeni](#monitör-düzeni) kalıcı:** Ekran sayfası düzeni `kanshi` profili olarak kaydeder.

## v0.1.3'teki yenilikler

- **Yeni `koon-settings` uygulaması (Kōon Ayarları).** Kōon Dark cam tasarımlı, sol kenar çubuğunda yedi sayfası olan bir pencere. Hızlı Ayarlar başlığındaki **dişli** ikonundan, launcher'dan ya da dock'tan (`koon-settings.desktop`) veya `koon-settings --page <appearance|panel|dock|display|shortcuts|network|about>` komutuyla açılır. Zaten açıksa ikinci başlatma açık pencereyi öne getirir.
  - **Görünüm:** `/usr/share/backgrounds`, `/usr/share/wallpapers` ve `~/.local/share/wallpapers` klasörlerindeki duvar kağıtlarının küçük önizlemeleri, dosya seçici (`zenity` / `kdialog`) veya elle yazılan yol. Duvar kağıdı anında değişir (`swaybg`) ve `KOON_WALLPAPER` olarak kaydedilir. Ayrıca vurgu rengi paletleri (Kōon Sky `#38bdf8`, Indigo, Emerald, Rose, Amber), cam opaklığı (%50–95) ve animasyon modu (Akıcı, Hızlı, Azaltılmış hareket).
  - **Panel ve Bildirimler:** 24/12 saat, saniye ve tarih gösterimi; üst çubuk modül anahtarları (çalışma alanları, sistem tepsisi, pil yüzdesi, ağ, ses); Rahatsız Etme; bildirim ekranda kalma süresi (3–10 sn) ve bildirim köşesi (sağ üst / sağ alt).
  - **Dock:** simge boyutu (36–64 px), dalga büyütmesi, akıllı gizlenme ve sabitlenmiş uygulamalar (yukarı / aşağı taşı, kaldır).
  - **Kısayollar:** labwc `rc.xml` içindeki `<keybind>` tanımları okunaklı bir tabloda (`Super + Shift + 1` → eylem); **Düzenle** bir tuşu yerinde değiştirir (yorumlar ve geri kalan her şey olduğu gibi kalır) ve `labwc --reconfigure` çalıştırır.
  - **Ekran ve Giriş:** `wlr-randr` ile monitör başına çözünürlük, yenileme hızı ve ölçek (çalışan oturum için); klavye düzeni (TR / US); doğal kaydırma ve fare hızı (labwc `rc.xml`).
  - **Ağ ve Bluetooth:** Wi-Fi aç/kapat, mevcut bağlantı, şifre sorulan ağ listesi; Bluetooth aç/kapat, eşleşmiş cihazlar (bağlan / bağlantıyı kes / unut) ve eşleştirmeli 30 sn'lik cihaz arama.
  - **Hakkında:** Kōon OS ve `koon-shell` sürümü, donanım özeti (sistem, çekirdek, işlemci, ekran kartı, bellek), Secure Boot MOK kartı (şifre `koonos`; tek tıkla terminalde `ujust enroll-secure-boot-key` çalışır) ve GitHub / Ko-fi / Kreosus bağlantıları.
- **Canlı yapılandırma yenileme.** Ayarlar `~/.config/koon/shell.toml` dosyasına anahtar anahtar yazılır (yorumlarınız korunur), ardından oturum D-Bus'ında `org.koon.Shell.ReloadConfig` sinyali yayınlanır. Çalışan panel, dock ve bildirim merkezi değişikliği yeniden oturum açmadan hemen uygular. Elle yaptığınız bir değişikliği uygulamak için `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig` ya da `koon-panel --ctl reload-config` çalıştırın.
- **Rahatsız Etme uçtan uca çalışıyor.**
  - `koon-notify` artık kendi D-Bus adını **`org.koon.Notify`** (`/org/koon/Notify`) her zaman alır. Bu arayüzde `GetDoNotDisturb`, `SetDoNotDisturb`, `ToggleDoNotDisturb` metotları ve `DoNotDisturbChanged` sinyali var.
  - `org.freedesktop.Notifications` adını başka bir sunucu (plasmashell, mako…) tutuyorsa koon-notify artık kapanmıyor: Rahatsız Etme ve çekmece çalışmaya devam eder, diğer sunucu çekilince bildirimleri devralır.
  - Panel servisi canlı izler (ad sahibi değişiklikleri ve sinyaller). Bu yüzden Hızlı Ayarlar kutucuğu *Unavailable* yerine Açık / Kapalı gösterir; koon-notify sonradan başlasa ya da yeniden başlasa da öyle kalır.
  - Rahatsız Etme açıkken üst çubukta hafif vurgu parıltısı üzerinde üstü çizili bir zil görünür. Yeni bildirimler yalnızca çekmeceye gider; kritik olanlar yine açılır.
  - Durum, oturumlar arasında `~/.local/state/koon-shell/dnd-state.json` dosyasında saklanır.
  - Oturum betiği koon-notify'ı panelden önce başlatır.
- **Her yerde akıcı 60–144 FPS animasyonlar.** Yeni ortak animasyon motoru (`koon_core::anim`), değerleri **sönümlü yay fiziğiyle** (sertlik/sönüm; gerçek kare süresi üzerinden kapalı formda çözülür) ve yumuşak `cubic-bezier(0.22, 1, 0.36, 1)` eğrisiyle hareket ettirir; açılış, kapanış ve boyut geçişleri yaklaşık 280–360 ms'de oturur. Hareket 60 Hz ve 144 Hz ekranlarda birebir aynıdır (kare atlansa bile), hareket sırasında hedef değişirse ivme korunur ve hiçbir yerde sabit 16 ms adım varsayılmaz. Kare aboneliği yalnızca bir değer hâlâ hareket ederken çalışır ve sonra kendiliğinden durur; boştaki kabuk animasyon için **%0 CPU/GPU** harcar.
  - **Panel:** Yeni çalışma alanı hapları (`ext-workspace-v1`); çalışma alanı değişince tek bir vurgu hapı yuvadan yuvaya akarak kayar (konum ve genişliği yayla). Sağdaki kapsüllerin dolgusu, kenar parlaklığı ve hafif ışıltısı fare üzerine gelince 240 ms'de yumuşakça belirir.
  - **Dock:** Fareyi izleyen bir büyütme dalgası: imlecin altındaki simge 1.24× büyüyüp 6 px kalkar, komşuları 1.12× ve 1.04× olur, fare dock'tan çıkınca hepsi yaylanarak 1.0×'a döner; uygulama başlatılınca simge vurgu rengiyle parlayıp zıplar; çalışan uygulama göstergesi noktalardan odaktaki uygulama için geniş bir vurgu çizgisine akıcı biçimde uzar.
  - **Başlatıcı:** Arka plan kararırken kart tek bir ~300 ms yay ile ölçeklenir (0.94 → 1.0), 14 px yükselir ve belirir; daha hızlı bir yayla kapanır. Seçim vurgusu ok tuşlarını sert ve yağ gibi akan bir yayla izler.
  - **Bildirimler:** Baloncuklar ~320 ms'lik yaylarla sağ kenardan kayarak ve belirerek gelir, kapatılınca veya süresi dolunca kayarak çıkar; alttaki kartlar boşluğu akıcı şekilde doldurur.
  - **Kilit ekranı ve giriş ekranı:** Giriş kartı yaylanarak (~310 ms) açılır, şifre kutusunun odak halkası yavaşça parlar, hatalı şifrede kart kısa ve zarif bir şekilde titrer.
- **Yeniden tasarlanan kilit ekranı (`koon-lock`).**
  - Duvar kâğıdı (ya da Kōon gradyanı) yumuşak koyu bir katmanın altında durur; merkezin arkasında çok hafif, yavaşça nefes alan gök mavisi `#38bdf8` / çivit `#6366f1` bir ortam ışığı parlar (her karede değil saniyede 10 kez çizilir; kilitli ekran az kaynak harcar).
  - Üstte büyük, ince ve hafif harf aralıklı saat (80 px) ile altında yumuşak gri tarih; sağ üst köşede pil, klavye düzeni ve ağ için parlak kenarlı cam kapsüller.
  - Halkalı avatar (resminiz ya da gök mavisinden çivide geçen rozette baş harfiniz), adınız ve şifre kutusu ortalanmış `rgba(15, 20, 34, 0.78)` cam bir kartta durur: 1 px parlak kenarlık ve derin, yumuşak gölge. Şifre kutusunda göster/gizle göz düğmesi var; PAM doğrularken gönder oku dönen bir yükleme halkasına dönüşür, Caps Lock uyarısı hemen altında çıkar, hatalı şifrede kart yine titrer.
  - Altta küçük cam bir güç çubuğu: **Uyku**, **Yeniden Başlat** ve **Kapat**. İlk tıklamada düğme kırmızıya döner ve "Click again to …" (onaylamak için tekrar tıklayın) yazar; yalnızca 4 sn içindeki ikinci tıklama eylemi yapar (`Esc` iptal eder).
  - Giriş ekranı da yeni şifre kutusunu (göz düğmesi, yükleme halkası) ve ortam ışığını kullanır.
- **Hızlı Ayarlar'da Bluetooth cihaz tarama ve eşleştirme.**
  - Bluetooth görünümü açılınca adaptör açıksa BlueZ taraması (`StartDiscovery`) başlar; 30 sn sonra, geri okuna basınca ve Hızlı Ayarlar kapanınca durur (`StopDiscovery`). Başlıktaki **Tara** düğmesi tarama sürerken döner ve yeni bir tur başlatır.
  - **Cihazlarım (My Devices):** Eşleşmiş cihazlar; tıklayınca bağlanır ya da bağlantı kesilir, bağlı cihazların yanında pil yüzdesi (`org.bluez.Battery1`) görünür, ⋮ düğmesi **Unut** (`RemoveDevice`) seçeneğini açar.
  - **Kullanılabilir Cihazlar (Available Devices):** Yeni keşfedilen, gerçek bir adı olan cihazlar (yalnızca MAC adresi olan isimsiz sinyaller gizlenir), en güçlü sinyal en üstte. Tek tıklamayla satırda *Pairing…* / *Connecting…* görünür; arka planda `Pair()`, `Trusted = true` ve `Connect()` çalışır, cihaz ardından Cihazlarım listesine geçer. Hata olursa listenin altında kısa bir uyarı çıkar.
  - Cihaz ikonları BlueZ'nin `Icon` ipucunu izler: kulaklık-mikrofon, kulaklık, fare, klavye, oyun kolu, telefon.
  - PIN ya da şifre onayı isteyen cihazlar henüz panelden eşleştirilemez (eşleştirme ajanı yok); bunlar için `bluetoothctl` kullanın.
- **Yenilenen `koon-launcher`.**
  - Raycast tarzı cam düzen: Odaklanınca vurgu rengiyle parlayan geniş arama kutusu, mod rozeti ve temizleme butonu; ikon, kalın uygulama adı, soluk açıklama ve kategori / `Enter` rozetinden oluşan sonuç kartları; klavye kısayollarını gösteren ince durum çubuğu.
  - Kategori sekmeleri (**All, Frequent, Internet, Development, Multimedia, System** — Tümü, Sık Kullanılanlar, İnternet, Geliştirme, Multimedya, Sistem); `Tab` / `Shift+Tab` ile aralarında geçilir.
  - `Name`, `GenericName`, `Keywords` ve `Comment` alanlarında bulanık (fuzzy) arama; sonuçlar **frecency**'ye (açılma sayısı × yakınlık, `~/.local/state/koon-shell/launcher-history.json` dosyasında tutulur) göre sıralanır. Arama boşken en çok açtığınız uygulamalar en üstte görünür.
  - **Hesap makinesi:** `128 * 4`, `(1920 - 40) / 2` veya `15% of 240` yazınca canlı bir sonuç kartı çıkar; `Enter` sonucu `wl-copy` ile panoya kopyalar.
  - **Komut çalıştırıcı:** `> htop`, `> btop`, `> ujust update` komutu doğrudan ya da terminalde çalıştırır (terminal Enter'a basana kadar açık kalır).
  - **Sistem eylemleri:** Ekranı Kilitle (`koon-lock`), Oturumu Kapat, Uyku, Yeniden Başlat ve Bilgisayarı Kapat doğrudan sonuçlarda.
  - Karartılmış arka plana tıklayınca veya `Esc` ile animasyonlu kapanır; `↑`/`↓`, `Ctrl+N`/`Ctrl+P` ve `PageUp`/`PageDown` seçimi taşır.
- **Rafine Kōon Dark cam tasarım.** Bütün bileşenler artık `#0b0e17` taban, `rgba(15, 20, 34, 0.82)` cam, 1 px `rgba(148, 163, 184, 0.16)` kenar çizgisi ve gök mavisi `#38bdf8` / çivit `#6366f1` vurgu renklerini paylaşır (labwc `themerc` dosyası ve logo da güncellendi).
- **Panel:** Sistem tepsisi, zil, ses, ağ, pil ve güç modülleri iç boşluklu kapsüllerden oluşan tek bir yuvarlak grupta. Ses kapsülü üzerinde fare tekerleği sesi değiştirir; pil kapsülü yüzdeyi ve şarj ikonunu gösterir.
- **Dock:** Belirgin cam kenarlık ve sabitlenmiş uygulamalarla diğer açık pencereler arasında 1 px dikey ayırıcı.
  - **Cam derinliği:** Üst kenarda, ışık yukarıdan vuruyormuş hissi veren 1 px'lik iç parlama çizgisi ve katmanlı yumuşak gölge (dar temas gölgesi ile geniş ortam gölgesi).
  - **Çalışma göstergeleri:** Arka plandaki uygulamalarda soluk 6×3 px çizgi, odaktaki uygulamada hafifçe parlayan yuvarlatılmış 14×3 px vurgu ışık çizgisi.
  - **"Tüm uygulamalar" kapsülü:** 9 noktalı başlatıcı düğmesi kendi yuvarlak cam kapsülünde durur, üzerine gelince vurgu rengiyle parlar.
  - **İsim baloncuğu:** Bir simgenin üzerine gelince uygulamanın adı simgenin üstünde koyu cam bir baloncukta görünür; yayla belirip hafifçe yükselir, fare dock boyunca gezerken yatay olarak yeni simgenin üzerine kayar.
  - **Sağ tık menüsü:** *New Window* (Yeni Pencere), *Pin to Dock* / *Unpin from Dock* (Sabitle / Sabitlemeyi Kaldır) ve *Close* (uygulamanın pencerelerini kapatır). Sabitlemeler `~/.config/koon-shell/dock-pins.json` dosyasına kaydedilir; bu dosya oluştuktan sonra `[dock].pinned` yerine o kullanılır.
  - **Akıllı gizlenme** (`[dock] intelli_hide = true`): Odaktaki pencere büyütülmüş veya tam ekranken dock ekranın altına kayarak gizlenir; fare dock'un altındaki en alt 2 px'e değince geri yükselir. Wayland pencere konumlarını istemcilere bildirmediği için "büyütülmüş veya tam ekran" durumu "dock ile çakışıyor" kabul edilir.
- **`koon-welcome`:** Secure Boot adımı artık şifre seçmenizi istemek yerine Kōon OS imajının gerçek MOK kayıt şifresini, **`koonos`**, açıkça gösterir.
- `.github/FUNDING.yml` (Ko-fi ve Kreosus).

## v0.1.2'deki yenilikler

- **Sistem tepsisi** (`koon-panel`). Panel artık oturumun `org.kde.StatusNotifierWatcher` servisi ve tepsi sunucusudur (host). StatusNotifierItem / AppIndicator kullanan arka plan uygulamalarının (Steam, Discord, Tailscale, VPN istemcileri…) ikonları bildirim zilinin solunda görünür. Sol tık uygulamayı etkinleştirir, orta tık ikincil eylemini çalıştırır, sağ tık uygulamanın menüsünü (DBusMenu) Kōon Dark cam efektli bir açılır pencerede gösterir. Bu adı başka bir watcher zaten almışsa panel ona host olarak bağlanır.
- **`koon-welcome`**: İlk girişte açılan, üç sayfalı karşılama penceresi:
  - **Dil ve Klavye:** Dil (`TR`/`EN`) ve klavye düzeni (`tr`/`us`) seçilir. Seçim `~/.config/koon/labwc/environment` dosyasına kaydedilir; klavye düzeni hemen değişir, dil bir sonraki girişte uygulanır.
  - **Kısayollar:** Klavye kısayolları rehberi.
  - **Sistem ve Sürücüler:** NVIDIA sürücüleri için tek tıkla Secure Boot (MOK) anahtarı kaydı (terminalde `ujust enroll-secure-boot-key` çalıştırır; Kōon OS imajının MOK şifresi **`koonos`**), ayrıca yazılım merkezi ve Flathub kısayolları.

  **Başlangıçta göster** işareti kaldırılana kadar `start-koon-desktop` onu her girişte açar. İşaret kaldırılınca `~/.config/koon/welcome-shown` dosyası oluşturulur. Pencereyi başlatıcıdan (**Welcome to Kōon**) yeniden açabilirsiniz.
- **Kilitli giriş ekranı.** `assets/greeter/labwc-greeter.xml`, giriş ekranında labwc'nin bütün varsayılan klavye ve fare kısayollarını devre dışı bırakır. Böylece giriş ekranından terminal (`Super+Enter`), kök menü veya pencere değiştirici açılamaz. greetd örneği artık `labwc -c /etc/greetd/labwc-greeter.xml -s koon-greeter` komutunu çalıştırır.

## v0.1.1'deki yenilikler

- **`koon-notify`**: Yerel bildirim merkezi. D-Bus üzerinde `org.freedesktop.Notifications` sunucusu olarak çalışır. Bildirimleri sağ üst köşede baloncuk olarak gösterir: aynı anda en fazla üç tane, her birinde ikon, aksiyon butonları ve zaman aşımı çubuğu bulunur. Geçmiş çekmecesinde **Tümünü Temizle** ve **Rahatsız Etme** seçenekleri yer alır.
- **Hızlı Ayarlar** (`koon-panel`): Wi-Fi (ağ seçici dahil), Bluetooth (eşleşmiş cihazlar), Rahatsız Etme, güç profili, ses kaydırıcısı ve çıkış cihazı seçici, parlaklık kaydırıcısı, MPRIS2 medya kartı, pil durumu ve güç menüsü. Panelin sağ üst köşesinden yaylanarak açılır, kapanırken aynı animasyonu tersine oynatır; kutucuklar açık/kapalı arasında yumuşakça renk değiştirir, fare üzerine gelince parlar ve basılınca hafifçe içe göçer, çıkış cihazı listesi ile güç menüsü yaylanarak açılır ve kaydırıcılar yumuşakça kayar (fare tekerleği de çalışır). Tepsi menüleri ve bildirim çekmecesi de aynı şekilde açılıp kapanır.
- **Mini OSD**: Ses veya parlaklık tuşlarına basıldığında dock'un üzerinde 1,5 saniye görünen gösterge.
- **`koon-lock`**: `ext-session-lock-v1` kilit ekranı. Gerçek kullanıcı şifresini PAM üzerinden doğrular. Caps Lock uyarısı, medya kontrolleri, pil durumu ve güç butonları içerir.
- **`koon-greeter`**: Aynı görsel dille tasarlanmış greetd giriş ekranı. Kullanıcı seçici, oturum seçici (varsayılan Kōon Desktop) ve klavye düzeni göstergesi içerir.
- **`koon-core`**: MPRIS2, ses çıkış cihazı, parlaklık, Wi-Fi, BlueZ, güç profili, PAM, kullanıcı hesabı ve oturum keşfi modülleri ile ortak widget'lar (kutucuklar, kaydırıcılar, saat başlığı, avatar, medya kartı) eklendi.
- Belgeler artık iki dilli: İngilizce `README.md` ve Türkçe `README.tr.md`.

## Bileşenler

| Crate | Tür | Görev |
|---|---|---|
| `koon-core` | kütüphane | Kōon Dark paleti, widget stilleri ve yeniden kullanılabilir widget'lar; sembolik ikonlar ve ikon teması çözümleme; `.desktop` ve Wayland oturumu ayrıştırma; süreç başlatma; `shell.toml` yapılandırması (okuma ve yorumları koruyan düzenleme); Unix soket IPC; D-Bus (NetworkManager, UPower, logind, BlueZ, power-profiles-daemon, MPRIS2, bildirim merkezi, StatusNotifierItem sistem tepsisi, canlı yapılandırma yenileme); ses seviyesi ve çıkış cihazları; ekran parlaklığı; monitörler (`wlr-randr`); sistem bilgisi; çalışma zamanında yüklenen PAM; kullanıcı hesapları ve avatarlar; `wlr-foreign-toplevel` pencere takibi; oturum ayarları (dil, klavye, duvar kağıdı, fare, karşılama bayrağı); Wayfire (`wayfire.ini` düzenleme, kısayollar, oturumu kapatma) ve hafif mod. Vurgu rengi, cam opaklığı ve animasyon modu çalışırken değiştirilebilir |
| `koon-panel` | program | Üst kenara sabit, alan ayıran (exclusive zone) ince durum çubuğu. **Solda** Kōon logosu (başlatıcıyı açar), animasyonlu çalışma alanı hapları ve aktif pencere başlığı, **ortada** tarih ve saat, **sağda** sistem tepsisi ikonları (StatusNotifierItem; sağ tık uygulamanın menüsünü açar), bildirim zili (sayı, Rahatsız Etme) ve ağ, ses (tekerlekle değişir) ile pili gösteren, **Hızlı Ayarlar**'ı açan tek bir kapsül bulunur. Ses ve parlaklık **OSD**'sini de panel çizer |
| `koon-dock` | program | Alt kenarda ortalanmış, yuvarlak köşeli cam dock. Sabitlenmiş uygulamaları, bir ayırıcıyı ve ardından sabitlenmemiş çalışan uygulamaları animasyonlu çalışma göstergeleriyle gösterir. Simgeler fareyi izleyen bir dalgayla büyür, üstlerinde yüzen bir isim baloncuğu gösterir, başlatılınca zıplar; orta tık yeni pencere açar, sağ tık Yeni Pencere, Sabitle / Kaldır ve Kapat seçeneklerini sunar. İsteğe bağlı akıllı gizlenme. Tıklama davranışı: çalışmıyorsa başlatır, çalışıyorsa öne getirir, odaktaysa simge durumuna küçültür, birden fazla penceresi varsa aralarında geçiş yapar |
| `koon-launcher` | program | Tam ekran katmanda açılan başlatıcı: kategori sekmeleri, bulanık + frecency arama, hesap makinesi (`Enter` kopyalar), `>` komut çalıştırıcı ve sistem eylemleri (kilitle, oturumu kapat, uyku, yeniden başlat, kapat). Açıkken tekrar çağrılırsa kapanır. `koon-launcher --daemon` (autostart başlatır) onu `.desktop` kayıtları ve simgeler önbellekte, gizli olarak bellekte tutar; `Super` yalnızca kartı gösterir, uygulama dizinleri değiştiğinde yeniden okunur. `SIGUSR1` de aç/kapat yapar |
| `koon-notify` | program | Bildirim sunucusu (`org.freedesktop.Notifications`): kayarak gelen baloncuklar (sağ üst veya sağ alt), geçmiş çekmecesi, Rahatsız Etme; `org.koon.Notify` üzerinden yönetilir |
| `koon-lock` | program | Oturum kilidi (`ext-session-lock-v1`), PAM ile doğrulama, her monitörde ayrı yüzey: saat, cam giriş kartı, durum kapsülleri, medya kartı ve ikinci tıklamayla onaylanan güç çubuğu |
| `koon-greeter` | program | greetd giriş ekranı: kullanıcı seçici, oturum seçici, klavye düzeni göstergesi, güç menüsü |
| `koon-polkit-agent` | program (arka plan) | polkit kimlik doğrulama aracısı: yönetici parolası penceresi |
| `koon-welcome` | program | İlk girişte açılan karşılama penceresi (katman yüzeyi değil, normal pencere): dil ve klavye düzeni, kısayol rehberi, Secure Boot anahtarı kaydı, yazılım merkezi kısayolları |
| `koon-settings` | program | Kōon Ayarları (normal pencere): ağ ve Bluetooth, ekran ve gece ışığı, ses, güç, fare ve klavye, görünüm, panel ve bildirimler, dock, başlangıç, kısayollar, hakkında. Türkçe ve İngilizce; değişiklikler canlı uygulanır |

### Sistem entegrasyonu

| Bilgi | Kaynak |
|---|---|
| Ağ durumu, Wi-Fi aç/kapat, tarama, bağlanma | NetworkManager, sistem D-Bus'ı (değişikliklere polkit izin verir) |
| Bluetooth gücü, tarama, eşleştirme, eşleşmiş cihazlar, cihaz pili | BlueZ (`org.bluez`), sistem D-Bus'ı |
| Pil | UPower, sistem D-Bus'ı (`DisplayDevice`) |
| Güç profili | power-profiles-daemon (`org.freedesktop.UPower.PowerProfiles`, yoksa `net.hadess.PowerProfiles`), o da yoksa TuneD (`com.redhat.tuned`, ardından `tuned-adm`) |
| Askıya alma / yeniden başlatma / kapatma | systemd-logind (yetkiyi polkit verir) |
| Ses seviyesi, sessize alma, çıkış cihazları | PipeWire `wpctl`, yoksa PulseAudio `pactl`. PipeWire'ın standart bir D-Bus ses API'si olmadığı için bu kısım D-Bus kullanmaz. Panel değişiklikleri `pactl subscribe` ile izler |
| Ses tamponu | `pw-metadata` PipeWire quantum değerini hemen ayarlar; `~/.config/pipewire/pipewire.conf.d/99-koon-quantum.conf` kalıcı kılar |
| Gece ışığı | `wlsunset`; `wayfire.ini` `[autostart]` bölümündeki `nightlight` ile başlar |
| Başlangıç uygulamaları | `~/.config/koon/wayfire/autostart` sonunda işaretli bir bölüm; kendi satırlarınız korunur |
| Uygulama stili (koyu / açık) | `gsettings` (`org.gnome.desktop.interface`) |
| Parlaklık | `/sys/class/backlight`'tan okunur, logind `Session.SetBrightness` ile yazılır (yedek: `brightnessctl`). Arka ışığı olmayan makinelerde kaydırıcı gizlenir |
| Medya | MPRIS2 (`org.mpris.MediaPlayer2.*`), oturum D-Bus'ı |
| Bildirimler | `koon-notify`, `org.koon.Notify` adını her zaman alır; `org.freedesktop.Notifications` adını da alır ya da onun için sırada bekler. Panel ve koon-settings Rahatsız Etme, sayaç ve çekmece için `org.koon.Notify` kullanır |
| Canlı yapılandırma yenileme | Oturum D-Bus'ında `org.koon.Shell.ReloadConfig` sinyali (`koon-settings` gönderir); panel, dock, başlatıcı ve bildirim merkezi dinler |
| Duvar kağıdı | `koon-settings`, oturumun `environment` dosyasına `KOON_WALLPAPER` yazar ve `swaybg`'yi yeniden başlatır |
| Monitörler | Değişiklikleri `wlr-randr` (wlr-output-management) uygular; `wayfire.ini` içindeki `[output:AD]` kalıcı kılar |
| Fare ve dokunmatik yüzey hızı, doğal kaydırma, dokunarak tıklama | `koon-settings`, `wayfire.ini` dosyasının `[input]` bölümünü düzenler (Wayfire hemen uygular) |
| Sistem tepsisi | StatusNotifierItem: oturum D-Bus'ında `org.kde.StatusNotifierWatcher` adını `koon-panel` alır; menüler `com.canonical.dbusmenu` üzerinden okunur |
| Dil, klavye düzeni | `koon-welcome` (dil ve düzen) ve `koon-settings` (düzen), oturumun `environment` dosyasına `LANG` / `XKB_DEFAULT_LAYOUT`, `wayfire.ini` dosyasına da `[input] xkb_layout` yazar (anında) |
| Kilitleme | `koon-lock`: `ext-session-lock-v1` + `koon-lock` PAM servisi |
| Giriş | `koon-greeter` ↔ greetd (`$GREETD_SOCK`) |
| Aktif pencere, çalışan uygulamalar | Wayland `zwlr_foreign_toplevel_manager_v1` (Wayfire'ın `foreign-toplevel` eklentisi) |
| Çalışma alanı hapları | `ext_workspace_manager_v1`; bileşik yönetici desteklemiyorsa gizlenir (Wayfire 0.11 desteklemiyor) |
| Başlatıcı geçmişi | `~/.local/state/koon-shell/launcher-history.json` (`$XDG_STATE_HOME`) |
| Oturumu kapatma | Wayfire'a SIGTERM (`$KOON_WAYFIRE_PID`) |
| Hafif mod | yazılımsal çizim veya `power-saver` profili: daha hızlı kabuk animasyonları, dock dalgası yok, Wayfire blur'u ve pencere animasyonları kapalı |

## Gereksinimler

### Derleme

- Rust **1.88+** (2024 edition). Kurulum: `rustup`
- `pkg-config` ve **libxkbcommon** geliştirme dosyaları

**v0.1.1 yeni bir derleme bağımlılığı getirmez.** PAM, Wayland, xkbcommon ve EGL/Vulkan gibi çalışma zamanında `libpam.so.0`'dan yüklenir (`koon_core::pam`). Bu yüzden `libpam0g-dev`, `pam-devel` veya libclang gerekmez ve tüm programlar yalnızca `libc`'ye bağlanır. GTK veya Qt de gerekmez.

| Dağıtım | Komut |
|---|---|
| PikaOS / Debian / Ubuntu | `sudo apt install build-essential pkg-config libxkbcommon-dev libwayland-dev` |
| Fedora / Kōon OS (Atomic) | `sudo dnf install gcc pkgconf-pkg-config libxkbcommon-devel wayland-devel` |
| Arch | `sudo pacman -S --needed base-devel pkgconf libxkbcommon wayland` |

### Çalışma zamanı

| Paket | Neden | Zorunlu mu? |
|---|---|---|
| `wayfire` (≥ 0.9) | compositor; giriş ekranını da çalıştırır | evet |
| `xdg-desktop-portal`, `xdg-desktop-portal-wlr`, `xdg-desktop-portal-gtk` | Masaüstü portalları, ekran paylaşımı, ekran görüntüsü ve dosya seçimi | gerekli |
| `pixdecor`, `wayfire-plugin-winshadows` | yuvarlak pencere köşeleri ve gölgeler (kuruluysa kullanılır) | isteğe bağlı |
| PAM (`libpam0g` / `pam`) | `koon-lock` şifre doğrulaması (her dağıtımda kurulu gelir) | evet |
| Mesa (Vulkan veya GL) | GPU ile çizim. Yoksa yazılım çiziciye (tiny-skia) düşer | önerilir |
| `wireplumber` (`wpctl`) ve `pulseaudio-utils` (`pactl`) | ses seviyesi ve çıkış cihazları; değişiklikleri `pactl` bildirir, o yoksa panel sesi 3 saniyede bir okur | önerilir |
| NetworkManager, UPower, systemd-logind | ağ, pil, güç menüsü, parlaklık | önerilir |
| `bluez` | Bluetooth (yoksa gizlenir ya da "Unavailable" görünür) | isteğe bağlı |
| `tuned` veya `power-profiles-daemon` | güç profilleri; `tuned`, `platform_profile` olmayan makineleri de kapsar | isteğe bağlı |
| `pipewire` araçları (`pw-metadata`) | `koon-settings` içinde ses tamponu boyutu | isteğe bağlı |
| `gsettings` (glib) ve GNOME masaüstü şemaları | `koon-settings` içinde koyu / açık uygulama stili | isteğe bağlı |
| `greetd` | giriş ekranı (`koon-greeter`) | isteğe bağlı |
| `swayidle` | Boştayken, askıya almadan önce ve logind üzerinden `koon-lock --wait-locked` ile kilitleme | otomatik kilitleme için gerekli |
| `polkit` | yönetici pencereleri (`koon-polkit-agent`) | önerilir |
| `xdg-user-dirs` | yeni ev dizininde standart klasörler | önerilir |
| `swaybg` | duvar kâğıdı | isteğe bağlı |
| Inter, JetBrains Mono | kabuğun yazı tipleri (Debian `fonts-inter`, `fonts-jetbrains-mono`; Fedora `rsms-inter-fonts`, `jetbrains-mono-fonts`); yoksa Cantarell, Noto Sans ya da DejaVu kullanılır |
| `kitty` (veya `TERMINAL` değişkeni) | terminal kısayolu (`Super+Enter`), `Terminal=true` uygulamalar ve Kōon renklerindeki hazır yapılandırma (`assets/kitty/kitty.conf`; yoksa ilk girişte `~/.config/kitty/` altına kopyalanır; JetBrains Mono Nerd Font) | isteğe bağlı |
| `nautilus` | dosya yöneticisi kısayolu (`Super+E`; yoksa `xdg-open ~`) | isteğe bağlı |
| `grim`, `slurp`, `satty` | `Print`: alan seçilir, satty'de düzenlenir (satty yoksa alan `~/Pictures/Screenshots` içine kaydedilir) | isteğe bağlı |
| `cliphist`, `wl-clipboard` ve `fuzzel`, `wofi` ya da `bemenu` | koon-clip kurulu değilken `Super+V` pano geçmişi (autostart `wl-paste --watch cliphist store` çalıştırır) | isteğe bağlı |
| `wlsunset` | gece ışığı, `koon-settings` içinden ayarlanır (varsayılan konum `KOON_LATITUDE` / `KOON_LONGITUDE`, varsayılan 37.7 / 29.1) | isteğe bağlı |
| [koon-apps](https://github.com/egehansimarikk/koon-apps) | ekran görüntüsü, pano geçmişi, tekrar kaydı, panel rozetleri, duvar kâğıdı vurgu rengi ([ayrıntılar](#koon-apps-entegrasyonu)) | isteğe bağlı |
| `wl-clipboard` (`wl-copy`) | başlatıcıda hesap sonucunu kopyalama | isteğe bağlı |
| `brightnessctl` | logind izin vermezse parlaklık için yedek | isteğe bağlı |
| `ujust` (Universal Blue tabanlı imajlar) | `koon-welcome` ve `koon-settings` içinde Secure Boot anahtarı kaydı (yoksa buton devre dışıdır) | isteğe bağlı |
| `wlr-randr` | `koon-settings` içinde monitör çözünürlüğü, yenileme hızı ve ölçek | isteğe bağlı |
| `zenity` veya `kdialog` | `koon-settings` içinde duvar kağıdı için **Choose file…** (yol her zaman elle yazılabilir) | isteğe bağlı |
| `pciutils` (`lspci`) | Hakkında sayfasında ekran kartı adları (yoksa yalnızca üretici gösterilir) | isteğe bağlı |
| `bazaar`, `gnome-software` veya `plasma-discover` | `koon-welcome` içindeki **Open software centre** butonu (yoksa yalnızca Flathub bağlantısı görünür) | isteğe bağlı |
| Papirus / Adwaita / Breeze ikon teması | uygulama ikonları: önce GTK ikon teması (`gtk-icon-theme-name`) ve onun miras aldığı temalar aranır, `hicolor` ve `pixmaps` yedektir | önerilir |

`mako`, `swaylock` ve SDDM artık gerekli değildir.

## Derleme

```sh
git clone https://github.com/egehansimarikk/koon-shell.git
cd koon-shell
cargo build --release      # target/release/koon-{panel,dock,launcher,notify,lock,greeter,welcome}
cargo test --workspace
```

## Yerel test

### 1. Wayfire'ı mevcut oturumda pencere olarak açma (önerilen)

Zaten bir Wayland oturumundaysanız (GNOME, KDE, Sway…) Wayfire **iç içe (nested)** bir pencere olarak açılır. Oturum betiği kaynak klasöründen çalıştırıldığını kendisi algılar:

```sh
cargo build                                  # veya --release
./assets/session/start-koon-desktop
```

Kaynak klasöründen çalıştırıldığında betik şunları yapar:

- `target/release` ve `target/debug` içindeki programları `PATH`'in başına ekler.
- `assets/wayfire/` dosyalarından geçici bir Wayfire yapılandırması üretir: `$XDG_RUNTIME_DIR/koon-dev/wayfire`. Kendi `~/.config` klasörünüze dokunmaz.
- Wayfire'ı başlatır; onun `[autostart]` bölümü `koon-panel`, `koon-dock` ve `koon-notify`'ı çalıştırır. Bu programlar çökerse yeniden başlatılır.
- `~/.config/koon/welcome-shown` yoksa `koon-welcome`'u açar. Dil ve klavye ayarları geçici yapılandırmaya yazılır.
- Günlükleri `$XDG_RUNTIME_DIR/koon-desktop.log` dosyasına yazar.

İç içe pencerede `Super` tuşunu host compositor yakalayabilir. Bu durumda `Alt+Space` kullanın. Çıkmak için Hızlı Ayarlar → güç menüsünden **Log Out** seçin ya da pencereyi kapatın.

### 2. Tek bir bileşeni çalıştırma

`wlr-layer-shell` destekleyen her compositor'de (Wayfire, Sway, Hyprland, labwc, KDE Plasma) bileşenleri tek tek çalıştırabilirsiniz:

```sh
RUST_LOG=debug cargo run -p koon-launcher
cargo run -p koon-panel -- --output DP-1     # paneli belirli bir monitöre sabitle
cargo run -p koon-dock
cargo run -p koon-notify                     # önce mako/dunst'ı kapatın
notify-send -u critical "Merhaba" "koon-notify'dan"
cargo run -p koon-greeter                    # greetd olmadan demo modu; Esc ile çıkılır
cargo run -p koon-polkit-agent -- --demo   # örnek yönetici penceresi; parola: `koon`
cargo run -p koon-welcome                    # karşılama penceresi (normal pencere, her compositor'de)
cargo run -p koon-settings -- --page dock    # ayarlar (normal pencere, her compositor'de)
```

> **`koon-lock`'a dikkat:** Oturumunuzu gerçekten kilitler ve yalnızca gerçek şifrenizle açılır. İlk denemeyi iç içe Wayfire içinde yapın (`Super+L`).

> GNOME (Mutter) `wlr-layer-shell` ve `ext-session-lock-v1` desteklemez. GNOME altında 1. yöntemi kullanın.

### 3. Gerçek oturum olarak

```sh
cargo build --release
sudo scripts/install.sh --prefix /usr
```

Oturumu kapatın. Giriş ekranında oturum listesinden **Kōon Desktop**'u seçin. Kaldırmak için: `sudo scripts/install.sh --prefix /usr --uninstall`.

### 4. Kōon giriş ekranı (greetd)

```sh
sudo apt install greetd            # Fedora: sudo dnf install greetd
sudo cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
sudo cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini
# dosyadaki `user` değerini dağıtımınızın greeter hesabına göre ayarlayın, sonra:
sudo systemctl disable sddm gdm 2>/dev/null; sudo systemctl enable greetd
```

greetd, `wayfire -c /etc/greetd/wayfire-greeter.ini` komutunu (`KOON_WAYFIRE_PID` ayarlı olarak) çalıştırır; `koon-greeter` bu yapılandırmanın `[autostart]` bölümünden başlar. Yapılandırma yalnızca `autostart` eklentisini yükler, bu yüzden giriş ekranında hiçbir kısayol (terminal, pencere değiştirici, expo…) çalışmaz. Başarılı girişten sonra giriş ekranı Wayfire'ı kapatır ve greetd seçilen oturumu başlatır. Giriş ekranının kendine ait bir kullanıcı yapılandırması olmadığı için `[greeter]` ayarlarını `/etc/xdg/koon/shell.toml` dosyasından okur.

## Kurulum düzeni

`scripts/install.sh` dosyaları şu yerlere kurar (`--prefix /usr` ile):

```
/usr/bin/{koon-panel,koon-dock,koon-launcher,koon-notify,koon-lock,koon-greeter,koon-polkit-agent,koon-welcome,koon-settings}
/usr/bin/start-koon-desktop
/usr/share/wayland-sessions/koon-shell.desktop
/usr/share/xdg-desktop-portal/koon-portals.conf
/usr/share/koon-shell/wayfire/{wayfire.ini,autostart,environment}
/usr/share/koon-shell/shell.toml
/usr/share/koon-shell/greeter/greetd.toml
/usr/share/koon/wayfire-greeter.ini        # giriş ekranı kiosk yapılandırması; /etc/greetd/ altına kopyalayın
/usr/share/applications/{koon-welcome,koon-settings}.desktop
/usr/share/icons/hicolor/scalable/apps/koon-logo.svg
/usr/share/licenses/koon-shell/LICENSE
/usr/share/doc/koon-shell/{README.md,README.tr.md}
/etc/pam.d/koon-lock                       # --sysconfdir, varsayılan /etc
```

İlk girişte `start-koon-desktop`, `/usr/share/koon-shell/wayfire/` içeriğini `~/.config/koon/wayfire/` klasörüne kopyalar (kuruluysa `pixdecor` / `winshadows` eklentilerine geçer ve eski labwc `environment` dosyasını korur). Sonraki girişlerde kullanıcının kopyası kullanılır. Varsayılanlara dönmek için bu klasörü silmeniz yeterlidir.

## koon-apps entegrasyonu

Kabuk [koon-apps](https://github.com/egehansimarikk/koon-apps) paketiyle birlikte çalışır. Buradaki her şey isteğe bağlıdır: uygulamalar yoksa hiçbir şey gösterilmez ve hata kaydı yazılmaz.

| Servis | Kabuğun gösterdiği | Tıklayınca açılan |
|---|---|---|
| `org.koon.Perf` | çubukta güç profili ve GPU modu rozeti (yeniden başlatma beklerken uyarı renginde) ve Quick Settings'te *Graphics* satırı | `koon-perf` |
| `org.koon.Audio` | ses ve sessize alma bunu izler, ekolayzır açıkken `EQ` etiketi; Quick Settings'te *Advanced audio settings* | `koon-audio` |
| `org.koon.Hub` | bekleyen güncelleme sayısını gösteren gök mavisi rozet | `koon-hub` |
| `org.koon.Capture` | anlık tekrar arabelleği kayıttayken kırmızı nokta | `koon-capture` |
| `org.koon.Wall` | `accent = "auto"` iken duvar kâğıdı vurgu rengi tüm kabukta (`~/.config/koon/theme.json` dosyasından da okunur) | |

`koon-perf`, `koon-audio` ve `koon-hub` D-Bus servisini yalnızca pencereleri açıkken sunar; rozetleri de o zaman görünür (`koon-hub` kapandıktan sonra son güncelleme sayısı kalır). GPU modu `koon-perf` içinden değiştirilir; kabuk yalnızca gösterir.

Wayfire XDG autostart çalıştırmaz; bu yüzden oturumun `autostart` dosyası, kuruluysa `koon-clip --daemon` ve `koon-wall --restore` komutlarını başlatır. `koon-wall` ile kaydedilen duvar kâğıdı, girişte Kōon Ayarları'nda seçilenin yerini alır; pencere süslemeleri gök mavisi vurguyu, kilit ekranı ise `KOON_WALLPAPER` görselini korur.

**Yükseltme:** `~/.config/koon/wayfire/wayfire.ini` ve `autostart` yalnızca ilk girişte kopyalanır. `/usr/share/koon-shell/wayfire/` altındaki yeni satırları kendi kopyalarınıza ekleyin. Mevcut `accent = "sky"` ayarı gök mavisi kalır; duvar kâğıdını izlemek için `accent = "auto"` yazın.

## Monitör düzeni

Ekran sayfasındaki **Uygula**, monitörü `wlr-randr` ile anında değiştirir; ardından `mode` ve `scale` değerlerini `~/.config/koon/wayfire/wayfire.ini` içindeki `[output:AD]` bölümüne kaydeder. Wayfire bu bölümü girişte ve monitör takılınca okur, bu yüzden ek bir daemon gerekmez. Bölümdeki diğer seçenekler (`position`, `transform`, `vrr`) yazdığınız gibi kalır.

**`kanshi`'den geçiş:** `~/.config/koon/wayfire/autostart` dosyanızdaki `kanshi` satırını silin, yoksa eski bir profil girişte kayıtlı modu ezebilir. Ardından bir kez **Uygula**'ya basın.

## Yapılandırma

### Kabuk: `~/.config/koon/shell.toml`

Tüm anahtarlar isteğe bağlıdır. Açıklamalı örnek dosya: [`assets/config/shell.toml`](assets/config/shell.toml). **Kōon Ayarları** bu dosyayı sizin yerinize düzenler ve kabuk değişiklikleri canlı uygular; elle düzenledikten sonra `busctl --user emit /org/koon/Shell org.koon.Shell ReloadConfig` çalıştırın.

```toml
terminal = "kitty"
lock_command = "koon-lock"

[appearance]
accent = "auto"                 # auto (duvar kâğıdı), sky, indigo, emerald, rose, amber, "#rrggbb"
glass_opacity = 0.78            # 0.50 – 0.95
blur = true                     # bulanıklık; kapalıyken yüzeyler neredeyse opak
font = ""                       # arayüz yazı tipi; boş = Inter
motion = "smooth"               # smooth, fast, reduced
performance_mode = false        # eski donanım: blur ve pencere animasyonu yok

[panel]
clock_format = "%H:%M"
date_format = "%a %e %b"        # $LC_TIME / $LANG diline göre yerelleştirilir
show_date = true
show_workspaces = true          # üst çubuk modülleri
show_tray = true
show_battery_percent = true
show_network = true
show_volume = true
status_interval_secs = 3        # ses yenileme aralığı, yalnızca pactl yokken

[dock]
# "a|b": kurulu olan ilk alternatifi sabitle (hangisi varsa tek bir tarayıcı)
pinned = ["org.gnome.Nautilus.desktop", "firefox.desktop|org.mozilla.firefox.desktop|chromium.desktop", "kitty.desktop"]
icon_size = 42
exclusive = true                # büyütülmüş pencereler dock'un üstüne taşmaz
intelli_hide = false            # büyütülmüş/tam ekran pencere odaktayken gizlen
magnification = true            # imleç dalgası

[launcher]
width = 600
height = 480
max_results = 50

[notify]
default_timeout_ms = 5000       # uygulama süre belirtmezse
max_visible = 3                 # aynı anda gösterilen baloncuk
history_limit = 100
do_not_disturb = false          # yalnızca ilk açılış; sonra ~/.local/state/koon-shell/dnd-state.json
position = "top-right"          # veya "bottom-right"

[osd]
timeout_ms = 1500
step = 5                        # ses/parlaklık tuşu başına %

[lock]
pam_service = "koon-lock"       # /etc/pam.d/koon-lock, yoksa "login"
wallpaper = ""                  # boşsa $KOON_WALLPAPER, o da yoksa gradyan
clock_format = "%H:%M"
date_format = "%A, %e %B"

[greeter]                       # /etc/xdg/koon/shell.toml'dan okunur
default_session = "koon-shell"
wallpaper = ""
```

Ortam değişkenleri: `KOON_ICON_THEME` (ikon teması; GTK temasının önüne geçer), `KOON_WALLPAPER` (duvar kâğıdı yolu), `TERMINAL`, `RUST_LOG`. Bu değişkenleri `~/.config/koon/wayfire/environment` dosyasına yazabilirsiniz (girişte okunur).

### Kısayollar (`wayfire.ini`)

| Kısayol | İşlev |
|---|---|
| `Super` (bırakınca), `Alt+Space`, `Super+Space` | Kōon başlatıcıyı aç/kapat |
| `Super+A` | Hızlı Ayarlar'ı aç/kapat |
| `Super+N` | Bildirim çekmecesini aç/kapat |
| `Super+L` | Ekranı kilitle (`koon-lock`) |
| `Super+Enter` | Terminal (`kitty` veya `$TERMINAL`) |
| `Super+E` | Dosya yöneticisi (`nautilus`; yoksa `xdg-open` ile ev klasörü) |
| `Super+Q` | Pencereyi kapat |
| `Super+↑` / `Super+↓` | Büyüt / eski boyutuna döndür |
| `Super+←` / `Super+→` | Pencereyi sola / sağa yasla |
| `Super+F` / `Super+H` / `Super+D` | Tam ekran / simge durumuna küçült / masaüstünü göster |
| `Super+1…4`, `Super+Shift+1…4` | Çalışma alanına git / pencereyi oraya taşı |
| `Super+Ctrl+←/→` (`+Shift`: pencereyle) | Önceki / sonraki çalışma alanı |
| `Alt+Tab` | 3B pencere değiştirici (`switcher`); `Alt+Esc` hızlı geçiş |
| `Super+Tab` | Tüm çalışma alanları (`expo`) |
| `Super+W` / `Super+Shift+W` | Bu çalışma alanının / tüm çalışma alanlarının pencereleri (`scale`) |
| `Super`+sürükle / `Super`+sağ sürükle | Pencereyi taşı / boyutlandır |
| `Ctrl+Alt`+sürükle | Çalışma alanı küpünü döndür |
| Ses ve parlaklık tuşları | `koon-panel --ctl …`: seviyeyi değiştirir, OSD gösterir |
| Mikrofon tuşu | `wpctl set-mute @DEFAULT_AUDIO_SOURCE@ toggle` |
| `Print` / `Shift+Print` | Seçili alan / tam ekran görüntüsü (`koon-capture`; yoksa `Print` = `grim -g "$(slurp)" - \| satty -f -`) |
| `Super+V` | Pano geçmişi (`koon-clip --toggle`; yoksa fuzzel / wofi / bemenu ile `cliphist` seçici) |
| `Super+Shift+R` | Anlık tekrarı kaydet (`koon-capture --save-replay`; tekrar arabelleği çalışıyor olmalı) |

### Panel uzaktan kontrolü

`koon-panel --ctl <komut>` komutu çalışan panele iletir. Panel çalışmıyorsa ses ve parlaklık komutları doğrudan uygulanır.

| Komut | Etki |
|---|---|
| `volume-up`, `volume-down`, `volume-mute` | Sesi değiştir, OSD göster |
| `brightness-up`, `brightness-down` | Parlaklığı değiştir, OSD göster |
| `quick-settings` | Hızlı Ayarlar'ı aç/kapat |
| `notifications` | `koon-notify` geçmiş çekmecesini aç/kapat |
| `reload-config` | `shell.toml` dosyasını yeniden oku (koon-settings bunu D-Bus üzerinden de yayınlar) |

Betikten Rahatsız Etme: `busctl --user call org.koon.Notify /org/koon/Notify org.koon.Notify ToggleDoNotDisturb`.

## Kōon OS entegrasyonu

`v*` biçiminde bir etiket gönderildiğinde [`release.yml`](.github/workflows/release.yml) workflow'u testleri çalıştırır, dokuz programın release derlemesini alır, `scripts/install.sh` ile hazırlar ve `koon-shell-linux-x86_64.tar.gz` arşivini (yanında `.sha256` ile) GitHub Release'e yükler. Arşiv `usr/` ağacını ve `etc/pam.d/koon-lock` dosyasını içerir, yani doğrudan `/` dizinine açılabilir.

Yeni sürüm yayınlamak için:

```sh
# Cargo.toml → [workspace.package] version = "0.1.12"
git tag v0.1.12
git push origin v0.1.12
```

Kōon OS imajının `recipe.yml` dosyasında (BlueBuild) kullanım:

```yaml
modules:
  - type: dnf            # veya imajınızın paket modülü (rpm-ostree vb.)
    install:
      packages:
        - wayfire
        - xdg-desktop-portal
        - xdg-desktop-portal-wlr
        - xdg-desktop-portal-gtk
        - greetd
        - swaybg
        - swayidle
        - polkit
        - xdg-user-dirs
        - kitty
        - nautilus
        - wireplumber
        - NetworkManager
        - upower
        - bluez
        - tuned
        - tuned-ppd
        - papirus-icon-theme

  - type: script
    snippets:
      # Tekrarlanabilir imajlar için "latest" yerine sabit bir etiket kullanın:
      #   .../releases/download/v0.1.12/koon-shell-linux-x86_64.tar.gz
      - >-
        curl -fsSL -o /tmp/koon-shell.tar.gz
        https://github.com/egehansimarikk/koon-shell/releases/latest/download/koon-shell-linux-x86_64.tar.gz
        && tar -xzf /tmp/koon-shell.tar.gz -C /
        && rm /tmp/koon-shell.tar.gz
      # Kōon giriş ekranı (`user` değerini imajın greeter hesabına göre ayarlayın)
      - cp /usr/share/koon-shell/greeter/greetd.toml /etc/greetd/config.toml
      - cp /usr/share/koon/wayfire-greeter.ini /etc/greetd/wayfire-greeter.ini

  - type: systemd
    system:
      enabled:
        - greetd.service
```

Bu adımlardan sonra **Kōon Desktop** oturum olarak görünür (`/usr/share/wayland-sessions/koon-shell.desktop`) ve greetd Kōon giriş ekranını açar. Sistem genelinde varsayılan kabuk ayarı (`[greeter]` dahil) vermek için `/etc/xdg/koon/shell.toml` dosyasını imaja ekleyebilirsiniz. Bu dosya `/usr/share/koon-shell/shell.toml`'dan önce okunur.

> Release programları `ubuntu-24.04` (glibc 2.39) üzerinde derlenir. Hedef imajın glibc sürümü en az bu kadar olmalıdır. Güncel Fedora tabanlı imajlar bu koşulu karşılar.

## Proje yapısı

```
koon-shell/
├── Cargo.toml                    # workspace, ortak bağımlılıklar, release profili
├── crates/
│   ├── koon-core/src/
│   │   ├── anim.rs               # tween, yumuşatma eğrileri, kare aboneliği, Transform widget'ı
│   │   ├── theme.rs              # Kōon Dark paleti + iced stilleri
│   │   ├── widgets.rs            # kutucuk, kaydırıcı, saat başlığı, avatar, medya kartı, şifre alanı
│   │   ├── icons.rs              # sembolik SVG'ler, ikon teması araması
│   │   ├── desktop.rs            # .desktop keşfi/ayrıştırma/bulanık arama
│   │   ├── history.rs            # başlatıcı frecency geçmişi
│   │   ├── calc.rs               # başlatıcı hesap makinesi
│   │   ├── sessions.rs           # /usr/share/wayland-sessions
│   │   ├── launch.rs             # süreç başlatma
│   │   ├── config.rs             # shell.toml (okuma + yorumları koruyan düzenleme)
│   │   ├── state.rs              # oturumlar arası Rahatsız Etme durumu
│   │   ├── display.rs            # wlr-randr ile monitörler
│   │   ├── sysinfo.rs            # sistem / işlemci / ekran kartı / bellek özeti
│   │   ├── ipc.rs                # Unix soket IPC
│   │   ├── audio.rs              # ses seviyesi + çıkış cihazları (wpctl / pactl)
│   │   ├── brightness.rs         # arka ışık (sysfs + logind)
│   │   ├── pam.rs                # çalışma zamanında yüklenen Linux-PAM
│   │   ├── users.rs              # hesaplar, avatarlar
│   │   ├── keyboard.rs           # Caps Lock, klavye düzeni
│   │   ├── locale.rs             # yerelleştirilmiş tarih
│   │   ├── toplevel.rs           # wlr-foreign-toplevel takibi
│   │   ├── workspace.rs          # ext-workspace-v1 takibi
│   │   ├── setup.rs              # oturum ortamı, duvar kağıdı, fare, karşılama bayrağı
│   │   ├── wayfire.rs            # wayfire.ini düzenleme, oturumu kapatma, hafif efektler
│   │   ├── keybinds.rs           # wayfire.ini kısayolları (listeleme, yeniden atama)
│   │   ├── perf.rs               # hafif mod (yazılımsal çizim, power-saver, performans modu)
│   │   ├── night_light.rs        # wayfire.ini içindeki wlsunset ayarları
│   │   ├── autostart.rs          # autostart betiğindeki başlangıç uygulamaları
│   │   └── dbus/{network,battery,session,bluetooth,power_profiles,mpris,notify_center,shell,tray}.rs
│   ├── koon-panel/src/{main,quick_settings,tray,osd,ctl}.rs
│   ├── koon-dock/src/{main,layout}.rs
│   ├── koon-launcher/src/main.rs
│   ├── koon-notify/src/{main,server,notification}.rs
│   ├── koon-lock/src/main.rs
│   ├── koon-greeter/src/{main,greetd}.rs
│   ├── koon-polkit-agent/src/{main,agent,helper,request}.rs
│   ├── koon-welcome/src/{main,strings}.rs
│   └── koon-settings/src/{main,pages,strings,system}.rs, pages/{sound,power,startup}.rs
├── assets/
│   ├── session/{start-koon-desktop,koon-shell.desktop,koon-welcome.desktop}
│   ├── portals/koon-portals.conf
│   ├── applications/koon-settings.desktop
│   ├── wayfire/{wayfire.ini,autostart,environment}
│   ├── greeter/{greetd.toml,wayfire-greeter.ini}
│   ├── pam/koon-lock
│   ├── config/shell.toml
│   └── icons/koon-logo.svg
├── scripts/install.sh
└── .github/{FUNDING.yml,release-notes.md,workflows/{ci.yml,release.yml}}
```

## Bilinen sınırlamalar ve yol haritası

- Panel ve dock şimdilik yalnızca **etkin monitörde** açılır. Belirli bir monitör için `koon-panel --output <ad>` kullanılabilir. Çoklu monitör desteği planlanıyor.
- Kilit ve giriş ekranı duvar kâğıdını koyu bir katmanın altında gösterir (oturum kilidi ve giriş ekranı yüzeyleri compositor blur'u almaz).
- Wayfire 0.11'de `ext-workspace-v1` olmadığından Kōon oturumunda panelin çalışma alanı hapları gizlidir. Çekirdek `decoration` eklentisi yuvarlak köşe çizmez; bunun için `pixdecor` kurun.
- Bildirim ve albüm görselleri yalnızca yerel dosyalardan yüklenir. `http(s)` adresli görsellerin yerine yer tutucu gösterilir.
- Giriş ekranı klavye düzenini gösterir ama henüz değiştiremez. Düzeni `XKB_DEFAULT_LAYOUT` veya `localectl` ile ayarlayın.
- Tepsi menüsü ikonun altında değil, sağ üst köşede açılır; alt menüler iç içe (girintili) gösterilir. XEmbed tepsi ikonları (eski X11 uygulamaları) desteklenmez.
- Arayüz metinleri İngilizce (Kōon Ayarları Türkçe de). Tarih biçimi sistem diline göre yerelleştirilir.
- Bluetooth eşleştirmede henüz PIN penceresi yok: yalnızca kod istemeyen aygıtlar eşleşir.
- Kōon Ayarları çözünürlük, yenileme hızı ve ölçeği değiştirir. Konum, döndürme ve açık/kapalı durumu için henüz denetim yoktur; bunları `wayfire.ini` içindeki `[output:AD]` bölümünde ayarlayın.
- `org.freedesktop.Notifications` adını başka bir bildirim sunucusu tutarken (ör. KDE içinde iç içe test ederken plasmashell) açılır bildirimleri o sunucu göstermeye devam eder; koon-notify o sunucu çekilince devralır.
- `Cargo.toml` dosyasında `winit-core`/`winit-common` için geçici bir sürüm sabitlemesi var. Nedeni ve kaldırılma koşulu `CLAUDE.md` dosyasında açıklanıyor.

## Lisans

Copyright (C) 2026 Egehan Şımarık ([@egehansimarikk](https://github.com/egehansimarikk))

Kōon Shell özgür bir yazılımdır: **GNU General Public License v3.0** ya da (tercihinize bağlı olarak) daha sonraki bir sürümünün koşulları altında dağıtabilir ve/veya değiştirebilirsiniz (`GPL-3.0-or-later`). Tam metin için [LICENSE](LICENSE) dosyasına bakın.

`koon-greeter`, `greetd_ipc` (GPL-3.0-only) kütüphanesine bağlandığı için dağıtılan `koon-greeter` programları GPL-3.0 kapsamındadır.
