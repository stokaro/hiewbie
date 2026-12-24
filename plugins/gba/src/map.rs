//! The address map (ADR 0015, address-map point 2).

use std::fmt::Write;

use crate::Source;
use crate::header::{Header, Load, MAX_MULTIBOOT, MAX_ROM};

/// The slot whose two banks are the load addresses of the file.
pub const SLOT: usize = 0;
/// The entry point for a program that a GameCube sends.
const JOYBUS_ENTRY: u32 = 0xe0;

/// Memory without file bytes below and above the cartridge.
const BIOS: &str = "R 0 16383 - - rx\n";
const WORK_RAM: &str = "R 33554432 33816575 - - rwx\n";
const MEMORY: &str = "R 50331648 50364415 - - rwx\n\
    R 67108864 67109887 - - rw\n\
    R 83886080 83887103 - - rw\n\
    R 100663296 100761599 - - rwx\n\
    R 117440512 117441535 - - rw\n";
const SAVE_RAM: &str = "R 234881024 234946559 - - rw\n";

/// The records of the map. Empty for a file without a header, which the editor
/// reports.
pub fn reply(source: &mut dyn Source, selected: Option<u64>) -> String {
    let Ok(header) = Header::read(source) else {
        return String::new();
    };
    let load = header.load(selected);
    // A slot needs both of its banks, so a file that is too large for the
    // second one has no slot.
    let slot = header.can_multiboot().then_some(SLOT);
    let shown = header.len.min(MAX_ROM);
    let mut out = String::from(BIOS);
    match load {
        Load::Cartridge => {
            out.push_str(WORK_RAM);
            out.push_str(MEMORY);
            window(&mut out, load.base(), MAX_ROM, slot, shown, "rx");
            out.push_str(SAVE_RAM);
            for mirror in [0x0a00_0000_u64, 0x0c00_0000] {
                let _ = writeln!(out, "M {mirror} {} {}", mirror + shown - 1, load.base());
            }
        }
        Load::Multiboot => {
            window(&mut out, load.base(), MAX_MULTIBOOT, slot, shown, "rwx");
            out.push_str(MEMORY);
        }
    }
    if let Some(slot) = slot {
        let _ = writeln!(out, "S {slot} Load address {}", Load::ALL.len());
        // Both banks have the same bytes, and the first one that has a byte is
        // the one that the editor marks in its list.
        let mut banks = Load::ALL;
        if load == Load::Multiboot {
            banks.reverse();
        }
        for bank in banks {
            let _ = writeln!(
                out,
                "B {slot} {} 0 {shown} {} at {:08X}h",
                bank as usize,
                bank.name(),
                bank.base()
            );
        }
    }
    let _ = writeln!(out, "E {} Entry entry", load.base() + header.entry(load));
    if load == Load::Multiboot && header.len > JOYBUS_ENTRY.into() {
        let _ = writeln!(out, "E {} Joybus", load.base() + JOYBUS_ENTRY);
    }
    if header.len > shown {
        let _ = writeln!(
            out,
            "N {shown} {} Behind the 32 MiB of a cartridge",
            header.len - shown
        );
    }
    out
}

/// A window of `size` bytes with the first `shown` bytes of the file.
fn window(out: &mut String, base: u32, size: u64, slot: Option<usize>, shown: u64, access: &str) {
    let base = u64::from(base);
    let slot = slot.map_or_else(|| "-".into(), |slot| slot.to_string());
    let _ = writeln!(out, "R {base} {} {slot} 0 {access}", base + shown - 1);
    if shown < size {
        let _ = writeln!(out, "R {} {} - - {access}", base + shown, base + size - 1);
    }
}
