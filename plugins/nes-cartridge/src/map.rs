//! The CPU address map (ADR 0015, address-map point 2).

use std::fmt::Write;

use crate::Source;
use crate::cartridge::{
    Banks, Cartridge, Domain, HEADER_LEN, Image, MapperProfile, PRG_BANK_LEN, Span,
};

/// A cartridge switches at most one kind of bank, in this slot.
pub const SLOT: usize = 0;

/// Read the bank that the user selected in [`SLOT`] as what it means for
/// this board.
pub fn banks(cartridge: &Cartridge, selected: Option<u64>) -> Banks {
    match cartridge.switchable() {
        Some(Domain::Prg) => Banks {
            prg: selected,
            chr: None,
        },
        Some(Domain::Chr) => Banks {
            prg: None,
            chr: selected,
        },
        None => Banks::default(),
    }
}

/// The records of the map. Empty for a file that has none, which the editor
/// reports.
pub fn reply(source: &mut dyn Source, selected: Option<u64>) -> String {
    let Ok(image) = Image::read(source) else {
        return String::new();
    };
    let cartridge = &image.cartridge;
    let mut out = String::from("R 0 8191 - - rw\nR 8192 24575 - - rw\n");
    if cartridge.prg_ram.is_some() || cartridge.prg_nvram.is_some() {
        out.push_str("R 24576 32767 - - rwx\n");
    }
    if cartridge.profile != MapperProfile::Unqualified {
        windows(&mut out, cartridge, banks(cartridge, selected));
    }
    slot(&mut out, cartridge);
    for (index, vector) in cartridge.vectors(Banks::default()).into_iter().enumerate() {
        if let Some(vector) = vector {
            let name = ["NMI", "RESET entry", "IRQ"][index];
            let _ = writeln!(out, "E {} {name}", vector.address);
        }
    }
    notes(&mut out, cartridge, source.len());
    out
}

/// The two 16 KiB windows of the program ROM.
fn windows(out: &mut String, cartridge: &Cartridge, banks: Banks) {
    let mut window = |start: u16, slot: Option<usize>| {
        let mapping = cartridge.cpu(banks, start);
        let part = mapping
            .bank
            .and_then(|bank| cartridge.prg.part(bank, PRG_BANK_LEN))
            .filter(|part| part.available > 0);
        let start = u64::from(start);
        let Some(part) = part else {
            let _ = writeln!(out, "R {start} {} - - rx", start + PRG_BANK_LEN - 1);
            return;
        };
        let end = start + part.available;
        let slot = slot.map_or_else(|| "-".into(), |slot| slot.to_string());
        let _ = writeln!(out, "R {start} {} {slot} {} rx", end - 1, part.start);
        if part.available < PRG_BANK_LEN {
            let _ = writeln!(out, "R {end} {} - - rx", start + PRG_BANK_LEN - 1);
        }
    };
    let switched = cartridge.switchable() == Some(Domain::Prg);
    window(0x8000, switched.then_some(SLOT));
    if switched || cartridge.bank_count(Domain::Prg) != 1 {
        window(0xC000, None);
        return;
    }
    // A single bank shows twice.
    let available = cartridge.prg.available;
    for (start, end) in [(0, available), (available, PRG_BANK_LEN)] {
        if start < end {
            let _ = writeln!(
                out,
                "M {} {} {}",
                0xC000 + start,
                0xC000 + end - 1,
                0x8000 + start
            );
        }
    }
}

/// The banks to choose from. The pattern tables of CNROM are not in the CPU's
/// address space, so their slot has no range.
fn slot(out: &mut String, cartridge: &Cartridge) {
    let Some(domain) = cartridge.switchable() else {
        return;
    };
    let count = cartridge.selectable(domain);
    if count == 0 {
        return;
    }
    let label = domain.label();
    let _ = writeln!(out, "S {SLOT} {label}-ROM {count}");
    for bank in 0..count {
        if let Some(part) = cartridge.section(domain).part(bank, domain.unit()) {
            let _ = writeln!(
                out,
                "B {SLOT} {bank} {} {} {label} bank {bank}",
                part.start, part.available
            );
        }
    }
}

/// Names for the bytes that the CPU never addresses.
fn notes(out: &mut String, cartridge: &Cartridge, len: u64) {
    let header = Span {
        start: 0,
        declared: HEADER_LEN,
        available: HEADER_LEN.min(len),
    };
    let trailing = if cartridge.miscellaneous_roms.unwrap_or(0) > 0 {
        "Miscellaneous ROM"
    } else {
        "Trailing data"
    };
    for (span, name) in [
        (Some(header), "NES header"),
        (cartridge.trainer, "Trainer"),
        (Some(cartridge.chr), "CHR-ROM"),
        (cartridge.trailing, trailing),
    ] {
        if let Some(range) = span.and_then(Span::range) {
            let _ = writeln!(out, "N {} {} {name}", range.offset, range.len);
        }
    }
}
