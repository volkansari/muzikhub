//! Ayarlar sayfası: sekmelere ayrılmış tüm sunucu ve arayüz ayarları.

use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::{open_path, App, AMBER, RED};
use crate::config::{Config, Theme};
use crate::library::AUDIO_EXTENSIONS;
use crate::player;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Network,
    Bluetooth,
    Audio,
    Library,
    Permissions,
    Interface,
}

impl SettingsTab {
    const ALL: [SettingsTab; 7] = [
        SettingsTab::General,
        SettingsTab::Network,
        SettingsTab::Bluetooth,
        SettingsTab::Audio,
        SettingsTab::Library,
        SettingsTab::Permissions,
        SettingsTab::Interface,
    ];

    fn title(self) -> &'static str {
        match self {
            SettingsTab::General => "📁 Genel",
            SettingsTab::Network => "🌐 Ağ",
            SettingsTab::Bluetooth => "📶 Bluetooth",
            SettingsTab::Audio => "🔊 Ses",
            SettingsTab::Library => "🎵 Kütüphane",
            SettingsTab::Permissions => "🔒 İzinler",
            SettingsTab::Interface => "🖥 Arayüz",
        }
    }
}

pub fn show(app: &mut App, ui: &mut egui::Ui) {
    ui.horizontal_wrapped(|ui| {
        for tab in SettingsTab::ALL {
            ui.selectable_value(
                &mut app.settings_tab,
                tab,
                RichText::new(tab.title()).size(14.0),
            );
        }
    });
    ui.separator();

    // Alt çubuk: doğrulama ve kaydetme
    egui::Panel::bottom("settings-actions").show(ui, |ui| {
        ui.add_space(4.0);
        let errs = app.draft.clone().normalized().validate();
        for e in &errs {
            ui.colored_label(RED, format!("⚠ {e}"));
        }
        let dirty = app.dirty();
        ui.horizontal_wrapped(|ui| {
            let can_save = dirty && errs.is_empty();
            if ui
                .add_enabled(can_save, egui::Button::new("💾 Kaydet"))
                .clicked()
            {
                app.save();
            }
            let apply_label = if app.running() {
                "💾 Kaydet ve uygula"
            } else {
                "💾 Kaydet ve başlat"
            };
            let apply_enabled = errs.is_empty() && (dirty || app.needs_restart() || !app.running());
            if ui
                .add_enabled(apply_enabled, egui::Button::new(apply_label))
                .on_hover_text(
                    "Kaydeder ve sunucuyu yeni ayarlarla (yeniden) başlatır. Çalan şarkı durur.",
                )
                .clicked()
            {
                if app.running() {
                    app.save_and_apply();
                } else if !dirty || app.save() {
                    app.start_server();
                }
            }
            if ui
                .add_enabled(dirty, egui::Button::new("↺ Değişiklikleri geri al"))
                .clicked()
            {
                app.draft = app.saved.clone();
                app.sync_ext_text();
            }
            if ui
                .button("Varsayılanlar")
                .on_hover_text("Tüm ayarları varsayılana döndürür (kaydedene kadar uygulanmaz)")
                .clicked()
            {
                app.draft = Config::default();
                app.sync_ext_text();
            }
            ui.separator();
            if ui.button("⬆ Dışa aktar…").clicked() {
                export(app);
            }
            if ui.button("⬇ İçe aktar…").clicked() {
                import(app);
            }
            if dirty {
                ui.colored_label(AMBER, "Kaydedilmemiş değişiklikler var");
            }
        });
        ui.add_space(2.0);
    });

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(4.0);
            match app.settings_tab {
                SettingsTab::General => general(app, ui),
                SettingsTab::Network => network(app, ui),
                SettingsTab::Bluetooth => bluetooth(app, ui),
                SettingsTab::Audio => audio(app, ui),
                SettingsTab::Library => library(app, ui),
                SettingsTab::Permissions => permissions(app, ui),
                SettingsTab::Interface => interface(app, ui),
            }
            ui.add_space(12.0);
        });
}

