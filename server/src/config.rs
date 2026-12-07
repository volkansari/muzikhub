//! Sunucu ayarları: komut satırından ya da TOML ayar dosyasından okunur;
//! arayüz bu dosyayı düzenler.

use std::net::IpAddr;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::library::AUDIO_EXTENSIONS;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Yalnızca masaüstü arayüzünü ilgilendiren ayarlar.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiConfig {
    /// Arayüz açılınca sunucuyu hemen başlat.
    pub autostart_server: bool,
    /// Pencereyi simge durumunda başlat.
    pub start_minimized: bool,
    /// Oturum açılınca uygulamayı başlat.
    pub launch_at_login: bool,
    /// Sunucu çalışırken pencere kapatılınca onay iste.
    pub confirm_exit: bool,
    pub theme: Theme,
    /// Arayüz ölçeği (1.0 = %100).
    pub scale: f32,
    /// Günlük ekranında en fazla kaç satır gösterilsin.
    pub log_lines: usize,
}

impl Default for GuiConfig {
    fn default() -> Self {
        Self {
            autostart_server: true,
            start_minimized: false,
            launch_at_login: false,
            confirm_exit: true,
            theme: Theme::System,
            scale: 1.0,
            log_lines: 2000,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    // ------------------------------------------------------------ klasörler
    pub music_dir: PathBuf,
    pub playlist_dir: PathBuf,

    // ----------------------------------------------------------------- ağ
    pub tcp_enabled: bool,
    pub bind: String,
    pub port: u16,
    /// Boşsa parola istenmez.
    pub password: String,
    /// Aynı anda en fazla bağlantı (0 = sınırsız).
    pub max_clients: u32,
    /// Bu kadar saniye komut gelmezse bağlantı kapatılır (0 = kapalı).
    pub idle_timeout_secs: u64,

    // ----------------------------------------------------------- bluetooth
    pub bluetooth: bool,
    /// RFCOMM kanalı (Linux; Windows otomatik seçer).
    pub bt_channel: u8,
    /// SDP kaydında görünen hizmet adı.
    pub bt_name: String,

    // ----------------------------------------------------------------- ses
    /// Ses çıkış cihazının adı (boş = sistem varsayılanı).
    pub audio_device: String,
    pub volume: u8,
    /// İstemcilerin ayarlayabileceği en yüksek ses düzeyi.
    pub max_volume: u8,
    pub repeat: bool,
    pub random: bool,
    pub single: bool,
    pub consume: bool,

    // ------------------------------------------------------------ kütüphane
    pub show_hidden: bool,
    pub follow_symlinks: bool,
    /// Çalınabilir kabul edilen uzantılar (noktasız, küçük harf).
    pub extensions: Vec<String>,

    // -------------------------------------------------------------- izinler
    pub allow_upload: bool,
    pub allow_overwrite: bool,
    pub allow_mkdir: bool,
    pub allow_playlist_edit: bool,
    pub max_upload_mb: u64,

    // --------------------------------------------------------------- günlük
    /// off, error, warn, info, debug, trace
    pub log_level: String,

    pub gui: GuiConfig,
}

impl Default for Config {
    fn default() -> Self {
        let dirs = directories::UserDirs::new();
        let music_dir = dirs
            .as_ref()
            .and_then(|d| d.audio_dir().map(Path::to_path_buf))
            .unwrap_or_else(|| PathBuf::from("music"));
        let playlist_dir = project_dirs()
            .map(|p| p.data_dir().join("playlists"))
            .unwrap_or_else(|| PathBuf::from("playlists"));
        Self {
            music_dir,
            playlist_dir,
            tcp_enabled: true,
            bind: "0.0.0.0".into(),
            port: 6600,
            password: String::new(),
            max_clients: 0,
            idle_timeout_secs: 0,
            bluetooth: false,
            bt_channel: 1,
            bt_name: "MüzikHub Sunucu".into(),
            audio_device: String::new(),
            volume: 80,
            max_volume: 100,
            repeat: false,
            random: false,
            single: false,
            consume: false,
            show_hidden: false,
            follow_symlinks: true,
            extensions: AUDIO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            allow_upload: true,
            allow_overwrite: false,
            allow_mkdir: true,
            allow_playlist_edit: true,
            max_upload_mb: 2048,
            log_level: "info".into(),
            gui: GuiConfig::default(),
        }
    }
}

fn project_dirs() -> Option<directories::ProjectDirs> {
    directories::ProjectDirs::from("com", "MuzikHub", "MuzikHub")
}

/// Arayüzün kullandığı varsayılan ayar dosyası.
pub fn default_path() -> PathBuf {
    project_dirs()
        .map(|p| p.config_dir().join("config.toml"))
        .unwrap_or_else(|| PathBuf::from("muzikhub.toml"))
}

impl Config {
    pub fn load(path: &Path) -> anyhow::Result<Self> {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("{} okunamadı", path.display()))?;
        let cfg: Config =
            toml::from_str(&text).with_context(|| format!("{} geçersiz", path.display()))?;
        Ok(cfg.normalized())
    }

    /// Dosya yoksa varsayılanları döndürür; bozuksa hatayı da bildirir.
    pub fn load_or_default(path: &Path) -> (Self, Option<String>) {
        if !path.exists() {
            return (Self::default(), None);
        }
        match Self::load(path) {
            Ok(c) => (c, None),
            Err(e) => (Self::default(), Some(format!("{e:#}"))),
        }
    }

    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)
                .with_context(|| format!("{} oluşturulamadı", dir.display()))?;
        }
        let text = toml::to_string_pretty(self)?;
        let tmp = path.with_extension("toml.tmp");
        std::fs::write(&tmp, text).with_context(|| format!("{} yazılamadı", tmp.display()))?;
        std::fs::rename(&tmp, path).with_context(|| format!("{} yazılamadı", path.display()))?;
        Ok(())
    }

    /// Uzantıları temizler, değerleri sınırlar içine alır.
    pub fn normalized(mut self) -> Self {
        let mut ext: Vec<String> = self
            .extensions
            .iter()
            .map(|e| e.trim().trim_start_matches('.').to_ascii_lowercase())
            .filter(|e| !e.is_empty())
            .collect();
        ext.sort();
        ext.dedup();
        self.extensions = ext;
        self.max_volume = self.max_volume.clamp(1, 100);
        self.volume = self.volume.min(self.max_volume);
        self.bt_channel = self.bt_channel.clamp(1, 30);
        self.gui.scale = self.gui.scale.clamp(0.5, 3.0);
        self.gui.log_lines = self.gui.log_lines.clamp(100, 5000);
        self
    }

    /// Sunucuyu başlatmayı engelleyen sorunlar.
    pub fn validate(&self) -> Vec<String> {
        let mut errs = Vec::new();
        if self.music_dir.as_os_str().is_empty() {
            errs.push("Müzik klasörü boş olamaz.".into());
        }
        if self.playlist_dir.as_os_str().is_empty() {
            errs.push("Çalma listesi klasörü boş olamaz.".into());
        }
        if !self.tcp_enabled && !self.bluetooth {
            errs.push("TCP ve Bluetooth'un ikisi birden kapalı: istemciler bağlanamaz.".into());
        }
        if self.tcp_enabled {
            if self.bind.trim().parse::<IpAddr>().is_err() {
                errs.push(format!(
                    "Geçersiz dinleme adresi: \"{}\" (ör. 0.0.0.0 ya da ::)",
                    self.bind
                ));
            }
            if self.port == 0 {
                errs.push("Port 0 olamaz.".into());
            }
        }
        if self.extensions.iter().all(|e| e.trim().is_empty()) {
            errs.push("En az bir dosya uzantısı gerekli.".into());
        }
        if self.max_upload_mb == 0 && self.allow_upload {
            errs.push("Yükleme açıkken en büyük yükleme boyutu 0 olamaz.".into());
        }
        if logbuf_level(&self.log_level).is_none() {
            errs.push(format!("Geçersiz günlük düzeyi: {}", self.log_level));
        }
        errs
    }

    pub fn log_filter(&self) -> log::LevelFilter {
        logbuf_level(&self.log_level).unwrap_or(log::LevelFilter::Info)
    }
}

fn logbuf_level(s: &str) -> Option<log::LevelFilter> {
    crate::logbuf::parse_level(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.port = 7000;
        c.extensions = vec![".MP3".into(), "flac".into(), "".into(), "mp3".into()];
        let c = c.normalized();
        assert_eq!(c.extensions, vec!["flac", "mp3"]);
        let text = toml::to_string_pretty(&c).unwrap();
        let back: Config = toml::from_str(&text).unwrap();
        assert_eq!(back, c);
    }

    #[test]
    fn missing_fields_use_defaults() {
        let c: Config = toml::from_str("port = 6700\n[gui]\nscale = 1.5\n").unwrap();
        assert_eq!(c.port, 6700);
        assert!(c.tcp_enabled);
        assert_eq!(c.gui.scale, 1.5);
        assert!(c.gui.confirm_exit);
    }

    #[test]
    fn validation() {
        let mut c = Config::default();
        assert!(c.validate().is_empty());
        c.tcp_enabled = false;
        assert!(!c.validate().is_empty());
        c.tcp_enabled = true;
        c.bind = "abc".into();
        assert!(!c.validate().is_empty());
    }
}
