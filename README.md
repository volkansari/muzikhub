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
app/      Flutter uygulaması (Android + Windows; Bluetooth yalnızca Android)
server/   Rust sunucusu (muzikhub-server)
```

## Sunucu (Rust)

### Derleme

```bash
cd server
cargo build --release
```

- **Windows:** ek bir şey gerekmez. Bluetooth desteği her zaman derlenir.
- **Linux:** ses için ALSA başlıkları gerekir: `sudo apt install libasound2-dev pkg-config`.
  Bluetooth için ayrıca `sudo apt install libdbus-1-dev` ve:
  ```bash
  cargo build --release --features bluetooth
  ```

### Çalıştırma

```bash
muzikhub-server --music-dir /srv/muzik --playlist-dir /srv/listeler
muzikhub-server --music-dir D:\Muzik --bluetooth            # WiFi + Bluetooth
muzikhub-server --music-dir ~/Muzik --bluetooth --no-tcp    # yalnızca Bluetooth
```

| Seçenek | Varsayılan | Açıklama |
|---|---|---|
| `-m, --music-dir` | `music` | Listelenecek ve çalınacak müzik klasörü |
| `--playlist-dir` | `playlists` | Çalma listelerinin (`.m3u`) saklandığı klasör |
| `-b, --bind` | `0.0.0.0` | Dinlenecek adres |
| `-p, --port` | `6600` | TCP portu |
| `--password` | — | Bağlantı parolası (`MUZIKHUB_PASSWORD` ortam değişkeni de olur) |
| `--max-upload-mb` | `2048` | En büyük yükleme boyutu |
| `--volume` | `80` | Başlangıç ses düzeyi |
| `--bluetooth` | kapalı | Bluetooth RFCOMM dinleyicisini aç |
| `--bt-channel` | `1` | RFCOMM kanalı (Linux; Windows otomatik seçer) |
| `--no-tcp` | kapalı | TCP'yi kapat |

Günlük ayrıntısı: `RUST_LOG=debug`.

Desteklenen biçimler: mp3, flac, ogg/vorbis, wav, m4a/aac/alac, aiff.
Gizli (`.` ile başlayan) dosya ve klasörler gösterilmez.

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

Orijinal MALP GPL-3.0 lisanslıdır; MüzikHub da GPL-3.0-or-later olarak lisanslanmıştır.
