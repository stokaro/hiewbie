//! Where Decode shows names in place of addresses, after HIEW 8.63.

use std::borrow::Cow;
use std::fmt::{self, Write as _};

use demangler::{Budget, Demangler, Scheme};
use unicode_segmentation::UnicodeSegmentation;
use unicode_width::UnicodeWidthStr;

use super::printable;
use super::text::{TextKind, TextPart};
use crate::formats::{BinaryFormat, Executable, Machine, VirtualAddress};
use crate::instructions::{AddressOperand, DecodeMode};
use crate::symbols::MAX_SYMBOL_NAME_BYTES;
use crate::{CodeName, CodeNameSource, CodeNames, CodeRow};

/// The cells of a name in an operand. A longer one ends with `→`.
const OPERAND_CELLS: usize = 24;
const LISTING_NAME_CELLS: usize = 64;

struct SymbolText(String);

impl fmt::Write for SymbolText {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        if text.len() > MAX_SYMBOL_NAME_BYTES.saturating_sub(self.0.len()) {
            return Err(fmt::Error);
        }
        self.0.push_str(text);
        Ok(())
    }
}

fn rust_name(name: &str) -> Option<String> {
    if name.len() > MAX_SYMBOL_NAME_BYTES {
        return None;
    }
    // Mach-O adds one leading underscore. Legacy Rust shares the _ZN
    // prefix with Itanium C++; require the compiler's trailing Rust hash.
    let prefix = if name.starts_with("__") {
        &name[1..]
    } else {
        name
    };
    if !prefix.starts_with("_R") {
        let legacy = prefix.strip_prefix("_ZN")?.split('.').next()?;
        let (_, hash) = legacy.strip_suffix('E')?.rsplit_once("17h")?;
        if hash.len() != 16 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return None;
        }
    }
    let name = rustc_demangle::try_demangle(name).ok()?;
    let mut output = SymbolText(String::new());
    write!(output, "{name:#}").ok()?;
    (!output.0.contains("{recursion limit reached}")).then_some(output.0)
}

fn demangled_symbol(text: &str, image: Option<(BinaryFormat, Machine)>) -> Option<String> {
    if text.len() > MAX_SYMBOL_NAME_BYTES {
        return None;
    }
    if let Some(rust) = rust_name(text) {
        return Some(rust);
    }
    let macho = image
        .is_some_and(|(format, _)| matches!(format, BinaryFormat::MachO32 | BinaryFormat::MachO64));
    let windows = image.is_some_and(|(format, _)| {
        matches!(
            format,
            BinaryFormat::Pe32 | BinaryFormat::Pe64 | BinaryFormat::Coff32 | BinaryFormat::Coff64
        )
    });
    let name = if macho {
        text.strip_prefix('_').unwrap_or(text)
    } else {
        text
    };
    let scheme = if name.starts_with("_Z") {
        Scheme::CppItanium
    } else if windows && name.starts_with('?') {
        Scheme::CppMsvc
    } else if name.starts_with("$s") || name.starts_with("$S") || name.starts_with("_T0") {
        Scheme::SwiftStable
    } else if name.starts_with("_D") {
        Scheme::D
    } else if name.starts_with("__") && name.contains("_MOD_") {
        Scheme::Fortran
    } else {
        return c_linkage_name(name, image, macho, windows, text != name).map(str::to_owned);
    };
    let budget = Budget::new()
        .with_input_bytes(MAX_SYMBOL_NAME_BYTES)
        .with_parse_depth(48)
        .with_work(16 * MAX_SYMBOL_NAME_BYTES)
        .with_nodes(MAX_SYMBOL_NAME_BYTES)
        .with_expansion_visits(8 * MAX_SYMBOL_NAME_BYTES)
        .with_expansion_bytes(4 * MAX_SYMBOL_NAME_BYTES);
    let parsed = Demangler::with_budget(budget)
        .demangle_with_scheme(scheme, name)
        .ok()?;
    let mut output = SymbolText(String::new());
    write!(output, "{parsed}").ok()?;
    Some(output.0)
}

