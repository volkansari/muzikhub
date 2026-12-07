//! MPD protokolünün bir alt kümesi + dosya yükleme uzantıları.
//!
//! Aynı oturum kodu TCP (WiFi) ve Bluetooth RFCOMM bağlantılarında kullanılır.
//!
//! Uzantılar (gerçek MPD'de yoktur):
//! * `mkdir "klasör/yolu"`
//! * `upload "klasör/dosya.mp3" <bayt>` — satırın hemen ardından tam olarak
//!   `<bayt>` kadar ham veri gönderilir; sunucu veriyi aldıktan sonra `OK`
//!   ya da `ACK` ile yanıt verir.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::io::{
    AsyncBufRead, AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader,
};
use tokio::sync::{watch, Notify};

use crate::error::Ack;
use crate::library::Library;
use crate::player::Core;
use crate::playlists::PlaylistStore;

pub const GREETING: &str = "OK MPD 0.23.5\n";
const MAX_LINE: u64 = 64 * 1024;

/// İstemcilere tanınan izinler.
#[derive(Clone, Copy, Debug)]
pub struct Permissions {
    pub allow_upload: bool,
    pub allow_mkdir: bool,
    pub allow_playlist_edit: bool,
}

/// Bağlı bir istemci.
#[derive(Clone)]
pub struct ClientInfo {
    pub id: u64,
    pub peer: String,
    pub since: Instant,
    pub commands: Arc<AtomicU64>,
    kick: Arc<Notify>,
}

impl ClientInfo {
    /// Bağlantıyı sunucu tarafından keser.
    pub fn kick(&self) {
        self.kick.notify_one();
    }

    pub fn is_bluetooth(&self) -> bool {
        self.peer.starts_with("bt:")
    }
}

/// Sunucu açıldığından beri sayaçlar.
#[derive(Default)]
pub struct Stats {
    pub connections: AtomicU64,
    pub rejected: AtomicU64,
    pub commands: AtomicU64,
    pub uploads: AtomicU64,
    pub upload_bytes: AtomicU64,
}

pub struct Ctx {
    pub core: Mutex<Core>,
    pub library: Arc<Library>,
    pub playlists: PlaylistStore,
    pub password: Option<String>,
    pub max_upload: u64,
    pub started: Instant,
    pub perms: Permissions,
    /// Bu süre boyunca komut gelmezse bağlantı kapatılır.
    pub idle_timeout: Option<Duration>,
    /// Aynı anda en fazla bağlantı (0 = sınırsız).
    pub max_clients: u32,
    /// Ses çıkış cihazının adı (`outputs` yanıtı için).
    pub output_name: String,
    pub stats: Stats,
    pub clients: Mutex<Vec<ClientInfo>>,
    next_client: AtomicU64,
    /// `true` olunca tüm oturumlar kapanır.
    pub shutdown: watch::Receiver<bool>,
}

impl Ctx {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        core: Core,
        library: Arc<Library>,
        playlists: PlaylistStore,
        password: Option<String>,
        max_upload: u64,
        perms: Permissions,
        idle_timeout: Option<Duration>,
        max_clients: u32,
        output_name: String,
        shutdown: watch::Receiver<bool>,
    ) -> Self {
        Self {
            core: Mutex::new(core),
            library,
            playlists,
            password,
            max_upload,
            started: Instant::now(),
            perms,
            idle_timeout,
            max_clients,
            output_name,
            stats: Stats::default(),
            clients: Mutex::new(Vec::new()),
            next_client: AtomicU64::new(1),
            shutdown,
        }
    }

    pub fn core(&self) -> std::sync::MutexGuard<'_, Core> {
        self.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn client_list(&self) -> Vec<ClientInfo> {
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// Bağlantı sınırı aşılmadıysa istemciyi kaydeder.
    fn register(&self, peer: &str) -> Option<ClientInfo> {
        let mut list = self.clients.lock().unwrap_or_else(|e| e.into_inner());
        if self.max_clients > 0 && list.len() >= self.max_clients as usize {
            return None;
        }
        let info = ClientInfo {
            id: self.next_client.fetch_add(1, Ordering::Relaxed),
            peer: peer.to_string(),
            since: Instant::now(),
            commands: Arc::new(AtomicU64::new(0)),
            kick: Arc::new(Notify::new()),
        };
        list.push(info.clone());
        Some(info)
    }

    fn unregister(&self, id: u64) {
        self.clients
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .retain(|c| c.id != id);
    }
}

