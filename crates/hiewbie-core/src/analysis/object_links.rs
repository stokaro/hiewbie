//! Branches inside an object file, which a linker has not processed.
//!
//! HIEW 8.63 marks every branch of a relocatable ELF file with `X` and does
//! not follow it. Here a branch leads to its target when the file itself
//! settles it. The bytes alone are not enough: a relocation can change them.
//! So the target of a relocated branch comes from the symbol, and the decoder
//! only tells how far the stored distance goes. The rule is the same for the
//! built-in decoders and those of extensions.
//!
//! The rows of an ELF or COFF object show file offsets, because its sections
//! have no addresses yet. A Mach-O object has addresses of its own.

use std::ops::Range;
use std::sync::Arc;

use super::{Analysis, elf_file_type};
use crate::file_text::file_text;
use crate::formats::{
    BinaryFormat, CoffObject, ElfSection, Endian, Executable, FileRange, Machine, VirtualAddress,
    coff_symbol_section, elf::dynamic::word,
};
use crate::instructions::{BranchTarget, DecodeMode, DecodedInstruction, WordBranch};
use crate::symbols::MAX_SYMBOL_NAME_BYTES;
use crate::{ByteSource, Document, DocumentRevision, Error, FileOffset};

const ET_REL: u64 = 1;
const MH_OBJECT: u64 = 1;
const SHT_SYMTAB: u32 = 2;
const SHT_STRTAB: u32 = 3;
const SHT_RELA: u32 = 4;
const SHT_NOBITS: u32 = 8;
const SHT_REL: u32 = 9;
/// Packed tables: `SHT_CREL`, `SHT_ANDROID_REL` and `SHT_ANDROID_RELA`.
const PACKED_TABLES: [u32; 3] = [0x4000_0014, 0x6000_0001, 0x6000_0002];
const I386: u64 = 3;
const M68K: u64 = 4;
const MIPS: u64 = 8;
const PPC: u64 = 20;
const PPC64: u64 = 21;
const S390: u64 = 22;
const ARM: u64 = 40;
const ALPHA: u64 = 0x9026;
const ALPHA_ASSIGNED: u64 = 41;
const SH: u64 = 42;
const IA_64: u64 = 50;
const SPARC: u64 = 2;
const SPARC32PLUS: u64 = 18;
const SPARCV9: u64 = 43;
const X86_64: u64 = 62;
const AARCH64: u64 = 183;
const RISCV: u64 = 243;
const BPF: u64 = 247;
const LOONGARCH: u64 = 258;
const PPC_PLTREL24: u32 = 18;
const ALPHA_BRSGP: u32 = 28;
const R_68K_8: u32 = 3;
const SHF_EXECINSTR: u64 = 4;
const SHF_COMPRESSED: u64 = 0x800;
const STT_FUNC: u8 = 2;
const STT_GNU_IFUNC: u8 = 10;
/// The most relocation entries read for one section, over all its tables.
const MAX_ENTRIES: u64 = 1 << 18;
/// The most sections and relocations that stay in memory for the next row.
const KEPT_SECTIONS: usize = 1024;
const KEPT_RELOCATIONS: usize = 4 << 18;
/// A multiple of every entry size: 8, 10, 12, 16 and 24 bytes.
const CHUNK: usize = 240 * 200;
/// `CPU_TYPE_MC680x0` of a Mach-O file.
const MACHO_M68K: u32 = 6;
/// `IMAGE_SCN_CNT_CODE` and `IMAGE_SCN_MEM_EXECUTE`.
const COFF_CODE: u32 = 0x2000_0020;
/// `IMAGE_SCN_MEM_EXECUTE`, `IMAGE_SCN_MEM_READ` and `IMAGE_SCN_MEM_WRITE`. No
/// section of a DJGPP object has them.
const COFF_ACCESS: u32 = 0xe000_0000;
/// `S_ATTR_PURE_INSTRUCTIONS` and `S_ATTR_SOME_INSTRUCTIONS`.
const MACHO_CODE: u32 = 0x8000_0400;
const COFF_EXTERNAL: u8 = 2;
const COFF_WEAK_EXTERNAL: u8 = 105;

/// Where a branch of an object file leads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum ObjectLink {
    Target(BranchTarget),
    /// Another file has the symbol with this name.
    External(String),
    Unknown,
}

/// What [`crate::Editor::link_instruction`] did to a branch.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum BranchLink {
    /// The bytes alone give the target, or there is none.
    Stored,
    /// The instruction now has the target inside the object file.
    Linked,
    /// Another file has the symbol with this name.
    External(String),
    /// The object file does not tell where the branch leads. Code marks such
    /// a row with `X`.
    Unknown,
}

/// The relocation that changes the bytes of an instruction.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum FieldRelocation {
    None,
    /// The file offset of the changed bytes.
    Site(u64),
    /// There are several, or the tables were not read in full.
    Unclear,
}

/// How a relocation gives the target of a branch.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Encoding {
    /// The field holds a distance from the instruction.
    Distance,
    /// The field holds the low bits of an address, as in a MIPS `jal`.
    Region,
    /// The field already leads to the target when the symbol is the section of
    /// the instruction.
    Finished,
    /// The field holds a distance between addresses of the object, as if all
    /// sections started at their own addresses. It includes the value of a
    /// symbol that the object defines. DJGPP writes such fields.
    Placed,
    /// Not the relocation of a branch, or one that is not known here.
    Unknown,
}

/// One entry of a relocation table.
#[derive(Clone, Copy, Debug)]
struct Relocation {
    /// The file offset of the bytes that it changes.
    site: u64,
    encoding: Encoding,
    symbol: Option<u32>,
    /// `None` when the instruction holds it.
    addend: Option<i64>,
    kind: u32,
}

/// The symbol of a relocation.
enum Symbol {
    Defined {
        /// An address in Mach-O and a file offset in the other formats.
        address: u64,
        /// The part of the file that the target must be in.
        section: Option<Range<u64>>,
        /// Whether ARM code starts there in Thumb state, if the file says so.
        thumb: Option<bool>,
    },
    External(String),
    Unknown,
}

