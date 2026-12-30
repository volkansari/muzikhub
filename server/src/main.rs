//! muzikhub-server — MüzikHub Flutter istemcisi için dosya tabanlı müzik sunucusu.
//!
//! * MPD protokolünün bir alt kümesini konuşur (TCP, varsayılan port 6600).
//! * Albüm/veritabanı yoktur: müzik klasöründeki dosyalar doğrudan listelenir.
//! * Çalma kuyruğu, kayıtlı çalma listeleri (.m3u), dosya yükleme ve klasör oluşturma.
//! * İsteğe bağlı Bluetooth RFCOMM (SPP) dinleyicisi.
//! * Masaüstü yönetim arayüzü (`gui` özelliği): argümansız açılınca ya da `--gui` ile.

// Bazı yardımcılar yalnızca arayüz tarafından kullanılır.
#![cfg_attr(not(feature = "gui"), allow(dead_code))]

mod bluetooth;
mod config;
mod error;
#[cfg(feature = "gui")]
mod gui;
mod library;
mod logbuf;
mod player;
mod playlists;
mod protocol;
mod server;

use std::path::PathBuf;

use clap::Parser;

use crate::config::Config;
use crate::server::{BtState, Server};

#[derive(Parser, Debug)]
#[command(
    name = "muzikhub-server",
    version,
    about = "MüzikHub için MPD uyumlu müzik sunucusu"
)]
struct Args {
    /// Masaüstü yönetim arayüzünü aç
    #[arg(long, conflicts_with = "headless")]
    gui: bool,

    /// Arayüzü simge durumunda aç (oturum açılınca otomatik başlatmada kullanılır)
    #[cfg(feature = "gui")]
    #[arg(long, conflicts_with = "headless")]
    minimized: bool,

    /// Oturum açılınca otomatik başlatmayı aç ya da kapat ve çık
    #[cfg(feature = "gui")]
    #[arg(long, value_name = "on|off", value_parser = ["on", "off"], conflicts_with = "config")]
    set_autostart: Option<String>,

    /// Arayüz olmadan, yalnızca komut satırında çalış
    #[arg(long)]
    headless: bool,

    /// Ayarları bu TOML dosyasından oku (arayüzün kaydettiği biçim).
    /// Verilirse aşağıdaki ayar seçenekleri yok sayılır.
    #[arg(short = 'c', long)]
    config: Option<PathBuf>,

    /// Ses çıkış cihazlarını listele ve çık
    #[arg(long)]
    list_devices: bool,

    /// Müzik dosyalarının bulunduğu klasör
    #[arg(short = 'm', long, default_value = "music")]
    music_dir: PathBuf,

    /// Çalma listelerinin (.m3u) saklanacağı klasör
    #[arg(long, default_value = "playlists")]
    playlist_dir: PathBuf,

    /// Dinlenecek adres
    #[arg(short, long, default_value = "0.0.0.0")]
    bind: String,

    /// TCP portu
    #[arg(short, long, default_value_t = 6600)]
    port: u16,

    /// Bağlantı parolası (isteğe bağlı)
    #[arg(long, env = "MUZIKHUB_PASSWORD")]
    password: Option<String>,

    /// En büyük yükleme boyutu (MB)
    #[arg(long, default_value_t = 2048)]
    max_upload_mb: u64,

    /// Başlangıç ses düzeyi (0-100)
    #[arg(long, default_value_t = 80)]
    volume: u8,

    /// Ses çıkış cihazı (adı; `--list-devices` ile görülebilir)
    #[arg(long)]
    audio_device: Option<String>,

    /// Bluetooth RFCOMM dinleyicisini etkinleştir
    #[arg(long)]
    bluetooth: bool,

    /// RFCOMM kanalı (Linux; Windows'ta otomatik seçilir)
    #[arg(long, default_value_t = 1)]
    bt_channel: u8,

    /// TCP dinleyicisini kapat (yalnızca Bluetooth)
    #[arg(long)]
    no_tcp: bool,

    /// Aynı anda en fazla bağlantı (0 = sınırsız)
    #[arg(long, default_value_t = 0)]
    max_clients: u32,

    /// Dosya yüklemeyi ve klasör oluşturmayı kapat
    #[arg(long)]
    read_only: bool,
}

impl Args {
    fn to_config(&self) -> Config {
        let d = Config::default();
        Config {
            music_dir: self.music_dir.clone(),
            playlist_dir: self.playlist_dir.clone(),
            tcp_enabled: !self.no_tcp,
            bind: self.bind.clone(),
            port: self.port,
            password: self.password.clone().unwrap_or_default(),
            max_clients: self.max_clients,
            bluetooth: self.bluetooth,
            bt_channel: self.bt_channel,
            audio_device: self.audio_device.clone().unwrap_or_default(),
            volume: self.volume.min(100),
            allow_upload: !self.read_only,
            allow_mkdir: !self.read_only,
            max_upload_mb: self.max_upload_mb,
            log_level: std::env::var("RUST_LOG")
                .ok()
                .filter(|l| logbuf::parse_level(l).is_some())
                .unwrap_or(d.log_level.clone()),
            ..d
        }
        .normalized()
    }
}

/// Arayüz mü açılsın? `--gui` her zaman; argümansız başlatmada ekran varsa.
fn want_gui(args: &Args) -> bool {
    if !cfg!(feature = "gui") || args.headless {
        return false;
    }
    if args.gui {
        return true;
    }
    #[cfg(feature = "gui")]
    if args.minimized {
        return true;
    }
    let no_args = std::env::args_os().len() <= 1;
    no_args && display_available()
}

fn display_available() -> bool {
    if cfg!(any(windows, target_os = "macos")) {
        return true;
    }
    std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some()
}

fn main() -> anyhow::Result<()> {
    let args = Args::parse();

    if args.list_devices {
        for d in player::output_devices() {
            println!("{d}");
        }
        return Ok(());
    }

    #[cfg(feature = "gui")]
    if let Some(v) = &args.set_autostart {
        return gui::autostart::configure(v == "on");
    }

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    if want_gui(&args) {
        #[cfg(feature = "gui")]
        {
            let path = args.config.clone().unwrap_or_else(config::default_path);
            let (cfg, load_error) = Config::load_or_default(&path);
            logbuf::init(cfg.log_filter());
            if let Some(e) = &load_error {
                log::error!("Ayar dosyası okunamadı, varsayılanlar kullanılıyor: {e}");
            }
            return gui::run(rt, path, cfg, args.minimized);
        }
    }

    let cfg = match &args.config {
        Some(path) => Config::load(path)?,
        None => args.to_config(),
    };
    logbuf::init(cfg.log_filter());
    if let Some(path) = &args.config {
        log::info!("Ayarlar: {}", path.display());
    }
    rt.block_on(run_headless(cfg))
}

async fn run_headless(cfg: Config) -> anyhow::Result<()> {
    let server = Server::start(&cfg).await?;
    if let BtState::Failed(e) = &server.bt_state {
        log::warn!("Bluetooth kullanılamıyor: {e}");
    }
    log::info!("Çalışıyor. Çıkmak için Ctrl+C.");
    tokio::signal::ctrl_c().await?;
    log::info!("Kapatılıyor");
    server.stop();
    Ok(())
}
