//! Generate mapped PE32 and PE32+ for the H18 offset picker replay.

#[path = "pe_loader.rs"]
mod loader;

fn main() -> std::io::Result<()> {
    let output = std::env::args_os()
        .nth(1)
        .ok_or_else(|| std::io::Error::other("usage: pe_offset_pointers OUTPUT_DIRECTORY"))?;
    let dir = std::path::PathBuf::from(output);
    std::fs::create_dir_all(&dir)?;
    for (bits, base) in [(32, 0x400000_u64), (64, 0x140000000)] {
        let mut bytes = loader::image(bits, false);
        bytes.resize(0xa03, 0);
        if bits == 64 {
            bytes[0xb0..0xb8].copy_from_slice(&base.to_le_bytes());
        }
        let width = usize::from(bits / 8);
        // Opening OffTbl at A01h uses this alignment and leaves a final partial row.
        let last = 1 + (0xa02 / width - 1) * width;
        for (start, target) in [
            (0x240, base + 0x1080),
            (0x240 + width, base + 0x1090),
            (last, base + 0x1090),
        ] {
            bytes[start..start + width].copy_from_slice(&target.to_le_bytes()[..width]);
        }
        bytes[0x250..0x254].copy_from_slice(&[0x40, 0x01, 0x00, 0x00]);
        bytes[0x280..0x288].copy_from_slice(b"TARGET80");
        bytes[0x290..0x298].copy_from_slice(b"TARGET90");
        std::fs::write(dir.join(format!("pointer-{bits}.exe")), bytes)?;
    }
    Ok(())
}