/// A section of code and the relocations of its instructions.
#[derive(Debug)]
pub(crate) struct ObjectSection {
    revision: DocumentRevision,
    file: Range<u64>,
    /// Whether the file says that the section has instructions.
    code: bool,
    /// Sorted by site. `None` when the tables were not read in full.
    relocations: Option<Vec<Relocation>>,
    /// The section with the symbols of an ELF file.
    symbols: usize,
    /// The file offset of address zero in a COFF section. It is the start,
    /// unless the object gives the section an address.
    zero: u64,
}

/// The sections that the last rows were in, the newest one at the end. A page
/// can show many small ones, and each has a table to read.
#[derive(Debug, Default)]
pub(crate) struct ObjectSections(Vec<Arc<ObjectSection>>);

impl ObjectSections {
    fn at<S: ByteSource>(
        &self,
        document: &Document<S>,
        offset: u64,
    ) -> Option<&Arc<ObjectSection>> {
        let mut newest = self.0.iter().rev();
        newest
            .find(|section| section.file.contains(&offset))
            .filter(|section| section.revision.matches(document))
    }

    fn keep<S: ByteSource>(&mut self, document: &Document<S>, section: Arc<ObjectSection>) {
        self.0.retain(|known| known.revision.matches(document));
        self.0.push(section);
        let mut relocations = 0;
        let kept = self.0.iter().rev().take(KEPT_SECTIONS).take_while(|known| {
            relocations += known.relocations.as_ref().map_or(0, Vec::len);
            relocations <= KEPT_RELOCATIONS
        });
        let kept = kept.count();
        self.0.drain(..self.0.len() - kept);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ObjectFormat {
    Elf,
    Coff,
    MachO,
}

fn object_format(image: &Executable) -> Option<ObjectFormat> {
    if image.coff_object().is_some() {
        Some(ObjectFormat::Coff)
    } else if image.regions.is_empty() && elf_file_type(image) == Some(ET_REL) {
        Some(ObjectFormat::Elf)
    } else {
        let macho = matches!(image.format, BinaryFormat::MachO32 | BinaryFormat::MachO64)
            && header_field(image, "MachO.FileType") == Some(MH_OBJECT);
        macho.then_some(ObjectFormat::MachO)
    }
}

fn header_field(image: &Executable, name: &str) -> Option<u64> {
    let field = image.fields.iter().find(|field| field.name == name)?;
    Some(field.value)
}

fn elf_section(image: &Executable, index: usize) -> Option<&ElfSection> {
    let sections = image.elf_sections();
    sections
        .get(index)
        .filter(|section| section.index == index)
        .or_else(|| sections.iter().find(|section| section.index == index))
}

/// The bytes of a section in the file.
fn elf_bytes(image: &Executable, section: &ElfSection) -> Option<Range<u64>> {
    if matches!(section.kind, 0 | SHT_NOBITS) || section.flags & SHF_COMPRESSED != 0 {
        return None;
    }
    let start = image.slice.offset.get().checked_add(section.offset)?;
    Some(start..start.checked_add(section.size)?)
}

/// Whether the file has more sections than the list of them.
fn cuts_elf_sections(image: &Executable) -> bool {
    let facts = image.elf_section_facts.as_ref();
    facts.is_some_and(|facts| facts.cut)
}

impl Analysis {
    /// Whether the rows of the file are an object at file offsets.
    pub(crate) fn shows_object_file(&self) -> bool {
        matches!(
            self.object_format(),
            Some(ObjectFormat::Elf | ObjectFormat::Coff)
        )
    }

    /// Whether relocations can change the branches of the file.
    pub(crate) fn has_object_links(&self) -> bool {
        self.object_format().is_some()
    }

    fn object_format(&self) -> Option<ObjectFormat> {
        if self.active_map().is_some() {
            return None;
        }
        object_format(self.executable.as_ref()?)
    }

    /// Where the branch in the bytes at `instruction` of an object file leads.
    /// `address` is the one of the instruction, and `encoded` is the target
    /// that the bytes alone give. `None` for a file of another kind. The section
    /// stays in memory for the next rows.
    pub(crate) fn object_link<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        (instruction, address): (Range<u64>, VirtualAddress),
        encoded: BranchTarget,
    ) -> Result<Option<ObjectLink>, Error> {
        let section = match self.object_sections.at(document, instruction.start) {
            Some(section) => Some(Arc::clone(section)),
            None => {
                let section = self.object_section(document, instruction.start, None)?;
                if let Some(section) = &section {
                    self.object_sections.keep(document, Arc::clone(section));
                }
                section
            }
        };
        let source = (instruction, address);
        self.link_in_section(document, section.as_deref(), source, encoded)
    }

    /// The section around `offset`: `known`, when it still is that section.
    pub(crate) fn object_section<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        offset: u64,
        known: Option<Arc<ObjectSection>>,
    ) -> Result<Option<Arc<ObjectSection>>, Error> {
        if !self.has_object_links() {
            return Ok(None);
        }
        if let Some(section) = known
            && section.file.contains(&offset)
            && section.revision.matches(document)
        {
            return Ok(Some(section));
        }
        let Some(image) = &self.executable else {
            return Ok(None);
        };
        let section = match object_format(image) {
            Some(ObjectFormat::Elf) => read_elf_section(document, image, offset)?,
            Some(ObjectFormat::Coff) => read_coff_section(document, image, offset)?,
            Some(ObjectFormat::MachO) => read_macho_section(document, image, offset)?,
            None => None,
        };
        Ok(section.map(Arc::new))
    }

