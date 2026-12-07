//! Linux (BlueZ) RFCOMM sunucusu — `bluer` ile SPP profili kaydedilir.

use std::sync::Arc;

use bluer::rfcomm::{Profile, Role};
use futures_util::StreamExt;

use super::SPP_UUID;
use crate::protocol::{handle_client, Ctx};

/// Profil görevini tutar; bırakıldığında görev durdurulur ve profil kaydı silinir.
pub struct ProfileTask(tokio::task::AbortHandle);

impl Drop for ProfileTask {
    fn drop(&mut self) {
        self.0.abort();
        log::info!("Bluetooth profili kaldırıldı");
    }
}

pub async fn start(
    ctx: Arc<Ctx>,
    channel: u8,
    name: &str,
) -> anyhow::Result<(ProfileTask, String)> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    adapter.set_powered(true).await?;
    adapter.set_pairable(true).await?;
    let adapter_desc = format!("{} ({})", adapter.name(), adapter.address().await?);
    log::info!("Bluetooth adaptörü: {adapter_desc}");

    let name = if name.trim().is_empty() {
        "MüzikHub Sunucu"
    } else {
        name.trim()
    };
    let profile = Profile {
        uuid: bluer::Uuid::from_u128(SPP_UUID),
        name: Some(name.to_string()),
        channel: Some(channel as u16),
        role: Some(Role::Server),
        require_authentication: Some(false),
        require_authorization: Some(false),
        ..Default::default()
    };
    let mut handle = session.register_profile(profile).await?;
    log::info!("Bluetooth RFCOMM dinleniyor (kanal {channel}, SPP)");

    let task = tokio::spawn(async move {
        // `session` profil kaydı süresince yaşamalı.
        let _session = session;
        while let Some(req) = handle.next().await {
            let peer = format!("bt:{}", req.device());
            match req.accept() {
                Ok(stream) => {
                    tokio::spawn(handle_client(ctx.clone(), stream, peer));
                }
                Err(e) => log::warn!("Bluetooth bağlantısı kabul edilemedi: {e}"),
            }
        }
        log::warn!("Bluetooth profili sonlandı");
    });
    Ok((ProfileTask(task.abort_handle()), adapter_desc))
}