// ------------------------------------------------------------ yardımcılar

fn section(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong().size(15.0));
    ui.add_space(2.0);
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            egui::Grid::new(title)
                .num_columns(2)
                .spacing([20.0, 10.0])
                .min_col_width(190.0)
                .show(ui, add);
        });
}

/// Etiket + denetim + (isteğe bağlı) açıklama satırı.
fn row(ui: &mut egui::Ui, label: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    row_en(ui, true, label, help, add);
}

/// `enabled` yanlışsa satır soluk ve düzenlenemez görünür.
fn row_en(
    ui: &mut egui::Ui,
    enabled: bool,
    label: &str,
    help: &str,
    add: impl FnOnce(&mut egui::Ui),
) {
    let r = ui.add_enabled(enabled, egui::Label::new(label));
    if !help.is_empty() {
        r.on_hover_text(help);
    }
    ui.add_enabled_ui(enabled, |ui| {
        ui.vertical(|ui| {
            add(ui);
            if !help.is_empty() {
                ui.weak(help);
            }
        });
    });
    ui.end_row();
}

fn folder_row(ui: &mut egui::Ui, label: &str, help: &str, path: &mut PathBuf) {
    row(ui, label, help, |ui| {
        ui.horizontal(|ui| {
            let mut s = path.display().to_string();
            if ui
                .add(egui::TextEdit::singleline(&mut s).desired_width(360.0))
                .changed()
            {
                *path = PathBuf::from(s);
            }
            if ui.button("Seç…").clicked() {
                let mut dlg = rfd::FileDialog::new();
                if path.is_dir() {
                    dlg = dlg.set_directory(&*path);
                }
                if let Some(p) = dlg.pick_folder() {
                    *path = p;
                }
            }
            if ui
                .add_enabled(path.is_dir(), egui::Button::new("📂"))
                .on_hover_text("Klasörü aç")
                .clicked()
            {
                open_path(path);
            }
        });
        if !path.as_os_str().is_empty() && !path.exists() {
            ui.colored_label(AMBER, "Klasör yok; sunucu başlarken oluşturulacak.");
        }
    });
}

// ----------------------------------------------------------------- sekmeler

fn general(app: &mut App, ui: &mut egui::Ui) {
    let d = &mut app.draft;
    section(ui, "Klasörler", |ui| {
        folder_row(
            ui,
            "Müzik klasörü",
            "Uygulamada listelenecek ve çalınacak müzik dosyalarının bulunduğu klasör.",
            &mut d.music_dir,
        );
        folder_row(
            ui,
            "Çalma listesi klasörü",
            "Kayıtlı çalma listelerinin (.m3u) saklandığı klasör.",
            &mut d.playlist_dir,
        );
    });
    section(ui, "Günlük", |ui| {
        row(
            ui,
            "Günlük düzeyi",
            "Ne kadar ayrıntılı kayıt tutulacağı. Sorun ararken “Ayrıntılı” seçin.",
            |ui| {
                egui::ComboBox::from_id_salt("log-level")
                    .selected_text(log_level_label(&d.log_level))
                    .show_ui(ui, |ui| {
                        for (v, l) in LOG_LEVELS {
                            ui.selectable_value(&mut d.log_level, v.to_string(), *l);
                        }
                    });
            },
        );
    });
}

const LOG_LEVELS: &[(&str, &str)] = &[
    ("error", "Yalnızca hatalar"),
    ("warn", "Uyarılar ve hatalar"),
    ("info", "Bilgi (önerilen)"),
    ("debug", "Ayrıntılı"),
    ("trace", "Her şey (çok ayrıntılı)"),
    ("off", "Kapalı"),
];

fn log_level_label(v: &str) -> &'static str {
    LOG_LEVELS
        .iter()
        .find(|(k, _)| *k == v)
        .map(|(_, l)| *l)
        .unwrap_or("?")
}