    fn link_in_section<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        section: Option<&ObjectSection>,
        (instruction, address): (Range<u64>, VirtualAddress),
        encoded: BranchTarget,
    ) -> Result<Option<ObjectLink>, Error> {
        if !self.has_object_links() {
            return Ok(None);
        }
        let (Some(section), Some(image)) = (section, &self.executable) else {
            return Ok(Some(ObjectLink::Unknown));
        };
        let link = section.link(document, image, (instruction, address), encoded)?;
        // A row can lead only to bytes of the file.
        let missing = match &link {
            ObjectLink::Target(target) if self.shows_object_file() => {
                target.address.get() >= document.len()
            }
            ObjectLink::Target(target) => {
                self.operand_offset(target.address, document.len()).is_err()
            }
            ObjectLink::External(_) | ObjectLink::Unknown => false,
        };
        Ok(Some(if missing { ObjectLink::Unknown } else { link }))
    }

    /// Give a row at `offset` the target that its branch has in an object file.
    /// `None` when it has no branch, or for a file of another kind.
    pub(crate) fn link_row<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        instruction: &mut DecodedInstruction,
        (offset, address): (FileOffset, VirtualAddress),
    ) -> Result<Option<ObjectLink>, Error> {
        let Some(encoded) = self.object_branch(instruction) else {
            return Ok(None);
        };
        let end = offset.get().saturating_add(instruction.length as u64);
        let source = (offset.get()..end, address);
        let link = self.object_link(document, source, encoded)?;
        if let Some(ObjectLink::Target(target)) = link {
            retarget(instruction, target);
        }
        Ok(link)
    }

    /// The branch target that the bytes of a row give, with all its digits in
    /// 16-bit code.
    pub(crate) fn object_branch(
        &self,
        instruction: &mut DecodedInstruction,
    ) -> Option<BranchTarget> {
        let encoded = instruction.direct_branch?;
        if let Some(form) = instruction.x86_word_branch {
            let start = instruction.address.get();
            let end = start.wrapping_add(instruction.length as u64);
            let address = self.word_target(encoded.address, start..end, form);
            retarget(instruction, BranchTarget { address, ..encoded });
        }
        instruction.direct_branch
    }

    /// The target of a branch in 16-bit code at `source` that gives only the low
    /// 16 bits of its target. The branch wraps inside a segment of 64 KiB. The
    /// segments of a flat file are not known, and HIEW 8.63 keeps a 16-bit
    /// displacement inside the 64 KiB that the instruction is in. It counts one
    /// of 8 bits from the next instruction. The rows of an ELF or COFF object
    /// have file offsets, so there each one is a distance.
    pub(crate) fn word_target(
        &self,
        target: VirtualAddress,
        source: Range<u64>,
        form: WordBranch,
    ) -> VirtualAddress {
        if self.shows_object_file() || (form == WordBranch::Short && self.has_flat_words()) {
            let end = source.end;
            let distance = (target.get() as u16).wrapping_sub(end as u16) as i16;
            return VirtualAddress::new(end.wrapping_add_signed(distance.into()));
        }
        if self.has_flat_words() {
            return VirtualAddress::new(source.start & !0xffff | target.get() & 0xffff);
        }
        target
    }

    /// Whether 16-bit code has addresses of the whole file and no segments.
    pub(crate) fn has_flat_words(&self) -> bool {
        !self.interpretation.dos_com
            && (self.interpretation.raw
                || self.executable.as_ref().is_none_or(|image| {
                    image.dos.is_none()
                        && image.ne.is_none()
                        && image.netware.is_none()
                        && !matches!(
                            image.format,
                            BinaryFormat::Com | BinaryFormat::Le | BinaryFormat::Lx
                        )
                }))
    }

    /// The target of a branch during a scan, which keeps the section itself.
    /// `None` when the file does not have it.
    pub(crate) fn linked_target<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        section: Option<&ObjectSection>,
        source: (Range<u64>, VirtualAddress),
        encoded: BranchTarget,
    ) -> Result<Option<BranchTarget>, Error> {
        let link = self.link_in_section(document, section, source, encoded)?;
        Ok(match link {
            None => Some(encoded),
            Some(ObjectLink::Target(target)) => Some(target),
            Some(ObjectLink::External(_) | ObjectLink::Unknown) => None,
        })
    }

    /// The bytes of the code sections in an ELF or COFF object.
    pub(crate) fn object_code(&self) -> impl Iterator<Item = Range<u64>> {
        let image = self
            .executable
            .as_ref()
            .filter(|_| self.shows_object_file());
        let elf = image.into_iter().flat_map(|image| {
            image
                .elf_sections()
                .iter()
                .filter(|section| section.flags & SHF_EXECINSTR != 0)
                .filter_map(|section| elf_bytes(image, section))
        });
        let coff = image.into_iter().flat_map(|image| {
            image
                .pe_sections()
                .iter()
                .enumerate()
                .filter(|(_, section)| section.characteristics & COFF_CODE != 0)
                .filter_map(|(index, _)| coff_bytes(image, index))
        });
        elf.chain(coff)
    }

    /// The address that the assembler has for the bytes at `offset`, if any.
    /// The sections of an ELF or COFF object have only file offsets.
    pub(crate) fn assembly_address(
        &self,
        offset: FileOffset,
    ) -> Result<Option<VirtualAddress>, Error> {
        let (address, mapped) = self.address_at(offset)?;
        Ok((mapped || self.shows_object_file()).then_some(address))
    }

    /// The address from which the alignment of the code at `address` counts.
    pub(crate) fn code_origin(&self, address: VirtualAddress) -> u64 {
        self.object_code()
            .find(|file| file.contains(&address.get()))
            .map_or(0, |file| file.start)
    }

    /// Whether the section table of an ELF or COFF object is longer than the
    /// part that was read, so that code can be missing from a search.
    pub(crate) fn omits_object_code(&self) -> bool {
        let Some(image) = self.executable.as_ref() else {
            return false;
        };
        match self.object_format() {
            Some(ObjectFormat::Elf) => cuts_elf_sections(image),
            Some(ObjectFormat::Coff) => header_field(image, "COFF.NumberOfSections")
                .is_some_and(|count| count > image.pe_sections().len() as u64),
            Some(ObjectFormat::MachO) | None => false,
        }
    }

    /// Whether the bytes at `offset` belong to a section of code in an ELF or
    /// COFF object, and where that ends.
    pub(crate) fn object_code_run(&self, offset: u64, end: u64) -> (bool, u64) {
        let mut next = end;
        for file in self.object_code() {
            if file.contains(&offset) {
                return (true, file.end.min(end));
            }
            if file.start > offset && !file.is_empty() {
                next = next.min(file.start);
            }
        }
        (false, next)
    }
}

impl ObjectSection {
    /// Whether branches of this section can have relocations that were not
    /// read.
    pub(crate) fn hides_relocations(&self) -> bool {
        self.code && self.relocations.is_none()
    }