fn c_linkage_name(
    name: &str,
    image: Option<(BinaryFormat, Machine)>,
    macho: bool,
    windows: bool,
    platform_prefix: bool,
) -> Option<&str> {
    if macho {
        return (platform_prefix && c_identifier(name)).then_some(name);
    }
    if !windows || !image.is_some_and(|(_, machine)| machine == Machine::X86) {
        return None;
    }
    let (name, fastcall) = match name.strip_prefix('@') {
        Some(name) => (name, true),
        None => (name.strip_prefix('_')?, false),
    };
    if let Some((identifier, size)) = name.split_once('@') {
        if !size.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        let size = size.parse::<u32>().ok()?;
        return (size % 4 == 0 && c_identifier(identifier)).then_some(identifier);
    }
    (!fastcall && c_identifier(name)).then_some(name)
}

fn c_identifier(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|byte| byte.is_ascii_alphabetic() || byte == b'_')
        && bytes.all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

fn symbol_text(
    text: &str,
    readable_names: bool,
    binary: bool,
    image: Option<&Executable>,
) -> String {
    if !readable_names {
        return printable(text);
    }
    let demangled = if binary {
        demangled_symbol(text, image.map(|image| (image.format, image.machine)))
    } else {
        None
    };
    let text = printable(demangled.as_deref().unwrap_or(text));
    match shorten_name(&text, LISTING_NAME_CELLS) {
        Cow::Owned(shortened) => shortened,
        Cow::Borrowed(_) => text,
    }
}

pub(super) fn code_name_text(
    name: &CodeName,
    readable_names: bool,
    image: Option<&Executable>,
) -> String {
    let from_binary =
        name.source.is_symbol() || matches!(name.source, CodeNameSource::Export { .. });
    symbol_text(&name.text, readable_names, from_binary, image)
}

/// The longest start of `text` that fits in `cells` cells.
fn leading(text: &str, cells: usize) -> &str {
    let mut used = 0;
    let end = text
        .graphemes(true)
        .take_while(|grapheme| {
            used += UnicodeWidthStr::width(*grapheme);
            used <= cells
        })
        .map(str::len)
        .sum();
    &text[..end]
}

/// Keep both ends of a name in a bounded number of terminal cells.
pub fn shorten_name(text: &str, cells: usize) -> Cow<'_, str> {
    if UnicodeWidthStr::width(text) <= cells {
        return Cow::Borrowed(text);
    }
    let Some(room) = cells.checked_sub(1) else {
        return Cow::Borrowed("");
    };
    let head = leading(text, room / 3);
    let tail_room = room - UnicodeWidthStr::width(head);
    let mut used = 0;
    let tail_len = text
        .graphemes(true)
        .rev()
        .take_while(|grapheme| {
            used += UnicodeWidthStr::width(*grapheme);
            used <= tail_room
        })
        .map(str::len)
        .sum::<usize>();
    Cow::Owned(format!("{head}…{}", &text[text.len() - tail_len..]))
}

/// `text` in at most `cells` cells, with `→` in the last one when it is cut.
fn cut_name(text: &str, cells: usize) -> String {
    if UnicodeWidthStr::width(text) <= cells {
        text.to_owned()
    } else {
        format!("{}→", leading(text, cells.saturating_sub(1)))
    }
}

/// A name in an operand. The arrow of a cut name is of the kind `rest`, like the
/// text around it.
pub(super) fn operand_name(text: &str, rest: TextKind) -> Vec<TextPart> {
    match text.strip_suffix('→') {
        Some(start) => vec![
            TextPart::new(start.to_owned(), TextKind::Name),
            TextPart::new("→", rest),
        ],
        None => vec![TextPart::new(text.to_owned(), TextKind::Name)],
    }
}

/// The name at the start of a row in at most `cells` cells, and the mark in
/// its last cell: a colon, or `→` in place of the rest of the name.
pub fn row_label(name: &str, cells: usize) -> (&str, char) {
    if UnicodeWidthStr::width(name) < cells {
        (name, ':')
    } else {
        (leading(name, cells.saturating_sub(1)), '→')
    }
}

