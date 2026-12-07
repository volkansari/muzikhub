//! Çalışan bir sunucu örneği: ayarlardan başlatılır, bırakıldığında
//! (ya da `stop` ile) tüm dinleyiciler ve bağlantılar kapanır.

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio::task::JoinHandle;

use crate::bluetooth::{self, BtGuard};
use crate::config::Config;
use crate::library::{Library, LibraryOptions};
use crate::player::{self, AudioOutput, Core, PlayerOptions};
use crate::playlists::PlaylistStore;
use crate::protocol::{handle_client, Ctx, Permissions};

/// Bluetooth dinleyicisinin durumu.
#[derive(Clone, Debug)]
pub enum BtState {
    Off,
    On(String),
    Failed(String),
}

pub struct Server {
    pub ctx: Arc<Ctx>,
    pub tcp_addr: Option<SocketAddr>,
    pub bt_state: BtState,
    /// Müzik klasörü (gösterim için sadeleştirilmiş).
    pub music_dir: PathBuf,
    /// Ses çıkışı açılamadıysa nedeni.
    pub audio_error: Option<String>,
    shutdown: watch::Sender<bool>,
    _tasks: Tasks,
    // Sıra önemli: önce Bluetooth, sonra ses cihazı kapanır.
    _bt: Option<BtGuard>,
    _audio: Option<AudioOutput>,
}

impl Server {
    pub async fn start(cfg: &Config) -> anyhow::Result<Self> {
        let errs = cfg.validate();
        if !errs.is_empty() {
            anyhow::bail!(errs.join("\n"));
        }

        std::fs::create_dir_all(&cfg.music_dir).with_context(|| {
            format!("Müzik klasörü oluşturulamadı: {}", cfg.music_dir.display())
        })?;
        let music_dir = cfg.music_dir.canonicalize()?;
        let library = Arc::new(Library::new(
            music_dir.clone(),
            LibraryOptions {
                show_hidden: cfg.show_hidden,
                follow_symlinks: cfg.follow_symlinks,
                extensions: cfg.extensions.clone(),
                allow_overwrite: cfg.allow_overwrite,
            },
        ));
        let playlists = PlaylistStore::new(cfg.playlist_dir.clone()).with_context(|| {
            format!(
                "Çalma listesi klasörü oluşturulamadı: {}",
                cfg.playlist_dir.display()
            )
        })?;

        let device = cfg.audio_device.clone();
        let (audio, audio_error) =
            match tokio::task::spawn_blocking(move || player::open_output(&device)).await? {
                Ok(a) => {
                    log::info!("Ses çıkışı: {}", a.name);
                    (Some(a), None)
                }
                Err(e) => {
                    log::error!("Ses çıkışı açılamadı ({e}); çalma devre dışı.");
                    (None, Some(e.to_string()))
                }
            };
        let output_name = audio
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_else(|| "Ses çıkışı yok".into());

        let core = Core::new(
            audio.as_ref().map(|a| a.handle.clone()),
            library.clone(),
            PlayerOptions {
                volume: cfg.volume,
                max_volume: cfg.max_volume,
                repeat: cfg.repeat,
                random: cfg.random,
                single: cfg.single,
                consume: cfg.consume,
            },
        );

        let (shutdown, shutdown_rx) = watch::channel(false);
        let ctx = Arc::new(Ctx::new(
            core,
            library,
            playlists,
            Some(cfg.password.clone()).filter(|p| !p.is_empty()),
            cfg.max_upload_mb.saturating_mul(1024 * 1024),
            Permissions {
                allow_upload: cfg.allow_upload,
                allow_mkdir: cfg.allow_mkdir,
                allow_playlist_edit: cfg.allow_playlist_edit,
            },
            (cfg.idle_timeout_secs > 0).then(|| Duration::from_secs(cfg.idle_timeout_secs)),
            cfg.max_clients,
            output_name,
            shutdown_rx,
        ));
        log::info!("Müzik klasörü: {}", display_path(&music_dir).display());

        let mut tasks = Tasks::default();

        // Şarkı bitişlerini izleyen görev
        {
            let ctx = ctx.clone();
            tasks.0.push(tokio::spawn(async move {
                let mut iv = tokio::time::interval(Duration::from_millis(250));
                loop {
                    iv.tick().await;
                    ctx.core().tick();
                }
            }));
        }

        let mut tcp_addr = None;
        if cfg.tcp_enabled {
            let addr = format!("{}:{}", cfg.bind.trim(), cfg.port);
            let addr: SocketAddr = match cfg.bind.trim().parse::<std::net::IpAddr>() {
                Ok(ip) => SocketAddr::new(ip, cfg.port),
                Err(_) => anyhow::bail!("Geçersiz dinleme adresi: {addr}"),
            };
            // Yeniden başlatmada eski dinleyicinin kapanması birkaç ms sürebilir.
            let mut attempt = 0;
            let listener = loop {
                match TcpListener::bind(addr).await {
                    Ok(l) => break l,
                    Err(e) if e.kind() == std::io::ErrorKind::AddrInUse && attempt < 15 => {
                        attempt += 1;
                        tokio::time::sleep(Duration::from_millis(100)).await;
                    }
                    Err(e) => {
                        let hint = if e.kind() == std::io::ErrorKind::AddrInUse {
                            " (port başka bir program tarafından kullanılıyor)"
                        } else {
                            ""
                        };
                        return Err(
                            anyhow::Error::new(e).context(format!("{addr} dinlenemedi{hint}"))
                        );
                    }
                }
            };
            let local = listener.local_addr().unwrap_or(addr);
            log::info!("TCP dinleniyor: {local}");
            tcp_addr = Some(local);
            let ctx = ctx.clone();
            tasks.0.push(tokio::spawn(async move {
                loop {
                    match listener.accept().await {
                        Ok((stream, peer)) => {
                            let _ = stream.set_nodelay(true);
                            tokio::spawn(handle_client(ctx.clone(), stream, peer.to_string()));
                        }
                        Err(e) => {
                            log::warn!("accept hatası: {e}");
                            tokio::time::sleep(Duration::from_millis(200)).await;
                        }
                    }
                }
            }));
        }

        let mut bt = None;
        let mut bt_state = BtState::Off;
        if cfg.bluetooth {
            match bluetooth::start(ctx.clone(), cfg.bt_channel, &cfg.bt_name).await {
                Ok(g) => {
                    bt_state = BtState::On(g.description.clone());
                    bt = Some(g);
                }
                Err(e) => {
                    log::error!("Bluetooth başlatılamadı: {e:#}");
                    if !cfg.tcp_enabled {
                        let _ = shutdown.send(true);
                        return Err(e.context("Bluetooth başlatılamadı ve TCP kapalı"));
                    }
                    bt_state = BtState::Failed(format!("{e:#}"));
                }
            }
        }

        Ok(Self {
            ctx,
            tcp_addr,
            bt_state,
            music_dir: display_path(&music_dir),
            audio_error,
            shutdown,
            _tasks: tasks,
            _bt: bt,
            _audio: audio,
        })
    }