    /// The relocation that changes the bytes in `span`.
    pub(crate) fn relocation_in(&self, span: Range<u64>) -> FieldRelocation {
        let Some(relocations) = &self.relocations else {
            return FieldRelocation::Unclear;
        };
        let first = relocations.partition_point(|entry| entry.site < span.start);
        let mut inside = relocations[first..]
            .iter()
            .take_while(|entry| entry.site < span.end);
        match (inside.next(), inside.next()) {
            (None, _) => FieldRelocation::None,
            (Some(relocation), None) => FieldRelocation::Site(relocation.site),
            _ => FieldRelocation::Unclear,
        }
    }

    fn link<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        image: &Executable,
        (instruction, address): (Range<u64>, VirtualAddress),
        encoded: BranchTarget,
    ) -> Result<ObjectLink, Error> {
        let Some(relocations) = &self.relocations else {
            return Ok(ObjectLink::Unknown);
        };
        let first = relocations.partition_point(|entry| entry.site < instruction.start);
        let mut inside = relocations[first..]
            .iter()
            .take_while(|entry| entry.site < instruction.end);
        let Some(relocation) = inside.next() else {
            // The bytes of a Mach-O branch hold an address of the file, which
            // the caller checks as in an executable.
            let known = object_format(image) == Some(ObjectFormat::MachO)
                || self.file.contains(&encoded.address.get());
            return Ok(if known {
                ObjectLink::Target(encoded)
            } else {
                ObjectLink::Unknown
            });
        };
        if relocation.encoding == Encoding::Unknown || inside.next().is_some() {
            return Ok(ObjectLink::Unknown);
        }
        let Some(index) = relocation.symbol else {
            return Ok(ObjectLink::Target(encoded));
        };
        let (symbol, distance) = if let Some(object) = image.coff_object() {
            let distance = coff_distance(image.machine, relocation, self, encoded);
            let placed = relocation.encoding == Encoding::Placed;
            let symbol = coff_symbol(document, image, object, index, placed)?;
            (symbol, distance)
        } else if object_format(image) == Some(ObjectFormat::Elf) {
            let table = elf_section(image, self.symbols).filter(|table| table.kind == SHT_SYMTAB);
            let machine = header_field(image, "ELF.Machine").unwrap_or_default();
            let start = self.file.start;
            let distance = elf_distance(machine, relocation, start, &instruction, encoded);
            let (Some(table), Some(distance)) = (table, distance) else {
                return Ok(ObjectLink::Unknown);
            };
            let symbols = ElfSymbols {
                image,
                machine,
                table,
            };
            let symbol = symbols.read(document, index, relocation.kind)?;
            if relocation.encoding == Encoding::Finished {
                let start = self.file.start;
                let own = matches!(symbol, Symbol::Defined { address, .. } if address == start);
                return Ok(if own && self.file.contains(&encoded.address.get()) {
                    ObjectLink::Target(encoded)
                } else {
                    ObjectLink::Unknown
                });
            }
            (symbol, distance)
        } else {
            let distance = macho_distance(image, relocation, &instruction, encoded, address.get());
            (macho_symbol(document, image, index)?, distance)
        };
        let distance = if image.bitness == 32 {
            i64::from(distance as i32)
        } else {
            distance
        };
        Ok(match symbol {
            Symbol::External(name) => ObjectLink::External(match distance {
                0 => name,
                distance if distance < 0 => format!("{name}-{:X}", distance.unsigned_abs()),
                distance => format!("{name}+{distance:X}"),
            }),
            Symbol::Defined {
                address,
                section,
                thumb,
            } => {
                let address = address.wrapping_add_signed(distance);
                if section.is_some_and(|section| !section.contains(&address)) {
                    return Ok(ObjectLink::Unknown);
                }
                let mode = match (encoded.mode, thumb) {
                    (DecodeMode::Arm | DecodeMode::Thumb, Some(true)) => DecodeMode::Thumb,
                    (DecodeMode::Arm | DecodeMode::Thumb, Some(false)) => DecodeMode::Arm,
                    (mode, _) => mode,
                };
                ObjectLink::Target(BranchTarget {
                    address: VirtualAddress::new(address),
                    mode,
                })
            }
            Symbol::Unknown => ObjectLink::Unknown,
        })
    }
}

/// What a relocation of an ELF object does to a branch, or `None` when it is
/// only a note for the linker. The numbers come from the psABI of each machine.
fn elf_encoding(machine: u64, wide: bool, kind: u32) -> Option<Encoding> {
    use Encoding::{Distance, Region, Unknown};

    Some(match (machine, kind) {
        // R_AARCH64_NONE had the number 256 first.
        (_, 0) | (AARCH64, 256) => return None,
        (I386, 2 | 4 | 21 | 23) | (X86_64, 2 | 4 | 13 | 15) => Distance,
        // R_68K_32 to R_68K_8 of an absolute jump or call, R_68K_PC32 to
        // R_68K_PC8 and R_68K_PLT32 to R_68K_PLT8.
        (M68K, 1..=6 | 13..=15) => Distance,
        // R_ARM_V4BX
        (ARM, 40) => return None,
        (ARM, 1 | 10 | 27..=30 | 51 | 52 | 102 | 103) => Distance,
        (AARCH64, 279 | 280 | 282 | 283) if wide => Distance,
        (AARCH64, 18..=21) if !wide => Distance,
        // R_RISCV_ALIGN and R_RISCV_RELAX
        (RISCV, 43 | 51) => return None,
        (RISCV, 16 | 17 | 44 | 45) => Distance,
        (MIPS, 4) => Region,
        // R_MIPS_JALR
        (MIPS, 37) => return None,
        (MIPS, 10 | 60 | 61) => Distance,
        (PPC, 10..=13 | PPC_PLTREL24 | 23) | (PPC64, 10..=13) => Distance,
        (SPARC | SPARC32PLUS | SPARCV9, 7 | 8 | 18 | 40 | 41 | 88) => Distance,
        (S390, 17..=20 | 62..=65) => Distance,
        // R_LARCH_RELAX and R_LARCH_ALIGN
        (LOONGARCH, 100 | 102) => return None,
        (LOONGARCH, 64..=66) => Distance,
        (BPF, 10) => Distance,
        (ALPHA | ALPHA_ASSIGNED, 7 | ALPHA_BRSGP) => Distance,
        // The assembler fills in R_SH_DIR8WPN, which only helps the linker to
        // shorten code. So do R_SH_USES to R_SH_LABEL.
        (SH, 3) => Encoding::Finished,
        (SH, 4) => Distance,
        (SH, 27..=32) => return None,
        (IA_64, 0x48..=0x4b) => Distance,
        _ => Unknown,
    })
}

