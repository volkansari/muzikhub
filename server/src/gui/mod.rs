//! Masaüstü yönetim arayüzü (egui/eframe).
//!
//! Sunucuyu başlatır/durdurur, bağlantı bilgilerini ve istemcileri gösterir,
//! çalmayı denetler, günlükleri izler ve tüm ayarları düzenler.

pub mod autostart;
#[cfg(windows)]
mod instance;
mod settings;
#[cfg(debug_assertions)]
mod shots;

use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, RichText};
use log::Level;

use crate::config::{Config, Theme};
use crate::library::{Library, LibraryOptions, ScanStats};
use crate::logbuf::{self, LogLine};
use crate::player::{self, PlayState};
use crate::server::{BtState, Server};

pub use settings::SettingsTab;

const APP_NAME: &str = "MüzikHub Sunucu";
const GREEN: Color32 = Color32::from_rgb(46, 160, 67);
const RED: Color32 = Color32::from_rgb(218, 54, 51);
const AMBER: Color32 = Color32::from_rgb(210, 153, 34);
const ACCENT: Color32 = Color32::from_rgb(124, 77, 255);

/// Otomatik açılışta ses aygıtı, Bluetooth ya da ağ hazır değilse kaç kez ve
/// ne sıklıkta yeniden denensin.
const LOGIN_RETRIES: u32 = 12;
const LOGIN_RETRY_INTERVAL: Duration = Duration::from_secs(10);
const ADDRESS_REFRESH_INTERVAL: Duration = Duration::from_secs(5);

/// `minimized`: oturum açılınca otomatik başlatıldı; pencere simge durumunda açılır.
pub fn run(
    rt: tokio::runtime::Runtime,
    path: PathBuf,
    cfg: Config,
    minimized: bool,
) -> anyhow::Result<()> {
    #[cfg(windows)]
    detach_console();

    // Başka bir ayar dosyasıyla açılan kopya ayrı bir sunucudur, engellenmez.
    #[cfg(windows)]
    if path == crate::config::default_path() && !instance::acquire() {
        if !minimized {
            instance::show_existing(APP_NAME);
        }
        return Ok(());
    }

    // Uygulama ancak çizim yüzeyi hazır olunca kurulur; o ana dek başarısız olan
    // bir çizici durumu tüketmez ve sıradaki denenebilir.
    let mut state = Some((rt, path, cfg, minimized));
    let result = run_with(eframe::Renderer::Glow, &mut state);

    // Ekran kartı sürücüsü kurulu olmayan Windows'ta (ayrıca uzak masaüstü ve sanal
    // makinelerde) yalnızca OpenGL 1.1 vardır. Direct3D 12 Windows 10 ile gelir ve
    // ekran kartı yoksa yazılımla (WARP) çizer.
    #[cfg(windows)]
    let result = match result {
        Err(e) if state.is_some() => {
            log::warn!("OpenGL kullanılamıyor ({e}); arayüz Direct3D 12 ile açılıyor");
            run_direct3d(&mut state)
        }
        r => r,
    };

    #[cfg(windows)]
    if let Err(e) = &result {
        show_startup_error(&e.to_string());
    }
    result.map_err(|e| anyhow::anyhow!("Arayüz başlatılamadı: {e}"))
}

type StartState = (tokio::runtime::Runtime, PathBuf, Config, bool);

fn run_with(renderer: eframe::Renderer, state: &mut Option<StartState>) -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_NAME)
            .with_app_id("muzikhub-server")
            .with_inner_size([1000.0, 700.0])
            .with_min_inner_size([760.0, 500.0])
            .with_icon(Arc::new(app_icon())),
        renderer,
        #[cfg(windows)]
        wgpu_options: direct3d_options(),
        ..Default::default()
    };
    eframe::run_native(
        APP_NAME,
        options,
        Box::new(move |cc| {
            let (rt, path, cfg, minimized) = state.take().ok_or("arayüz zaten başlatıldı")?;
            Ok(Box::new(App::new(cc, rt, path, cfg, minimized)))
        }),
    )
}

/// wgpu sürücü hatalarında `Err` döndürmek yerine panikler; açılış sırasındaki
/// panik de hataya çevrilir ki kullanıcı hata penceresini görsün.
#[cfg(windows)]
fn run_direct3d(state: &mut Option<StartState>) -> eframe::Result {
    use std::panic::{catch_unwind, resume_unwind, AssertUnwindSafe};

    let run = AssertUnwindSafe(|| run_with(eframe::Renderer::Wgpu, state));
    match catch_unwind(run) {
        Ok(r) => r,
        Err(p) if state.is_some() => {
            let msg = match p.downcast_ref::<String>() {
                Some(s) => s.clone(),
                None => "Direct3D 12 başlatılamadı".to_string(),
            };
            Err(eframe::Error::AppCreation(msg.into()))
        }
        Err(p) => resume_unwind(p),
    }
}

/// Yalnızca Direct3D 12; eski ekran kartlarında da açılsın diye düşük sınırlarla.
#[cfg(windows)]
fn direct3d_options() -> eframe::WgpuConfiguration {
    use eframe::{egui_wgpu, wgpu};

    let mut setup = egui_wgpu::WgpuSetupCreateNew::without_display_handle();
    setup.instance_descriptor.backends = wgpu::Backends::DX12;
    setup.device_descriptor = Arc::new(|adapter| wgpu::DeviceDescriptor {
        label: Some("muzikhub"),
        required_limits: wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits()),
        ..Default::default()
    });
    eframe::WgpuConfiguration {
        wgpu_setup: setup.into(),
        ..Default::default()
    }
}

/// Çift tıklamayla açıldığında konsol kapalıdır; hata ancak pencereyle görülebilir.
#[cfg(windows)]
fn show_startup_error(error: &str) {
    log::error!("Arayüz açılamadı: {error}");
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title(APP_NAME)
        .set_description(format!(
            "Yönetim arayüzü açılamadı:\n{error}\n\n\
             Ekran kartı sürücüsünü güncellemeyi deneyin. Sunucu arayüz olmadan da çalışır:\n\
             muzikhub-server.exe --headless --music-dir C:\\Muzik"
        ))
        .show();
}

