//! Çalma kuyruğu ve ses çıkışı (rodio).

use std::collections::HashMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::BufReader;
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::Duration;

use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};

use crate::error::Ack;
use crate::library::Library;

#[derive(Clone, Debug)]
pub struct QueueItem {
    pub id: u32,
    pub uri: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlayState {
    Stop,
    Play,
    Pause,
}

impl PlayState {
    pub fn as_str(self) -> &'static str {
        match self {
            PlayState::Stop => "stop",
            PlayState::Play => "play",
            PlayState::Pause => "pause",
        }
    }
}

// ------------------------------------------------------------ ses iş parçacığı
//
// Tüm cpal çağrıları (cihaz listeleme, akış açma/kapama) program boyunca yaşayan
// tek bir iş parçacığında yapılır. cpal Windows'ta COM nesnelerini ilk kullanan
// iş parçacığında oluşturur; o iş parçacığı kapanırsa nesneler geçersiz kalır ve
// başka bir iş parçacığından kullanımları süreci çökertir (STATUS_ACCESS_VIOLATION).
// Ayrıca `OutputStream` `Send` değildir; burada tutulur.

type OpenReply = Result<(u64, OutputStreamHandle, String), String>;

enum AudioRequest {
    List(mpsc::Sender<Vec<String>>),
    Open(String, mpsc::Sender<OpenReply>),
    Close(u64),
}

fn audio_thread() -> Option<&'static Mutex<mpsc::Sender<AudioRequest>>> {
    static TX: OnceLock<Option<Mutex<mpsc::Sender<AudioRequest>>>> = OnceLock::new();
    TX.get_or_init(|| {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || audio_loop(rx))
            .map_err(|e| log::error!("Ses iş parçacığı başlatılamadı: {e}"))
            .ok()?;
        Some(Mutex::new(tx))
    })
    .as_ref()
}

fn audio_request(req: AudioRequest) -> bool {
    match audio_thread() {
        Some(tx) => tx
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .send(req)
            .is_ok(),
        None => false,
    }
}

fn audio_loop(rx: mpsc::Receiver<AudioRequest>) {
    use rodio::cpal::traits::{DeviceTrait, HostTrait};
    let host = rodio::cpal::default_host();
    let mut streams: HashMap<u64, OutputStream> = HashMap::new();
    let mut next_id = 1u64;
    let named = |d: &rodio::cpal::Device, n: &str| d.name().map(|x| x == n).unwrap_or(false);

    while let Ok(req) = rx.recv() {
        match req {
            AudioRequest::List(reply) => {
                let mut names: Vec<String> = host
                    .output_devices()
                    .map(|it| it.filter_map(|d| d.name().ok()).collect())
                    .unwrap_or_default();
                names.dedup();
                let _ = reply.send(names);
            }
            AudioRequest::Close(id) => {
                streams.remove(&id);
            }
            AudioRequest::Open(wanted, reply) => {
                // Yalnızca listelenen cihazlar açılır: cihaz yokken varsayılan cihaz yoluna girilmez.
                let devices: Vec<_> = host
                    .output_devices()
                    .map(|it| it.collect())
                    .unwrap_or_default();
                if devices.is_empty() {
                    let _ = reply.send(Err("Ses çıkış cihazı bulunamadı".into()));
                    continue;
                }
                let mut chosen = None;
                if !wanted.is_empty() {
                    chosen = devices.iter().find(|d| named(d, &wanted));
                    if chosen.is_none() {
                        log::warn!("Ses cihazı bulunamadı: \"{wanted}\"; varsayılan kullanılıyor");
                    }
                }
                if chosen.is_none() {
                    let default_name = host.default_output_device().and_then(|d| d.name().ok());
                    chosen = default_name.and_then(|n| devices.iter().find(|d| named(d, &n)));
                }
                let device = chosen.unwrap_or(&devices[0]);
                let name = device.name().unwrap_or_else(|_| "Ses çıkışı".into());
                match OutputStream::try_from_device(device) {
                    Ok((stream, handle)) => {
                        let id = next_id;
                        next_id += 1;
                        streams.insert(id, stream);
                        let _ = reply.send(Ok((id, handle, name)));
                    }
                    Err(e) => {
                        let _ = reply.send(Err(e.to_string()));
                    }
                }
            }
        }
    }
}

/// Açık bir ses çıkışı. Bırakıldığında cihaz kapatılır.
pub struct AudioOutput {
    pub handle: OutputStreamHandle,
    /// Kullanılan cihazın adı.
    pub name: String,
    id: u64,
}

impl Drop for AudioOutput {
    fn drop(&mut self) {
        audio_request(AudioRequest::Close(self.id));
    }
}