/// How far from its symbol a relocated branch leads.
///
/// The linker stores `S + A - P`, and the instruction adds that to a base of
/// its own. When the table has no `A`, the bytes hold it, so the target that
/// they give now is that base plus `A`.
fn elf_distance(
    machine: u64,
    relocation: &Relocation,
    start: u64,
    instruction: &Range<u64>,
    encoded: BranchTarget,
) -> Option<i64> {
    let site = relocation.site;
    let target = encoded.address.get();
    Some(match (relocation.addend, relocation.encoding) {
        // The field has 26 bits of a signed number of four-byte words.
        (None, Encoding::Region) => (target << 36) as i64 >> 36,
        (None, _) => {
            // A `blx` to ARM code counts from a word of the section.
            let place = match encoded.mode {
                DecodeMode::Arm => site - (site.wrapping_sub(start) & 3),
                _ => site,
            };
            target.wrapping_sub(place) as i64
        }
        (Some(addend), Encoding::Region) => addend,
        // The addend of R_PPC_PLTREL24 belongs to the PLT stub.
        (Some(_), _) if machine == PPC && relocation.kind == PPC_PLTREL24 => 0,
        (Some(addend), _) => {
            let base = match machine {
                I386 | X86_64 => instruction.end - site,
                // An absolute address needs none. The others count from the
                // word behind the opcode, or from the displacement of `fdbcc`,
                // which the bytes of a zero displacement show.
                M68K if relocation.kind <= R_68K_8 || target == site => 0,
                M68K => (instruction.start + 2).wrapping_sub(site),
                MIPS => 4,
                S390 => instruction.start.wrapping_sub(site),
                SH => 4,
                // Only the tables without addends are in use.
                ARM => return None,
                _ => 0,
            };
            addend.wrapping_add_unsigned(base)
        }
    })
}

/// The symbols that a section of an ELF object uses.
struct ElfSymbols<'a> {
    image: &'a Executable,
    machine: u64,
    table: &'a ElfSection,
}

impl ElfSymbols<'_> {
    /// The symbol `index`, as a relocation of the type `relocation` sees it.
    fn read<S: ByteSource>(
        &self,
        document: &mut Document<S>,
        index: u32,
        relocation: u32,
    ) -> Result<Symbol, Error> {
        let image = self.image;
        let wide = image.bitness == 64;
        let size = if wide { 24 } else { 16 };
        let mut entry = [0; 24];
        let entry = &mut entry[..size];
        if !read_entry(document, elf_bytes(image, self.table), index, entry)? {
            return Ok(Symbol::Unknown);
        }
        let field = |at: usize, width: usize| word(entry, at, width, image.endian);
        let half = |at: usize| match image.endian {
            Endian::Little => u16::from_le_bytes([entry[at], entry[at + 1]]),
            Endian::Big => u16::from_be_bytes([entry[at], entry[at + 1]]),
        };
        let (info, other, section, value) = if wide {
            (entry[4], entry[5], half(6), field(8, 8))
        } else {
            (entry[12], entry[13], half(14), field(4, 4))
        };
        let kind = info & 0xf;
        if section == 0 {
            let strings = elf_section(image, self.table.link as usize)
                .filter(|strings| strings.kind == SHT_STRTAB)
                .and_then(|strings| elf_bytes(image, strings));
            return external(document, strings, field(0, 4));
        }
        // The numbers from FF00h up have meanings of their own.
        let Some(section) = Some(section)
            .filter(|&section| section < 0xff00 && kind != STT_GNU_IFUNC)
            .and_then(|section| elf_section(image, section.into()))
            // The symbol of a function is its descriptor, not its code.
            .filter(|section| self.machine != PPC64 || section.name != ".opd")
        else {
            return Ok(Symbol::Unknown);
        };
        let Some(file) = elf_bytes(image, section) else {
            return Ok(Symbol::Unknown);
        };
        let (value, thumb) = match self.machine {
            ARM if kind == STT_FUNC => (value & !1, Some(value & 1 != 0)),
            // A MIPS16 or microMIPS function. STO_MIPS16 and STO_MICROMIPS
            // mark it, and its address can be even.
            MIPS if value & 1 != 0 || other & 0xf0 == 0xf0 || other & 0xc0 == 0x80 => {
                return Ok(Symbol::Unknown);
            }
            // Such a call skips the two instructions that set the GP. The low
            // bits are the visibility of the symbol.
            ALPHA | ALPHA_ASSIGNED if relocation == ALPHA_BRSGP && other & 0xfc == 0x88 => {
                (value.wrapping_add(8), None)
            }
            // A call inside the module skips the code that sets the TOC.
            PPC64 => match other >> 5 {
                0 | 1 => (value, None),
                7 => return Ok(Symbol::Unknown),
                shift => (value.wrapping_add(1 << shift), None),
            },
            _ => (value, None),
        };
        Ok(Symbol::Defined {
            address: file.start.wrapping_add(value),
            section: Some(file),
            thumb,
        })
    }
}

/// The bytes of a section of a COFF object.
fn coff_bytes(image: &Executable, index: usize) -> Option<Range<u64>> {
    let bytes = image.coff_section_bytes(index)?;
    Some(bytes.offset.get()..bytes.end().ok()?.get())
}

/// What a relocation of a COFF object does to a branch, or `None` when the
/// linker ignores it. The numbers come from the PE/COFF specification.
fn coff_encoding(machine: Machine, characteristics: u32, kind: u32) -> Option<Encoding> {
    let branch = match machine {
        _ if kind == 0 => return None,
        Machine::X86 if kind == 0x14 && characteristics & COFF_ACCESS == 0 => {
            return Some(Encoding::Placed);
        }
        // IMAGE_REL_I386_REL32
        Machine::X86 => kind == 0x14,
        // IMAGE_REL_AMD64_REL32 to IMAGE_REL_AMD64_REL32_5
        Machine::X86_64 => (4..=9).contains(&kind),
        // BRANCH24, BRANCH11, BLX24, BLX11, BRANCH20T, BRANCH24T and BLX23T
        Machine::Arm | Machine::Thumb => {
            matches!(kind, 3 | 4 | 8 | 9 | 0x12 | 0x14 | 0x15)
        }
        // IMAGE_REL_ARM64_BRANCH26, BRANCH19 and BRANCH14
        Machine::Aarch64 => matches!(kind, 3 | 0xf | 0x10),
        Machine::Other(_) => false,
    };
    Some(if branch {
        Encoding::Distance
    } else {
        Encoding::Unknown
    })
}

