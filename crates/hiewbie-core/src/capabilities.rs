//! Versioned descriptions of compiled capabilities, independent of host CPU.
//!
//! Availability describes implementation scope, not successful execution on a
//! particular release target. Research probes are never production backends.

use std::fmt;

use serde::Serialize;

pub const SCHEMA_VERSION: u32 = 1;
pub const MAX_CAPABILITIES: usize = 128;
const MAX_ID_BYTES: usize = 96;
const MAX_TEXT_BYTES: usize = 512;
const MAX_DETAIL_ITEMS: usize = 16;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Category {
    Raw,
    Decode,
    Assembly,
    References,
    Symbols,
    Format,
    Extensions,
    Devices,
    Transform,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Status {
    /// The named operation is implemented within its described scope.
    Available,
    /// A usable implementation has the listed incomplete coverage.
    Limited,
    /// No production implementation is loaded for this operation.
    Unavailable,
}

impl Status {
    #[must_use]
    pub const fn is_usable(self) -> bool {
        !matches!(self, Self::Unavailable)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::Available => "available",
            Self::Limited => "limited",
            Self::Unavailable => "unavailable",
        })
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Backend<'a> {
    pub name: &'a str,
    pub version: &'a str,
}

/// A host-supplied description for one operation, not permission to execute it.
///
/// Slices and strings are borrowed from backend-owned metadata. This descriptor
/// is deliberately not deserializable: an untrusted manifest cannot register a
/// backend, grant a device capability, or provide an executable implementation.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
pub struct Capability<'a> {
    pub id: &'a str,
    pub category: Category,
    pub status: Status,
    pub backend: Option<Backend<'a>>,
    pub modes: &'a [&'a str],
    pub byte_orders: &'a [&'a str],
    pub limitations: &'a [&'a str],
    pub evidence: &'a [&'a str],
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct CapabilityReport<'a> {
    pub schema_version: u32,
    pub version: &'a str,
    /// This is implementation availability, not target runtime evidence.
    pub scope: &'a str,
    pub capabilities: &'a [Capability<'a>],
}

impl<'a> CapabilityReport<'a> {
    #[must_use]
    pub fn get(&self, id: &str) -> Option<&'a Capability<'a>> {
        self.capabilities.iter().find(|entry| entry.id == id)
    }

    /// Distinguish a known but unavailable operation from an unknown identifier.
    pub fn require(&self, id: &str) -> Result<&'a Capability<'a>, LookupError> {
        match self.get(id) {
            Some(entry) if entry.status.is_usable() => Ok(entry),
            Some(_) => Err(LookupError::Unavailable),
            None => Err(LookupError::Absent),
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum LookupError {
    Absent,
    Unavailable,
}

impl fmt::Display for LookupError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::Absent => "capability identifier is not registered",
            Self::Unavailable => "capability has no loaded production implementation",
        })
    }
}

impl std::error::Error for LookupError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistrationError {
    InvalidDescriptor,
    Duplicate,
    Capacity,
}

impl fmt::Display for RegistrationError {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str(match self {
            Self::InvalidDescriptor => "capability descriptor is invalid or exceeds a limit",
            Self::Duplicate => "capability identifier is already registered",
            Self::Capacity => "capability registry is full",
        })
    }
}

impl std::error::Error for RegistrationError {}

/// Bounded capability registration for a frontend or a future extension host.
///
/// The host must load and validate an actual backend before registering its
/// usable operations. Registration only stores descriptions; it never loads code,
/// changes the built-in report, edits a document, or grants file/device access.
/// The portable extension loader, ABI and permission contract remain issue #82.
#[derive(Debug, Default)]
pub struct Registry<'a> {
    entries: Vec<Capability<'a>>,
}

impl<'a> Registry<'a> {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert a descriptor in stable identifier order without replacing a peer.
    pub fn register(&mut self, capability: Capability<'a>) -> Result<(), RegistrationError> {
        validate(&capability)?;
        let position = match self
            .entries
            .binary_search_by_key(&capability.id, |entry| entry.id)
        {
            Ok(_) => return Err(RegistrationError::Duplicate),
            Err(position) => position,
        };
        if self.entries.len() == MAX_CAPABILITIES {
            return Err(RegistrationError::Capacity);
        }
        self.entries.insert(position, capability);
        Ok(())
    }

