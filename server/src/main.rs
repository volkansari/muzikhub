//! muzikhub-server — MüzikHub Flutter istemcisi için dosya tabanlı müzik sunucusu.
//!
//! * MPD protokolünün bir alt kümesini konuşur (TCP, varsayılan port 6600).
//! * Albüm/veritabanı yoktur: müzik klasöründeki dosyalar doğrudan listelenir.
//! * Çalma kuyruğu, kayıtlı çalma listeleri (.m3u), dosya yükleme ve klasör oluşturma.
//! * İsteğe bağlı Bluetooth RFCOMM (SPP) dinleyicisi.

mod bluetooth;
mod error;
mod library;
mod player;
mod playlists;
mod protocol;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use clap::Parser;
use tokio::net::TcpListener;

use crate::library::Library;
use crate::player::Core;
use crate::playlists::PlaylistStore;
use crate::protocol::{handle_client, Ctx};

#[derive(Parser, Debug)]
#[command(name = "muzikhub-server", version, about = "MüzikHub için MPD uyumlu müzik sunucusu")]
struct Args {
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

    /// Bluetooth RFCOMM dinleyicisini etkinleştir
    #[arg(long)]
    bluetooth: bool,

    /// RFCOMM kanalı (Linux; Windows'ta otomatik seçilir)
    #[arg(long, default_value_t = 1)]
    bt_channel: u8,

    /// TCP dinleyicisini kapat (yalnızca Bluetooth)
    #[arg(long)]
    no_tcp: bool,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();
    let args = Args::parse();

    std::fs::create_dir_all(&args.music_dir)
        .with_context(|| format!("Müzik klasörü oluşturulamadı: {}", args.music_dir.display()))?;
    let music_dir = args.music_dir.canonicalize()?;
    let library = Arc::new(Library::new(music_dir.clone()));
    let playlists = PlaylistStore::new(args.playlist_dir.clone())
        .with_context(|| format!("Çalma listesi klasörü oluşturulamadı: {}", args.playlist_dir.display()))?;

    let output = match player::open_output() {
        Ok(h) => Some(h),
        Err(e) => {
            log::error!("Ses çıkışı açılamadı ({e}); çalma devre dışı.");
            None
        }
    };

    let ctx = Arc::new(Ctx {
        core: Mutex::new(Core::new(output, library.clone(), args.volume)),
        library,
        playlists,
        password: args.password.clone().filter(|p| !p.is_empty()),
        max_upload: args.max_upload_mb.saturating_mul(1024 * 1024),
        started: Instant::now(),
    });

    log::info!("Müzik klasörü: {}", music_dir.display());

    // Şarkı bitişlerini izleyen görev
    {
        let ctx = ctx.clone();
        tokio::spawn(async move {
            let mut iv = tokio::time::interval(Duration::from_millis(250));
            loop {
                iv.tick().await;
                ctx.core.lock().unwrap_or_else(|e| e.into_inner()).tick();
            }
        });
    }

    if args.bluetooth {
        if let Err(e) = bluetooth::start(ctx.clone(), args.bt_channel).await {
            log::error!("Bluetooth başlatılamadı: {e:#}");
            if args.no_tcp {
                return Err(e);
            }
        }
    }

    if args.no_tcp {
        log::info!("TCP kapalı; yalnızca Bluetooth. Çıkmak için Ctrl+C.");
        tokio::signal::ctrl_c().await?;
        return Ok(());
    }

    let addr = format!("{}:{}", args.bind, args.port);
    let listener = TcpListener::bind(&addr)
        .await
        .with_context(|| format!("{addr} dinlenemedi"))?;
    log::info!("TCP dinleniyor: {addr}");

    loop {
        tokio::select! {
            res = listener.accept() => {
                match res {
                    Ok((stream, peer)) => {
                        let _ = stream.set_nodelay(true);
                        tokio::spawn(handle_client(ctx.clone(), stream, peer.to_string()));
                    }
                    Err(e) => log::warn!("accept hatası: {e}"),
                }
            }
            _ = tokio::signal::ctrl_c() => {
                log::info!("Kapatılıyor");
                return Ok(());
            }
        }
    }
}