/// How far from its symbol a relocated COFF branch leads. The table has no
/// addend. The linker counts from the end of the field, or from the value that
/// the program counter has in the instruction.
fn coff_distance(
    machine: Machine,
    relocation: &Relocation,
    section: &ObjectSection,
    encoded: BranchTarget,
) -> i64 {
    if relocation.encoding == Encoding::Placed {
        return encoded.address.get().wrapping_sub(section.zero) as i64;
    }
    let site = relocation.site;
    let base = match (machine, relocation.kind) {
        (Machine::X86, _) => 4,
        (Machine::X86_64, kind) => u64::from(kind),
        // BRANCH24 and BLX24 are in ARM code, also when the target is Thumb.
        (Machine::Arm | Machine::Thumb, 3 | 8) => 8,
        // A Thumb `blx` to ARM code counts from a word of the section.
        (Machine::Arm | Machine::Thumb, 9 | 0x15) if encoded.mode == DecodeMode::Arm => {
            4_u64.wrapping_sub(site.wrapping_sub(section.file.start) & 3)
        }
        (Machine::Arm | Machine::Thumb, _) => 4,
        _ => 0,
    };
    let place = site.wrapping_add(base);
    encoded.address.get().wrapping_sub(place) as i64
}

fn coff_symbol<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    object: &CoffObject,
    index: u32,
    placed: bool,
) -> Result<Symbol, Error> {
    let range = |file: FileRange| Some(file.offset.get()..file.end().ok()?.get());
    let mut entry = [0; 20];
    let entry = &mut entry[..object.symbol_size as usize];
    if !read_entry(document, object.symbols.and_then(range), index, entry)? {
        return Ok(Symbol::Unknown);
    }
    let long = |at: usize| word(entry, at, 4, Endian::Little) as u32;
    let section = coff_symbol_section(entry);
    let class = entry[if entry.len() == 20 { 18 } else { 16 }];
    let value = u64::from(long(8));
    if section == 0 {
        // A value makes it a common block.
        return if value != 0 || !matches!(class, COFF_EXTERNAL | COFF_WEAK_EXTERNAL) {
            Ok(Symbol::Unknown)
        } else if long(0) == 0 {
            external(document, object.strings.and_then(range), long(4).into())
        } else {
            let end = entry[..8].iter().position(|&byte| byte == 0);
            Ok(Symbol::External(file_text(&entry[..end.unwrap_or(8)])))
        };
    }
    let section = usize::try_from(section).ok().and_then(|number| {
        let index = number.checked_sub(1)?;
        let file = coff_bytes(image, index)?;
        let address = if placed {
            // The field includes the value.
            coff_zero(image, index, &file)
        } else {
            file.start.wrapping_add(value)
        };
        Some((address, file))
    });
    Ok(match section {
        Some((address, file)) => Symbol::Defined {
            address,
            section: Some(file),
            thumb: None,
        },
        None => Symbol::Unknown,
    })
}

/// The file offset of address zero in a section. An object can give a section
/// an address, and the relocations include it.
fn coff_zero(image: &Executable, index: usize, file: &Range<u64>) -> u64 {
    file.start
        .wrapping_sub(image.pe_sections()[index].rva.get())
}

fn read_coff_section<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    offset: u64,
) -> Result<Option<ObjectSection>, Error> {
    let sections = 0..image.pe_sections().len();
    let Some((index, file)) = sections
        .filter_map(|index| Some((index, coff_bytes(image, index)?)))
        .find(|(_, file)| file.contains(&offset))
    else {
        return Ok(None);
    };
    let characteristics = image.pe_sections()[index].characteristics;
    let zero = coff_zero(image, index, &file);
    let mut found = ObjectSection {
        revision: document.revision()?,
        file,
        code: characteristics & COFF_CODE != 0,
        relocations: None,
        symbols: 0,
        zero,
    };
    let table = image
        .coff_object()
        .and_then(|object| object.relocations.get(index).copied().flatten())
        .and_then(|table| Some(table.offset.get()..table.end().ok()?.get()));
    let mut relocations = Vec::new();
    let whole = read_table(document, table, 10, &mut { MAX_ENTRIES }, |entry| {
        let long = |at: usize| word(entry, at, 4, Endian::Little);
        let kind = u16::from_le_bytes([entry[8], entry[9]]).into();
        if let Some(encoding) = coff_encoding(image.machine, characteristics, kind) {
            relocations.push(Relocation {
                site: zero.wrapping_add(long(0)),
                encoding,
                symbol: Some(long(4) as u32),
                addend: None,
                kind,
            });
        }
    })?;
    if whole {
        relocations.sort_by_key(|entry| entry.site);
        found.relocations = Some(relocations);
    }
    Ok(Some(found))
}

/// Read entry `index` of a table. False when the file does not have it.
fn read_entry<S: ByteSource>(
    document: &mut Document<S>,
    table: Option<Range<u64>>,
    index: u32,
    entry: &mut [u8],
) -> Result<bool, Error> {
    let size = entry.len() as u64;
    let Some(start) = table.and_then(|table| {
        let start = table.start.checked_add(u64::from(index) * size)?;
        let end = start.checked_add(size)?;
        (end <= table.end.min(document.len())).then_some(start)
    }) else {
        return Ok(false);
    };
    Ok(document.read_at(FileOffset::new(start), entry)? == entry.len())
}