    #[must_use]
    pub fn report(&self) -> CapabilityReport<'_> {
        report(&self.entries)
    }
}

/// Query the exact production catalog used by native and headless output.
///
/// Browser adapters can use the same inventory. Runtime support and frontend
/// command coverage require their own evidence.
#[must_use]
pub const fn current() -> CapabilityReport<'static> {
    report(BUILT_INS)
}

const fn report<'a>(capabilities: &'a [Capability<'a>]) -> CapabilityReport<'a> {
    CapabilityReport {
        schema_version: SCHEMA_VERSION,
        version: env!("CARGO_PKG_VERSION"),
        scope: "compiled implementation availability; target runtime evidence is separate",
        capabilities,
    }
}

fn valid_text(value: &str) -> bool {
    !value.is_empty() && value.len() <= MAX_TEXT_BYTES && !value.chars().any(char::is_control)
}

fn validate(entry: &Capability<'_>) -> Result<(), RegistrationError> {
    let valid_id = !entry.id.is_empty()
        && entry.id.len() <= MAX_ID_BYTES
        && entry.id.bytes().all(|byte| {
            byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-')
        })
        && entry.id.as_bytes()[0].is_ascii_lowercase()
        && !entry.id.ends_with('.')
        && !entry.id.ends_with('-')
        && !entry.id.contains("..");
    let valid_details = [
        entry.modes,
        entry.byte_orders,
        entry.limitations,
        entry.evidence,
    ]
    .into_iter()
    .all(|items| items.len() <= MAX_DETAIL_ITEMS && items.iter().all(|item| valid_text(item)));
    let valid_backend = match entry.backend {
        Some(backend) => valid_text(backend.name) && valid_text(backend.version),
        None => !entry.status.is_usable(),
    };
    let valid_scope = !entry.evidence.is_empty()
        && (entry.status == Status::Available || !entry.limitations.is_empty())
        && (entry.status.is_usable() || (entry.modes.is_empty() && entry.byte_orders.is_empty()));
    if valid_id && valid_details && valid_backend && valid_scope {
        Ok(())
    } else {
        Err(RegistrationError::InvalidDescriptor)
    }
}

const CORE: Backend<'static> = Backend {
    name: "hiewbie-core",
    version: env!("CARGO_PKG_VERSION"),
};
const X86: Backend<'static> = Backend {
    name: "iced-x86",
    version: "1.22.0",
};
const X86_ASSEMBLY_EVIDENCE: &[&str] = &[
    "docs/x86-text-assembly.md",
    "crates/hiewbie-core/src/assembly/tests.rs",
];

const ARM: Backend<'static> = Backend {
    name: "yaxpeax-arm",
    version: "0.5.0",
};