/// The view that decides which operands take a name.
#[derive(Clone, Copy)]
pub(super) struct NameView<'a> {
    pub image: Option<&'a Executable>,
    /// Alt+F11 has not hidden the names.
    pub symbolic: bool,
    pub editing: bool,
    /// The address column shows file offsets, with or without a base.
    pub file_offsets: bool,
    pub based: bool,
    /// Do not cut a name that is longer than its column.
    pub whole: bool,
    pub readable_names: bool,
}

/// The names in the operands of one row, ready for display.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct RowNames {
    pub branch: Option<String>,
    pub memory: Option<String>,
    pub immediate: Option<String>,
}

impl RowNames {
    pub(super) fn new(row: &CodeRow, names: &CodeNames, view: NameView<'_>) -> Self {
        let instruction = &row.instruction;
        let x86 = row.mode.is_some_and(DecodeMode::is_x86);
        let long_mode = row.mode == Some(DecodeMode::X86_64);
        let shows_offsets = view.editing || view.file_offsets;
        let short_names = view.editing || (view.file_offsets && !view.based);
        let cells = if view.whole {
            usize::MAX
        } else {
            OPERAND_CELLS
        };
        let cut = |name: &CodeName| {
            cut_name(
                &code_name_text(name, view.readable_names, view.image),
                cells,
            )
        };
        // HIEW 8.63 names data operands only for the user. Since 8.66 exported
        // data has a name here too. The address of a function keeps its number.
        let data = |address: VirtualAddress| {
            names
                .at_data(address)
                .filter(|name| !matches!(name.source, CodeNameSource::Export { data: false }))
                .map(cut)
        };
        let branch = instruction.direct_branch.and_then(|target| {
            // The linker replaces the number, so the name is all there is.
            if view.symbolic
                && let Some(name) = &row.external_branch
            {
                return Some(if view.readable_names {
                    symbol_text(name, true, true, view.image)
                } else {
                    name.to_string()
                });
            }
            let name = names.at_address(target.address)?;
            let symbol = name.source.is_symbol();
            let export = symbol || matches!(name.source, CodeNameSource::Export { .. });
            // A near branch shows the whole name of an export or a symbol, and
            // the screen edge cuts it. HIEW reads no Mach-O file for ARM64, and
            // a call there shows the name too.
            let near = if x86 {
                instruction.x86_immediate_bytes == 4
            } else {
                symbol
            };
            if export && !view.editing && near {
                return Some(code_name_text(name, view.readable_names, view.image));
            }
            // The default view keeps the number of a short or ARM branch.
            (!export || short_names).then(|| cut(name))
        });
        // An operand that counts from the instruction shows its file offset
        // in these views, so the address has no name there.
        let relative = !x86 || instruction.x86_rip_relative;
        let memory = match instruction.address_operand {
            Some(
                AddressOperand::Memory(address) | AddressOperand::Indirect { slot: address, .. },
            ) => (!relative || !shows_offsets).then_some(address),
            _ => instruction.x86_address_displacement,
        }
        .and_then(data);
        let literal = match instruction.address_operand {
            Some(AddressOperand::Literal(address)) => Some(address),
            _ => None,
        };
        let immediate = instruction
            .x86_address_immediate
            .or(literal)
            .filter(|_| {
                if x86 {
                    !(view.editing && long_mode)
                } else {
                    !shows_offsets
                }
            })
            // HIEW 8.63 keeps the number of an immediate in a Mach-O file. It
            // can be a plain constant.
            .filter(|&address| {
                names
                    .at_address(address)
                    .is_none_or(|name| !name.source.is_symbol())
            })
            .and_then(data);
        Self {
            branch,
            memory,
            immediate,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_names_keep_both_ends_within_the_cell_budget() {
        let name = format!("package::{}::deallocate", "内部::".repeat(24));
        let shortened = symbol_text(&name, true, false, None);
        assert_eq!(
            UnicodeWidthStr::width(shortened.as_str()),
            LISTING_NAME_CELLS
        );
        assert_eq!(shortened.matches('…').count(), 1);
        assert!(shortened.starts_with("package::"));
        assert!(shortened.ends_with("::deallocate"));
        assert_eq!(symbol_text(&name, false, false, None), name);
        assert_eq!(shorten_name("a界b", 3), "…b");
        assert_eq!(shorten_name("a界b", 1), "…");
        assert_eq!(shorten_name("a界b", 0), "");
    }

    #[test]
    fn compiler_symbols_select_their_abi_without_rewriting_lookalikes() {
        let elf = Some((BinaryFormat::Elf64, Machine::X86_64));
        let macho = Some((BinaryFormat::MachO64, Machine::Aarch64));
        let coff = Some((BinaryFormat::Coff32, Machine::X86));
        let pe64 = Some((BinaryFormat::Pe64, Machine::X86_64));
        for (symbol, image, expected) in [
            ("_ZN4mesh4Grid5solveEi", elf, "mesh::Grid::solve(int)"),
            ("_ZN4mesh4Grid5solveEd", elf, "mesh::Grid::solve(double)"),
            ("__ZN4mesh4GridC1Ev", macho, "mesh::Grid::Grid()"),
            ("__ZN4mesh4GridD1Ev", macho, "mesh::Grid::~Grid()"),
            ("??0Grid@mesh@@QAE@XZ", coff, "mesh::Grid::Grid(void)"),
            ("??1Grid@mesh@@QAE@XZ", coff, "mesh::Grid::~Grid(void)"),
            ("_$s4Mesh4GridV5solveyxxlF", macho, "Mesh.Grid.solve"),
            ("_$s4Mesh4GridVMa", macho, "Mesh.Grid"),
            ("_ZN4mesh4areaIiEET_S1_", elf, "mesh::area<int>(int)"),
            ("??$area@H@mesh@@YAHH@Z", coff, "mesh::area<int>(int)"),
            ("?solve@Grid@mesh@@QAEHH@Z", coff, "mesh::Grid::solve(int)"),
            (
                "?solve@Grid@mesh@@QAEHN@Z",
                coff,
                "mesh::Grid::solve(double)",
            ),
            ("_D4mesh__T5solveTiZFiZi", elf, "mesh.solve!(int)(int)"),
            ("_D4mesh5solveFdZd", elf, "mesh.solve(double)"),
            ("_D4mesh5solveFiZi", elf, "mesh.solve"),
            ("__mesh_MOD_solve", elf, "mesh.solve"),
            ("___mesh_MOD_solve", macho, "mesh.solve"),
            ("_floor_value", macho, "floor_value"),
            ("__floor_value", macho, "_floor_value"),
            ("_floor_value", coff, "floor_value"),
            ("_stdcall_value@8", coff, "stdcall_value"),
            ("@fastcall_value@8", coff, "fastcall_value"),
        ] {
            let readable = demangled_symbol(symbol, image).unwrap_or_else(|| panic!("{symbol}"));
            assert!(readable.contains(expected), "{symbol}: {readable}");
        }
        for (symbol, image) in [
            ("floor_value", elf),
            ("floor_value_", elf),
            ("_stdcall_value@8", pe64),
            ("_stdcall_value@+8", coff),
            ("@fastcall_value", coff),
            ("_stdcall_value@3", coff),
            ("_Zbad", elf),
            ("_Dpartial", elf),
            ("$sBadSwift", elf),
            ("__mesh_MOD_!", elf),
        ] {
            assert_eq!(demangled_symbol(symbol, image), None, "{symbol}");
        }
        assert!(
            demangled_symbol(&format!("_Z{}", "x".repeat(MAX_SYMBOL_NAME_BYTES)), elf).is_none()
        );
    }

    #[test]
    fn rust_names_preserve_invalid_and_user_labels() {
        let rust = "__ZN4demo4name17h0123456789abcdefE.llvm.0123";
        assert_eq!(symbol_text(rust, true, true, None), "demo::name");
        assert_eq!(symbol_text(rust, false, true, None), rust);
        for symbol in ["_Zbad", "__R-invalid", "main"] {
            assert_eq!(symbol_text(symbol, true, true, None), symbol);
        }
        let name = CodeName {
            text: rust.to_owned(),
            source: CodeNameSource::User,
        };
        assert_eq!(code_name_text(&name, true, None), rust);
        let long = format!(
            "__RNvC{}{}",
            MAX_SYMBOL_NAME_BYTES + 1,
            "x".repeat(MAX_SYMBOL_NAME_BYTES + 1)
        );
        assert!(rust_name(&long).is_none());
    }
}