/// The symbol of another file whose name starts at `offset` in `strings`.
fn external<S: ByteSource>(
    document: &mut Document<S>,
    strings: Option<Range<u64>>,
    offset: u64,
) -> Result<Symbol, Error> {
    let Some(range) = strings.and_then(|strings| {
        let start = strings.start.checked_add(offset)?;
        let end = strings.end.min(document.len());
        (start < end).then(|| start..end.min(start.saturating_add(MAX_SYMBOL_NAME_BYTES as u64)))
    }) else {
        return Ok(Symbol::Unknown);
    };
    let mut name = Vec::new();
    let mut chunk = [0; 64];
    let mut at = range.start;
    while at < range.end {
        let length = (range.end - at).min(chunk.len() as u64) as usize;
        let read = document.read_at(FileOffset::new(at), &mut chunk[..length])?;
        let end = chunk[..read].iter().position(|&byte| byte == 0);
        name.extend_from_slice(&chunk[..end.unwrap_or(read)]);
        if end.is_some() || read != length {
            break;
        }
        at += length as u64;
    }
    Ok(if name.is_empty() {
        Symbol::Unknown
    } else {
        Symbol::External(file_text(&name))
    })
}

fn read_elf_section<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    offset: u64,
) -> Result<Option<ObjectSection>, Error> {
    let sections = image.elf_sections();
    let Some((section, file)) = sections
        .iter()
        .filter_map(|section| Some((section, elf_bytes(image, section)?)))
        .find(|(_, file)| file.contains(&offset))
    else {
        return Ok(None);
    };
    let machine = header_field(image, "ELF.Machine").unwrap_or_default();
    let wide = image.bitness == 64;
    let mut found = ObjectSection {
        revision: document.revision()?,
        file,
        code: section.flags & SHF_EXECINSTR != 0,
        relocations: None,
        symbols: 0,
        zero: 0,
    };
    // A longer section table is cut, and a relocation table can be missing.
    if cuts_elf_sections(image) {
        return Ok(Some(found));
    }
    let mut relocations = Vec::new();
    let tables = sections.iter().filter(|table| {
        usize::try_from(table.info) == Ok(section.index)
            && (matches!(table.kind, SHT_REL | SHT_RELA) || PACKED_TABLES.contains(&table.kind))
    });
    let (width, endian) = (usize::from(image.bitness / 8), image.endian);
    let mut left = MAX_ENTRIES;
    for table in tables {
        let explicit = table.kind == SHT_RELA;
        let size = width * if explicit { 3 } else { 2 };
        let link = table.link as usize;
        if PACKED_TABLES.contains(&table.kind)
            || found.symbols != 0 && found.symbols != link
            || !table.size.is_multiple_of(size as u64)
        {
            return Ok(Some(found));
        }
        found.symbols = link;
        let start = found.file.start;
        let decode = |entry: &[u8]| {
            let info = word(entry, width, width, endian);
            let (symbol, kind) = match (machine, wide) {
                // Three types follow the symbol, the first one at the end.
                (MIPS, true) if endian == Endian::Little => {
                    (info as u32, ((info >> 32) as u32).swap_bytes())
                }
                // The other bits of the type hold data.
                (SPARCV9, true) => ((info >> 32) as u32, info as u32 & 0xff),
                (_, true) => ((info >> 32) as u32, info as u32),
                (_, false) => (info as u32 >> 8, info as u32 & 0xff),
            };
            let encoding = elf_encoding(machine, wide, kind)?;
            let addend = explicit.then(|| {
                let addend = word(entry, 2 * width, width, endian);
                if wide {
                    addend as i64
                } else {
                    i64::from(addend as u32 as i32)
                }
            });
            let site = word(entry, 0, width, endian);
            let site = if machine == IA_64 {
                // The low bits hold the slot, whose row is at 0, 5 or 10.
                (site & !15) + 5 * (site & 3)
            } else {
                site
            };
            Some(Relocation {
                site: start.checked_add(site)?,
                encoding,
                symbol: Some(symbol),
                addend,
                kind,
            })
        };
        let bytes = elf_bytes(image, table);
        if !read_table(document, bytes, size, &mut left, |entry| {
            relocations.extend(decode(entry));
        })? {
            return Ok(Some(found));
        }
    }
    relocations.sort_by_key(|entry| entry.site);
    found.relocations = Some(relocations);
    Ok(Some(found))
}

/// Give each entry of a table to `keep`. False when the file does not have the
/// whole table, or it has more entries than `left`, which counts down.
fn read_table<S: ByteSource>(
    document: &mut Document<S>,
    table: Option<Range<u64>>,
    size: usize,
    left: &mut u64,
    mut keep: impl FnMut(&[u8]),
) -> Result<bool, Error> {
    let Some(table) = table.filter(|table| table.end <= document.len()) else {
        return Ok(false);
    };
    let entries = (table.end - table.start) / size as u64;
    let Some(rest) = left.checked_sub(entries) else {
        return Ok(false);
    };
    *left = rest;
    let mut buffer = vec![0; CHUNK];
    let mut at = table.start;
    while at < table.end {
        let length = (table.end - at).min(CHUNK as u64) as usize;
        if document.read_at(FileOffset::new(at), &mut buffer[..length])? != length {
            return Ok(false);
        }
        buffer[..length].chunks_exact(size).for_each(&mut keep);
        at += length as u64;
    }
    Ok(true)
}

