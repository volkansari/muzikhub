# MüzikHub

[MALP](https://gitlab.com/gateship-one/malp) (Android MPD istemcisi) fikrinden yola çıkılarak
sıfırdan yazılmış bir **Flutter istemcisi** ve **Rust sunucusu**.

- **Albüm/sanatçı veritabanı yok.** Uygulama, sunucudaki müzik klasörünü doğrudan klasör/dosya
  olarak listeler.
- Çalma (sunucunun hoparlöründen), kuyruk, kayıtlı çalma listeleri (oluşturma, ekleme, silme,
  sıralama, yeniden adlandırma).
- Telefondan **sunucuya dosya kopyalama** ve klasör oluşturma.
- **WiFi (TCP)** ve **Bluetooth (RFCOMM / Seri Port Profili)** bağlantısı: ikisi de aynı protokolü
  taşır.
- Protokol MPD'nin bir alt kümesidir; bu yüzden uygulama gerçek bir MPD sunucusuyla da çalışır
  (dosya kopyalama ve klasör oluşturma hariç — bunlar MüzikHub uzantısıdır).

```
app/      Flutter uygulaması (Android, iOS, Windows, Linux; Bluetooth yalnızca Android)
server/   Rust sunucusu (muzikhub-server)
```

## İndir

Tanıtım sayfası: https://volkansari.github.io/muzikhub/

Bağlantılar her zaman [en son sürümü](https://github.com/volkansari/muzikhub/releases/latest)
indirir. Eski sürümler: [tüm sürümler](https://github.com/volkansari/muzikhub/releases).

### Sunucu (müziği çalan bilgisayar)

Masaüstü yönetim arayüzü dahildir. Windows'ta kurulum programını çalıştırın; diğerlerinde (ve
kurulumsuz Windows sürümünde) arşivi açıp programı çift tıklayın.

| Platform | 64 bit | 32 bit |
|---|---|---|
| Windows (kurulum programı) | [x64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-setup-windows-x64.exe) · [ARM64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-setup-windows-arm64.exe) | [x86](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-setup-windows-x86.exe) |
| Windows (kurulumsuz zip) | [x64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-windows-x64.zip) · [ARM64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-windows-arm64.zip) | [x86](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-windows-x86.zip) |
| Linux | [x64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-linux-x64.tar.gz) · [ARM64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-linux-arm64.tar.gz) | [x86](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-linux-x86.tar.gz) · [ARMv7 (Raspberry Pi)](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-linux-armv7.tar.gz) |
| macOS | [Apple Silicon](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-macos-arm64.tar.gz) · [Intel](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-server-macos-x64.tar.gz) | — |

Linux için `libasound2` ve `libdbus-1-3`, arayüz için ayrıca X11/Wayland ve OpenGL gerekir.

### Uygulama (kumanda)

| Platform | İndir | Not |
|---|---|---|
| Android | [Tüm cihazlar (universal)](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-android-universal.apk) | Emin değilseniz bunu seçin |
| Android | [ARM64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-android-arm64.apk) · [ARM 32 bit](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-android-arm32.apk) · [x86_64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-android-x86_64.apk) | Daha küçük, cihaza özel |
| iOS | [IPA (imzasız)](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-ios-unsigned.ipa) | AltStore / Sideloadly ile yüklenir |
| Windows | [x64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-windows-x64.zip) | |
| Linux | [x64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-linux-x64.tar.gz) · [ARM64](https://github.com/volkansari/muzikhub/releases/latest/download/muzikhub-linux-arm64.tar.gz) | GTK 3 gerekir |

Bluetooth bağlantısı yalnızca Android uygulamasında vardır; diğer platformlar WiFi ile bağlanır.
Dosyaları doğrulamak için: [SHA256SUMS.txt](https://github.com/volkansari/muzikhub/releases/latest/download/SHA256SUMS.txt).

## Sunucu (Rust)

### Derleme

```bash
cd server
cargo build --release
```

- **Windows:** ek bir şey gerekmez. Bluetooth desteği her zaman derlenir. Arayüz OpenGL ile,
  OpenGL 2.0 sürücüsü yoksa Direct3D 12 ile çizilir (Windows 10 ve sonrası).
- **Linux:** ses için ALSA başlıkları gerekir: `sudo apt install libasound2-dev pkg-config`.
  Bluetooth için ayrıca `sudo apt install libdbus-1-dev` ve:
  ```bash
  cargo build --release --features bluetooth
  ```
- Masaüstü arayüzü varsayılan olarak derlenir. Yalnızca komut satırı sürümü için:
  `cargo build --release --no-default-features`.

### Windows kurulum programı ve otomatik başlatma

`muzikhub-server-setup-windows-*.exe` programı kurar, Başlat menüsüne ekler ve şunları sorar
(hepsi işaretli gelir):

- **Bilgisayar açılınca otomatik başlat:** oturum açılınca sunucu simge durumunda başlar. Ses
  aygıtı ya da Bluetooth henüz hazır değilse iki dakika boyunca yeniden denenir. Sonradan
  *Ayarlar → Arayüz → Oturum açılınca başlat* ile değiştirilebilir.
- **Güvenlik duvarı izni:** yalnızca *özel* ağlardan gelen bağlantılar için. Windows ağınızı
  *Ortak* saydıysa ağ ayarlarından *Özel* yapın.
- **Masaüstü kısayolu.**

Program zaten çalışıyorsa kısayol, açık olan pencereyi öne getirir. Yeni sürümü üzerine kurmak
ayarları korur. Kaldırmak için *Ayarlar → Uygulamalar*; ayar dosyası ve müzikler silinmez.

Kurulumsuz sürümde, Linux'ta ve macOS'ta otomatik başlatma aynı ayardan ya da
`muzikhub-server --set-autostart on` (kapatmak için `off`) ile açılır.

### Masaüstü arayüzü

`muzikhub-server` programı argümansız açılınca (ör. çift tıklayınca) yönetim arayüzü gelir;
`--gui` ile her zaman açılır.

- **Durum:** sunucuyu başlat / durdur / yeniden başlat; telefona girilecek IP adresleri
  (kopyalanabilir), Bluetooth ve ses çıkışı durumu; çalan şarkı, ilerleme çubuğu, çalma
  düğmeleri, ses düzeyi, karışık/tekrar modları ve kuyruk; istatistikler; kütüphane taraması
  (klasör, şarkı sayısı, toplam boyut).
- **Bağlantılar:** bağlı istemciler (adres, WiFi/Bluetooth, süre, komut sayısı); tek tek ya da
  topluca bağlantı kesme.
- **Ayarlar:**
  - *Genel:* müzik ve çalma listesi klasörleri, günlük düzeyi
  - *Ağ:* TCP aç/kapat, dinleme adresi, port, parola (rastgele üretme), en fazla bağlantı,
    boşta kalma zaman aşımı
  - *Bluetooth:* aç/kapat, hizmet adı, RFCOMM kanalı
  - *Ses:* çıkış cihazı seçimi, en yüksek ve başlangıç ses düzeyi, başlangıç çalma modları
  - *Kütüphane:* gizli dosyalar, sembolik bağlantılar, çalınabilir dosya uzantıları
  - *İzinler:* dosya yükleme, üzerine yazma, en büyük dosya boyutu, klasör oluşturma, çalma
    listesi düzenleme, tek tıkla salt okunur
  - *Arayüz:* sunucuyu otomatik başlat, simge durumunda başlat, oturum açılınca başlat,
    kapatırken onay, tema (sistem/açık/koyu), arayüz ölçeği
  - Kaydet, kaydet ve uygula (sunucuyu yeniden başlatır), geri al, varsayılanlar,
    dışa/içe aktar (TOML)
- **Günlük:** düzeye göre süzme, arama, kopyalama, dosyaya kaydetme.

Ayarlar bir TOML dosyasında saklanır (yolu *Ayarlar → Arayüz* ve *Hakkında* sayfasında yazar).
Aynı dosya arayüzsüz çalıştırmada da kullanılabilir:

```bash
muzikhub-server --headless --config ~/.config/MuzikHub/config.toml
```

Linux'ta arayüz için X11 ya da Wayland ve OpenGL gerekir (masaüstü dağıtımlarında hazır gelir).

### Komut satırı

```bash
muzikhub-server --music-dir /srv/muzik --playlist-dir /srv/listeler
muzikhub-server --music-dir D:\Muzik --bluetooth            # WiFi + Bluetooth
muzikhub-server --music-dir ~/Muzik --bluetooth --no-tcp    # yalnızca Bluetooth
```

| Seçenek | Varsayılan | Açıklama |
|---|---|---|
| `--gui` / `--headless` | — | Arayüzü zorla aç / arayüz olmadan çalış |
| `--minimized` | — | Arayüzü simge durumunda aç (otomatik başlatma bunu kullanır) |
| `--set-autostart on\|off` | — | Oturum açılınca otomatik başlatmayı aç / kapat ve çık |
| `-c, --config` | — | Ayarları TOML dosyasından oku (diğer ayar seçenekleri yok sayılır) |
| `-m, --music-dir` | `music` | Listelenecek ve çalınacak müzik klasörü |
| `--playlist-dir` | `playlists` | Çalma listelerinin (`.m3u`) saklandığı klasör |
| `-b, --bind` | `0.0.0.0` | Dinlenecek adres |
| `-p, --port` | `6600` | TCP portu |
| `--password` | — | Bağlantı parolası (`MUZIKHUB_PASSWORD` ortam değişkeni de olur) |
| `--max-upload-mb` | `2048` | En büyük yükleme boyutu |
| `--volume` | `80` | Başlangıç ses düzeyi |
| `--audio-device` | sistem varsayılanı | Ses çıkış cihazı (`--list-devices` ile listelenir) |
| `--bluetooth` | kapalı | Bluetooth RFCOMM dinleyicisini aç |
| `--bt-channel` | `1` | RFCOMM kanalı (Linux; Windows otomatik seçer) |
| `--no-tcp` | kapalı | TCP'yi kapat |
| `--max-clients` | `0` | Aynı anda en fazla bağlantı (0 = sınırsız) |
| `--read-only` | kapalı | Dosya yüklemeyi ve klasör oluşturmayı kapat |

Günlük ayrıntısı: `RUST_LOG=debug`.

Desteklenen biçimler: mp3, flac, ogg/vorbis, wav, m4a/aac/alac, aiff.
Gizli (`.` ile başlayan) dosya ve klasörler varsayılan olarak gösterilmez.

### Bluetooth kurulumu

1. Sunucu bilgisayarı ile telefonu işletim sistemi ayarlarından **eşleştirin**.
2. Sunucuyu `--bluetooth` ile başlatın. Sunucu SPP hizmetini
   (`00001101-0000-1000-8000-00805F9B34FB`) kaydeder.
3. Uygulamada *Sunucu ekle → Bluetooth → Seç* ile eşleştirilmiş cihazı seçin.

Linux'ta kullanıcının BlueZ'e D-Bus erişimi olmalıdır (genellikle `bluetooth` grubu).

## Uygulama (Flutter)

Flutter 3.24+ gerekir.

```bash
cd app
flutter pub get
flutter run                 # bağlı Android cihazda
flutter build apk --release
flutter test                # protokol istemcisi birim testleri
```

Ekranlar:

- **Sunucular:** WiFi (IP/port) ya da Bluetooth (eşleştirilmiş cihaz) bağlantıları, isteğe bağlı parola.
- **Dosyalar:** sunucudaki klasörler. Bir dosyaya dokunmak o klasörü kuyruğa alıp o dosyadan
  başlatır. Uzun basınca: şimdi çal, kuyruğa ekle, çalma listesine ekle. `+` düğmesi:
  *Dosya kopyala* (telefondan sunucudaki açık klasöre) ve *Yeni klasör*.
- **Kuyruk:** sürükleyerek sıralama, sola kaydırarak silme, liste olarak kaydetme, temizleme.
- **Listeler:** kayıtlı çalma listeleri; oluşturma, çalma, kuyruğa ekleme, yeniden adlandırma,
  silme; liste içinde sıralama ve şarkı silme.
- **Şimdi çalıyor:** sarma, önceki/sonraki, karışık, tekrar (tümü / tek şarkı), ses düzeyi.

## Protokol uzantıları

Standart MPD komutlarına ek olarak:

```
mkdir "klasör/yolu"
upload "klasör/dosya.mp3" <bayt>\n<tam olarak <bayt> kadar ham veri>
```

Sunucu `upload` verisini her durumda sonuna kadar okur, ardından `OK` ya da `ACK` döner; böylece
hata olsa bile bağlantı senkronize kalır. Var olan dosyanın üzerine yazılmaz (`ACK [56@0]`).
Yollar müzik klasörünün dışına çıkamaz (`..`, mutlak yollar reddedilir).

## Lisans

Orijinal MALP GPL-3.0 lisanslıdır; MüzikHub da **GNU General Public License v3.0 veya sonrası
(GPL-3.0-or-later)** ile lisanslanmıştır.

Developed by Volkan SARI with AI assistance.
