//! Müzik klasörü üzerinde dosya sistemi işlemleri: güvenli yol çözümleme,
//! dizin listeleme, etiket okuma (önbellekli) ve özyinelemeli tarama.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use lofty::prelude::*;

use crate::error::Ack;

/// Çalınabilir kabul edilen dosya uzantıları.
pub const AUDIO_EXTENSIONS: &[&str] = &[
    "mp3", "flac", "ogg", "oga", "wav", "m4a", "aac", "aif", "aiff", "mp4",
];

#[derive(Clone, Default, Debug)]
pub struct Meta {
    pub duration: Option<f64>,
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub track: Option<u32>,
}

/// Kütüphanenin davranışını belirleyen ayarlar.
#[derive(Clone, Debug)]
pub struct LibraryOptions {
    /// `.` ile başlayan dosya ve klasörleri göster.
    pub show_hidden: bool,
    /// Sembolik bağlantıları izle.
    pub follow_symlinks: bool,
    /// Çalınabilir uzantılar (noktasız, küçük harf).
    pub extensions: Vec<String>,
    /// Yüklemede var olan dosyanın üzerine yazılabilir.
    pub allow_overwrite: bool,
}

impl Default for LibraryOptions {
    fn default() -> Self {
        Self {
            show_hidden: false,
            follow_symlinks: true,
            extensions: AUDIO_EXTENSIONS.iter().map(|s| s.to_string()).collect(),
            allow_overwrite: false,
        }
    }
}

/// Kütüphane taraması özeti.
#[derive(Clone, Copy, Debug, Default)]
pub struct ScanStats {
    pub dirs: u64,
    pub songs: u64,
    pub bytes: u64,
}

pub struct Library {
    pub root: PathBuf,
    pub opts: LibraryOptions,
    cache: Mutex<HashMap<PathBuf, (Option<SystemTime>, Meta)>>,
}

fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Yarım kalmış yükleme dosyası (`.ad.mp3.part`): hiçbir zaman gösterilmez.
fn is_partial_upload(name: &str) -> bool {
    name.starts_with('.') && name.ends_with(".part")
}

/// URI'yi normalize eder: baştaki/sondaki `/` kaldırılır, boş parçalar atılır.
/// `..`, `.`, `\`, `:` içeren parçalar reddedilir (klasör dışına çıkmayı önler).
pub fn normalize_uri(uri: &str) -> Result<String, Ack> {
    let mut parts = Vec::new();
    for part in uri.split('/') {
        if part.is_empty() {
            continue;
        }
        if part == "."
            || part == ".."
            || part.contains('\\')
            || part.contains(':')
            || part.contains('\0')
        {
            return Err(Ack::arg(format!("Geçersiz yol: {uri}")));
        }
        parts.push(part);
    }
    Ok(parts.join("/"))
}

pub fn format_time(t: SystemTime) -> String {
    humantime::format_rfc3339_seconds(t).to_string()
}

impl Library {
    pub fn new(root: PathBuf, opts: LibraryOptions) -> Self {
        Self {
            root,
            opts,
            cache: Mutex::new(HashMap::new()),
        }
    }

    pub fn is_audio(&self, path: &Path) -> bool {
        path.extension()
            .and_then(|e| e.to_str())
            .map(|e| {
                let e = e.to_ascii_lowercase();
                self.opts.extensions.contains(&e)
            })
            .unwrap_or(false)
    }

    /// Bir klasör girdisinin listelenip listelenmeyeceği.
    fn visible(&self, name: &str) -> bool {
        !is_partial_upload(name) && (self.opts.show_hidden || !is_hidden(name))
    }

    /// Sembolik bağlantı ayarına göre girdinin klasör olup olmadığı; `None` = atla.
    fn entry_is_dir(&self, entry: &std::fs::DirEntry) -> Option<bool> {
        let ft = entry.file_type().ok()?;
        if ft.is_symlink() {
            if !self.opts.follow_symlinks {
                return None;
            }
            return Some(entry.path().is_dir());
        }
        Some(ft.is_dir())
    }

    /// Tüm kütüphaneyi tarar: klasör, şarkı sayısı ve toplam boyut.
    pub fn scan_stats(&self) -> ScanStats {
        let mut st = ScanStats::default();
        self.scan_dir(&self.root, &mut st, 0);
        st
    }