fn network(app: &mut App, ui: &mut egui::Ui) {
    let show_pw = &mut app.show_password;
    let d = &mut app.draft;
    section(ui, "WiFi / TCP", |ui| {
        row(
            ui,
            "TCP sunucusu",
            "Kapatılırsa yalnızca Bluetooth ile bağlanılabilir.",
            |ui| {
                ui.checkbox(&mut d.tcp_enabled, "Etkin");
            },
        );
        let en = d.tcp_enabled;
        row_en(
            ui,
            en,
            "Dinleme adresi",
            "0.0.0.0: tüm ağ arayüzleri. 127.0.0.1: yalnızca bu bilgisayar. ::: IPv6 dahil tümü.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.bind).desired_width(160.0));
                    for (v, l) in [
                        ("0.0.0.0", "Tümü"),
                        ("127.0.0.1", "Yalnızca bu bilgisayar"),
                        ("::", "IPv6"),
                    ] {
                        if ui.small_button(l).clicked() {
                            d.bind = v.into();
                        }
                    }
                });
            },
        );
        let en = d.tcp_enabled;
        row_en(
            ui,
            en,
            "Port",
            "Uygulamada girilecek port. MPD'nin varsayılanı 6600'dür.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(egui::DragValue::new(&mut d.port).range(1..=65535));
                    if ui.small_button("6600").clicked() {
                        d.port = 6600;
                    }
                });
            },
        );
    });
    section(ui, "Güvenlik", |ui| {
        row(ui, "Parola", "Boş bırakılırsa ağdaki herkes bağlanabilir. Uygulamada sunucu eklerken aynı parolayı girin.", |ui| {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut d.password)
                        .password(!*show_pw)
                        .hint_text("(parola yok)")
                        .desired_width(200.0),
                );
                ui.toggle_value(show_pw, "👁").on_hover_text("Göster / gizle");
                if ui.small_button("Rastgele").on_hover_text("12 karakterlik rastgele parola").clicked() {
                    d.password = random_password(12);
                    *show_pw = true;
                }
                if ui.small_button("Temizle").clicked() {
                    d.password.clear();
                }
            });
        });
        row(
            ui,
            "En fazla bağlantı",
            "Aynı anda bağlanabilecek istemci sayısı. 0 = sınırsız.",
            |ui| {
                ui.add(
                    egui::DragValue::new(&mut d.max_clients)
                        .range(0..=1000)
                        .suffix(" istemci"),
                );
            },
        );
        row(
            ui,
            "Boşta kalma süresi",
            "Bu kadar saniye hiç komut göndermeyen bağlantılar kapatılır. 0 = kapalı.",
            |ui| {
                ui.add(
                    egui::DragValue::new(&mut d.idle_timeout_secs)
                        .range(0..=86_400)
                        .suffix(" sn"),
                );
            },
        );
    });
}

