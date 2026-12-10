//! Write existing generated DOS and NetWare fixtures for terminal replays.

#[path = "dos_images.rs"]
mod dos;
#[path = "netware_images.rs"]
#[allow(
    dead_code,
    reason = "The shared module also supplies other NetWare scenarios"
)]
mod netware;

fn main() -> std::io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: legacy_header_edits OUTPUT_DIRECTORY"))?;
    let output = std::path::PathBuf::from(output);
    std::fs::create_dir_all(&output)?;
    for (name, bytes) in [
        ("root.exe", dos::mz()),
        ("overlay.exe", dos::nested_overlays(false)),
        ("module.nlm", netware::netware(0)),
        ("module.lan", netware::netware(1)),
        ("module.dsk", netware::netware(2)),
    ] {
        std::fs::write(output.join(name), bytes)?;
    }
    Ok(())
}
