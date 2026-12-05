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

#[cfg(windows)]
pub async fn start(ctx: Arc<Ctx>, _channel: u8) -> anyhow::Result<()> {
    windows::start(ctx, tokio::runtime::Handle::current())
}

#[cfg(all(target_os = "linux", feature = "bluetooth"))]
pub async fn start(ctx: Arc<Ctx>, channel: u8) -> anyhow::Result<()> {
    linux::start(ctx, channel).await
}

#[cfg(not(any(windows, all(target_os = "linux", feature = "bluetooth"))))]
pub async fn start(_ctx: Arc<Ctx>, _channel: u8) -> anyhow::Result<()> {
    anyhow::bail!(
        "Bu derlemede Bluetooth desteği yok. Linux'ta `cargo build --release --features bluetooth` ile derleyin."
    )
}