/// The relocations of a Mach-O section. The addresses in the file are complete
/// except for the symbols of other files and, on 64-bit machines, for every
/// symbol with a name.
fn read_macho_section<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    offset: u64,
) -> Result<Option<ObjectSection>, Error> {
    let base = image.slice.offset.get();
    let Some((section, file)) = image
        .macho_sections()
        .iter()
        .filter(|section| section.offset != 0)
        .filter_map(|section| {
            let start = base.checked_add(section.offset.into())?;
            Some((section, start..start.checked_add(section.size)?))
        })
        .find(|(_, file)| file.contains(&offset))
    else {
        return Ok(None);
    };
    let mut found = ObjectSection {
        revision: document.revision()?,
        file,
        code: section.flags & MACHO_CODE != 0,
        relocations: None,
        symbols: 0,
        zero: 0,
    };
    // The table and its length follow the other fields of the header.
    let place = if image.bitness == 64 { 56 } else { 48 };
    let mut header = [0; 8];
    let Some(record) = image.records.get(section.record).map(|row| row.record) else {
        return Ok(Some(found));
    };
    let at = FileOffset::new(record.offset.get() + place);
    if document.read_at(at, &mut header)? != header.len() {
        return Ok(Some(found));
    }
    let start = base + word(&header, 0, 4, image.endian);
    let table = start..start + 8 * word(&header, 4, 4, image.endian);
    let first = found.file.start;
    let mut relocations = Vec::new();
    // ARM64_RELOC_ADDEND belongs to the entry behind it.
    let mut addend = None;
    let whole = read_table(document, Some(table), 8, &mut { MAX_ENTRIES }, |entry| {
        let place = word(entry, 0, 4, image.endian) as u32;
        let info = word(entry, 4, 4, image.endian) as u32;
        let bit = |at: u32| info & 1 << at != 0;
        // The compiler that wrote the file laid out the bit fields.
        let (symbol, relative, length, named, kind) = match image.endian {
            Endian::Little => (
                info & 0x00ff_ffff,
                bit(24),
                info >> 25 & 3,
                bit(27),
                info >> 28,
            ),
            Endian::Big => (info >> 8, bit(7), info >> 5 & 3, bit(4), info & 15),
        };
        if image.machine == Machine::Aarch64 && kind == 10 {
            addend = Some(i64::from((symbol << 8) as i32 >> 8));
            return;
        }
        // The other form of an entry has an address in place of the symbol,
        // and the type is in the first word.
        let scattered = image.bitness == 32 && place & 1 << 31 != 0;
        let kind = if scattered { place >> 24 & 15 } else { kind };
        // The second half of a pair has no place. It holds a part of the value.
        if kind == 1 && !matches!(image.machine, Machine::X86_64 | Machine::Aarch64) {
            return;
        }
        let branch = !scattered
            && match image.machine {
                Machine::X86_64 | Machine::Aarch64 => relative && kind == 2,
                Machine::X86 => relative && kind == 0,
                Machine::Arm => relative && matches!(kind, 5 | 6),
                // A jump or a call also takes an absolute address. The linker
                // counts a displacement from its own place, and the processor
                // counts one of a byte from the next one.
                Machine::Other(MACHO_M68K) => kind == 0 && (!relative || length != 0),
                _ => false,
            };
        relocations.push(Relocation {
            site: first
                + u64::from(if scattered {
                    place & 0x00ff_ffff
                } else {
                    place
                }),
            encoding: if branch {
                Encoding::Distance
            } else {
                Encoding::Unknown
            },
            symbol: named.then_some(symbol),
            addend: addend.take(),
            kind,
        });
    })?;
    if whole {
        relocations.sort_by_key(|entry| entry.site);
        found.relocations = Some(relocations);
    }
    Ok(Some(found))
}

/// How far from its symbol a relocated Mach-O branch leads.
fn macho_distance(
    image: &Executable,
    relocation: &Relocation,
    instruction: &Range<u64>,
    encoded: BranchTarget,
    address: u64,
) -> i64 {
    let target = encoded.address.get();
    match image.machine {
        Machine::Aarch64 => relocation.addend.unwrap_or_default(),
        // The field holds the addend alone.
        Machine::X86_64 => {
            let end = address.wrapping_add(instruction.end - instruction.start);
            target.wrapping_sub(end) as i64
        }
        // The field already counts from the instruction to address zero.
        _ => i64::from(target as u32 as i32),
    }
}

fn macho_symbol<S: ByteSource>(
    document: &mut Document<S>,
    image: &Executable,
    index: u32,
) -> Result<Symbol, Error> {
    let field = |name| header_field(image, name);
    let (Some(table), Some(count), Some(strings), Some(length)) = (
        field("Symtab.SymbolOffset"),
        field("Symtab.SymbolCount"),
        field("Symtab.StringOffset"),
        field("Symtab.StringBytes"),
    ) else {
        return Ok(Symbol::Unknown);
    };
    let base = image.slice.offset.get();
    let wide = image.bitness == 64;
    let size = if wide { 16 } else { 12 };
    let mut entry = [0; 16];
    let entry = &mut entry[..size];
    let table = base + table..base + table + count * size as u64;
    if !read_entry(document, Some(table), index, entry)? {
        return Ok(Symbol::Unknown);
    }
    let value = word(entry, 8, if wide { 8 } else { 4 }, image.endian);
    let kind = entry[4];
    // A debugger entry, or not a kind of its own.
    if kind & 0xe0 != 0 {
        return Ok(Symbol::Unknown);
    }
    match kind & 0x0e {
        // A value makes it a common block.
        0 if value == 0 => {
            let strings = base + strings..base + strings + length;
            external(document, Some(strings), word(entry, 0, 4, image.endian))
        }
        0x0e => Ok(Symbol::Defined {
            address: value,
            section: None,
            thumb: Some(entry[6] & 8 != 0),
        }),
        _ => Ok(Symbol::Unknown),
    }
}

/// Write `target` in place of the address in the text of a branch.
pub(super) fn retarget(instruction: &mut DecodedInstruction, target: BranchTarget) {
    let Some(old) = instruction.direct_branch.replace(target) else {
        return;
    };
    if old.address == target.address {
        return;
    }
    let Some(at) = instruction.branch_text(old.address) else {
        return;
    };
    let written = &instruction.text[at.clone()];
    let digits = written.trim_start_matches(['#', '$']);
    let digits = digits.strip_prefix("0x").unwrap_or(digits);
    let prefix = &written[..written.len() - digits.len()];
    // Leading zeros mean a fixed width.
    let width = if digits.len() > 1 && digits.starts_with('0') {
        digits.len()
    } else {
        0
    };
    let address = target.address.get();
    let new = if digits.contains(|digit: char| digit.is_ascii_uppercase()) {
        format!("{prefix}{address:0width$X}")
    } else {
        format!("{prefix}{address:0width$x}")
    };
    replace_text(instruction, at, &new);
}

/// Put `new` in place of a part of the text and move the operands behind it.
pub(super) fn replace_text(instruction: &mut DecodedInstruction, at: Range<usize>, new: &str) {
    let start = instruction.text[..at.start].chars().count();
    let before = instruction.text[at.clone()].chars().count();
    let after = new.chars().count();
    for span in &mut instruction.operand_spans {
        if span.end > start {
            span.end = span.end - before + after;
        }
        if span.start > start {
            span.start = span.start - before + after;
        }
    }
    instruction.text.replace_range(at, new);
}

#[cfg(test)]
#[path = "object_links_tests.rs"]
mod tests;