fn bluetooth(app: &mut App, ui: &mut egui::Ui) {
    let d = &mut app.draft;
    if !crate::bluetooth::SUPPORTED {
        ui.colored_label(
            AMBER,
            "Bu derlemede Bluetooth desteği yok (Linux'ta `--features bluetooth` ile derlenmeli).",
        );
    }
    section(ui, "Bluetooth RFCOMM (Seri Port Profili)", |ui| {
        row(
            ui,
            "Bluetooth sunucusu",
            "Telefon, eşleştirilmiş bu bilgisayara Bluetooth ile bağlanabilir.",
            |ui| {
                ui.add_enabled(
                    crate::bluetooth::SUPPORTED,
                    egui::Checkbox::new(&mut d.bluetooth, "Etkin"),
                );
            },
        );
        let en = d.bluetooth;
        row_en(
            ui,
            en,
            "Hizmet adı",
            "Telefonun Bluetooth hizmet listesinde görünen ad.",
            |ui| {
                ui.add(egui::TextEdit::singleline(&mut d.bt_name).desired_width(220.0));
            },
        );
        let en = d.bluetooth;
        row_en(
            ui,
            en,
            "RFCOMM kanalı",
            "Yalnızca Linux. Windows kanalı kendisi seçer.",
            |ui| {
                ui.add(egui::DragValue::new(&mut d.bt_channel).range(1..=30));
            },
        );
    });
    ui.add_space(8.0);
    ui.label(RichText::new("Kurulum").strong());
    ui.label("1. Bilgisayarı ve telefonu işletim sistemi ayarlarından eşleştirin.");
    ui.label("2. Bluetooth sunucusunu etkinleştirip kaydedin ve sunucuyu başlatın.");
    ui.label("3. Uygulamada Sunucu ekle » Bluetooth » Seç ile bu bilgisayarı seçin.");
    if cfg!(target_os = "linux") {
        ui.weak(
            "Linux'ta kullanıcının BlueZ'e D-Bus erişimi olmalıdır (genellikle `bluetooth` grubu).",
        );
    }
}

fn audio(app: &mut App, ui: &mut egui::Ui) {
    let devices = &mut app.devices;
    let d = &mut app.draft;
    section(ui, "Ses çıkışı", |ui| {
        row(
            ui,
            "Çıkış cihazı",
            "Müziğin çalınacağı hoparlör / ses kartı.",
            |ui| {
                ui.horizontal(|ui| {
                    let selected = if d.audio_device.is_empty() {
                        "Sistem varsayılanı".to_string()
                    } else if devices.contains(&d.audio_device) {
                        d.audio_device.clone()
                    } else {
                        format!("{} (bulunamadı)", d.audio_device)
                    };
                    egui::ComboBox::from_id_salt("audio-device")
                        .selected_text(selected)
                        .width(300.0)
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut d.audio_device,
                                String::new(),
                                "Sistem varsayılanı",
                            );
                            for dev in devices.iter() {
                                ui.selectable_value(&mut d.audio_device, dev.clone(), dev);
                            }
                        });
                    if ui
                        .button("⟳")
                        .on_hover_text("Cihaz listesini yenile")
                        .clicked()
                    {
                        *devices = player::output_devices();
                    }
                });
            },
        );
    });
    section(ui, "Ses düzeyi", |ui| {
        row(
            ui,
            "En yüksek ses düzeyi",
            "İstemciler sesi bu değerin üzerine çıkaramaz (hoparlörü ve kulakları korur).",
            |ui| {
                ui.add(egui::Slider::new(&mut d.max_volume, 1..=100).suffix("%"));
            },
        );
        let max = d.max_volume.max(1);
        row(
            ui,
            "Başlangıç ses düzeyi",
            "Sunucu başladığındaki ses düzeyi.",
            |ui| {
                if d.volume > max {
                    d.volume = max;
                }
                ui.add(egui::Slider::new(&mut d.volume, 0..=max).suffix("%"));
            },
        );
    });
    section(ui, "Başlangıç çalma modları", |ui| {
        row(ui, "Karışık", "Kuyruktan rastgele şarkı seç.", |ui| {
            ui.checkbox(&mut d.random, "Açık");
        });
        row(ui, "Tekrar", "Kuyruk bitince baştan başla.", |ui| {
            ui.checkbox(&mut d.repeat, "Açık");
        });
        row(
            ui,
            "Tek şarkı",
            "Bir şarkı bitince dur (tekrar açıksa aynı şarkıyı tekrarla).",
            |ui| {
                ui.checkbox(&mut d.single, "Açık");
            },
        );
        row(
            ui,
            "Çalınanı sil",
            "Biten şarkıyı kuyruktan çıkar.",
            |ui| {
                ui.checkbox(&mut d.consume, "Açık");
            },
        );
    });
}