/// Kayıtlı çalma listesini değiştiren komutlar.
const PLAYLIST_EDIT_COMMANDS: &[&str] = &[
    "save",
    "rm",
    "rename",
    "playlistadd",
    "playlistdelete",
    "playlistmove",
    "playlistclear",
];

pub fn tokenize(line: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut chars = line.chars().peekable();
    loop {
        while matches!(chars.peek(), Some(c) if c.is_whitespace()) {
            chars.next();
        }
        let Some(&first) = chars.peek() else { break };
        let mut tok = String::new();
        if first == '"' {
            chars.next();
            let mut closed = false;
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        if let Some(n) = chars.next() {
                            tok.push(n);
                        }
                    }
                    '"' => {
                        closed = true;
                        break;
                    }
                    _ => tok.push(c),
                }
            }
            if !closed {
                return Err("Kapanmayan tırnak işareti".into());
            }
        } else {
            while let Some(&c) = chars.peek() {
                if c.is_whitespace() {
                    break;
                }
                tok.push(c);
                chars.next();
            }
        }
        out.push(tok);
    }
    Ok(out)
}

fn arg<'a>(args: &'a [String], i: usize) -> Result<&'a str, Ack> {
    args.get(i)
        .map(|s| s.as_str())
        .ok_or_else(|| Ack::arg("Eksik argüman"))
}

fn parse_usize(s: &str) -> Result<usize, Ack> {
    s.parse()
        .map_err(|_| Ack::arg(format!("Sayı bekleniyordu: {s}")))
}

fn parse_u32(s: &str) -> Result<u32, Ack> {
    s.parse()
        .map_err(|_| Ack::arg(format!("Sayı bekleniyordu: {s}")))
}

fn parse_bool(s: &str) -> Result<bool, Ack> {
    match s {
        "0" => Ok(false),
        "1" => Ok(true),
        _ => Err(Ack::arg(format!("0 ya da 1 bekleniyordu: {s}"))),
    }
}

fn parse_f64(s: &str) -> Result<f64, Ack> {
    s.parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .ok_or_else(|| Ack::arg(format!("Sayı bekleniyordu: {s}")))
}

/// `N` ya da `START:END` (END boşsa sona kadar).
fn parse_range(s: &str, len: usize) -> Result<(usize, usize), Ack> {
    if let Some((a, b)) = s.split_once(':') {
        let start = parse_usize(a)?;
        let end = if b.is_empty() { len } else { parse_usize(b)? };
        Ok((start, end))
    } else {
        let p = parse_usize(s)?;
        Ok((p, p + 1))
    }
}

const COMMANDS: &[&str] = &[
    "add",
    "addid",
    "clear",
    "close",
    "command_list_begin",
    "command_list_end",
    "command_list_ok_begin",
    "commands",
    "consume",
    "currentsong",
    "delete",
    "deleteid",
    "listplaylist",
    "listplaylistinfo",
    "listplaylists",
    "load",
    "lsinfo",
    "mkdir",
    "move",
    "moveid",
    "next",
    "notcommands",
    "outputs",
    "password",
    "pause",
    "ping",
    "play",
    "playid",
    "playlistadd",
    "playlistclear",
    "playlistdelete",
    "playlistid",
    "playlistinfo",
    "playlistmove",
    "previous",
    "random",
    "rename",
    "repeat",
    "rescan",
    "rm",
    "save",
    "seek",
    "seekcur",
    "seekid",
    "setvol",
    "single",
    "stats",
    "status",
    "stop",
    "tagtypes",
    "update",
    "upload",
    "urlhandlers",
    "volume",
];

