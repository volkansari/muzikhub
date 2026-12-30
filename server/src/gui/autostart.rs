//! Oturum açılınca otomatik başlatma (Windows'ta `Run` kayıt anahtarı,
//! Linux'ta XDG autostart, macOS'ta LaunchAgent).

use crate::config::{self, Config};

pub fn set(enable: bool) -> anyhow::Result<()> {
    let exe = std::env::current_exe()?;
    let launcher = auto_launch::AutoLaunchBuilder::new()
        .set_app_name("MuzikHub Sunucu")
        .set_app_path(&exe.to_string_lossy())
        .set_windows_enable_mode(auto_launch::WindowsEnableMode::CurrentUser)
        .set_args(&["--minimized"])
        .build()
        .map_err(|e| anyhow::anyhow!("{e}"))?;
    // Zaten açıksa da yeniden yazılır: program başka klasöre taşınmış olabilir.
    if enable {
        launcher.enable()
    } else {
        launcher.disable()
    }
    .map_err(|e| anyhow::anyhow!("{e}"))
}

/// `--set-autostart`: işletim sistemi kaydını ve ayar dosyasını birlikte değiştirir.
pub fn configure(enable: bool) -> anyhow::Result<()> {
    set(enable)?;
    let path = config::default_path();
    if !enable && !path.exists() {
        return Ok(());
    }
    let mut cfg = if path.exists() {
        Config::load(&path)?
    } else {
        Config::default()
    };
    cfg.gui.launch_at_login = enable;
    if enable {
        cfg.gui.autostart_server = true;
    }
    cfg.save(&path)
}