/// Çift tıklamayla açıldıysa (konsol yalnızca bize aitse) konsol penceresini kapatır.
#[cfg(windows)]
fn detach_console() {
    use windows_sys::Win32::System::Console::{FreeConsole, GetConsoleProcessList};
    unsafe {
        let mut ids = [0u32; 4];
        if GetConsoleProcessList(ids.as_mut_ptr(), ids.len() as u32) == 1 {
            FreeConsole();
        }
    }
}

/// Basit bir uygulama simgesi: mor zemin üzerinde beyaz nota.
fn app_icon() -> egui::IconData {
    const N: usize = 64;
    let mut rgba = vec![0u8; N * N * 4];
    let inside_rounded = |x: f32, y: f32| {
        let r = 14.0;
        let cx = x.clamp(r, N as f32 - r);
        let cy = y.clamp(r, N as f32 - r);
        (x - cx).powi(2) + (y - cy).powi(2) <= r * r
    };
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let i = (y * N + x) * 4;
            if !inside_rounded(fx, fy) {
                continue;
            }
            let t = fy / N as f32;
            let mut c = [(124.0 - 40.0 * t) as u8, (77.0 - 20.0 * t) as u8, 255, 255];
            // nota: iki yuvarlak baş + gövdeler + üst kiriş
            let head =
                |hx: f32, hy: f32| ((fx - hx) / 7.5).powi(2) + ((fy - hy) / 6.0).powi(2) <= 1.0;
            let stem = |sx: f32| fx >= sx - 2.0 && fx <= sx + 1.5 && fy >= 16.0 && fy <= 44.0;
            let beam = fx >= 25.0 && fx <= 47.5 && fy >= 14.0 && fy <= 21.0 - (fx - 25.0) * 0.08;
            if head(21.0, 45.0) || head(41.0, 41.0) || stem(27.0) || stem(47.0) || beam {
                c = [255, 255, 255, 255];
            }
            rgba[i..i + 4].copy_from_slice(&c);
        }
    }
    egui::IconData {
        rgba,
        width: N as u32,
        height: N as u32,
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Status,
    Clients,
    Settings,
    Log,
    About,
}

struct Toast {
    text: String,
    error: bool,
    until: Instant,
}

/// Arka planda çalışan kütüphane taraması.
#[derive(Default)]
struct Scan {
    running: bool,
    result: Option<(ScanStats, Duration)>,
}

pub struct App {
    rt: tokio::runtime::Runtime,
    config_path: PathBuf,
    /// Diskteki (kaydedilmiş) ayarlar.
    saved: Config,
    /// Düzenlenmekte olan ayarlar.
    draft: Config,
    server: Option<Server>,
    /// Çalışan sunucunun başlatıldığı ayarlar.
    running_cfg: Option<Config>,
    start_error: Option<String>,
    page: Page,
    settings_tab: SettingsTab,
    addresses: Vec<String>,
    devices: Vec<String>,
    scan: Arc<Mutex<Scan>>,
    logs: VecDeque<LogLine>,
    log_seq: u64,
    log_level: Level,
    log_search: String,
    log_autoscroll: bool,
    toast: Option<Toast>,
    show_password: bool,
    ext_text: String,
    exit_dialog: bool,
    allow_close: bool,
    first_frame: bool,
    /// Oturum açılışında başlatıldı (`--minimized`).
    minimized: bool,
    /// Otomatik açılışta kalan deneme sayısı ve sıradaki denemenin zamanı.
    login_retry: Option<(u32, Instant)>,
    addresses_at: Instant,
    applied_theme: Option<Theme>,
    applied_scale: Option<f32>,
    seek: Option<f64>,
    #[cfg(debug_assertions)]
    shots: Option<shots::Shots>,
}

impl App {
    fn new(
        cc: &eframe::CreationContext<'_>,
        rt: tokio::runtime::Runtime,
        config_path: PathBuf,
        cfg: Config,
        minimized: bool,
    ) -> Self {
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.spacing.item_spacing = egui::vec2(8.0, 6.0);
        style.spacing.button_padding = egui::vec2(8.0, 4.0);
        cc.egui_ctx.set_global_style(style);

        let mut app = Self {
            rt,
            config_path,
            saved: cfg.clone(),
            draft: cfg.clone(),
            server: None,
            running_cfg: None,
            start_error: None,
            page: Page::Status,
            settings_tab: SettingsTab::General,
            addresses: Vec::new(),
            devices: player::output_devices(),
            scan: Arc::default(),
            logs: VecDeque::new(),
            log_seq: 0,
            log_level: Level::Info,
            log_search: String::new(),
            log_autoscroll: true,
            toast: None,
            show_password: false,
            ext_text: String::new(),
            exit_dialog: false,
            allow_close: false,
            first_frame: true,
            minimized,
            login_retry: minimized.then(|| (LOGIN_RETRIES, Instant::now() + LOGIN_RETRY_INTERVAL)),
            addresses_at: Instant::now(),
            applied_theme: None,
            applied_scale: None,
            seek: None,
            #[cfg(debug_assertions)]
            shots: shots::Shots::from_env(),
        };
        app.sync_ext_text();
        if cfg.gui.autostart_server {
            app.start_server();
        }
        app
    }

    // ------------------------------------------------------------ sunucu

    fn running(&self) -> bool {
        self.server.is_some()
    }

    fn start_server(&mut self) {
        if self.server.is_some() {
            return;
        }
        let cfg = self.saved.clone();
        logbuf::set_level(cfg.log_filter());
        match self.rt.block_on(Server::start(&cfg)) {
            Ok(s) => {
                self.addresses = listen_addresses(&s);
                if let BtState::Failed(e) = &s.bt_state {
                    self.notify(format!("Bluetooth başlatılamadı: {e}"), true);
                }
                self.server = Some(s);
                self.running_cfg = Some(cfg);
                self.start_error = None;
            }
            Err(e) => {
                let msg = format!("{e:#}");
                log::error!("Sunucu başlatılamadı: {msg}");
                self.start_error = Some(msg);
            }
        }
    }

