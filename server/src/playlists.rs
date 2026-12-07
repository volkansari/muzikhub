//! Kayıtlı çalma listeleri: `playlist_dir` içinde `.m3u` dosyaları.

use std::fmt::Write as _;
use std::path::PathBuf;

use crate::error::Ack;
use crate::library::{format_time, normalize_uri};

pub struct PlaylistStore {
    dir: PathBuf,
}

fn validate_name(name: &str) -> Result<(), Ack> {
    if name.trim().is_empty()
        || name.starts_with('.')
        || name.contains(['/', '\\', ':', '\0', '\n', '\r'])
        || name.len() > 200
    {
        return Err(Ack::arg(format!("Geçersiz çalma listesi adı: {name}")));
    }
    Ok(())
}

impl PlaylistStore {
    pub fn new(dir: PathBuf) -> std::io::Result<Self> {
        std::fs::create_dir_all(&dir)?;
        Ok(Self { dir })
    }

    fn path(&self, name: &str) -> Result<PathBuf, Ack> {
        validate_name(name)?;
        Ok(self.dir.join(format!("{name}.m3u")))
    }

    pub fn exists(&self, name: &str) -> bool {
        self.path(name).map(|p| p.is_file()).unwrap_or(false)
    }

    /// `listplaylists`
    pub fn list(&self) -> Result<String, Ack> {
        let mut items = Vec::new();
        for e in std::fs::read_dir(&self.dir)?.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) != Some("m3u") {
                continue;
            }
            let Some(stem) = p.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            if stem.starts_with('.') {
                continue;
            }
            let mtime = e.metadata().ok().and_then(|m| m.modified().ok());
            items.push((stem.to_string(), mtime));
        }
        items.sort_by_key(|(n, _)| n.to_lowercase());
        let mut out = String::new();
        for (name, mtime) in items {
            let _ = writeln!(out, "playlist: {name}");
            if let Some(t) = mtime {
                let _ = writeln!(out, "Last-Modified: {}", format_time(t));
            }
        }
        Ok(out)
    }

    pub fn load(&self, name: &str) -> Result<Vec<String>, Ack> {
        let p = self.path(name)?;
        let text = std::fs::read_to_string(&p)
            .map_err(|_| Ack::no_exist("Böyle bir çalma listesi yok"))?;
        Ok(text
            .lines()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
            .filter_map(|l| normalize_uri(&l.replace('\\', "/")).ok())
            .filter(|l| !l.is_empty())
            .collect())
    }

    fn write(&self, name: &str, uris: &[String]) -> Result<(), Ack> {
        let p = self.path(name)?;
        let mut text = String::from("#EXTM3U\n");
        for u in uris {
            text.push_str(u);
            text.push('\n');
        }
        let tmp = p.with_extension("m3u.tmp");
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &p)?;
        Ok(())
    }

    /// `save`: liste zaten varsa hata verir (MPD davranışı).
    pub fn save(&self, name: &str, uris: &[String]) -> Result<(), Ack> {
        if self.exists(name) {
            return Err(Ack::exist("Bu adla bir çalma listesi zaten var"));
        }
        self.write(name, uris)
    }

    /// `playlistadd`: liste yoksa oluşturur.
    pub fn append(&self, name: &str, uris: &[String]) -> Result<(), Ack> {
        let mut list = if self.exists(name) {
            self.load(name)?
        } else {
            Vec::new()
        };
        list.extend_from_slice(uris);
        self.write(name, &list)
    }

    pub fn delete_pos(&self, name: &str, pos: usize) -> Result<(), Ack> {
        let mut list = self.load(name)?;
        if pos >= list.len() {
            return Err(Ack::arg("Geçersiz şarkı sırası"));
        }
        list.remove(pos);
        self.write(name, &list)
    }

    pub fn move_pos(&self, name: &str, from: usize, to: usize) -> Result<(), Ack> {
        let mut list = self.load(name)?;
        if from >= list.len() || to >= list.len() {
            return Err(Ack::arg("Geçersiz şarkı sırası"));
        }
        let item = list.remove(from);
        list.insert(to, item);
        self.write(name, &list)
    }

    pub fn clear(&self, name: &str) -> Result<(), Ack> {
        self.write(name, &[])
    }

    pub fn remove(&self, name: &str) -> Result<(), Ack> {
        let p = self.path(name)?;
        std::fs::remove_file(&p).map_err(|_| Ack::no_exist("Böyle bir çalma listesi yok"))
    }

    pub fn rename(&self, from: &str, to: &str) -> Result<(), Ack> {
        let a = self.path(from)?;
        let b = self.path(to)?;
        if !a.is_file() {
            return Err(Ack::no_exist("Böyle bir çalma listesi yok"));
        }
        if b.exists() {
            return Err(Ack::exist("Bu adla bir çalma listesi zaten var"));
        }
        std::fs::rename(a, b)?;
        Ok(())
    }
}
