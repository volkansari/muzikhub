//! Linux (BlueZ) RFCOMM sunucusu — `bluer` ile SPP profili kaydedilir.

use std::sync::Arc;

use bluer::rfcomm::{Profile, Role};
use futures_util::StreamExt;

use super::SPP_UUID;
use crate::protocol::{handle_client, Ctx};

pub async fn start(ctx: Arc<Ctx>, channel: u8) -> anyhow::Result<()> {
    let session = bluer::Session::new().await?;
    let adapter = session.default_adapter().await?;
    adapter.set_powered(true).await?;
    adapter.set_pairable(true).await?;
    log::info!(
        "Bluetooth adaptörü: {} ({})",
        adapter.name(),
        adapter.address().await?
    );

    let profile = Profile {
        uuid: bluer::Uuid::from_u128(SPP_UUID),
        name: Some("MüzikHub Sunucu".to_string()),
        channel: Some(channel as u16),
        role: Some(Role::Server),
        require_authentication: Some(false),
        require_authorization: Some(false),
        ..Default::default()
    };
    let mut handle = session.register_profile(profile).await?;
    log::info!("Bluetooth RFCOMM dinleniyor (kanal {channel}, SPP)");

    tokio::spawn(async move {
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
    Ok(())
}
