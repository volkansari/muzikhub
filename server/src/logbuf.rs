//! Günlük kayıtları: stderr'e yazılır ve arayüzde gösterilmek üzere son
//! kayıtlar bellekte tutulur.

use std::collections::VecDeque;
use std::io::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use log::{Level, LevelFilter, Metadata, Record};

/// Bellekte tutulan en fazla kayıt sayısı.
const CAPACITY: usize = 5000;

#[derive(Clone, Debug)]
pub struct LogLine {
    pub seq: u64,
    pub time: String,
    pub level: Level,
    pub target: String,
    pub message: String,
}

static LINES: Mutex<VecDeque<LogLine>> = Mutex::new(VecDeque::new());
static SEQ: AtomicU64 = AtomicU64::new(0);
static LOGGER: Logger = Logger;

struct Logger;

const OWN_CRATE: &str = env!("CARGO_CRATE_NAME");

impl log::Log for Logger {
    fn enabled(&self, m: &Metadata) -> bool {
        if m.level() > log::max_level() {
            return false;
        }
        // Diğer kütüphanelerin ayrıntılı kayıtları gürültü yapar: yalnızca uyarı ve hatalar.
        m.target().starts_with(OWN_CRATE) || m.level() <= Level::Warn
    }

    fn log(&self, r: &Record) {
        if !self.enabled(r.metadata()) {
            return;
        }
        let time = chrono::Local::now().format("%H:%M:%S").to_string();
        let message = r.args().to_string();
        let target = r
            .target()
            .strip_prefix(OWN_CRATE)
            .map(|t| t.trim_start_matches("::"))
            .unwrap_or(r.target());
        let target = if target.is_empty() { "sunucu" } else { target }.to_string();
        // Konsol kapalı olabilir (arayüz modu): hatalar yok sayılır.
        let _ = writeln!(
            std::io::stderr(),
            "[{time} {:<5} {target}] {message}",
            r.level()
        );

        let line = LogLine {
            seq: SEQ.fetch_add(1, Ordering::Relaxed) + 1,
            time,
            level: r.level(),
            target,
            message,
        };
        let mut lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
        if lines.len() >= CAPACITY {
            lines.pop_front();
        }
        lines.push_back(line);
    }

    fn flush(&self) {}
}

pub fn init(level: LevelFilter) {
    if log::set_logger(&LOGGER).is_ok() {
        log::set_max_level(level);
    }
}

pub fn set_level(level: LevelFilter) {
    log::set_max_level(level);
}

/// `after` sıra numarasından sonraki kayıtları döndürür.
pub fn lines_after(after: u64) -> Vec<LogLine> {
    let lines = LINES.lock().unwrap_or_else(|e| e.into_inner());
    let start = lines.partition_point(|l| l.seq <= after);
    lines.range(start..).cloned().collect()
}

pub fn clear() {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).clear();
}

pub fn parse_level(s: &str) -> Option<LevelFilter> {
    match s.trim().to_ascii_lowercase().as_str() {
        "off" | "kapalı" => Some(LevelFilter::Off),
        "error" | "hata" => Some(LevelFilter::Error),
        "warn" | "warning" | "uyarı" => Some(LevelFilter::Warn),
        "info" | "bilgi" => Some(LevelFilter::Info),
        "debug" | "ayrıntı" => Some(LevelFilter::Debug),
        "trace" => Some(LevelFilter::Trace),
        _ => None,
    }
}
