//! Bluetooth RFCOMM (Seri Port Profili) sunucusu.
//!
//! Uygulama, eşleştirilmiş cihaza SPP UUID'si üzerinden bağlanır ve TCP ile
//! birebir aynı protokolü konuşur.

use std::sync::Arc;

use crate::protocol::Ctx;

#[allow(dead_code)]
pub const SPP_UUID: u128 = 0x00001101_0000_1000_8000_00805F9B34FB;

#[cfg(windows)]
mod windows;

#[cfg(all(target_os = "linux", feature = "bluetooth"))]
mod linux;

/// Çalışan Bluetooth dinleyicisi; bırakıldığında hizmet kaydı silinir ve dinleme durur.
pub struct BtGuard {
    _inner: Box<dyn Send>,
    /// Kullanıcıya gösterilecek açıklama (ör. "kanal 3").
    pub description: String,
}

/// Bu derlemede Bluetooth desteği var mı?
pub const SUPPORTED: bool = cfg!(any(
    windows,
    all(target_os = "linux", feature = "bluetooth")
));

#[cfg(windows)]
pub async fn start(ctx: Arc<Ctx>, _channel: u8, name: &str) -> anyhow::Result<BtGuard> {
    let (listener, port) = windows::start(ctx, tokio::runtime::Handle::current(), name)?;
    Ok(BtGuard {
        _inner: Box::new(listener),
        description: format!("RFCOMM kanal {port}"),
    })
}

#[cfg(all(target_os = "linux", feature = "bluetooth"))]
pub async fn start(ctx: Arc<Ctx>, channel: u8, name: &str) -> anyhow::Result<BtGuard> {
    let (task, adapter) = linux::start(ctx, channel, name).await?;
    Ok(BtGuard {
        _inner: Box::new(task),
        description: format!("{adapter}, RFCOMM kanal {channel}"),
    })
}

#[cfg(not(any(windows, all(target_os = "linux", feature = "bluetooth"))))]
pub async fn start(_ctx: Arc<Ctx>, _channel: u8, _name: &str) -> anyhow::Result<BtGuard> {
    anyhow::bail!(
        "Bu derlemede Bluetooth desteği yok. Linux'ta `cargo build --release --features bluetooth` ile derleyin."
    )
}