/// Sistemdeki ses çıkış cihazlarının adları.
pub fn output_devices() -> Vec<String> {
    let (tx, rx) = mpsc::channel();
    if !audio_request(AudioRequest::List(tx)) {
        return Vec::new();
    }
    rx.recv().unwrap_or_default()
}

/// Ses cihazını açar. `device` boşsa ya da bulunamazsa sistemin varsayılan cihazı kullanılır.
pub fn open_output(device: &str) -> anyhow::Result<AudioOutput> {
    let (tx, rx) = mpsc::channel();
    if !audio_request(AudioRequest::Open(device.trim().to_string(), tx)) {
        anyhow::bail!("Ses iş parçacığı çalışmıyor");
    }
    let (id, handle, name) = rx.recv()?.map_err(anyhow::Error::msg)?;
    Ok(AudioOutput { handle, name, id })
}

/// Başlangıç çalma ayarları.
#[derive(Clone, Copy, Debug)]
pub struct PlayerOptions {
    pub volume: u8,
    pub max_volume: u8,
    pub repeat: bool,
    pub random: bool,
    pub single: bool,
    pub consume: bool,
}

impl Default for PlayerOptions {
    fn default() -> Self {
        Self {
            volume: 80,
            max_volume: 100,
            repeat: false,
            random: false,
            single: false,
            consume: false,
        }
    }
}

pub struct Core {
    output: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    library: Arc<Library>,
    pub queue: Vec<QueueItem>,
    pub current: Option<usize>,
    pub state: PlayState,
    pub volume: u8,
    pub max_volume: u8,
    pub random: bool,
    pub repeat: bool,
    pub single: bool,
    pub consume: bool,
    pub version: u32,
    next_id: u32,
    pub duration: Option<f64>,
    pub last_error: Option<String>,
}

impl Core {
    pub fn new(
        output: Option<OutputStreamHandle>,
        library: Arc<Library>,
        opts: PlayerOptions,
    ) -> Self {
        let max_volume = opts.max_volume.clamp(1, 100);
        Self {
            output,
            sink: None,
            library,
            queue: Vec::new(),
            current: None,
            state: PlayState::Stop,
            volume: opts.volume.min(max_volume),
            max_volume,
            random: opts.random,
            repeat: opts.repeat,
            single: opts.single,
            consume: opts.consume,
            version: 1,
            next_id: 1,
            duration: None,
            last_error: None,
        }
    }

    fn bump(&mut self) {
        self.version = self.version.wrapping_add(1).max(1);
    }

    // ----------------------------------------------------------------- kuyruk

