//! The CPU address map (ADR 0015, address-map point 2).

use std::fmt::Write;

use crate::Source;
use crate::cartridge::{BANK, Cartridge, ENTRY, Span};

/// The slot of the bank at 4000h.
pub const SLOT: usize = 0;

/// The parts of the address space without file bytes.
const MEMORY: &str = "R 32768 40959 - - rw\n\
    R 40960 49151 - - rwx\n\
    R 49152 57343 - - rwx\n\
    M 57344 65023 49152\n\
    R 65024 65183 - - rw\n\
    R 65280 65407 - - rw\n\
    R 65408 65534 - - rwx\n\
    R 65535 65535 - - rw\n";

const INTERRUPTS: [(u16, &str); 5] = [
    (0x40, "VBlank"),
    (0x48, "STAT"),
    (0x50, "Timer"),
    (0x58, "Serial"),
    (0x60, "Joypad"),
];

/// The records of the map. Empty for a file without a header, which the editor
/// reports.
pub fn reply(source: &mut dyn Source, selected: Option<u64>) -> String {
    let Ok(cartridge) = Cartridge::read(source) else {
        return String::new();
    };
    let mut out = String::new();
    window(&mut out, 0, None, cartridge.bank(0));
    let slot = cartridge.mapper.switches().then_some(SLOT);
    window(&mut out, BANK, slot, cartridge.window(selected));
    out.push_str(MEMORY);
    if slot.is_some() {
        let count = cartridge.banks();
        let _ = writeln!(out, "S {SLOT} ROM {count}");
        for bank in 0..count {
            if let Some(part) = cartridge.bank(bank) {
                let note = if cartridge.mapper.reaches(bank) {
                    ""
                } else {
                    ", never at 4000h"
                };
                let _ = writeln!(
                    out,
                    "B {SLOT} {bank} {} {} ROM bank {bank}{note}",
                    part.start, part.len
                );
            }
        }
    }
    let _ = writeln!(out, "E {ENTRY} Entry entry");
    for (address, name) in INTERRUPTS {
        let _ = writeln!(out, "E {address} {name}");
    }
    if let Some(rest) = cartridge.rest() {
        let _ = writeln!(
            out,
            "N {} {} No bank of this cartridge type",
            rest.start, rest.len
        );
    }
    out
}

/// A window of 16 KiB. A file can end inside its bank.
fn window(out: &mut String, start: u64, slot: Option<usize>, part: Option<Span>) {
    let last = start + BANK - 1;
    let Some(part) = part else {
        let _ = writeln!(out, "R {start} {last} - - rx");
        return;
    };
    let end = start + part.len;
    let slot = slot.map_or_else(|| "-".into(), |slot| slot.to_string());
    let _ = writeln!(out, "R {start} {} {slot} {} rx", end - 1, part.start);
    if end <= last {
        let _ = writeln!(out, "R {end} {last} - - rx");
    }
}
