//! Diagnostic: move the pointer right using the remembered remote-desktop
//! permission (no dialog when a restore token exists), to test edge capture.
#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    use ashpd::desktop::{remote_desktop::{DeviceType, RemoteDesktop}, screencast::{CursorMode, Screencast, SourceType}, PersistMode};
    let path = dirs::config_dir().unwrap().join("trinix-ultra/portal-restore-token");
    let token = std::fs::read_to_string(&path).ok();
    let rd = RemoteDesktop::new().await?;
    let sc = Screencast::new().await?;
    let s = rd.create_session().await?;
    sc.select_sources(&s, CursorMode::Embedded, SourceType::Monitor.into(), false, None, PersistMode::DoNot).await?.response()?;
    rd.select_devices(&s, DeviceType::Pointer | DeviceType::Keyboard, token.as_deref().map(str::trim), PersistMode::ExplicitlyRevoked).await?.response()?;
    let r = rd.start(&s, None).await?.response()?;
    if let Some(t) = r.restore_token() { std::fs::write(&path, t)?; }
    let node = r.streams().and_then(|v| v.first()).map(|x| x.pipe_wire_node_id()).unwrap_or(0);
    let dx: f64 = std::env::var("PUSH_DX").ok().and_then(|v| v.parse().ok()).unwrap_or(25.0);
    if dx > 0.0 { rd.notify_pointer_motion_absolute(&s, node, 1500.0, 500.0).await?; }
    for _ in 0..80 {
        rd.notify_pointer_motion(&s, dx, 0.0).await?;
        tokio::time::sleep(std::time::Duration::from_millis(15)).await;
    }
    println!("pushed");
    tokio::time::sleep(std::time::Duration::from_secs(2)).await;
    s.close().await?;
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {}