const fn netware_v4(id: &'static str, modes: &'static [&'static str]) -> Capability<'static> {
    Capability {
        id,
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes,
        byte_orders: &["little"],
        limitations: &[
            "NetWare/x86 fixed header, code-relative procedures, checked payloads, autoload, public and debug names, external imports, local fixup sites, and revision-bound numeric header edits.",
            "Optional version, copyright, extended and vendor records retain their file spans. Checked SHARELIB loader tables and local fixup queries include file-only destinations. Packed modules and loader or device operations remain outside scope.",
        ],
        evidence: &[
            "tests/fixtures/netware_images.rs",
            "tests/fixtures/netware_shared_conformance.rs",
            "crates/hiewbie-core/src/formats/netware_tests.rs",
            "docs/evidence/hiew-8.63-windows-netware-headers.json",
            "docs/evidence/hiew-8.63-windows-header-editing.json",
        ],
    }
}

const BUILT_INS: &[Capability<'static>] = &[
    Capability {
        id: "assemble.aarch64",
        category: Category::Assembly,
        status: Status::Limited,
        backend: Some(Backend {
            name: "hiewbie-core",
            version: env!("CARGO_PKG_VERSION"),
        }),
        modes: &["aarch64"],
        byte_orders: &["little"],
        limitations: &[
            "One four-byte instruction with checked operands and actual address.",
            "Coverage is limited to the documented instruction forms and checked single-word patches.",
        ],
        evidence: &[
            "docs/aarch64-text-assembly.md",
            "tests/fixtures/aarch64-assembly.tsv",
        ],
    },
    Capability {
        id: "assemble.arm",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["No production textual assembler; research probes do not enable editing."],
        evidence: &["docs/adr/0006-text-assembler-selection.md"],
    },
    Capability {
        id: "assemble.ebpf",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Optional eBPF bytecode assembly is deferred; no execution or kernel loading is provided.",
        ],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.mips32",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.mips64",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.powerpc32",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.powerpc64",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.riscv32",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.riscv64",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Textual assembly is evaluated independently and deferred."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "assemble.thumb",
        category: Category::Assembly,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["No production textual assembler; research probes do not enable editing."],
        evidence: &["docs/adr/0006-text-assembler-selection.md"],
    },
    Capability {
        id: "assemble.x86-16",
        category: Category::Assembly,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-16"],
        byte_orders: &["little"],
        limitations: &[
            "Portable single-instruction encoding with checked patch review and overwrite.",
            "The supported legacy forms are documented in the x86 assembly contract.",
        ],
        evidence: X86_ASSEMBLY_EVIDENCE,
    },
    Capability {
        id: "assemble.x86-32",
        category: Category::Assembly,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-32"],
        byte_orders: &["little"],
        limitations: &[
            "Portable single-instruction encoding with checked patch review and overwrite.",
            "The x86 assembly contract documents the supported legacy, baseline AVX, and FMA3 forms.",
        ],
        evidence: X86_ASSEMBLY_EVIDENCE,
    },
    Capability {
        id: "assemble.x86-64",
        category: Category::Assembly,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-64"],
        byte_orders: &["little"],
        limitations: &[
            "Portable single-instruction encoding with checked patch review and overwrite.",
            "The x86 assembly contract documents the supported legacy, baseline AVX, and FMA3 forms.",
        ],
        evidence: X86_ASSEMBLY_EVIDENCE,
    },
    Capability {
        id: "decode.aarch64",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(ARM),
        modes: &["aarch64"],
        byte_orders: &["little"],
        limitations: &[
            "In-tree decoding covers BTI, selected SVE arithmetic, SVE memory and prefetch, SVE2 non-temporal transfers and selected arithmetic, and SME mode forms.",
            "Versioned LSE, LSE128, and RCpc memory fixtures cover baseline atomics, ordered pairs, writeback, and SIMD operands. Static Decode does not infer a CPU's execution features.",
            "Unpredicated SVE arithmetic includes immediate and complex integer operations, polynomial multiply, integer dot products, and BF16, FP16, and FP8 vector widening and dot products.",
            "Matrix multiply-accumulate tests distinguish SVE F32MM and F64MM operands and the SVE and Advanced SIMD I8MM and BF16 arrangements.",
            "PAuth_LR signing addresses are checked display operands. Authenticated returns require runtime state.",
            "A64 instruction bytes are always little-endian, including in big-endian images.",
            "Coverage of remaining SVE, SVE2, SME and other extensions is incomplete.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/aarch64_tests.rs",
            "docs/aarch64-decode-coverage.md",
        ],
    },
    Capability {
        id: "decode.arm",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(ARM),
        modes: &["arm"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Optional armv6 and armv6t2 profiles qualify integer forms. Whole-ISA revision validation is unavailable.",
            "Unrestricted Decode covers Advanced SIMD arithmetic, lane operations, immediates, memory transfers, and core-register moves with SIMD lanes and VFP registers. Other optional extensions remain incomplete.",
            "Automatic linked ARM ELF BE8 decoding uses little-endian instructions.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/tests.rs",
            "tests/fixtures/arm-neon-three-same.tsv",
            "tests/fixtures/arm-neon-misc.tsv",
            "tests/fixtures/arm-neon-immediates.tsv",
            "tests/fixtures/arm-neon-mixed-and-permute.tsv",
            "tests/fixtures/arm-neon-structures.tsv",
            "tests/fixtures/arm-neon-register-transfers.tsv",
            "docs/adr/0004-analysis-backends.md",
        ],
    },
    Capability {
        id: "decode.ebpf",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Optional eBPF bytecode inspection is deferred; classic BPF is a separate mode.",
        ],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.mips32",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.mips64",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.nes2a03",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["nes-2a03", "official-nmos-6502", "ines", "nes2"],
        byte_orders: &["little"],
        limitations: &[
            "All 151 official NMOS 6502 opcodes are decoded through qualified CPU-to-PRG mappings. Direct branch targets are followed only when uniquely file-backed in the selected bank context.",
            "NES cartridge panel and headless output only; no generic Code-mode integration, unofficial opcodes, assembly, mapper execution, or code/data inference.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/nes/disasm.rs",
            "crates/hiewbie-core/src/formats/nes_tests.rs",
            "crates/hiewbie/tests/nes_cli.rs",
            "crates/hiewbie/src/terminal/tests.rs",
        ],
    },
    Capability {
        id: "decode.powerpc32",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.powerpc64",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.riscv32",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.riscv64",
        category: Category::Decode,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Evaluated extension is deferred; no production decoder is loaded."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "decode.thumb",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(ARM),
        modes: &["thumb"],
        byte_orders: &["little", "big"],
        limitations: &[
            "IT state is tracked in decoded rows. A jump with no known nearby boundary reports unknown context.",
            "Optional armv6 and armv6t2 profiles qualify integer forms. Whole-ISA revision validation is unavailable.",
            "Unrestricted Decode covers Advanced SIMD arithmetic, lane operations, immediates, memory transfers, and core-register moves with SIMD lanes and VFP registers. Other optional extensions remain incomplete.",
            "Automatic linked ARM ELF BE8 decoding uses little-endian instructions.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/tests.rs",
            "crates/hiewbie-core/src/analysis_tests.rs",
            "tests/fixtures/arm-neon-three-same.tsv",
            "tests/fixtures/arm-neon-misc.tsv",
            "tests/fixtures/arm-neon-immediates.tsv",
            "tests/fixtures/arm-neon-mixed-and-permute.tsv",
            "tests/fixtures/arm-neon-structures.tsv",
            "tests/fixtures/arm-neon-register-transfers.tsv",
            "docs/adr/0004-analysis-backends.md",
        ],
    },
    Capability {
        id: "decode.x86-16",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-16"],
        byte_orders: &["little"],
        limitations: &[
            "Versioned extension coverage is incomplete; unknown encodings are not universally invalid.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/tests.rs",
            "docs/adr/0004-analysis-backends.md",
        ],
    },
    Capability {
        id: "decode.x86-32",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-32"],
        byte_orders: &["little"],
        limitations: &[
            "Versioned extension coverage is incomplete; unknown encodings are not universally invalid.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/tests.rs",
            "docs/adr/0004-analysis-backends.md",
        ],
    },
    Capability {
        id: "decode.x86-64",
        category: Category::Decode,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-64"],
        byte_orders: &["little"],
        limitations: &[
            "Versioned extension coverage is incomplete; unknown encodings are not universally invalid.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/instructions/tests.rs",
            "docs/adr/0004-analysis-backends.md",
        ],
    },
    Capability {
        id: "devices.raw",
        category: Category::Devices,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "No raw-device adapter or non-atomic device persistence; ordinary file access does not grant device access.",
        ],
        evidence: &["https://github.com/stokaro/hiewbie/issues/85"],
    },
    Capability {
        id: "extensions.hem",
        category: Category::Extensions,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "This build has no HEM adapter. Original Windows HEM DLLs run only in the Windows build, through its 32-bit helper; there --capabilities reports that backend instead of this entry. The browser cannot load them.",
            "The portable emulated HEM runtime (#516, #517) and a source-compatible API for rebuilding HEM modules for other hosts are not available. hiewbie's own WebAssembly plugins are a separate track, reported as extensions.portable.",
        ],
        evidence: &[
            "docs/adr/0012-windows-hem-helper.md",
            "docs/adr/0011-portable-hem-runtime.md",
            "https://github.com/stokaro/hiewbie/issues/516",
            "https://github.com/stokaro/hiewbie/issues/517",
        ],
    },
    Capability {
        id: "extensions.portable",
        category: Category::Extensions,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Single-file .hxe artifacts embed schema 4 metadata in hiewbie.manifest. They select bounded block operations or key maps, or run WebAssembly plugins identified by the whole artifact SHA-256 with plugin ABI 1: findings, marks and views, F8 formats, names and image sections, private data, derived output, long runs, services of other modules, values, requests, links, programs and function keys, and edits or resizes that need consent.",
            "Schema 4 plugin manifests add namespaced commands to the Advanced commands index, menu placements and suggested shortcuts. Plugin ABI 2 adds invocation and context imports and resident views that update with the editor.",
            "Each run gets a fresh instance with at most 16 MiB of memory, 200 million fuel units and 10 seconds, unless the manifest asks for a long run. Marks are never saved; F4 keeps findings as Names entries, which are saved with the annotations.",
            "The browser runs no other programs and keeps private data in its local storage. Native DLLs do not load; original HEM modules are reported as extensions.hem.",
        ],
        evidence: &[
            "docs/commands.md",
            "docs/adr/0008-wasm-plugin-runtime.md",
            "docs/adr/0013-integrated-plugin-workflows.md",
            "examples/plugins/inventory.json",
        ],
    },
    Capability {
        id: "format.ar",
        category: Category::Format,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &["Archive-member browsing is deferred; thin archive paths are not followed."],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "format.com",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["com", "x86-16"],
        byte_orders: &["little"],
        limitations: &[
            "Explicit headerless program mapping at PSP-relative offset 0100h. The PSP, stack and bytes beyond the 16-bit segment have no mapped file backing.",
            "Near code targets and branch references use the stored program bytes. Runtime segment state and loading remain outside this interpretation.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/dos_tests.rs",
            "crates/hiewbie/tests/structures_cli.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.elf",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["elf32", "elf64"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Extended numbering, program/section and dynamic-tag records, REL/RELA scalar relocations and section-backed RELR. Zlib, Zstandard and GNU legacy sections have bounded read-only logical views with raw provenance. Unqualified relocation encodings remain raw.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/tests.rs",
            "crates/hiewbie-core/src/formats/elf_structure_tests.rs",
            "crates/hiewbie-core/src/elf_structure_navigation_tests.rs",
            "crates/hiewbie/tests/elf_structures_cli.rs",
            "docs/elf-structures.md",
        ],
    },
    Capability {
        id: "format.fat-macho",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["fat32", "fat64"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Slice selection and checked global mappings; selected members must be supported thin Mach-O images.",
        ],
        evidence: &["crates/hiewbie-core/src/formats/tests.rs"],
    },
    Capability {
        id: "format.le",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["le", "x86-32"],
        byte_orders: &["little"],
        limitations: &[
            "Checked headers, object pages, local entries, names, imports, resources, and read-only fixup records. Checked iterated maps and physical slots provide read-only logical bytes. Source-undefined LE range and packed kinds remain distinct raw descriptors; full reference dialog parity remains open.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/linear_tests.rs",
            "crates/hiewbie/tests/structures_cli.rs",
        ],
    },
    Capability {
        id: "format.lx",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["lx", "x86-32"],
        byte_orders: &["little"],
        limitations: &[
            "Checked headers, object pages, local entries, names, imports, resources, and read-only fixup records. LX EXEPACK:1, EXEPACK:2, and OS/4 SixPack provide read-only logical bytes and checked internal fixup chains. Checked ranges retain per-page provenance. Reserved LX kind 4 remains raw; full reference dialog parity remains open.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/linear_tests.rs",
            "crates/hiewbie/tests/structures_cli.rs",
        ],
    },
    Capability {
        id: "format.macho",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["macho32", "macho64"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Every load command has a bounded raw record; sections, SG_HIGHVM, supported LC_UNIXTHREAD states and section relocations are inspectable. Unknown commands/types and dyld metadata remain explicit.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/macho_tests.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.macho.core",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["macho32", "macho64", "MH_CORE"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Core segment mappings include SG_HIGHVM and zero-fill; LC_THREAD is retained as state metadata, not invented as an executable entry. No process restoration or execution.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/macho_tests.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.macho.executable",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["macho32", "macho64", "MH_EXECUTE", "MH_DYLIB", "MH_BUNDLE"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Checked LC_MAIN and supported LC_UNIXTHREAD entry metadata; raw loader commands remain visible. No dyld binding, chained-fixup resolution or relocation application.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/macho_tests.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.macho.object",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["macho32", "macho64", "MH_OBJECT"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Section-relative relocation records, stored values, supported pairs and symbol/section references; unresolved and unsupported types remain visible. Objects are not linked and relocations are never applied.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/macho_tests.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.mz",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["mz", "zm", "x86-16"],
        byte_orders: &["little"],
        limitations: &[
            "DOS load ranges, entry and stack registers, contiguous overlay headers, bounded relocation records, and revision-bound numeric fields for the selected header. Segment queries are load-relative; no DOS execution, loader relocation or runtime segment recovery.",
            "Near targets are navigable within the initial code segment. COM, NE, LE and LX have separate capability entries. Segment-dependent reference scans and assembly remain unavailable for MZ.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/dos_tests.rs",
            "docs/format-records.md",
            "docs/evidence/hiew-8.63-windows-header-editing.json",
        ],
    },
    Capability {
        id: "format.ne",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["ne", "x86-16"],
        byte_orders: &["little"],
        limitations: &[
            "NE header fields, segment navigation, and x86-16 near branches. Win16 and OS/2 expose entry bundles, export names, module references, resource ranges, and checked stored-segment fixups.",
            "Checked iterated segments have a read-only expanded view. Win16 version A0 self-loader records expose raw slots and relocation-backed local procedure targets.",
            "Compact early NE headers retain exact common flag sources and independent entry, module, and segment records without reading absent fields from adjacent bytes. They use the conventional 512-byte alignment when the field is absent. Six Win16 OS fixup subtypes expose their source sites. External and kernel-supplied destinations remain unresolved. Other header and OS fixup variants and private loader algorithms remain open.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/ne_tests.rs",
            "docs/compatibility-status.md",
        ],
    },
    Capability {
        id: "format.nes",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[
            "ines",
            "nes2",
            "nrom",
            "uxrom",
            "cnrom",
            "chr-tiles",
            "asset-profiles",
        ],
        byte_orders: &[],
        limitations: &[
            "Container sections and physical banks are checked separately from CPU/PPU address domains. NROM, UxROM, and CNROM mappings require qualified layouts; switchable banks require explicit analyst selection.",
            "CHR tiles, raw resource profiles, official 2A03 disassembly, and reviewed geometry-preserving edits are available. No mapper emulation, game-specific directory, inferred palette, compressed-resource inverse, or checksum repair is claimed.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/nes_tests.rs",
            "crates/hiewbie/tests/nes_cli.rs",
            "docs/nes-cartridges.md",
        ],
    },
    netware_v4("format.netware", &["nlm-v4", "lan-v4", "dsk-v4"]),
    netware_v4("format.netware.dsk", &["dsk-v4"]),
    netware_v4("format.netware.lan", &["lan-v4"]),
    netware_v4("format.netware.nlm", &["nlm-v4"]),
    Capability {
        id: "format.pe",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["pe32", "pe32+"],
        byte_orders: &["little"],
        limitations: &[
            "Headers and load mappings, directory inventory, bounded resource trees, base relocations, certificate headers, debug records with CodeView RSDS/NB10 references, TLS templates and callbacks, AMD64 and AArch64 runtime functions, and the versioned Load Configuration prefix with SafeSEH and CFG tables.",
            "Other exception layouts, unwind operations and language-specific data, later configuration fields and remaining unparsed payloads are exposed as raw ranges. Resource rebuilding, relocation application and signature validation are unavailable.",
        ],
        evidence: &[
            "docs/format-records.md",
            "crates/hiewbie-core/src/formats/pe_directory_tests.rs",
        ],
    },
    Capability {
        id: "format.raw",
        category: Category::Format,
        status: Status::Available,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[],
        evidence: &["crates/hiewbie-core/src/analysis_tests.rs"],
    },
    Capability {
        id: "format.te",
        category: Category::Format,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["te32", "te64", "unknown-machine-metadata"],
        byte_orders: &["little"],
        limitations: &[
            "One 40-byte TE header; IA32, x64, ARM, mixed ARM/Thumb, ARMNT and AArch64 mapping. Unknown machines retain metadata without choosing a decoder.",
            "Base relocation/debug records and checked target spans; unknown types are explicit. No PE reconstruction, relocation application, PDB loading, or symbol/import/export tables.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/formats/te_tests.rs",
            "crates/hiewbie/tests/structures_cli.rs",
            "docs/format-records.md",
        ],
    },
    Capability {
        id: "format.wasm",
        category: Category::Format,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "WebAssembly module inspection is deferred and independent of compiling hiewbie for WASM.",
        ],
        evidence: &["docs/capabilities.md"],
    },
    Capability {
        id: "raw.overwrite",
        category: Category::Raw,
        status: Status::Available,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[],
        evidence: &[
            "crates/hiewbie-core/src/tests.rs",
            "crates/hiewbie/tests/persistence.rs",
        ],
    },
    Capability {
        id: "raw.read",
        category: Category::Raw,
        status: Status::Available,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[],
        evidence: &["crates/hiewbie-core/src/tests.rs"],
    },
    Capability {
        id: "references.aarch64",
        category: Category::References,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["aarch64"],
        byte_orders: &["little"],
        limitations: &[
            "Scans for direct branches, PC-relative address and literal operands, and supported file-backed relocations. Instruction bytes are little-endian in either image data order.",
            "Runtime register values and authenticated branch targets are outside static search.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/references.rs",
            "crates/hiewbie-core/src/analysis_tests.rs",
        ],
    },
    Capability {
        id: "references.arm",
        category: Category::References,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["arm"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Scans for direct branches, PC-relative address and literal operands, and supported file-backed relocations. Linked ARM ELF BE8 uses little-endian instruction bytes.",
            "Targets that depend on runtime registers or unresolved loader state remain outside the scan.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/references.rs",
            "crates/hiewbie-core/src/analysis_tests.rs",
        ],
    },
    Capability {
        id: "references.thumb",
        category: Category::References,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["thumb"],
        byte_orders: &["little", "big"],
        limitations: &[
            "Scans for direct branches, PC-relative operands and supported relocations, including qualified ELF Thumb-state pointers.",
            "Aligned scans use bounded IT context; results depend on established instruction starts and the selected ARM revision.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/references.rs",
            "crates/hiewbie-core/src/analysis_tests.rs",
        ],
    },
    Capability {
        id: "references.x86",
        category: Category::References,
        status: Status::Limited,
        backend: Some(X86),
        modes: &["x86-16", "x86-32", "x86-64"],
        byte_orders: &["little"],
        limitations: &[
            "Bounded branch, indirect-slot, selected mapped-memory and literal-operand search, and supported file-backed relocation records.",
            "Address-literal and opt-in raw-pointer matches are candidates. General control-flow analysis and runtime loader resolution remain unavailable.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/references.rs",
            "crates/hiewbie-core/src/analysis_tests.rs",
        ],
    },
    Capability {
        id: "repair.pe-checksum",
        category: Category::Format,
        status: Status::Available,
        backend: Some(CORE),
        modes: &["pe32", "pe32+"],
        byte_orders: &["little"],
        limitations: &[
            "Native and headless previews use the current logical bytes with a 64 KiB step budget. Native confirmation stages one reversible four-byte overwrite.",
            "Other repairs and cryptographic signature verification are unavailable.",
        ],
        evidence: &[
            "docs/commands.md#pe-checksum-repair",
            "crates/hiewbie-core/src/command/pe_checksum/tests.rs",
        ],
    },
    Capability {
        id: "symbols.borland-map",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["import", "export", "x86 PE32", "ILINK32 5.00"],
        byte_orders: &[],
        limitations: &[
            "The native Names dialog verifies logical segment ranges for ASCII Borland maps and presents alternate names for explicit selection. BSS and TLS symbols are omitted with reasons. Export a public-symbol report with a .borland.map path.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.coff-map",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(Backend {
            name: "hiewbie Names",
            version: env!("CARGO_PKG_VERSION"),
        }),
        modes: &[
            "import",
            "export",
            "PE32",
            "PE32+",
            "COFF /MAP public symbols",
        ],
        byte_orders: &[],
        limitations: &[
            "Public symbols require matching PE preferred base, section, offset, and flat address. Export requires single-token ASCII names at uniquely backed PE section addresses. Use NAMET for CP437 comments, spaced names, or raw offsets.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.dede-map",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[
            "import",
            "export",
            "x86 PE32",
            "DeDe 3.11 IDA MAP",
            "DeDe 3.50.02 IDA MAP",
        ],
        byte_orders: &[],
        limitations: &[
            "The native Names dialog checks the first PE code section and flat entry point. The ASCII dialect preserves handler names and marked references. Use .dede.map for export. Installed DeDe 3.50.02 confirms the populated grammar; HIEW LoadMapEx retains only 67 of 145 observed rows and loses a same-address control.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.elf",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Compressed and ordinary section-backed SYMTAB/DYNSYM with extended section indices. Sectionless PT_DYNAMIC provides bounded hash discovery, dependency and version metadata, and supported file-backed relocation slots. Runtime providers, bias and IFUNC results remain unresolved.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/symbols",
            "docs/adr/0005-symbol-navigation.md",
        ],
    },
    Capability {
        id: "symbols.gnu-pe-map",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["import", "export", "PE32 x86", "PE32+ x86-64", "GNU ld"],
        byte_orders: &[],
        limitations: &[
            "Transfers single-token ASCII symbol rows in backed output sections. The GNU PE target and declared base must match the selected image. Export a symbol report with a .gnu.map path.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.hiew-binary-names",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[
            "import",
            "export",
            "HIEW 8.63",
            "CP437",
            "names",
            "comments",
        ],
        byte_orders: &["little-endian"],
        limitations: &[
            "The native Names dialog transfers the observed HIEW 8.63 binary format. Virtual addresses require one uniquely backed byte in the selected image. Other binary Names versions are unverified.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.hiew-namet",
        category: Category::Symbols,
        status: Status::Available,
        backend: Some(Backend {
            name: "hiewbie Names",
            version: env!("CARGO_PKG_VERSION"),
        }),
        modes: &[
            "import",
            "export",
            "CP437",
            "file offsets",
            "virtual addresses",
        ],
        byte_orders: &[],
        limitations: &[
            "The native Names dialog owns file transfer. Virtual addresses require one uniquely backed byte in the selected image. Convert UTF-8 and other code pages to CP437 before importing.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.lld-map",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &["import", "export", "PE32", "PE32+", "LLD /LLDMAP"],
        byte_orders: &[],
        limitations: &[
            "Transfers ASCII symbol rows under matching PE output sections. Resolve RVAs using the selected image's preferred base. Export a symbol report with a .lldmap path.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.macho",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "LC_SYMTAB/nlist, export tries, classic dyld streams, legacy ARM64e threaded binds, indirect symbols, and checked chained fixups. Symbols can inspect bounded zlib name pools. Cache destinations require external bases, and runtime bindings are unresolved.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/symbols",
            "docs/adr/0005-symbol-navigation.md",
        ],
    },
    Capability {
        id: "symbols.other-linker-maps",
        category: Category::Symbols,
        status: Status::Unavailable,
        backend: None,
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Convert unsupported linker variants to CP437 NAMET with explicit backed virtual addresses.",
        ],
        evidence: &["docs/annotations.md#hiew-names-text-transfer"],
    },
    Capability {
        id: "symbols.pe",
        category: Category::Symbols,
        status: Status::Limited,
        backend: Some(CORE),
        modes: &[],
        byte_orders: &[],
        limitations: &[
            "Ordinary and delay imports, exports, bound DLL/forwarder records, embedded COFF symbols and auxiliary record spans, and offline CodeView references. Runtime bindings, external PDBs and other debug payloads are unavailable.",
        ],
        evidence: &[
            "crates/hiewbie-core/src/symbols",
            "docs/adr/0005-symbol-navigation.md",
        ],
    },
    Capability {
        id: "transform.crypt",
        category: Category::Transform,
        status: Status::Available,
        backend: Some(Backend {
            name: "hiewbie",
            version: env!("CARGO_PKG_VERSION"),
        }),
        modes: &["byte", "word", "dword", "qword"],
        byte_orders: &["little"],
        limitations: &[
            "Register and immediate operands, with 64 KiB input/output and bounded instructions.",
            "The native and browser frontends expose block, value, and settings forms.",
        ],
        evidence: &[
            "docs/crypt.md",
            "crates/hiewbie-core/src/transform/tests.rs",
            "fuzz/replay/src/crypt.rs",
            "scripts/pty_smoke.py",
            "scripts/web_smoke.mjs",
        ],
    },
];

#[cfg(test)]
#[path = "capabilities_tests.rs"]
mod tests;
