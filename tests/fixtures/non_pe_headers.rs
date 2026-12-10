//! The H21 TE, ELF, and Mach-O reference corpus, built from public integer
//! layouts. The generator and the terminal regressions share these bytes.

#[path = "elf_structures.rs"]
#[allow(
    dead_code,
    reason = "The shared fixture module supplies other ELF scenarios"
)]
pub mod elf;
#[path = "macho_images.rs"]
#[allow(
    dead_code,
    reason = "The shared fixture module supplies other Mach-O scenarios"
)]
pub mod macho;
#[path = "te_images.rs"]
#[allow(
    dead_code,
    reason = "The shared fixture module supplies other TE scenarios"
)]
pub mod te;

fn high_vm_macho64() -> Vec<u8> {
    let cpu = 0x0100_0007;
    let mut bytes = macho::unix_thread(cpu, false, false);
    macho::segment_mapping(&mut bytes, cpu, false, 0x1000, 0x300, 0x400, 0x100, 1);
    let pc = macho::header_size(cpu) + macho::segment_size(cpu) + 16 + 128;
    macho::put64(&mut bytes, pc, 0x1208, false);
    bytes
}

/// Every file of the corpus with the name used in the published evidence.
pub fn corpus() -> Vec<(&'static str, Vec<u8>)> {
    let mut truncated = te::te32();
    truncated.truncate(39);
    let mut malformed_extent = te::te32();
    te::put32(&mut malformed_extent, 56, u32::MAX);
    vec![
        ("te-x86", te::te32()),
        ("te-x86-64", te::te64()),
        ("te-arm", te::te(0x01c0)),
        ("te-aarch64", te::te(0xaa64)),
        ("te-unknown-machine", te::te(0xffff)),
        ("te-truncated-header", truncated),
        ("te-malformed-extent", malformed_extent),
        ("elf32-object", elf::elf(32, false, 1)),
        ("elf64-object", elf::elf(64, false, 1)),
        ("elf32-linked", elf::elf(32, false, 2)),
        ("elf64-linked", elf::elf(64, false, 2)),
        ("macho32-main", macho::main_entry(7, false)),
        ("macho64-main", macho::main_entry(0x0100_0007, false)),
        ("macho32-thread", macho::unix_thread(7, false, false)),
        (
            "macho64-thread",
            macho::unix_thread(0x0100_0007, false, false),
        ),
        ("macho64-high-vm", high_vm_macho64()),
        (
            "macho64-relocatable",
            macho::object(0x0100_0007, false, &[[4, 0x0400_0002]]),
        ),
        ("macho-universal", macho::fat_objects(false, true)),
    ]
}