    fn stop_server(&mut self) {
        if let Some(s) = self.server.take() {
            let _guard = self.rt.enter();
            s.stop();
        }
        self.running_cfg = None;
        self.addresses.clear();
    }

    fn restart_server(&mut self) {
        self.stop_server();
        self.start_server();
    }

    /// Bilgisayar yeni açılırken ses aygıtı, Bluetooth ya da ağ sunucudan sonra hazır
    /// olabilir; bağlı istemci yokken birkaç kez yeniden denenir.
    fn retry_after_login(&mut self) {
        let Some((left, at)) = self.login_retry else {
            return;
        };
        let (failed, busy) = match &self.server {
            Some(s) => (
                s.audio_error.is_some() || matches!(s.bt_state, BtState::Failed(_)),
                !s.ctx.client_list().is_empty(),
            ),
            None => (self.start_error.is_some(), false),
        };
        if !failed || left == 0 {
            self.login_retry = None;
        } else if !busy && Instant::now() >= at {
            log::info!("Açılışta hazır olmayan aygıtlar için sunucu yeniden başlatılıyor");
            self.restart_server();
            self.login_retry = Some((left - 1, Instant::now() + LOGIN_RETRY_INTERVAL));
        }
    }

    /// Ağa sonradan bağlanınca (ör. açılışta WiFi) gösterilen adresler güncellenir.
    fn refresh_addresses(&mut self) {
        if self.addresses_at.elapsed() < ADDRESS_REFRESH_INTERVAL {
            return;
        }
        self.addresses_at = Instant::now();
        if let Some(s) = &self.server {
            self.addresses = listen_addresses(s);
        }
    }

    fn needs_restart(&self) -> bool {
        matches!(&self.running_cfg, Some(c) if !same_server_settings(c, &self.saved))
    }

    // ------------------------------------------------------------ ayarlar

    fn dirty(&self) -> bool {
        self.draft.clone().normalized() != self.saved
    }

    fn sync_ext_text(&mut self) {
        self.ext_text = self.draft.extensions.join(", ");
    }

    /// Taslağı kaydeder; başarılıysa `true`.
    fn save(&mut self) -> bool {
        let mut cfg = self.draft.clone().normalized();
        let errs = cfg.validate();
        if !errs.is_empty() {
            self.notify(format!("Kaydedilmedi:\n{}", errs.join("\n")), true);
            return false;
        }
        let mut autostart_error = None;
        if cfg.gui.launch_at_login != self.saved.gui.launch_at_login {
            if let Err(e) = autostart::set(cfg.gui.launch_at_login) {
                cfg.gui.launch_at_login = self.saved.gui.launch_at_login;
                autostart_error = Some(format!(
                    "Oturum açılışında başlatma ayarlanamadı: {e:#}\nDiğer ayarlar kaydedildi."
                ));
            }
        }
        if let Err(e) = cfg.save(&self.config_path) {
            self.notify(format!("Ayarlar kaydedilemedi: {e:#}"), true);
            return false;
        }
        logbuf::set_level(cfg.log_filter());
        self.saved = cfg.clone();
        self.draft = cfg;
        self.sync_ext_text();
        log::info!("Ayarlar kaydedildi: {}", self.config_path.display());
        match autostart_error {
            Some(e) => self.notify(e, true),
            None => self.notify("Ayarlar kaydedildi", false),
        }
        true
    }

    fn save_and_apply(&mut self) {
        if self.save() && self.running() && self.needs_restart() {
            self.restart_server();
            if self.running() {
                self.notify("Ayarlar kaydedildi ve sunucu yeniden başlatıldı", false);
            }
        }
    }

    fn notify(&mut self, text: impl Into<String>, error: bool) {
        let secs = if error { 8 } else { 3 };
        self.toast = Some(Toast {
            text: text.into(),
            error,
            until: Instant::now() + Duration::from_secs(secs),
        });
    }

    fn apply_visuals(&mut self, ctx: &egui::Context) {
        let theme = self.draft.gui.theme;
        if self.applied_theme != Some(theme) {
            ctx.set_theme(match theme {
                Theme::System => egui::ThemePreference::System,
                Theme::Light => egui::ThemePreference::Light,
                Theme::Dark => egui::ThemePreference::Dark,
            });
            self.applied_theme = Some(theme);
        }
        let scale = self.draft.gui.scale.clamp(0.5, 3.0);
        if self.applied_scale != Some(scale) {
            ctx.set_zoom_factor(scale);
            self.applied_scale = Some(scale);
        }
    }

    fn poll_logs(&mut self) {
        let new = logbuf::lines_after(self.log_seq);
        if let Some(last) = new.last() {
            self.log_seq = last.seq;
        }
        self.logs.extend(new);
        let cap = self.saved.gui.log_lines.max(100);
        while self.logs.len() > cap {
            self.logs.pop_front();
        }
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.allow_close
            && self.running()
            && self.saved.gui.confirm_exit
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.exit_dialog = true;
        }
    }

    fn start_scan(&mut self) {
        let lib = match &self.server {
            Some(s) => s.ctx.library.clone(),
            None => {
                let c = &self.saved;
                Arc::new(Library::new(
                    c.music_dir.clone(),
                    LibraryOptions {
                        show_hidden: c.show_hidden,
                        follow_symlinks: c.follow_symlinks,
                        extensions: c.extensions.clone(),
                        allow_overwrite: c.allow_overwrite,
                    },
                ))
            }
        };
        let scan = self.scan.clone();
        scan.lock().unwrap().running = true;
        std::thread::spawn(move || {
            let t = Instant::now();
            let st = lib.scan_stats();
            let mut s = scan.lock().unwrap();
            s.result = Some((st, t.elapsed()));
            s.running = false;
        });
    }
}