    pub fn uptime(&self) -> Duration {
        self.ctx.started.elapsed()
    }

    /// Sunucuyu durdurur (bırakmakla aynı).
    pub fn stop(self) {}
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
        self.ctx.core().stop();
        log::info!("Sunucu durduruldu");
    }
}

/// Bırakıldığında tüm görevleri iptal eder (başlatma yarıda kalırsa da).
#[derive(Default)]
struct Tasks(Vec<JoinHandle<()>>);

impl Drop for Tasks {
    fn drop(&mut self) {
        for t in &self.0 {
            t.abort();
        }
    }
}

/// Windows'ta `canonicalize` yolları `\\?\C:\...` biçiminde döndürür; gösterim için öneki kaldırır.
pub fn display_path(p: &std::path::Path) -> PathBuf {
    let s = p.to_string_lossy();
    match s.strip_prefix(r"\\?\") {
        Some(rest) if rest.as_bytes().get(1) == Some(&b':') => PathBuf::from(rest),
        _ => p.to_path_buf(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn display_path_strips_verbatim_prefix() {
        let p = std::path::Path::new(r"\\?\C:\Users\x\music");
        assert_eq!(
            super::display_path(p),
            std::path::PathBuf::from(r"C:\Users\x\music")
        );
        // UNC yolları olduğu gibi kalır.
        let unc = std::path::Path::new(r"\\?\UNC\server\share");
        assert_eq!(super::display_path(unc), unc.to_path_buf());
        let plain = std::path::Path::new("/srv/muzik");
        assert_eq!(super::display_path(plain), plain.to_path_buf());
    }

    /// Durdurulan sunucunun portu hemen yeniden kullanılabilmeli (arayüzdeki "Yeniden başlat").
    #[tokio::test(flavor = "multi_thread")]
    async fn restart_on_same_port() {
        use tokio::io::AsyncReadExt;
        let dir = std::env::temp_dir().join(format!("muzikhub-test-{}", std::process::id()));
        let port = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let cfg = crate::config::Config {
            music_dir: dir.join("music"),
            playlist_dir: dir.join("playlists"),
            bind: "127.0.0.1".into(),
            port,
            ..Default::default()
        };
        let first = super::Server::start(&cfg).await.unwrap();
        assert_eq!(first.tcp_addr.unwrap().port(), port);
        let mut c = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        let mut buf = [0u8; 64];
        let n = c.read(&mut buf).await.unwrap();
        assert!(buf[..n].starts_with(b"OK MPD"));
        first.stop();
        // Açık bağlantı da kapanmalı.
        let n = tokio::time::timeout(std::time::Duration::from_secs(2), c.read(&mut buf))
            .await
            .unwrap()
            .unwrap_or(0);
        assert_eq!(n, 0);

        let second = super::Server::start(&cfg).await.unwrap();
        assert_eq!(second.tcp_addr.unwrap().port(), port);
        drop(second);
        let _ = std::fs::remove_dir_all(dir);
    }
}