fn library(app: &mut App, ui: &mut egui::Ui) {
    let ext_text = &mut app.ext_text;
    let d = &mut app.draft;
    section(ui, "Dosyalar", |ui| {
        row(
            ui,
            "Gizli dosyalar",
            "Adı nokta ile başlayan dosya ve klasörleri de listele.",
            |ui| {
                ui.checkbox(&mut d.show_hidden, "Göster");
            },
        );
        row(
            ui,
            "Sembolik bağlantılar",
            "Kısayol/bağlantı klasörlerinin içine de gir.",
            |ui| {
                ui.checkbox(&mut d.follow_symlinks, "İzle");
            },
        );
        row(
            ui,
            "Dosya uzantıları",
            "Çalınabilir kabul edilen uzantılar, virgülle ayrılmış. Desteklenen biçimler: mp3, flac, ogg, wav, m4a/aac/alac, aiff.",
            |ui| {
                ui.horizontal(|ui| {
                    if ui.add(egui::TextEdit::singleline(ext_text).desired_width(360.0)).changed() {
                        d.extensions = ext_text
                            .split([',', ' ', ';'])
                            .map(|s| s.trim().to_string())
                            .filter(|s| !s.is_empty())
                            .collect();
                    }
                    if ui.small_button("Varsayılan").clicked() {
                        d.extensions = AUDIO_EXTENSIONS.iter().map(|s| s.to_string()).collect();
                        *ext_text = d.extensions.join(", ");
                    }
                });
            },
        );
    });
}

fn permissions(app: &mut App, ui: &mut egui::Ui) {
    let d = &mut app.draft;
    section(ui, "Dosya yükleme", |ui| {
        row(
            ui,
            "Telefondan dosya kopyalama",
            "Uygulamadaki “Dosya kopyala” özelliği.",
            |ui| {
                ui.checkbox(&mut d.allow_upload, "İzin ver");
            },
        );
        let en = d.allow_upload;
        row_en(
            ui,
            en,
            "Üzerine yazma",
            "Aynı adlı dosya varsa üzerine yazılsın. Kapalıysa yükleme reddedilir.",
            |ui| {
                ui.checkbox(&mut d.allow_overwrite, "İzin ver");
            },
        );
        let en = d.allow_upload;
        row_en(
            ui,
            en,
            "En büyük dosya boyutu",
            "Bundan büyük dosyalar kabul edilmez.",
            |ui| {
                ui.add(
                    egui::DragValue::new(&mut d.max_upload_mb)
                        .range(1..=1_048_576)
                        .suffix(" MB")
                        .speed(16),
                );
            },
        );
    });
    section(ui, "Diğer izinler", |ui| {
        row(
            ui,
            "Klasör oluşturma",
            "Uygulamadaki “Yeni klasör” özelliği.",
            |ui| {
                ui.checkbox(&mut d.allow_mkdir, "İzin ver");
            },
        );
        row(ui, "Çalma listesi düzenleme", "Liste oluşturma, silme, yeniden adlandırma ve içerik değiştirme. Kapalıyken listeler yalnızca çalınabilir.", |ui| {
            ui.checkbox(&mut d.allow_playlist_edit, "İzin ver");
        });
    });
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        if ui
            .button("🔒 Salt okunur yap")
            .on_hover_text("Yükleme, klasör oluşturma ve liste düzenlemeyi kapatır")
            .clicked()
        {
            d.allow_upload = false;
            d.allow_mkdir = false;
            d.allow_playlist_edit = false;
        }
        if ui.button("🔓 Tümüne izin ver").clicked() {
            d.allow_upload = true;
            d.allow_mkdir = true;
            d.allow_playlist_edit = true;
        }
    });
}