impl eframe::App for App {
    /// Pencere simge durumundayken de çağrılır (`ui` çağrılmaz).
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.retry_after_login();
        self.refresh_addresses();
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.first_frame {
            self.first_frame = false;
            if self.minimized || self.saved.gui.start_minimized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
        }
        self.apply_visuals(&ctx);
        self.poll_logs();
        self.handle_close(&ctx);
        #[cfg(debug_assertions)]
        self.drive_shots(&ctx);

        egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        egui::Panel::bottom("status").show(ui, |ui| self.status_bar(ui));
        egui::Panel::left("nav")
            .resizable(false)
            .exact_size(180.0)
            .show(ui, |ui| self.nav(ui));
        egui::CentralPanel::default().show(ui, |ui| match self.page {
            Page::Status => self.status_page(ui),
            Page::Clients => self.clients_page(ui),
            Page::Settings => settings::show(self, ui),
            Page::Log => self.log_page(ui),
            Page::About => self.about_page(ui),
        });

        self.exit_modal(&ctx);
        self.toast_overlay(&ctx);
        ctx.request_repaint_after(Duration::from_millis(if self.running() {
            300
        } else {
            1000
        }));
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.stop_server();
    }
}

// ---------------------------------------------------------------- çerçeve

impl App {
    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("♫").size(22.0).color(ACCENT));
            ui.label(RichText::new(APP_NAME).size(18.0).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if self.running() {
                    if ui
                        .button("⟳ Yeniden başlat")
                        .on_hover_text("Sunucuyu kaydedilmiş ayarlarla yeniden başlatır")
                        .clicked()
                    {
                        self.restart_server();
                    }
                    if ui.button("⏹ Durdur").clicked() {
                        self.stop_server();
                    }
                } else if ui
                    .add(
                        egui::Button::new(RichText::new("▶ Başlat").color(Color32::WHITE))
                            .fill(GREEN),
                    )
                    .clicked()
                {
                    self.start_server();
                }
                if self.dirty() {
                    ui.colored_label(AMBER, "Kaydedilmemiş ayarlar");
                    dot(ui, AMBER);
                } else if self.needs_restart() {
                    ui.colored_label(AMBER, "Ayarların uygulanması için yeniden başlatın");
                    dot(ui, AMBER);
                }
            });
        });
        ui.add_space(4.0);
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            match &self.server {
                Some(s) => {
                    dot(ui, GREEN);
                    ui.label("Çalışıyor");
                    ui.separator();
                    ui.label(format!("{} istemci", s.ctx.client_list().len()));
                    if let Some(a) = self.addresses.first() {
                        ui.separator();
                        ui.label(a);
                    }
                    ui.separator();
                    ui.label(format!("Süre: {}", fmt_uptime(s.uptime())));
                }
                None if self.start_error.is_some() => {
                    dot(ui, RED);
                    ui.label("Başlatılamadı");
                }
                None => {
                    dot(ui, Color32::GRAY);
                    ui.label("Durduruldu");
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.weak(format!("v{}", env!("CARGO_PKG_VERSION")));
            });
        });
    }

    fn nav(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        let clients = self
            .server
            .as_ref()
            .map(|s| s.ctx.client_list().len())
            .unwrap_or(0);
        let errors = self.logs.iter().filter(|l| l.level == Level::Error).count();
        let items = [
            (Page::Status, "📊  Durum".to_string()),
            (Page::Clients, format!("🔌  Bağlantılar ({clients})")),
            (
                Page::Settings,
                format!("⚙  Ayarlar{}", if self.dirty() { " •" } else { "" }),
            ),
            (
                Page::Log,
                if errors > 0 {
                    format!("📜  Günlük ({errors} hata)")
                } else {
                    "📜  Günlük".into()
                },
            ),
            (Page::About, "ℹ  Hakkında".into()),
        ];
        for (page, label) in items {
            let selected = self.page == page;
            let btn = egui::Button::selectable(selected, RichText::new(label).size(15.0))
                .min_size(egui::vec2(ui.available_width(), 32.0));
            if ui.add(btn).clicked() {
                self.page = page;
            }
        }
    }

    fn exit_modal(&mut self, ctx: &egui::Context) {
        if !self.exit_dialog {
            return;
        }
        let mut close = false;
        let mut exit = false;
        let resp = egui::Modal::new(egui::Id::unique("exit-modal")).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Çıkılsın mı?");
            ui.add_space(4.0);
            ui.label("Sunucu çalışıyor. Pencereyi kapatırsanız sunucu da durur ve bağlı istemcilerin bağlantısı kesilir.");
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Sunucuyu durdur ve çık").color(Color32::WHITE)).fill(RED)).clicked() {
                    exit = true;
                }
                if ui.button("Simge durumuna küçült").clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                    close = true;
                }
                if ui.button("Vazgeç").clicked() {
                    close = true;
                }
            });
        });
        if resp.should_close() {
            close = true;
        }
        if exit {
            self.allow_close = true;
            self.exit_dialog = false;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        } else if close {
            self.exit_dialog = false;
        }
    }

    fn toast_overlay(&mut self, ctx: &egui::Context) {
        let Some(t) = &self.toast else { return };
        if Instant::now() > t.until {
            self.toast = None;
            return;
        }
        let (text, error) = (t.text.clone(), t.error);
        let mut dismiss = false;
        egui::Area::new(egui::Id::unique("toast"))
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -40.0))
            .order(egui::Order::Foreground)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style())
                    .fill(if error {
                        Color32::from_rgb(120, 28, 28)
                    } else {
                        Color32::from_rgb(28, 90, 48)
                    })
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(text).color(Color32::WHITE));
                            if ui.small_button("✖").clicked() {
                                dismiss = true;
                            }
                        });
                    });
            });
        if dismiss {
            self.toast = None;
        }
    }
}

// ------------------------------------------------------------- sayfalar

fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(title).strong().size(15.0));
            ui.add_space(4.0);
            add(ui)
        })
        .inner
}

impl App {
    fn status_page(&mut self, ui: &mut egui::Ui) {
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                if let Some(e) = self.start_error.clone() {
                    egui::Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(218, 54, 51, 40))
                        .inner_margin(egui::Margin::same(10))
                        .corner_radius(6)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.colored_label(RED, RichText::new("Sunucu başlatılamadı").strong());
                            ui.label(e);
                            if ui.button("Ayarlara git").clicked() {
                                self.page = Page::Settings;
                            }
                        });
                    ui.add_space(8.0);
                }

                self.connection_card(ui);
                ui.add_space(8.0);
                if self.server.is_some() {
                    self.player_card(ui);
                    ui.add_space(8.0);
                    self.stats_card(ui);
                    ui.add_space(8.0);
                } else {
                    card(ui, "Sunucu durduruldu", |ui| {
                        ui.label("İstemcilerin bağlanabilmesi için sunucuyu başlatın.");
                        ui.add_space(4.0);
                        if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("▶ Sunucuyu başlat").color(Color32::WHITE),
                                )
                                .fill(GREEN),
                            )
                            .clicked()
                        {
                            self.start_server();
                        }
                    });
                    ui.add_space(8.0);
                }
                self.library_card(ui);
            });
    }

    fn connection_card(&mut self, ui: &mut egui::Ui) {
        let mut copy = None;
        card(ui, "Bağlantı bilgileri", |ui| {
            egui::Grid::new("conn")
                .num_columns(2)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    let cfg = self.running_cfg.as_ref().unwrap_or(&self.saved);
                    ui.label("WiFi (TCP):");
                    ui.vertical(|ui| match &self.server {
                        Some(_) if self.addresses.is_empty() => {
                            ui.label("Kapalı");
                        }
                        Some(_) => {
                            for a in &self.addresses {
                                ui.horizontal(|ui| {
                                    ui.monospace(a);
                                    if ui.small_button("📋").on_hover_text("Kopyala").clicked() {
                                        copy = Some(a.clone());
                                    }
                                });
                            }
                        }
                        None if cfg.tcp_enabled => {
                            ui.weak(format!("{}:{} (çalışmıyor)", cfg.bind, cfg.port));
                        }
                        None => {
                            ui.weak("Kapalı");
                        }
                    });
                    ui.end_row();

                    ui.label("Bluetooth:");
                    match self.server.as_ref().map(|s| &s.bt_state) {
                        Some(BtState::On(d)) => ui.colored_label(GREEN, format!("Açık — {d}")),
                        Some(BtState::Failed(e)) => ui.colored_label(RED, format!("Hata: {e}")),
                        Some(BtState::Off) => ui.label("Kapalı"),
                        None if cfg.bluetooth => ui.weak("Açık (çalışmıyor)"),
                        None => ui.weak("Kapalı"),
                    };
                    ui.end_row();

                    ui.label("Parola:");
                    ui.label(if cfg.password.is_empty() {
                        "Yok (herkes bağlanabilir)"
                    } else {
                        "Var"
                    });
                    ui.end_row();

                    ui.label("Ses çıkışı:");
                    match &self.server {
                        Some(s) => match &s.audio_error {
                            Some(e) => ui.colored_label(RED, format!("Açılamadı: {e}")),
                            None => ui.label(&s.ctx.output_name),
                        },
                        None => ui.weak(if cfg.audio_device.is_empty() {
                            "Sistem varsayılanı"
                        } else {
                            &cfg.audio_device
                        }),
                    };
                    ui.end_row();

                    ui.label("Müzik klasörü:");
                    ui.horizontal(|ui| {
                        let dir = self
                            .server
                            .as_ref()
                            .map(|s| s.music_dir.clone())
                            .unwrap_or_else(|| cfg.music_dir.clone());
                        ui.monospace(dir.display().to_string());
                        if ui.small_button("📂").on_hover_text("Klasörü aç").clicked() {
                            open_path(&dir);
                        }
                    });
                    ui.end_row();
                });
            if self.server.is_some() {
                ui.add_space(4.0);
                ui.weak("Telefondaki MüzikHub uygulamasında “Sunucu ekle » WiFi” ile yukarıdaki adreslerden birini girin.");
            }
        });
        if let Some(a) = copy {
            ui.ctx().copy_text(a);
            self.notify("Adres kopyalandı", false);
        }
    }

    fn player_card(&mut self, ui: &mut egui::Ui) {
        let Some(server) = &self.server else { return };
        let ctx = server.ctx.clone();
        card(ui, "Çalma", |ui| {
            let mut core = ctx.core();
            let current = core.current.filter(|c| *c < core.queue.len());
            match current {
                Some(c) => {
                    let uri = core.queue[c].uri.clone();
                    let meta = ctx
                        .library
                        .resolve(&uri)
                        .map(|p| ctx.library.meta(&p))
                        .unwrap_or_default();
                    let title = meta.title.clone().unwrap_or_else(|| file_name(&uri));
                    ui.label(RichText::new(title).size(17.0).strong());
                    let sub: Vec<String> =
                        [meta.artist, meta.album].into_iter().flatten().collect();
                    if !sub.is_empty() {
                        ui.label(sub.join(" — "));
                    }
                    ui.weak(&uri);
                }
                None => {
                    ui.weak("Çalan şarkı yok");
                }
            }
            ui.add_space(6.0);

            // ilerleme
            let duration = core.duration.unwrap_or(0.0);
            let elapsed = core.elapsed();
            if core.state != PlayState::Stop && duration > 0.0 {
                let mut pos = self.seek.unwrap_or(elapsed).min(duration);
                ui.horizontal(|ui| {
                    ui.monospace(fmt_track(pos));
                    ui.spacing_mut().slider_width = (ui.available_width() - 60.0).max(100.0);
                    let r = ui.add(egui::Slider::new(&mut pos, 0.0..=duration).show_value(false));
                    if r.dragged() {
                        self.seek = Some(pos);
                    }
                    if r.drag_stopped() || (r.changed() && !r.dragged()) {
                        let _ = core.seek(pos);
                        self.seek = None;
                    }
                    ui.monospace(fmt_track(duration));
                });
            }

            ui.horizontal(|ui| {
                let big = |s: &str| {
                    egui::Button::new(RichText::new(s).size(18.0)).min_size(egui::vec2(40.0, 32.0))
                };
                if ui.add(big("⏮")).on_hover_text("Önceki").clicked() {
                    let _ = core.previous();
                }
                let playing = core.state == PlayState::Play;
                if ui
                    .add(big(if playing { "⏸" } else { "▶" }))
                    .on_hover_text(if playing { "Duraklat" } else { "Çal" })
                    .clicked()
                {
                    if core.state == PlayState::Stop {
                        let _ = core.play(None);
                    } else {
                        core.pause(None);
                    }
                }
                if ui.add(big("⏹")).on_hover_text("Durdur").clicked() {
                    core.stop();
                }
                if ui.add(big("⏭")).on_hover_text("Sonraki").clicked() {
                    core.next();
                }
                ui.separator();
                ui.label("🔊");
                let mut vol = core.volume;
                let max = core.max_volume;
                if ui
                    .add(egui::Slider::new(&mut vol, 0..=max).suffix("%"))
                    .changed()
                {
                    core.set_volume(vol as i64);
                }
            });
            ui.horizontal(|ui| {
                ui.toggle_value(&mut core.random, "🔀 Karışık");
                ui.toggle_value(&mut core.repeat, "🔁 Tekrar");
                ui.toggle_value(&mut core.single, "1️⃣ Tek şarkı");
                ui.toggle_value(&mut core.consume, "✂ Çalınanı sil");
            });
            if let Some(e) = &core.last_error {
                ui.colored_label(RED, format!("Son hata: {e}"));
            }

            ui.add_space(6.0);
            let qlen = core.queue.len();
            egui::CollapsingHeader::new(format!("Kuyruk ({qlen} şarkı)"))
                .default_open(qlen > 0 && qlen <= 50)
                .show(ui, |ui| {
                    if qlen == 0 {
                        ui.weak("Kuyruk boş. Telefondaki uygulamadan şarkı ekleyin.");
                        return;
                    }
                    let mut play = None;
                    let mut remove = None;
                    let row_h = ui.text_style_height(&egui::TextStyle::Body) + 8.0;
                    egui::ScrollArea::vertical()
                        .id_salt("queue")
                        .max_height(260.0)
                        .auto_shrink([false, true])
                        .show_rows(ui, row_h, qlen, |ui, range| {
                            for i in range {
                                let is_cur = current == Some(i);
                                ui.horizontal(|ui| {
                                    ui.weak(format!("{:>3}", i + 1));
                                    if ui.small_button("▶").on_hover_text("Bunu çal").clicked() {
                                        play = Some(i);
                                    }
                                    if ui
                                        .small_button("✖")
                                        .on_hover_text("Kuyruktan çıkar")
                                        .clicked()
                                    {
                                        remove = Some(i);
                                    }
                                    let name = file_name(&core.queue[i].uri);
                                    if is_cur {
                                        ui.colored_label(
                                            ACCENT,
                                            RichText::new(format!("♪ {name}")).strong(),
                                        );
                                    } else {
                                        ui.label(name).on_hover_text(&core.queue[i].uri);
                                    }
                                });
                            }
                        });
                    if let Some(i) = play {
                        let _ = core.play_index(i);
                    }
                    if let Some(i) = remove {
                        let _ = core.delete_range(i, i + 1);
                    }
                    if ui.button("🗑 Kuyruğu temizle").clicked() {
                        core.clear();
                    }
                });
        });
    }

    fn stats_card(&mut self, ui: &mut egui::Ui) {
        let Some(server) = &self.server else { return };
        let st = &server.ctx.stats;
        card(ui, "İstatistikler", |ui| {
            egui::Grid::new("stats")
                .num_columns(4)
                .spacing([24.0, 6.0])
                .show(ui, |ui| {
                    ui.label("Bağlı istemci:");
                    ui.strong(server.ctx.client_list().len().to_string());
                    ui.label("Çalışma süresi:");
                    ui.strong(fmt_uptime(server.uptime()));
                    ui.end_row();
                    ui.label("Toplam bağlantı:");
                    ui.strong(st.connections.load(Ordering::Relaxed).to_string());
                    ui.label("Reddedilen:");
                    ui.strong(st.rejected.load(Ordering::Relaxed).to_string());
                    ui.end_row();
                    ui.label("İşlenen komut:");
                    ui.strong(st.commands.load(Ordering::Relaxed).to_string());
                    ui.label("Yüklenen dosya:");
                    ui.strong(format!(
                        "{} ({})",
                        st.uploads.load(Ordering::Relaxed),
                        fmt_bytes(st.upload_bytes.load(Ordering::Relaxed))
                    ));
                    ui.end_row();
                });
        });
    }

    fn library_card(&mut self, ui: &mut egui::Ui) {
        let (running, result) = {
            let s = self.scan.lock().unwrap();
            (s.running, s.result)
        };
        let mut start = false;
        card(ui, "Kütüphane", |ui| {
            match result {
                Some((st, took)) => {
                    egui::Grid::new("lib")
                        .num_columns(2)
                        .spacing([24.0, 4.0])
                        .show(ui, |ui| {
                            ui.label("Klasör:");
                            ui.strong(st.dirs.to_string());
                            ui.end_row();
                            ui.label("Şarkı:");
                            ui.strong(st.songs.to_string());
                            ui.end_row();
                            ui.label("Toplam boyut:");
                            ui.strong(fmt_bytes(st.bytes));
                            ui.end_row();
                        });
                    ui.weak(format!("Tarama {:.1} sn sürdü.", took.as_secs_f32()));
                }
                None => {
                    ui.weak(
                        "Müzik klasöründeki şarkı sayısını ve toplam boyutu görmek için tarayın.",
                    );
                }
            }
            ui.horizontal(|ui| {
                if running {
                    ui.spinner();
                    ui.label("Taranıyor…");
                } else if ui.button("🔍 Kütüphaneyi tara").clicked() {
                    start = true;
                }
                if self.server.is_some()
                    && ui
                        .button("♻ Etiket önbelleğini temizle")
                        .on_hover_text("Değişen dosyaların etiketleri yeniden okunur")
                        .clicked()
                {
                    if let Some(s) = &self.server {
                        s.ctx.library.clear_cache();
                    }
                }
            });
        });
        if start {
            self.start_scan();
        }
    }

    fn clients_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Bağlı istemciler");
        ui.add_space(4.0);
        let Some(server) = &self.server else {
            ui.weak("Sunucu çalışmıyor.");
            return;
        };
        let clients = server.ctx.client_list();
        let max = server.ctx.max_clients;
        ui.label(if max > 0 {
            format!("{} / {} bağlantı", clients.len(), max)
        } else {
            format!("{} bağlantı (sınırsız)", clients.len())
        });
        ui.add_space(6.0);
        if clients.is_empty() {
            ui.weak("Şu anda bağlı istemci yok.");
            return;
        }
        egui::ScrollArea::vertical()
            .auto_shrink([false, false])
            .show(ui, |ui| {
                egui::Grid::new("clients")
                    .num_columns(6)
                    .striped(true)
                    .spacing([20.0, 8.0])
                    .show(ui, |ui| {
                        for h in ["No", "Adres", "Tür", "Süre", "Komut", ""] {
                            ui.strong(h);
                        }
                        ui.end_row();
                        for c in &clients {
                            ui.label(c.id.to_string());
                            ui.monospace(c.peer.trim_start_matches("bt:"));
                            ui.label(if c.is_bluetooth() {
                                "Bluetooth"
                            } else {
                                "WiFi"
                            });
                            ui.label(fmt_uptime(c.since.elapsed()));
                            ui.label(c.commands.load(Ordering::Relaxed).to_string());
                            if ui.button("Bağlantıyı kes").clicked() {
                                c.kick();
                            }
                            ui.end_row();
                        }
                    });
                ui.add_space(8.0);
                if ui.button("Tüm bağlantıları kes").clicked() {
                    for c in &clients {
                        c.kick();
                    }
                }
            });
    }

    fn log_page(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading("Günlük");
            ui.add_space(12.0);
            egui::ComboBox::from_id_salt("loglevel")
                .selected_text(level_name(self.log_level))
                .show_ui(ui, |ui| {
                    for l in [Level::Error, Level::Warn, Level::Info, Level::Debug, Level::Trace] {
                        ui.selectable_value(&mut self.log_level, l, level_name(l));
                    }
                })
                .response
                .on_hover_text("Gösterilecek en ayrıntılı düzey. Kaydedilen düzey Ayarlar » Genel'den değiştirilir.");
            ui.add(egui::TextEdit::singleline(&mut self.log_search).hint_text("🔍 Ara…").desired_width(180.0));
            ui.checkbox(&mut self.log_autoscroll, "Otomatik kaydır");
        });
        ui.horizontal(|ui| {
            let filtered = self.filtered_logs();
            if ui.button("📋 Kopyala").clicked() {
                let text: String = filtered.iter().map(|l| format_log(l) + "\n").collect();
                ui.ctx().copy_text(text);
                self.notify(format!("{} satır kopyalandı", filtered.len()), false);
            }
            if ui.button("💾 Dosyaya kaydet…").clicked() {
                if let Some(p) = rfd::FileDialog::new()
                    .set_file_name("muzikhub-gunluk.txt")
                    .add_filter("Metin", &["txt", "log"])
                    .save_file()
                {
                    let text: String = filtered.iter().map(|l| format_log(l) + "\n").collect();
                    match std::fs::write(&p, text) {
                        Ok(()) => self.notify("Günlük kaydedildi", false),
                        Err(e) => self.notify(format!("Kaydedilemedi: {e}"), true),
                    }
                }
            }
            if ui.button("🗑 Temizle").clicked() {
                logbuf::clear();
                self.logs.clear();
            }
            ui.weak(format!("{} / {} satır", filtered.len(), self.logs.len()));
        });
        ui.separator();

        let filtered = self.filtered_logs();
        let row_h = ui.text_style_height(&egui::TextStyle::Monospace) + 2.0;
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .stick_to_bottom(self.log_autoscroll)
            .show_rows(ui, row_h, filtered.len(), |ui, range| {
                for l in &filtered[range] {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.monospace(RichText::new(&l.time).weak());
                        ui.monospace(
                            RichText::new(format!("{:<5}", level_name_short(l.level)))
                                .color(level_color(l.level)),
                        );
                        ui.monospace(RichText::new(&l.target).weak());
                        ui.monospace(&l.message);
                    });
                }
            });
    }

    fn filtered_logs(&self) -> Vec<LogLine> {
        let q = self.log_search.to_lowercase();
        self.logs
            .iter()
            .filter(|l| l.level <= self.log_level)
            .filter(|l| {
                q.is_empty()
                    || l.message.to_lowercase().contains(&q)
                    || l.target.to_lowercase().contains(&q)
            })
            .cloned()
            .collect()
    }

    fn about_page(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("♫").size(40.0).color(ACCENT));
            ui.vertical(|ui| {
                ui.label(RichText::new(APP_NAME).size(22.0).strong());
                ui.label(format!("Sürüm {}", env!("CARGO_PKG_VERSION")));
                ui.label(RichText::new("Developed by Volkan SARI with AI assistance").italics());
            });
        });
        ui.add_space(8.0);
        ui.label("MPD uyumlu, dosya tabanlı müzik sunucusu. Telefondaki MüzikHub uygulaması WiFi ya da Bluetooth üzerinden bağlanır; müzik bu bilgisayarın hoparlöründen çalar.");
        ui.add_space(8.0);
        egui::Grid::new("about")
            .num_columns(2)
            .spacing([24.0, 6.0])
            .show(ui, |ui| {
                ui.label("Ayar dosyası:");
                ui.horizontal(|ui| {
                    ui.monospace(self.config_path.display().to_string());
                    if ui.small_button("📂").on_hover_text("Klasörü aç").clicked() {
                        if let Some(d) = self.config_path.parent() {
                            open_path(d);
                        }
                    }
                });
                ui.end_row();
                ui.label("Platform:");
                ui.label(format!(
                    "{} / {}",
                    std::env::consts::OS,
                    std::env::consts::ARCH
                ));
                ui.end_row();
                ui.label("Bluetooth desteği:");
                ui.label(if crate::bluetooth::SUPPORTED {
                    "Var"
                } else {
                    "Bu derlemede yok"
                });
                ui.end_row();
                ui.label("Geliştirici:");
                ui.label("Volkan SARI (yapay zekâ desteğiyle)");
                ui.end_row();
                ui.label("Lisans:");
                ui.vertical(|ui| {
                    ui.label("GNU General Public License v3.0 veya sonrası (GPL-3.0-or-later)");
                    ui.weak("Özgür yazılımdır: kaynak koduyla birlikte paylaşılabilir ve değiştirilebilir; değiştirilmiş sürümler de aynı lisansla dağıtılmalıdır. Hiçbir garanti verilmez.");
                });
                ui.end_row();
                ui.label("Kaynak kod:");
                const REPO: &str = "https://github.com/volkansari/muzikhub";
                if ui.link(REPO).on_hover_text("Tarayıcıda aç").clicked() {
                    open_url(REPO);
                }
                ui.end_row();
            });
        ui.add_space(12.0);
        ui.label(RichText::new("Komut satırı").strong());
        ui.label("Arayüz olmadan çalıştırmak için (ör. sunucu ya da Raspberry Pi):");
        ui.monospace("muzikhub-server --headless --config <ayar dosyası>");
        ui.monospace("muzikhub-server --music-dir /srv/muzik --bluetooth");
        ui.label("Tüm seçenekler: muzikhub-server --help");
    }
}