    fn scan_dir(&self, path: &Path, st: &mut ScanStats, depth: u32) {
        if depth > 32 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        for e in rd.flatten() {
            if !self.visible(&e.file_name().to_string_lossy()) {
                continue;
            }
            match self.entry_is_dir(&e) {
                Some(true) => {
                    st.dirs += 1;
                    self.scan_dir(&e.path(), st, depth + 1);
                }
                Some(false) if self.is_audio(&e.path()) => {
                    st.songs += 1;
                    st.bytes += e.metadata().map(|m| m.len()).unwrap_or(0);
                }
                _ => {}
            }
        }
    }

    /// URI'yi müzik klasörü içindeki mutlak yola çevirir.
    pub fn resolve(&self, uri: &str) -> Result<PathBuf, Ack> {
        let norm = normalize_uri(uri)?;
        let mut p = self.root.clone();
        for part in norm.split('/').filter(|s| !s.is_empty()) {
            p.push(part);
        }
        Ok(p)
    }

    pub fn clear_cache(&self) {
        self.cache.lock().unwrap().clear();
    }

    /// Etiket ve süre bilgisini okur; dosyanın değişme zamanına göre önbelleğe alır.
    pub fn meta(&self, path: &Path) -> Meta {
        let mtime = std::fs::metadata(path).and_then(|m| m.modified()).ok();
        if let Some((cached_time, meta)) = self.cache.lock().unwrap().get(path) {
            if *cached_time == mtime {
                return meta.clone();
            }
        }
        let meta = read_meta(path);
        self.cache
            .lock()
            .unwrap()
            .insert(path.to_path_buf(), (mtime, meta.clone()));
        meta
    }