pub struct Session {
    ctx: Arc<Ctx>,
    authed: bool,
}

impl Session {
    pub fn new(ctx: Arc<Ctx>) -> Self {
        let authed = ctx.password.is_none();
        Self { ctx, authed }
    }

    fn core(&self) -> std::sync::MutexGuard<'_, Core> {
        self.ctx.core.lock().unwrap_or_else(|e| e.into_inner())
    }

    async fn blocking<T, F>(&self, f: F) -> Result<T, Ack>
    where
        F: FnOnce(&Ctx) -> Result<T, Ack> + Send + 'static,
        T: Send + 'static,
    {
        let ctx = self.ctx.clone();
        tokio::task::spawn_blocking(move || f(&ctx))
            .await
            .map_err(|e| Ack::system(e.to_string()))?
    }

    pub async fn execute(&mut self, args: &[String]) -> Result<String, Ack> {
        let cmd = args[0].to_ascii_lowercase();
        if !self.authed
            && !matches!(
                cmd.as_str(),
                "password" | "ping" | "close" | "commands" | "notcommands"
            )
        {
            return Err(Ack::permission(
                "Bu komut için izniniz yok (parola gerekli)",
            ));
        }
        self.ctx.stats.commands.fetch_add(1, Ordering::Relaxed);
        if cmd == "mkdir" && !self.ctx.perms.allow_mkdir {
            return Err(Ack::permission("Klasör oluşturma bu sunucuda kapalı"));
        }
        if PLAYLIST_EDIT_COMMANDS.contains(&cmd.as_str()) && !self.ctx.perms.allow_playlist_edit {
            return Err(Ack::permission(
                "Çalma listesi düzenleme bu sunucuda kapalı",
            ));
        }
        let a = |i| arg(args, i);
        let mut out = String::new();
        match cmd.as_str() {
            "ping" => {}
            "password" => {
                let pw = a(1)?;
                if self.ctx.password.as_deref() == Some(pw) || self.ctx.password.is_none() {
                    self.authed = true;
                } else {
                    return Err(Ack::new(Ack::PASSWORD, "Yanlış parola"));
                }
            }
            "commands" => {
                for c in COMMANDS {
                    out.push_str(&format!("command: {c}\n"));
                }
            }
            "notcommands" | "tagtypes" | "urlhandlers" => {}
            "outputs" => {
                let name = self.ctx.output_name.replace(['\n', '\r'], " ");
                out.push_str(&format!(
                    "outputid: 0\noutputname: {name}\nplugin: rodio\noutputenabled: 1\n"
                ));
            }
            "stats" => {
                let up = self.ctx.started.elapsed().as_secs();
                out.push_str(&format!(
                    "uptime: {up}\nplaytime: 0\nartists: 0\nalbums: 0\nsongs: 0\ndb_playtime: 0\ndb_update: 0\n"
                ));
            }
            "update" | "rescan" => {
                self.ctx.library.clear_cache();
                out.push_str("updating_db: 1\n");
            }
            "status" => out = self.core().status(),
            "currentsong" => out = self.core().current_song(),

            // ------------------------------------------------------ dosyalar
            "lsinfo" => {
                let uri = args.get(1).cloned().unwrap_or_default();
                out = self.blocking(move |ctx| ctx.library.lsinfo(&uri)).await?;
            }
            "mkdir" => {
                let uri = a(1)?.to_string();
                self.blocking(move |ctx| ctx.library.mkdir(&uri)).await?;
            }

            // ------------------------------------------------------- kuyruk
            "add" => {
                let uri = a(1)?.to_string();
                let songs = self
                    .blocking(move |ctx| ctx.library.collect_songs(&uri))
                    .await?;
                self.core().add_many(songs);
            }
            "addid" => {
                let uri = a(1)?.to_string();
                let pos = args.get(2).map(|p| parse_usize(p)).transpose()?;
                let songs = self
                    .blocking(move |ctx| ctx.library.collect_songs(&uri))
                    .await?;
                if songs.len() != 1 {
                    return Err(Ack::arg("addid yalnızca tek bir dosya kabul eder"));
                }
                let id = self.core().add(songs.into_iter().next().unwrap(), pos)?;
                out.push_str(&format!("Id: {id}\n"));
            }
            "clear" => self.core().clear(),
            "delete" => {
                let mut core = self.core();
                let (s, e) = parse_range(a(1)?, core.queue.len())?;
                core.delete_range(s, e)?;
            }
            "deleteid" => {
                let id = parse_u32(a(1)?)?;
                let mut core = self.core();
                let p = core.position_of_id(id)?;
                core.delete_range(p, p + 1)?;
            }
            "move" => {
                let from = parse_usize(a(1)?)?;
                let to = parse_usize(a(2)?)?;
                self.core().move_pos(from, to)?;
            }
            "moveid" => {
                let id = parse_u32(a(1)?)?;
                let to = parse_usize(a(2)?)?;
                let mut core = self.core();
                let from = core.position_of_id(id)?;
                core.move_pos(from, to)?;
            }
            "playlistinfo" => {
                let core = self.core();
                let (s, e) = match args.get(1) {
                    Some(r) => parse_range(r, core.queue.len())?,
                    None => (0, core.queue.len()),
                };
                if s > e || e > core.queue.len() {
                    return Err(Ack::arg("Geçersiz aralık"));
                }
                for i in s..e {
                    out.push_str(&core.item_info(i));
                }
            }
            "playlistid" => {
                let core = self.core();
                match args.get(1) {
                    Some(id) => {
                        let p = core.position_of_id(parse_u32(id)?)?;
                        out = core.item_info(p);
                    }
                    None => {
                        for i in 0..core.queue.len() {
                            out.push_str(&core.item_info(i));
                        }
                    }
                }
            }

            // -------------------------------------------------------- çalma
            "play" => {
                let pos = args.get(1).map(|p| parse_usize(p)).transpose()?;
                self.core().play(pos)?;
            }
            "playid" => {
                let mut core = self.core();
                match args.get(1) {
                    Some(id) => {
                        let p = core.position_of_id(parse_u32(id)?)?;
                        core.play_index(p)?;
                    }
                    None => core.play(None)?,
                }
            }
            "pause" => {
                let p = args.get(1).map(|v| parse_bool(v)).transpose()?;
                self.core().pause(p);
            }
            "stop" => self.core().stop(),
            "next" => self.core().next(),
            "previous" => self.core().previous()?,
            "seek" => {
                let pos = parse_usize(a(1)?)?;
                let t = parse_f64(a(2)?)?;
                let mut core = self.core();
                if core.current != Some(pos) {
                    core.play_index(pos)?;
                }
                core.seek(t)?;
            }
            "seekid" => {
                let id = parse_u32(a(1)?)?;
                let t = parse_f64(a(2)?)?;
                let mut core = self.core();
                let pos = core.position_of_id(id)?;
                if core.current != Some(pos) {
                    core.play_index(pos)?;
                }
                core.seek(t)?;
            }
            "seekcur" => {
                let s = a(1)?;
                let mut core = self.core();
                let t = if s.starts_with('+') || s.starts_with('-') {
                    core.elapsed() + parse_f64(s)?
                } else {
                    parse_f64(s)?
                };
                core.seek(t)?;
            }
            "setvol" => {
                let v: i64 = a(1)?.parse().map_err(|_| Ack::arg("Geçersiz ses düzeyi"))?;
                if !(0..=100).contains(&v) {
                    return Err(Ack::arg("Ses düzeyi 0-100 arasında olmalı"));
                }
                self.core().set_volume(v);
            }
            "volume" => {
                let d: i64 = a(1)?.parse().map_err(|_| Ack::arg("Geçersiz değer"))?;
                let mut core = self.core();
                let v = core.volume as i64 + d;
                core.set_volume(v);
            }
            "random" => self.core().random = parse_bool(a(1)?)?,
            "repeat" => self.core().repeat = parse_bool(a(1)?)?,
            "single" => self.core().single = parse_bool(a(1)?)?,
            "consume" => self.core().consume = parse_bool(a(1)?)?,

            // ---------------------------------------------- çalma listeleri
            "listplaylists" => out = self.ctx.playlists.list()?,
            "listplaylist" => {
                for u in self.ctx.playlists.load(a(1)?)? {
                    out.push_str(&format!("file: {u}\n"));
                }
            }
            "listplaylistinfo" => {
                let name = a(1)?.to_string();
                out = self
                    .blocking(move |ctx| {
                        let mut s = String::new();
                        for (i, u) in ctx.playlists.load(&name)?.iter().enumerate() {
                            s.push_str(&ctx.library.song_info(u));
                            s.push_str(&format!("Pos: {i}\n"));
                        }
                        Ok(s)
                    })
                    .await?;
            }
            "load" => {
                let songs = self.ctx.playlists.load(a(1)?)?;
                self.core().add_many(songs);
            }
            "save" => {
                let uris = self.core().uris();
                self.ctx.playlists.save(a(1)?, &uris)?;
            }
            "rm" => self.ctx.playlists.remove(a(1)?)?,
            "rename" => self.ctx.playlists.rename(a(1)?, a(2)?)?,
            "playlistadd" => {
                let name = a(1)?.to_string();
                let uri = a(2)?.to_string();
                self.blocking(move |ctx| {
                    let songs = ctx.library.collect_songs(&uri)?;
                    ctx.playlists.append(&name, &songs)
                })
                .await?;
            }
            "playlistdelete" => self.ctx.playlists.delete_pos(a(1)?, parse_usize(a(2)?)?)?,
            "playlistmove" => {
                self.ctx
                    .playlists
                    .move_pos(a(1)?, parse_usize(a(2)?)?, parse_usize(a(3)?)?)?
            }
            "playlistclear" => self.ctx.playlists.clear(a(1)?)?,

            "idle" | "noidle" => return Err(Ack::new(Ack::UNKNOWN, "idle desteklenmiyor")),
            _ => {
                return Err(Ack::new(
                    Ack::UNKNOWN,
                    format!("bilinmeyen komut \"{}\"", args[0]),
                ))
            }
        }
        Ok(out)
    }

    /// `upload <uri> <boyut>` — ham veriyi okuyup dosyaya yazar.
    /// İkinci değer `true` ise bağlantı senkronizasyonu kaybolmuştur ve kapatılmalıdır.
    async fn upload<R: AsyncBufRead + Unpin>(
        &mut self,
        args: &[String],
        reader: &mut R,
    ) -> (Result<(), Ack>, bool) {
        let size = match args.get(2).and_then(|s| s.parse::<u64>().ok()) {
            Some(s) => s,
            None => return (Err(Ack::arg("Kullanım: upload <yol> <bayt>")), true),
        };
        if size > self.ctx.max_upload {
            return (
                Err(Ack::arg(format!(
                    "Dosya çok büyük (sınır {} bayt)",
                    self.ctx.max_upload
                ))),
                true,
            );
        }
        let target = if !self.authed {
            Err(Ack::permission(
                "Bu komut için izniniz yok (parola gerekli)",
            ))
        } else if !self.ctx.perms.allow_upload {
            Err(Ack::permission("Dosya yükleme bu sunucuda kapalı"))
        } else {
            self.ctx.library.upload_target(&args[1])
        };

        let mut file = None;
        let mut part_path = None;
        let mut error = target.as_ref().err().cloned();
        if let Ok(path) = &target {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(".part");
            let part = path.with_file_name(format!(".{}", name.to_string_lossy()));
            match tokio::fs::File::create(&part).await {
                Ok(f) => {
                    file = Some(f);
                    part_path = Some(part);
                }
                Err(e) => error = Some(Ack::system(e.to_string())),
            }
        }

        // Hata olsa bile tüm veriyi oku ki protokol senkron kalsın.
        let mut remaining = size;
        let mut buf = vec![0u8; 64 * 1024];
        while remaining > 0 {
            let want = remaining.min(buf.len() as u64) as usize;
            let n = match reader.read(&mut buf[..want]).await {
                Ok(0) | Err(_) => {
                    if let Some(p) = &part_path {
                        let _ = tokio::fs::remove_file(p).await;
                    }
                    return (Err(Ack::system("Bağlantı yükleme sırasında kesildi")), true);
                }
                Ok(n) => n,
            };
            remaining -= n as u64;
            if let Some(f) = file.as_mut() {
                if let Err(e) = f.write_all(&buf[..n]).await {
                    error = Some(Ack::system(e.to_string()));
                    file = None;
                }
            }
        }

        if let Some(mut f) = file {
            if let Err(e) = f.flush().await {
                error = Some(Ack::system(e.to_string()));
            }
            drop(f);
        }
        let no_error = error.is_none();
        if let (true, Some(part), Ok(path)) = (no_error, &part_path, &target) {
            if path.exists() && !self.ctx.library.opts.allow_overwrite {
                error = Some(Ack::exist("Bu adla bir dosya zaten var"));
            } else if let Err(e) = tokio::fs::rename(part, path).await {
                error = Some(Ack::system(e.to_string()));
            } else {
                self.ctx.stats.uploads.fetch_add(1, Ordering::Relaxed);
                self.ctx
                    .stats
                    .upload_bytes
                    .fetch_add(size, Ordering::Relaxed);
                log::info!("Yüklendi: {} ({} bayt)", args[1], size);
            }
        }
        if error.is_some() {
            if let Some(p) = &part_path {
                let _ = tokio::fs::remove_file(p).await;
            }
        }
        (error.map_or(Ok(()), Err), false)
    }
}