fn interface(app: &mut App, ui: &mut egui::Ui) {
    let path = app.config_path.clone();
    let d = &mut app.draft;
    section(ui, "Başlangıç", |ui| {
        row(
            ui,
            "Sunucuyu otomatik başlat",
            "Bu pencere açılınca sunucu da hemen başlar.",
            |ui| {
                ui.checkbox(&mut d.gui.autostart_server, "Açık");
            },
        );
        row(
            ui,
            "Simge durumunda başlat",
            "Programı kendiniz açtığınızda da pencere küçültülmüş gelir.",
            |ui| {
                ui.checkbox(&mut d.gui.start_minimized, "Açık");
            },
        );
        row(
            ui,
            "Oturum açılınca başlat",
            "Bilgisayar açılıp oturum açıldığında program kendiliğinden, simge durumunda başlar.",
            |ui| {
                ui.checkbox(&mut d.gui.launch_at_login, "Açık");
            },
        );
        row(
            ui,
            "Kapatırken onay iste",
            "Sunucu çalışırken pencere kapatılmak istendiğinde sorar.",
            |ui| {
                ui.checkbox(&mut d.gui.confirm_exit, "Açık");
            },
        );
    });
    section(ui, "Görünüm", |ui| {
        row(ui, "Tema", "", |ui| {
            ui.horizontal(|ui| {
                ui.selectable_value(&mut d.gui.theme, Theme::System, "Sistem");
                ui.selectable_value(&mut d.gui.theme, Theme::Light, "☀ Açık");
                ui.selectable_value(&mut d.gui.theme, Theme::Dark, "🌙 Koyu");
            });
        });
        row(
            ui,
            "Arayüz ölçeği",
            "Yazı ve düğmelerin boyutu.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Slider::new(&mut d.gui.scale, 0.75..=2.0)
                            .step_by(0.05)
                            .custom_formatter(|v, _| format!("%{:.0}", v * 100.0)),
                    );
                    if ui.small_button("%100").clicked() {
                        d.gui.scale = 1.0;
                    }
                });
            },
        );
        row(
            ui,
            "Günlük satır sınırı",
            "Günlük ekranında tutulacak en fazla satır.",
            |ui| {
                ui.add(
                    egui::DragValue::new(&mut d.gui.log_lines)
                        .range(100..=5000)
                        .speed(10),
                );
            },
        );
    });
    section(ui, "Ayar dosyası", |ui| {
        row(
            ui,
            "Konum",
            "Komut satırında `--config` ile aynı dosya kullanılabilir.",
            |ui| {
                ui.horizontal(|ui| {
                    ui.monospace(path.display().to_string());
                    if ui.small_button("📂").on_hover_text("Klasörü aç").clicked() {
                        if let Some(p) = path.parent() {
                            open_path(p);
                        }
                    }
                });
            },
        );
    });
    ui.weak("Tema ve ölçek hemen önizlenir; kalıcı olması için kaydedin.");
}

// ------------------------------------------------------------ içe / dışa aktar

fn export(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .set_file_name("muzikhub.toml")
        .add_filter("TOML", &["toml"])
        .save_file()
    else {
        return;
    };
    match app.draft.clone().normalized().save(&path) {
        Ok(()) => app.notify(format!("Ayarlar dışa aktarıldı: {}", path.display()), false),
        Err(e) => app.notify(format!("Dışa aktarılamadı: {e:#}"), true),
    }
}

fn import(app: &mut App) {
    let Some(path) = rfd::FileDialog::new()
        .add_filter("TOML", &["toml"])
        .pick_file()
    else {
        return;
    };
    match Config::load(&path) {
        Ok(c) => {
            app.draft = c;
            app.sync_ext_text();
            app.notify("Ayarlar içe aktarıldı. Uygulamak için kaydedin.", false);
        }
        Err(e) => app.notify(format!("İçe aktarılamadı: {e:#}"), true),
    }
}

fn random_password(n: usize) -> String {
    const CHARS: &[u8] = b"abcdefghijkmnpqrstuvwxyzABCDEFGHJKLMNPQRSTUVWXYZ23456789";
    (0..n)
        .map(|_| CHARS[fastrand::usize(..CHARS.len())] as char)
        .collect()
}
