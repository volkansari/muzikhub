//! Geliştirme aracı (yalnızca debug derlemesi): `MUZIKHUB_SCREENSHOTS=<klasör>`
//! ortam değişkeniyle açılınca her sayfanın ekran görüntüsünü PNG olarak kaydeder ve çıkar.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui;

use super::{App, Page, SettingsTab};

pub struct Shots {
    dir: PathBuf,
    step: usize,
    frames: u32,
    busy: Arc<AtomicBool>,
    started: std::time::Instant,
}

const STEPS: &[(&str, Page, Option<SettingsTab>)] = &[
    ("01-durum", Page::Status, None),
    ("02-baglantilar", Page::Clients, None),
    ("03-ayar-genel", Page::Settings, Some(SettingsTab::General)),
    ("04-ayar-ag", Page::Settings, Some(SettingsTab::Network)),
    (
        "05-ayar-bluetooth",
        Page::Settings,
        Some(SettingsTab::Bluetooth),
    ),
    ("06-ayar-ses", Page::Settings, Some(SettingsTab::Audio)),
    (
        "07-ayar-kutuphane",
        Page::Settings,
        Some(SettingsTab::Library),
    ),
    (
        "08-ayar-izinler",
        Page::Settings,
        Some(SettingsTab::Permissions),
    ),
    (
        "09-ayar-arayuz",
        Page::Settings,
        Some(SettingsTab::Interface),
    ),
    ("10-gunluk", Page::Log, None),
    ("11-hakkinda", Page::About, None),
];

impl Shots {
    pub fn from_env() -> Option<Self> {
        let dir = PathBuf::from(std::env::var_os("MUZIKHUB_SCREENSHOTS")?);
        std::fs::create_dir_all(&dir).ok()?;
        Some(Self {
            dir,
            step: 0,
            frames: 0,
            busy: Arc::default(),
            started: std::time::Instant::now(),
        })
    }
}

impl App {
    pub(super) fn drive_shots(&mut self, ctx: &egui::Context) {
        let Some(s) = self.shots.as_mut() else { return };
        ctx.request_repaint();
        if s.busy.load(Ordering::SeqCst) || s.started.elapsed().as_secs() < 3 {
            return;
        }
        let Some((name, page, tab)) = STEPS.get(s.step).copied() else {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            self.allow_close = true;
            return;
        };
        if s.frames == 0 {
            self.page = page;
            if let Some(t) = tab {
                self.settings_tab = t;
            }
        }
        s.frames += 1;
        // Düzenin oturması için birkaç kare bekle.
        if s.frames < 15 {
            return;
        }
        s.frames = 0;
        s.step += 1;
        s.busy.store(true, Ordering::SeqCst);
        let busy = s.busy.clone();
        let path = s.dir.join(format!("{name}.png"));
        let cb = egui::ScreenshotCallback::new(move |img| {
            let [w, h] = img.resolution();
            let rgba: Vec<u8> = img.pixels().iter().flat_map(|c| c.to_array()).collect();
            let _ = std::fs::write(&path, png(w as u32, h as u32, &rgba));
            busy.store(false, Ordering::SeqCst);
        });
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(cb));
    }
}

/// Sıkıştırmasız (stored deflate) en basit PNG kodlayıcı.
fn png(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    fn crc32(data: &[u8]) -> u32 {
        let mut c = 0xffff_ffffu32;
        for &b in data {
            c ^= b as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 {
                    0xedb8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
            }
        }
        !c
    }
    fn chunk(out: &mut Vec<u8>, kind: &[u8], data: &[u8]) {
        out.extend((data.len() as u32).to_be_bytes());
        let mut body = kind.to_vec();
        body.extend_from_slice(data);
        out.extend(&body);
        out.extend(crc32(&body).to_be_bytes());
    }
    let mut raw = Vec::with_capacity((w as usize * 4 + 1) * h as usize);
    for row in rgba.chunks(w as usize * 4) {
        raw.push(0);
        raw.extend_from_slice(row);
    }
    let mut z = vec![0x78, 0x01];
    let blocks: Vec<&[u8]> = raw.chunks(65535).collect();
    for (i, b) in blocks.iter().enumerate() {
        z.push((i + 1 == blocks.len()) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend_from_slice(b);
    }
    let (mut a, mut bsum) = (1u32, 0u32);
    for &x in &raw {
        a = (a + x as u32) % 65521;
        bsum = (bsum + a) % 65521;
    }
    z.extend(((bsum << 16) | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut ihdr = Vec::new();
    ihdr.extend(w.to_be_bytes());
    ihdr.extend(h.to_be_bytes());
    ihdr.extend([8, 6, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &z);
    chunk(&mut out, b"IEND", &[]);
    out
}