/// Tek bir istemci bağlantısını (TCP ya da Bluetooth) yönetir.
pub async fn handle_client<S>(ctx: Arc<Ctx>, stream: S, peer: String)
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut stream = stream;
    if *ctx.shutdown.borrow() {
        return;
    }
    let Some(info) = ctx.register(&peer) else {
        ctx.stats.rejected.fetch_add(1, Ordering::Relaxed);
        log::warn!("Reddedildi: {peer} (bağlantı sınırı {})", ctx.max_clients);
        let msg = Ack::new(Ack::SYSTEM, "Sunucu bağlantı sınırına ulaştı").format(0, "");
        let _ = stream.write_all(msg.as_bytes()).await;
        let _ = stream.shutdown().await;
        return;
    };
    ctx.stats.connections.fetch_add(1, Ordering::Relaxed);
    log::info!("Bağlandı: {peer}");
    let mut shutdown = ctx.shutdown.clone();
    tokio::select! {
        res = run_session(ctx.clone(), stream, info.commands.clone()) => {
            if let Err(e) = res {
                log::debug!("{peer}: {e}");
            }
        }
        _ = info.kick.notified() => log::info!("Bağlantı yönetici tarafından kesildi: {peer}"),
        _ = shutdown.wait_for(|stop| *stop) => {}
    }
    ctx.unregister(info.id);
    log::info!("Bağlantı kapandı: {peer}");
}