    pub fn add(&mut self, uri: String, pos: Option<usize>) -> Result<u32, Ack> {
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1).max(1);
        let item = QueueItem { id, uri };
        match pos {
            Some(p) if p > self.queue.len() => return Err(Ack::arg("Geçersiz konum")),
            Some(p) => {
                self.queue.insert(p, item);
                if let Some(c) = self.current {
                    if p <= c {
                        self.current = Some(c + 1);
                    }
                }
            }
            None => self.queue.push(item),
        }
        self.bump();
        Ok(id)
    }

    pub fn add_many(&mut self, uris: Vec<String>) {
        for u in uris {
            let _ = self.add(u, None);
        }
    }

    pub fn clear(&mut self) {
        self.stop_audio();
        self.queue.clear();
        self.current = None;
        self.state = PlayState::Stop;
        self.bump();
    }

    pub fn position_of_id(&self, id: u32) -> Result<usize, Ack> {
        self.queue
            .iter()
            .position(|q| q.id == id)
            .ok_or_else(|| Ack::no_exist("Böyle bir şarkı kimliği yok"))
    }

    /// `[start, end)` aralığını siler.
    pub fn delete_range(&mut self, start: usize, end: usize) -> Result<(), Ack> {
        if start >= end || end > self.queue.len() {
            return Err(Ack::arg("Geçersiz aralık"));
        }
        self.queue.drain(start..end);
        self.bump();
        match self.current {
            Some(c) if c >= start && c < end => {
                let was = self.state;
                self.stop_audio();
                self.current = None;
                self.state = PlayState::Stop;
                if was != PlayState::Stop && start < self.queue.len() {
                    let _ = self.play_index(start);
                    if was == PlayState::Pause {
                        self.pause(Some(true));
                    }
                } else if start < self.queue.len() {
                    self.current = Some(start);
                }
            }
            Some(c) if c >= end => self.current = Some(c - (end - start)),
            _ => {}
        }
        Ok(())
    }

    pub fn move_pos(&mut self, from: usize, to: usize) -> Result<(), Ack> {
        let len = self.queue.len();
        if from >= len || to >= len {
            return Err(Ack::arg("Geçersiz konum"));
        }
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        if let Some(c) = self.current {
            self.current = Some(if c == from {
                to
            } else if from < c && to >= c {
                c - 1
            } else if from > c && to <= c {
                c + 1
            } else {
                c
            });
        }
        self.bump();
        Ok(())
    }

    pub fn item_info(&self, pos: usize) -> String {
        let item = &self.queue[pos];
        let mut s = self.library.song_info(&item.uri);
        let _ = writeln!(s, "Pos: {pos}");
        let _ = writeln!(s, "Id: {}", item.id);
        s
    }

    // ------------------------------------------------------------------ çalma

    fn stop_audio(&mut self) {
        if let Some(s) = self.sink.take() {
            s.stop();
        }
        self.duration = None;
    }

    fn start_audio(&mut self, uri: &str) -> Result<Option<f64>, String> {
        let out = self.output.as_ref().ok_or("Ses çıkış cihazı bulunamadı")?;
        let path = self.library.resolve(uri).map_err(|a| a.message)?;
        let file = File::open(&path).map_err(|e| format!("{uri}: {e}"))?;
        let decoder = Decoder::new(BufReader::new(file)).map_err(|e| format!("{uri}: {e}"))?;
        let duration = self
            .library
            .meta(&path)
            .duration
            .or_else(|| decoder.total_duration().map(|d| d.as_secs_f64()));
        let sink = Sink::try_new(out).map_err(|e| e.to_string())?;
        sink.set_volume(self.volume as f32 / 100.0);
        sink.append(decoder);
        sink.play();
        self.sink = Some(sink);
        Ok(duration)
    }

    pub fn play_index(&mut self, idx: usize) -> Result<(), Ack> {
        let uri = self
            .queue
            .get(idx)
            .map(|q| q.uri.clone())
            .ok_or_else(|| Ack::arg("Geçersiz şarkı sırası"))?;
        self.stop_audio();
        self.current = Some(idx);
        match self.start_audio(&uri) {
            Ok(d) => {
                self.duration = d;
                self.state = PlayState::Play;
                self.last_error = None;
                log::info!("Çalınıyor: {uri}");
                Ok(())
            }
            Err(e) => {
                log::warn!("Çalınamadı: {e}");
                self.state = PlayState::Stop;
                self.last_error = Some(e.clone());
                Err(Ack::system(e))
            }
        }
    }

    pub fn play(&mut self, pos: Option<usize>) -> Result<(), Ack> {
        match pos {
            Some(p) => self.play_index(p),
            None => match self.state {
                PlayState::Pause => {
                    self.pause(Some(false));
                    Ok(())
                }
                PlayState::Play => Ok(()),
                PlayState::Stop => {
                    if self.queue.is_empty() {
                        return Ok(());
                    }
                    let idx = self.current.filter(|c| *c < self.queue.len()).unwrap_or(0);
                    self.play_index(idx)
                }
            },
        }
    }

    /// `pause [0|1]` — argümansız ise durum değiştirir.
    pub fn pause(&mut self, pause: Option<bool>) {
        match self.state {
            PlayState::Play if pause != Some(false) => {
                if let Some(s) = &self.sink {
                    s.pause();
                }
                self.state = PlayState::Pause;
            }
            PlayState::Pause if pause != Some(true) => {
                if let Some(s) = &self.sink {
                    s.play();
                }
                self.state = PlayState::Play;
            }
            _ => {}
        }
    }

    pub fn stop(&mut self) {
        self.stop_audio();
        self.state = PlayState::Stop;
    }

    fn next_index(&self, auto: bool) -> Option<usize> {
        let len = self.queue.len();
        if len == 0 {
            return None;
        }
        let cur = self.current.filter(|c| *c < len);
        if auto && self.single {
            return if self.repeat { cur } else { None };
        }
        if self.random {
            if len == 1 {
                return if self.repeat || cur.is_none() {
                    Some(0)
                } else {
                    None
                };
            }
            loop {
                let n = fastrand::usize(..len);
                if Some(n) != cur {
                    return Some(n);
                }
            }
        }
        match cur {
            None => Some(0),
            Some(c) if c + 1 < len => Some(c + 1),
            Some(_) => self.repeat.then_some(0),
        }
    }

    /// Bir şarkıyı çalmayı dener; başarısız olursa sıradakilere geçer.
    fn play_from(&mut self, mut next: Option<usize>) {
        let mut attempts = self.queue.len();
        while let Some(n) = next {
            if self.play_index(n).is_ok() {
                return;
            }
            attempts = attempts.saturating_sub(1);
            if attempts == 0 {
                break;
            }
            next = self.next_index(false);
        }
        self.stop();
    }

    pub fn next(&mut self) {
        let n = self.next_index(false);
        self.play_from(n);
    }

    pub fn previous(&mut self) -> Result<(), Ack> {
        if self.state != PlayState::Stop && self.elapsed() > 3.0 {
            return self.seek(0.0);
        }
        if self.queue.is_empty() {
            return Ok(());
        }
        let len = self.queue.len();
        let idx = match self.current {
            Some(c) if c > 0 && c <= len => c - 1,
            Some(_) if self.repeat => len - 1,
            _ => 0,
        };
        self.play_index(idx)
    }

    pub fn seek(&mut self, secs: f64) -> Result<(), Ack> {
        let sink = self
            .sink
            .as_ref()
            .ok_or_else(|| Ack::new(Ack::PLAYER_SYNC, "Çalan şarkı yok"))?;
        let target = secs.max(0.0);
        let target = match self.duration {
            Some(d) if target > d => d,
            _ => target,
        };
        sink.try_seek(Duration::from_secs_f64(target))
            .map_err(|e| Ack::system(format!("Sarma başarısız: {e}")))
    }

    pub fn elapsed(&self) -> f64 {
        self.sink
            .as_ref()
            .map(|s| s.get_pos().as_secs_f64())
            .unwrap_or(0.0)
    }

    pub fn set_volume(&mut self, v: i64) {
        self.volume = v.clamp(0, self.max_volume as i64) as u8;
        if let Some(s) = &self.sink {
            s.set_volume(self.volume as f32 / 100.0);
        }
    }

    /// Düzenli aralıkla çağrılır: şarkı bittiyse sıradakine geçer.
    pub fn tick(&mut self) {
        if self.state != PlayState::Play {
            return;
        }
        let finished = self.sink.as_ref().map(|s| s.empty()).unwrap_or(true);
        if !finished {
            return;
        }
        if self.consume {
            if let Some(c) = self.current.filter(|c| *c < self.queue.len()) {
                self.queue.remove(c);
                self.bump();
                self.current = if c == 0 { None } else { Some(c - 1) };
                if self.single && self.repeat && c < self.queue.len() {
                    self.current = Some(c);
                    self.play_from(Some(c));
                    return;
                }
            }
        }
        let n = self.next_index(true);
        self.play_from(n);
    }

    // ----------------------------------------------------------------- durum

    pub fn status(&self) -> String {
        let mut s = String::new();
        let b = |v: bool| if v { 1 } else { 0 };
        let _ = writeln!(s, "volume: {}", self.volume);
        let _ = writeln!(s, "repeat: {}", b(self.repeat));
        let _ = writeln!(s, "random: {}", b(self.random));
        let _ = writeln!(s, "single: {}", b(self.single));
        let _ = writeln!(s, "consume: {}", b(self.consume));
        let _ = writeln!(s, "playlist: {}", self.version);
        let _ = writeln!(s, "playlistlength: {}", self.queue.len());
        let _ = writeln!(s, "state: {}", self.state.as_str());
        if let Some(c) = self.current.filter(|c| *c < self.queue.len()) {
            let _ = writeln!(s, "song: {c}");
            let _ = writeln!(s, "songid: {}", self.queue[c].id);
            if !self.random && c + 1 < self.queue.len() {
                let _ = writeln!(s, "nextsong: {}", c + 1);
                let _ = writeln!(s, "nextsongid: {}", self.queue[c + 1].id);
            }
        }
        if self.state != PlayState::Stop {
            let el = self.elapsed();
            let _ = writeln!(s, "elapsed: {el:.3}");
            if let Some(d) = self.duration {
                let _ = writeln!(s, "time: {}:{}", el as u64, d.round() as u64);
                let _ = writeln!(s, "duration: {d:.3}");
            }
        }
        if let Some(e) = &self.last_error {
            let _ = writeln!(s, "error: {}", e.replace(['\n', '\r'], " "));
        }
        s
    }

    pub fn current_song(&self) -> String {
        match self.current.filter(|c| *c < self.queue.len()) {
            Some(c) => self.item_info(c),
            None => String::new(),
        }
    }

    pub fn uris(&self) -> Vec<String> {
        self.queue.iter().map(|q| q.uri.clone()).collect()
    }
}

#[cfg(test)]
mod tests {
    // Ses cihazı olmayan makinelerde (ör. CI) de çökmeden çalışmalı.

    #[test]
    fn a_list_devices() {
        eprintln!("cihazlar: {:?}", super::output_devices());
    }

    #[test]
    fn b_open_and_close_output() {
        match super::open_output("") {
            Ok(o) => {
                eprintln!("açıldı: {}", o.name);
                drop(o);
                eprintln!("kapandı");
            }
            Err(e) => eprintln!("açılamadı: {e}"),
        }
    }

    #[test]
    fn c_open_missing_device() {
        let r = super::open_output("böyle bir cihaz yok");
        eprintln!(
            "sonuç: {:?}",
            r.as_ref()
                .map(|o| o.name.clone())
                .map_err(|e| e.to_string())
        );
    }
}