    /// MPD biçiminde tek bir şarkının bilgi bloğu.
    pub fn song_info(&self, uri: &str) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "file: {uri}");
        if let Ok(path) = self.resolve(uri) {
            if let Ok(md) = std::fs::metadata(&path) {
                if let Ok(t) = md.modified() {
                    let _ = writeln!(out, "Last-Modified: {}", format_time(t));
                }
                let _ = writeln!(out, "size: {}", md.len());
                let meta = self.meta(&path);
                if let Some(d) = meta.duration {
                    let _ = writeln!(out, "Time: {}", d.round() as u64);
                    let _ = writeln!(out, "duration: {d:.3}");
                }
                if let Some(v) = &meta.title {
                    let _ = writeln!(out, "Title: {}", one_line(v));
                }
                if let Some(v) = &meta.artist {
                    let _ = writeln!(out, "Artist: {}", one_line(v));
                }
                if let Some(v) = &meta.album {
                    let _ = writeln!(out, "Album: {}", one_line(v));
                }
                if let Some(v) = meta.track {
                    let _ = writeln!(out, "Track: {v}");
                }
            }
        }
        out
    }

    /// `lsinfo`: bir klasörün alt klasörlerini ve ses dosyalarını listeler.
    pub fn lsinfo(&self, uri: &str) -> Result<String, Ack> {
        let norm = normalize_uri(uri)?;
        let path = self.resolve(&norm)?;
        let md = std::fs::metadata(&path)
            .map_err(|_| Ack::no_exist("Böyle bir dosya ya da klasör yok"))?;
        if md.is_file() {
            return Ok(self.song_info(&norm));
        }
        let mut dirs = Vec::new();
        let mut files = Vec::new();
        let rd = std::fs::read_dir(&path).map_err(|e| Ack::system(e.to_string()))?;
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if !self.visible(&name) {
                continue;
            }
            let Some(is_dir) = self.entry_is_dir(&entry) else {
                continue;
            };
            if is_dir {
                dirs.push((name, entry.metadata().ok().and_then(|m| m.modified().ok())));
            } else if self.is_audio(&entry.path()) {
                files.push(name);
            }
        }
        dirs.sort_by_key(|(n, _)| n.to_lowercase());
        files.sort_by_key(|n| n.to_lowercase());

        let join = |name: &str| {
            if norm.is_empty() {
                name.to_string()
            } else {
                format!("{norm}/{name}")
            }
        };
        let mut out = String::new();
        for (name, mtime) in dirs {
            let _ = writeln!(out, "directory: {}", join(&name));
            if let Some(t) = mtime {
                let _ = writeln!(out, "Last-Modified: {}", format_time(t));
            }
        }
        for name in files {
            out.push_str(&self.song_info(&join(&name)));
        }
        Ok(out)
    }

    /// Bir URI'nin altındaki tüm ses dosyalarını (sıralı) döndürür.
    /// URI bir dosya ise yalnızca kendisini döndürür.
    pub fn collect_songs(&self, uri: &str) -> Result<Vec<String>, Ack> {
        let norm = normalize_uri(uri)?;
        let path = self.resolve(&norm)?;
        let md = std::fs::metadata(&path)
            .map_err(|_| Ack::no_exist("Böyle bir dosya ya da klasör yok"))?;
        if md.is_file() {
            if !self.is_audio(&path) {
                return Err(Ack::arg("Desteklenmeyen dosya türü"));
            }
            return Ok(vec![norm]);
        }
        let mut out = Vec::new();
        self.walk(&path, &norm, &mut out, 0);
        Ok(out)
    }

    fn walk(&self, path: &Path, uri: &str, out: &mut Vec<String>, depth: u32) {
        if depth > 32 {
            return;
        }
        let Ok(rd) = std::fs::read_dir(path) else {
            return;
        };
        let mut entries: Vec<_> = rd
            .flatten()
            .filter(|e| self.visible(&e.file_name().to_string_lossy()))
            .filter_map(|e| self.entry_is_dir(&e).map(|d| (e, d)))
            .collect();
        entries
            .sort_by_key(|(e, is_dir)| (!is_dir, e.file_name().to_string_lossy().to_lowercase()));
        for (e, is_dir) in entries {
            let name = e.file_name().to_string_lossy().to_string();
            let child_uri = if uri.is_empty() {
                name.clone()
            } else {
                format!("{uri}/{name}")
            };
            let p = e.path();
            if is_dir {
                self.walk(&p, &child_uri, out, depth + 1);
            } else if self.is_audio(&p) {
                out.push(child_uri);
            }
        }
    }

    /// `mkdir`: müzik klasörü içinde yeni klasör oluşturur.
    pub fn mkdir(&self, uri: &str) -> Result<(), Ack> {
        let norm = normalize_uri(uri)?;
        if norm.is_empty() {
            return Err(Ack::arg("Klasör adı boş"));
        }
        if norm.split('/').any(is_hidden) {
            return Err(Ack::arg("Gizli klasör oluşturulamaz"));
        }
        let path = self.resolve(&norm)?;
        if path.exists() {
            return Err(Ack::exist("Bu adla bir dosya ya da klasör zaten var"));
        }
        std::fs::create_dir_all(&path).map_err(|e| Ack::system(e.to_string()))
    }

    /// Yükleme hedefini doğrular ve mutlak yolu döndürür.
    pub fn upload_target(&self, uri: &str) -> Result<PathBuf, Ack> {
        let norm = normalize_uri(uri)?;
        if norm.is_empty() {
            return Err(Ack::arg("Dosya adı boş"));
        }
        if norm.split('/').any(is_hidden) {
            return Err(Ack::arg("Gizli dosya yüklenemez"));
        }
        let path = self.resolve(&norm)?;
        if path.is_dir() {
            return Err(Ack::exist("Bu adla bir klasör var"));
        }
        if path.exists() && !self.opts.allow_overwrite {
            return Err(Ack::exist("Bu adla bir dosya zaten var"));
        }
        let parent = path.parent().ok_or_else(|| Ack::arg("Geçersiz yol"))?;
        if !parent.is_dir() {
            return Err(Ack::no_exist("Hedef klasör yok"));
        }
        Ok(path)
    }
}

fn one_line(s: &str) -> String {
    s.replace(['\n', '\r'], " ")
}

fn read_meta(path: &Path) -> Meta {
    let mut meta = Meta::default();
    let Ok(tagged) = lofty::read_from_path(path) else {
        return meta;
    };
    let d = tagged.properties().duration().as_secs_f64();
    if d > 0.0 {
        meta.duration = Some(d);
    }
    if let Some(tag) = tagged.primary_tag().or_else(|| tagged.first_tag()) {
        meta.title = tag.title().map(|s| s.to_string()).filter(|s| !s.is_empty());
        meta.artist = tag
            .artist()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        meta.album = tag.album().map(|s| s.to_string()).filter(|s| !s.is_empty());
        meta.track = tag.track();
    }
    meta
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_rejects_traversal() {
        assert!(normalize_uri("../etc").is_err());
        assert!(normalize_uri("a/../b").is_err());
        assert!(normalize_uri("C:/x").is_err());
        assert!(normalize_uri("a\\b").is_err());
        assert_eq!(normalize_uri("/Rock//Album/").unwrap(), "Rock/Album");
        assert_eq!(normalize_uri("").unwrap(), "");
    }
}