// --------------------------------------------------------------- yardımcılar

/// Durum göstergesi: küçük renkli daire.
fn dot(ui: &mut egui::Ui, color: Color32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), 4.5, color);
}

/// Ayarların sunucuyu etkileyen kısmı aynı mı? (Arayüz ayarları yeniden başlatma gerektirmez.)
fn same_server_settings(a: &Config, b: &Config) -> bool {
    let mut a = a.clone();
    a.gui = b.gui.clone();
    a.log_level = b.log_level.clone();
    a == *b
}

/// İstemcilerin girebileceği adresler.
fn listen_addresses(s: &Server) -> Vec<String> {
    let Some(addr) = s.tcp_addr else {
        return Vec::new();
    };
    let port = addr.port();
    if !addr.ip().is_unspecified() {
        return vec![addr.to_string()];
    }
    let want_v6 = addr.is_ipv6();
    let mut out: Vec<String> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| !i.is_loopback())
        .map(|i| i.ip())
        .filter(|ip| ip.is_ipv4() || (want_v6 && !matches!(ip, std::net::IpAddr::V6(v6) if (v6.segments()[0] & 0xffc0) == 0xfe80)))
        .map(|ip| std::net::SocketAddr::new(ip, port).to_string())
        .collect();
    out.sort();
    out.dedup();
    // IPv4 adresleri önce
    out.sort_by_key(|a| a.starts_with('['));
    if out.is_empty() {
        out.push(format!("127.0.0.1:{port}"));
    }
    out
}