async fn run_session<S>(ctx: Arc<Ctx>, stream: S, counter: Arc<AtomicU64>) -> std::io::Result<()>
where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let (r, mut w) = tokio::io::split(stream);
    let mut reader = BufReader::with_capacity(64 * 1024, r);
    w.write_all(GREETING.as_bytes()).await?;
    w.flush().await?;

    let idle = ctx.idle_timeout;
    let mut session = Session::new(ctx);
    let mut list: Option<(bool, Vec<Vec<String>>)> = None;
    let mut line = Vec::new();

    loop {
        line.clear();
        let mut limited = (&mut reader).take(MAX_LINE);
        let read = limited.read_until(b'\n', &mut line);
        let n = match idle {
            Some(t) => match tokio::time::timeout(t, read).await {
                Ok(r) => r?,
                Err(_) => {
                    log::info!("Boşta kalma süresi doldu ({} sn)", t.as_secs());
                    return Ok(());
                }
            },
            None => read.await?,
        };
        if n == 0 {
            return Ok(());
        }
        counter.fetch_add(1, Ordering::Relaxed);
        if line.last() != Some(&b'\n') {
            if n as u64 >= MAX_LINE {
                w.write_all(Ack::arg("Satır çok uzun").format(0, "").as_bytes())
                    .await?;
            }
            return Ok(());
        }
        let text = String::from_utf8_lossy(&line);
        let text = text.trim_end_matches(['\r', '\n']);
        let args = match tokenize(text) {
            Ok(a) => a,
            Err(m) => {
                w.write_all(Ack::arg(m).format(0, "").as_bytes()).await?;
                w.flush().await?;
                continue;
            }
        };
        if args.is_empty() {
            w.write_all(Ack::new(Ack::UNKNOWN, "Komut yok").format(0, "").as_bytes())
                .await?;
            w.flush().await?;
            continue;
        }
        let cmd = args[0].to_ascii_lowercase();

        if let Some((ok_mode, cmds)) = list.as_mut() {
            if cmd != "command_list_end" {
                cmds.push(args);
                continue;
            }
            let ok_mode = *ok_mode;
            let cmds = std::mem::take(cmds);
            list = None;
            let mut resp = String::new();
            let mut failed = false;
            for (i, c) in cmds.iter().enumerate() {
                let name = c[0].to_ascii_lowercase();
                if matches!(
                    name.as_str(),
                    "upload" | "close" | "command_list_begin" | "command_list_ok_begin"
                ) {
                    resp.push_str(
                        &Ack::new(Ack::NOT_LIST, "Komut listesinde kullanılamaz").format(i, &name),
                    );
                    failed = true;
                    break;
                }
                match session.execute(c).await {
                    Ok(s) => {
                        resp.push_str(&s);
                        if ok_mode {
                            resp.push_str("list_OK\n");
                        }
                    }
                    Err(a) => {
                        resp.push_str(&a.format(i, &name));
                        failed = true;
                        break;
                    }
                }
            }
            if !failed {
                resp.push_str("OK\n");
            }
            w.write_all(resp.as_bytes()).await?;
            w.flush().await?;
            continue;
        }

        match cmd.as_str() {
            "close" => return Ok(()),
            "command_list_begin" => list = Some((false, Vec::new())),
            "command_list_ok_begin" => list = Some((true, Vec::new())),
            "command_list_end" => {
                w.write_all(
                    Ack::new(Ack::NOT_LIST, "Komut listesi başlatılmadı")
                        .format(0, &cmd)
                        .as_bytes(),
                )
                .await?;
            }
            "upload" => {
                let (res, fatal) = session.upload(&args, &mut reader).await;
                let resp = match res {
                    Ok(()) => "OK\n".to_string(),
                    Err(a) => a.format(0, &cmd),
                };
                w.write_all(resp.as_bytes()).await?;
                w.flush().await?;
                if fatal {
                    return Ok(());
                }
            }
            _ => {
                let resp = match session.execute(&args).await {
                    Ok(mut s) => {
                        s.push_str("OK\n");
                        s
                    }
                    Err(a) => a.format(0, &cmd),
                };
                w.write_all(resp.as_bytes()).await?;
            }
        }
        w.flush().await?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokenizer() {
        assert_eq!(
            tokenize(r#"add "a b/c \"d\".mp3""#).unwrap(),
            vec!["add", r#"a b/c "d".mp3"#]
        );
        assert_eq!(tokenize("  play   3 ").unwrap(), vec!["play", "3"]);
        assert_eq!(tokenize(r#"lsinfo """#).unwrap(), vec!["lsinfo", ""]);
        assert!(tokenize(r#"add "x"#).is_err());
    }

    #[test]
    fn range() {
        assert_eq!(parse_range("3", 10).unwrap(), (3, 4));
        assert_eq!(parse_range("2:5", 10).unwrap(), (2, 5));
        assert_eq!(parse_range("2:", 10).unwrap(), (2, 10));
    }
}
