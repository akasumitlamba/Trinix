//! Diagnostic: which InputCapture barrier geometries does this compositor accept?
#[cfg(target_os = "linux")]
#[tokio::main(flavor = "current_thread")]
async fn main() -> anyhow::Result<()> {
    use ashpd::desktop::input_capture::{Barrier, Capabilities, InputCapture};
    let p = InputCapture::new().await?;
    let (s, _) = p.create_session(None, Capabilities::Keyboard | Capabilities::Pointer).await?;
    let z = p.zones(&s).await?.response()?;
    for r in z.regions() {
        println!("zone {}x{} at {},{}", r.width(), r.height(), r.x_offset(), r.y_offset());
    }
    let r = z.regions()[0];
    let (x, y, w, h) = (r.x_offset(), r.y_offset(), r.width() as i32, r.height() as i32);
    let variants = [
        ("right full x+w", (x + w, y, x + w, y + h - 1)),
        ("right full x+w-1", (x + w - 1, y, x + w - 1, y + h - 1)),
        ("right partial x+w", (x + w, y + 100, x + w, y + h - 200)),
        ("right partial x+w-1", (x + w - 1, y + 100, x + w - 1, y + h - 200)),
        ("left full", (x, y, x, y + h - 1)),
        ("top full", (x, y, x + w - 1, y)),
    ];
    for (i, (name, pos)) in variants.iter().enumerate() {
        let b = Barrier::new(std::num::NonZeroU32::new(i as u32 + 1).unwrap(), *pos);
        let resp = p.set_pointer_barriers(&s, &[b], z.zone_set()).await?.response()?;
        println!("{name:22} {:?} -> {}", pos, if resp.failed_barriers().is_empty() { "ACCEPTED" } else { "rejected" });
    }
    s.close().await?;
    Ok(())
}
#[cfg(not(target_os = "linux"))]
fn main() {}