/// Klasörü işletim sisteminin dosya yöneticisinde açar.
pub fn open_path(p: &Path) {
    open_with_system(p.as_os_str());
}

/// Adresi varsayılan tarayıcıda açar (Windows'ta `explorer <url>` tarayıcıyı açar).
fn open_url(url: &str) {
    open_with_system(std::ffi::OsStr::new(url));
}

fn open_with_system(target: &std::ffi::OsStr) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    if let Err(e) = std::process::Command::new(program).arg(target).spawn() {
        log::warn!("{} açılamadı: {e}", target.to_string_lossy());
    }
}

fn file_name(uri: &str) -> String {
    uri.rsplit('/').next().unwrap_or(uri).to_string()
}

fn fmt_track(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn fmt_uptime(d: Duration) -> String {
    let s = d.as_secs();
    let (days, h, m, sec) = (s / 86400, s / 3600 % 24, s / 60 % 60, s % 60);
    if days > 0 {
        format!("{days} gün {h} sa {m} dk")
    } else if h > 0 {
        format!("{h} sa {m} dk")
    } else if m > 0 {
        format!("{m} dk {sec} sn")
    } else {
        format!("{sec} sn")
    }
}

pub fn fmt_bytes(b: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = b as f64;
    let mut i = 0;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", U[i])
    }
}

fn level_name(l: Level) -> &'static str {
    match l {
        Level::Error => "Yalnızca hatalar",
        Level::Warn => "Uyarılar",
        Level::Info => "Bilgi",
        Level::Debug => "Ayrıntılı",
        Level::Trace => "Her şey (iz)",
    }
}

fn level_name_short(l: Level) -> &'static str {
    match l {
        Level::Error => "HATA",
        Level::Warn => "UYARI",
        Level::Info => "BİLGİ",
        Level::Debug => "AYRNT",
        Level::Trace => "İZ",
    }
}

fn level_color(l: Level) -> Color32 {
    match l {
        Level::Error => RED,
        Level::Warn => AMBER,
        Level::Info => GREEN,
        Level::Debug | Level::Trace => Color32::GRAY,
    }
}

fn format_log(l: &LogLine) -> String {
    format!(
        "[{} {} {}] {}",
        l.time,
        level_name_short(l.level),
        l.target,
        l.message
    )
}
