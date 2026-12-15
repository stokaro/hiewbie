//! Navigator for the editor's checked NES image records. This guest neither
//! guesses bank state nor implements a second cartridge parser.
#![no_std]

use core::fmt::{self, Write};
use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn image(from: i32, to: *mut u8, len: i32) -> i32;
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
}

const INPUT: usize = 128 * 1024;
const OUTPUT: usize = 256 * 1024;
const ROWS: usize = 1000;
static mut INDEX: [u8; INPUT] = [0; INPUT];
static mut REPORT: [u8; OUTPUT] = [0; OUTPUT];

struct Report<'a> {
    bytes: &'a mut [u8],
    used: usize,
}

impl Write for Report<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        let end = self.used.checked_add(text.len()).ok_or(fmt::Error)?;
        self.bytes
            .get_mut(self.used..end)
            .ok_or(fmt::Error)?
            .copy_from_slice(text.as_bytes());
        self.used = end;
        Ok(())
    }
}

fn decimal(word: &str) -> Option<u64> {
    word.parse().ok()
}

fn label(name: &str) -> (&str, &str) {
    for (prefix, title) in [
        ("nes.prg.bank.", "PRG bank"),
        ("nes.chr.bank.", "CHR bank"),
        ("nes.resource.", "Asset"),
        ("nes.attributes.", "Attributes"),
        ("nes.pointer.", "Pointer"),
        ("nes.vector.", "Vector"),
    ] {
        if let Some(suffix) = name.strip_prefix(prefix) {
            return (title, suffix);
        }
    }
    match name {
        "nes.header" => ("Header", ""),
        "nes.prg" => ("PRG-ROM", ""),
        "nes.chr" => ("CHR-ROM", ""),
        "nes.trainer" => ("Trainer", ""),
        "nes.trailing" => ("Trailing data", ""),
        _ => ("", name),
    }
}

fn source(report: &mut Report<'_>, row: &str) -> fmt::Result {
    let mut fields = row.splitn(5, ' ');
    let mut take = || fields.next().unwrap_or("");
    let (offset, len, raw, changed, id) = (take(), take(), take(), take(), take());
    let (category, name) = label(id);
    let Some(at) = decimal(offset) else {
        return writeln!(report, "V {category} {name:.50}   missing");
    };
    let size = decimal(len).ok_or(fmt::Error)?;
    let selection = id.starts_with("nes.prg.bank.")
        || id.starts_with("nes.chr.bank.")
        || id.starts_with("nes.resource.")
        || id.starts_with("nes.attributes.");
    let command = if selection {
        "block.select-file-range"
    } else {
        "view.set-mode=hex"
    };
    write!(
        report,
        "C {at} {size} {command} {size:>6}  {category} {name:.46}"
    )?;
    if raw != offset {
        if let Some(raw) = decimal(raw) {
            write!(report, "  raw {raw:08X}")?;
        } else {
            write!(report, "  no contiguous source")?;
        }
    }
    if changed == "1" {
        write!(report, "  edited")?;
    }
    writeln!(report)
}

fn destination(report: &mut Report<'_>, row: &str) -> fmt::Result {
    let mut fields = row.splitn(6, ' ');
    let mut take = || fields.next().unwrap_or("");
    let (domain, location, bank, offset, status, id) =
        (take(), take(), take(), take(), take(), take());
    let address = decimal(location).ok_or(fmt::Error)?;
    let (bus, kind) = if domain == "ppu" {
        ("PPU", "CHR")
    } else {
        ("CPU", "PRG")
    };
    if let Some(at) = decimal(offset) {
        write!(report, "C {at} 1 view.set-mode=hex")?;
    } else {
        write!(report, "V")?;
    }
    let (category, name) = label(id);
    writeln!(
        report,
        " {bus} ${address:04X}   {kind} {bank:>3}   {status}  {category} {name:.48}"
    )
}

fn index(report: &mut Report<'_>, text: &str) -> fmt::Result {
    let Some(context) = text.lines().find_map(|line| line.strip_prefix("nes 1 ")) else {
        return writeln!(
            report,
            "M No current NES cartridge records. Inspect the raw bytes in Hex."
        );
    };
    let mut fields = context.splitn(4, ' ');
    let mut take = || fields.next().unwrap_or("");
    let (generation, revision, mapper, board) = (take(), take(), take(), take());
    writeln!(report, "V Mapper {mapper}  {board}")?;
    writeln!(report, "V Document {generation}  /  Context {revision}")?;
    let mut count = 2;
    let mut heading = false;
    for line in text.lines() {
        if count >= ROWS - 1 || line.starts_with("nes-more ") {
            writeln!(
                report,
                "V Index shortened. Use --nes-json for the full snapshot."
            )?;
            break;
        }
        if let Some(row) = line
            .strip_prefix("nes-window ")
            .or_else(|| line.strip_prefix("nes-target "))
        {
            destination(report, row)?;
        } else if let Some(row) = line.strip_prefix("nes-source ") {
            // The native Fields page already covers the 16 header bytes.
            if row
                .splitn(5, ' ')
                .nth(4)
                .is_some_and(|id| id.starts_with("nes.header."))
            {
                continue;
            }
            if !heading {
                writeln!(report, "V  Bytes  Source")?;
                heading = true;
                count += 1;
            }
            source(report, row)?;
        } else {
            continue;
        }
        count += 1;
    }
    Ok(())
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(REPORT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host invokes exports serially in a fresh single-threaded instance.
    // The guest buffers are disjoint and each import receives the bounds of its buffer.
    let mut signature = [0; 4];
    let (data, bytes, valid) = unsafe {
        let data = &mut *addr_of_mut!(INDEX);
        let valid = read(0, signature.as_mut_ptr(), 4) == 4 && signature == *b"NES\x1a";
        let size = if valid {
            image(0, data.as_mut_ptr(), INPUT as i32)
        } else {
            0
        };
        (data.get(..size as usize), &mut *addr_of_mut!(REPORT), valid)
    };
    let mut report = Report { bytes, used: 0 };
    let text = data
        .and_then(|s| core::str::from_utf8(s).ok())
        .unwrap_or_default();
    if !valid {
        let _ = writeln!(report, "M Open an iNES or NES 2.0 cartridge.");
    } else if index(&mut report, text).is_err() {
        report.used = 0;
        let _ = writeln!(
            report,
            "M Cartridge index unavailable. Reopen the header in the editor."
        );
    }
    report.used as i32
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
