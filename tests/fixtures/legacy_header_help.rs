//! Write generated NE, LE, LX, and NetWare images for the native Help replay.

#[allow(
    dead_code,
    reason = "The shared fixtures also cover unrelated loader behaviors"
)]
#[path = "linear_images.rs"]
mod linear;
#[allow(
    dead_code,
    reason = "The shared fixtures also cover unrelated loader behaviors"
)]
#[path = "ne_images.rs"]
mod ne;
#[allow(
    dead_code,
    reason = "The shared fixtures also cover unrelated loader behaviors"
)]
#[path = "netware_images.rs"]
mod netware;

fn main() -> std::io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: legacy_header_help OUTPUT_DIRECTORY"))?;
    let output = std::path::PathBuf::from(output);
    std::fs::create_dir_all(&output)?;
    for (name, bytes) in [
        ("chained.exe", ne::with_chained_self_loader()),
        ("mixed.exe", ne::with_self_loader()),
        ("standard.exe", ne::with_loader()),
        ("sample.le", linear::with_tables(false)),
        ("sample.lx", linear::with_tables(true)),
        ("sample.nlm", netware::with_loader(0)),
    ] {
        std::fs::write(output.join(name), bytes)?;
    }
    Ok(())
}
