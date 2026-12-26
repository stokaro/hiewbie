//! Actual-binary tests use generated integer fields and known instruction bytes.
//! No executable sample or proprietary reference program is redistributed.

use std::{
    ffi::OsStr,
    fs,
    path::Path,
    process::{Command, Output, Stdio},
};

#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;

#[path = "../../../tests/fixtures/coff_objects.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod coff_objects;
#[path = "../../../tests/fixtures/macho_objects.rs"]
mod macho_objects;
#[path = "../../../tests/fixtures/object_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod object_images;
#[path = "../../../tests/fixtures/pe_navigation.rs"]
mod pe_navigation;

fn invoke(path: &Path, arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(arguments)
        .arg(path)
        .stdin(Stdio::null())
        .output()
        .unwrap()
}

fn text(output: &Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(!output.stdout.contains(&0x1b));
    String::from_utf8(output.stdout.clone()).unwrap()
}

#[test]
fn assemble_uses_mapped_aarch64_addresses_in_both_elf_byte_orders() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("mapped.elf");
    for big_endian in [false, true] {
        let image = aarch64_images::arm64_elf(big_endian);
        fs::write(&path, &image).unwrap();
        let mtime = fs::metadata(&path).unwrap().modified().unwrap();
        for (source, position, expected) in [
            ("b 140002018", &["--entry"][..], "06 00 00 14\n"),
            ("b 140002018", &["--offset", ".140002004"], "05 00 00 14\n"),
            ("ldr x3, 140002018", &["--entry"], "C3 00 00 58\n"),
            ("adrp x1, 140004234", &["--entry"], "01 00 00 D0\n"),
            ("cset x4, vs", &["--entry"], "E4 77 9F 9A\n"),
            ("ldxrb w1, [x2]", &["--entry"], "41 7C 5F 08\n"),
            (
                "stlxp wzr, x0, x1, [sp]",
                &["--offset", ".140002004"],
                "E0 87 3F C8\n",
            ),
            ("clrex #0", &["--entry"], "5F 30 03 D5\n"),
            ("ldpsw x3, x5, [sp], #-4", &["--entry"], "E3 97 FF 68\n"),
            (
                "ldtrsw xzr, [sp, #255t]",
                &["--offset", ".140002004"],
                "FF FB 8F B8\n",
            ),
            ("rprfm #63t, xzr, [sp]", &["--entry"], "FF FB BF F8\n"),
            ("smaddl x1, w2, w3, x4", &["--entry"], "41 10 23 9B\n"),
            (
                "smax w3, w4, #127t",
                &["--offset", ".140002004"],
                "83 FC C1 11\n",
            ),
            ("crc32ch w1, w2, w3", &["--entry"], "41 54 C3 1A\n"),
            ("fmadd h19, h0, h31, h11", &["--entry"], "13 2C DF 1F\n"),
            ("fccmpe h0, h31, #10t, nv", &["--entry"], "1A F4 FF 1E\n"),
            ("fmov h31, #0.125", &["--entry"], "1F 10 E8 1E\n"),
            ("fcvtzu x11, h19, #64t", &["--entry"], "6B 02 D9 9E\n"),
            ("ucvtf d5, d31, #64t", &["--entry"], "E5 E7 40 7F\n"),
            ("scvtf s31, d4", &["--entry"], "9F 00 3C 9E\n"),
            ("tlbip vae1is, x30, xzr", &["--entry"], "3E 83 48 D5\n"),
            ("msr daifset, #15t", &["--entry"], "DF 4F 03 D5\n"),
            ("ldclrpal x30, x19, [sp]", &["--entry"], "FE 13 F3 19\n"),
            ("dup v29.16b, v25.b[10]", &["--entry"], "3D 07 15 4E\n"),
            ("saddlp v0.1d, v17.2s", &["--entry"], "20 2A A0 0E\n"),
            ("sshr d0, d17, #64t", &["--entry"], "20 06 40 5F\n"),
            (
                "ld3 {v30.b-v0.b}[15], [sp], #3",
                &["--entry"],
                "FE 3F DF 4D\n",
            ),
            (
                "ld4r {v31.1d-v2.1d}, [x24], #32t",
                &["--offset", ".140002004"],
                "1F EF FF 0D\n",
            ),
            (
                "pmull2 v0.1q, v17.2d, v31.2d",
                &["--offset", ".140002004"],
                "20 E2 FF 4E\n",
            ),
            (
                "cmlt v0.2d, v17.2d, v31.2d",
                &["--offset", ".140002004"],
                "E0 37 F1 4E\n",
            ),
            (
                "tbl v0.16b, {v30.16b-v1.16b}, v1.16b",
                &["--offset", ".140002004"],
                "C0 63 01 4E\n",
            ),
            (
                "caspalt x28, x29, x30, xzr, [sp]",
                &["--entry"],
                "FE FF DC 49\n",
            ),
            ("faddp h0, v17.2h", &["--entry"], "20 DA 30 5E\n"),
            ("fmov v31.4h, #0.125", &["--entry"], "1F FC 02 0F\n"),
            ("fmmla z31.d, z0.d, z16.d", &["--entry"], "1F E4 F0 64\n"),
            (
                "sm3tt2b v31.4s, v0.4s, v16.s[0]",
                &["--entry"],
                "1F 8C 50 CE\n",
            ),
            ("movi v0.2s, #0x80, msl #16", &["--entry"], "00 D4 04 0F\n"),
            (
                "fdot v3.2s, v29.4h, v9.2h[3]",
                &["--entry"],
                "A3 9B 69 0F\n",
            ),
            ("fcvtzs v0.2d, v17.2d, #64t", &["--entry"], "20 FE 40 4F\n"),
            (
                "fcvtn v0.16b, v17.8h, v31.8h",
                &["--entry"],
                "20 F6 5F 4E\n",
            ),
        ] {
            let mut args = vec!["--read-only", "--assemble", source];
            args.extend_from_slice(position);
            assert_eq!(text(&invoke(&path, &args)), expected);
        }
        for (args, reason) in [
            (
                &["--assemble", "b 140002018", "--offset", ".140002040"][..],
                "zero-fill memory",
            ),
            (
                &["--assemble", "b 140002018", "--offset", "101"],
                "four-byte aligned",
            ),
            (
                &["--assemble", "cset x4, nv", "--entry"],
                "cannot invert AL or NV",
            ),
            (
                &["--assemble", "stlxr w1, x1, [sp]", "--entry"],
                "status overlaps a source or base register",
            ),
            (
                &["--assemble", "prfm #24t, [x1, x2]", "--entry"],
                "use the RPRFM encoding",
            ),
            (
                &["--assemble", "smaddl x1, x2, w3, x4", "--entry"],
                "Expected a W register",
            ),
            (
                &["--assemble", "fmadd s0, s1, s2, h3", "--entry"],
                "matching H, S or D",
            ),
            (
                &["--assemble", "fcvtzs w9, h5, #33t", "--entry"],
                "scale must be 1 through",
            ),
            (
                &["--assemble", "msrr ttbr0_el1, x1, x2", "--entry"],
                "even X register",
            ),
            (
                &["--assemble", "caspt x1, x2, x30, xzr, [sp]", "--entry"],
                "even register and its successor",
            ),
            (
                &["--assemble", "nop", "--entry", "--endian", "big"],
                "No assembler for this architecture and byte order",
            ),
        ] {
            let output = invoke(&path, args);
            assert!(!output.status.success());
            assert!(output.stdout.is_empty());
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains(reason), "{error}");
        }
        assert_eq!(fs::read(&path).unwrap(), image);
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), mtime);
    }
}

#[test]
fn assemble_prints_alternatives_and_respects_the_raw_base() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("raw.bin");
    fs::write(&path, [0x90; 32]).unwrap();
    let encodings = text(&invoke(
        &path,
        &["--assemble", "nop", "--arch", "x86-32", "--raw"],
    ));
    let encodings: Vec<_> = encodings.lines().collect();
    assert_eq!(encodings.len(), 9);
    assert_eq!(&encodings[..3], ["90", "66 90", "0F 1F 00"]);
    for (offset, expected) in [("0", "01 00 00 F0\n"), ("C", "01 00 00 D0\n")] {
        assert_eq!(
            text(&invoke(
                &path,
                &[
                    "--assemble",
                    "adrp x1, 140004234",
                    "--arch",
                    "aarch64",
                    "--base",
                    "140001FF8",
                    "--offset",
                    offset,
                ],
            )),
            expected,
        );
    }
    let conflict = invoke(&path, &["--assemble", "nop", "--disassemble"]);
    assert!(!conflict.status.success());
    assert!(String::from_utf8_lossy(&conflict.stderr).contains("mutually exclusive"));
    assert_eq!(fs::read(&path).unwrap(), [0x90; 32]);
}

fn put16(bytes: &mut [u8], at: usize, value: u16) {
    bytes[at..at + 2].copy_from_slice(&value.to_le_bytes());
}
fn put32(bytes: &mut [u8], at: usize, value: u32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
fn put64(bytes: &mut [u8], at: usize, value: u64) {
    bytes[at..at + 8].copy_from_slice(&value.to_le_bytes());
}

fn pe() -> Vec<u8> {
    let mut bytes = vec![0; 0x400];
    bytes[..2].copy_from_slice(b"MZ");
    put32(&mut bytes, 0x3c, 0x80);
    bytes[0x80..0x84].copy_from_slice(b"PE\0\0");
    put16(&mut bytes, 0x84, 0x14c);
    put16(&mut bytes, 0x86, 1);
    put16(&mut bytes, 0x94, 96);
    put16(&mut bytes, 0x98, 0x10b);
    put32(&mut bytes, 0xa8, 0x1000);
    put32(&mut bytes, 0xb4, 0x40_0000);
    put32(&mut bytes, 0xb8, 0x1000);
    put32(&mut bytes, 0xbc, 0x200);
    put32(&mut bytes, 0xd0, 0x2000);
    put32(&mut bytes, 0xd4, 0x200);
    bytes[0xf8..0xfd].copy_from_slice(b".text");
    put32(&mut bytes, 0x100, 0x100);
    put32(&mut bytes, 0x104, 0x1000);
    put32(&mut bytes, 0x108, 0x200);
    put32(&mut bytes, 0x10c, 0x200);
    put32(&mut bytes, 0x11c, 0x6000_0020);
    bytes[0x200..0x204].copy_from_slice(&[0x90, 0xeb, 0xfd, 0xc3]);
    bytes
}

fn macho(cpu: u32) -> Vec<u8> {
    let mut bytes = vec![0; 0x200];
    put32(&mut bytes, 0, 0xfeed_facf);
    put32(&mut bytes, 4, cpu);
    put32(&mut bytes, 12, 2);
    put32(&mut bytes, 16, 2);
    put32(&mut bytes, 20, 96);
    put32(&mut bytes, 32, 0x19);
    put32(&mut bytes, 36, 72);
    bytes[40..46].copy_from_slice(b"__TEXT");
    put64(&mut bytes, 56, 0x1_0000_0000);
    put64(&mut bytes, 64, 0x1000);
    put64(&mut bytes, 80, 0x200);
    put32(&mut bytes, 88, 7);
    put32(&mut bytes, 92, 5);
    put32(&mut bytes, 104, 0x8000_0028);
    put32(&mut bytes, 108, 24);
    put64(&mut bytes, 112, 0x100);
    if cpu == 0x0100_000c {
        put32(&mut bytes, 0x100, 0xd503_201f); // nop
        put32(&mut bytes, 0x104, 0x17ff_ffff); // b back to the nop
        put32(&mut bytes, 0x108, 0xd65f_03c0); // ret
    } else {
        bytes[0x100..0x104].copy_from_slice(&[0x90, 0xeb, 0xfd, 0xc3]);
    }
    bytes
}

fn fat() -> Vec<u8> {
    let mut bytes = vec![0; 0x600];
    bytes[..4].copy_from_slice(&0xcafe_babe_u32.to_be_bytes());
    bytes[4..8].copy_from_slice(&2_u32.to_be_bytes());
    for (index, cpu) in [0x0100_0007_u32, 0x0100_000c].into_iter().enumerate() {
        let at = 8 + index * 20;
        let start = 0x200 + index * 0x200;
        bytes[at..at + 4].copy_from_slice(&cpu.to_be_bytes());
        bytes[at + 8..at + 12].copy_from_slice(&(start as u32).to_be_bytes());
        bytes[at + 12..at + 16].copy_from_slice(&0x200_u32.to_be_bytes());
        bytes[at + 16..at + 20].copy_from_slice(&9_u32.to_be_bytes());
        bytes[start..start + 0x200].copy_from_slice(&macho(cpu));
    }
    bytes
}

fn many_regions_elf() -> Vec<u8> {
    let mut bytes = vec![0; 0x3000];
    bytes[..7].copy_from_slice(b"\x7fELF\x02\x01\x01");
    put16(&mut bytes, 16, 2);
    put16(&mut bytes, 18, 62);
    put32(&mut bytes, 20, 1);
    put64(&mut bytes, 24, 0x40_0000);
    put64(&mut bytes, 32, 64);
    put16(&mut bytes, 52, 64);
    put16(&mut bytes, 54, 56);
    put16(&mut bytes, 56, 100);
    for index in 0..100 {
        let at = 64 + index * 56;
        put32(&mut bytes, at, 1);
        put32(&mut bytes, at + 4, 5);
        put64(&mut bytes, at + 8, (0x2000 + index * 8) as u64);
        put64(&mut bytes, at + 16, (0x40_0000 + index * 8) as u64);
        put64(&mut bytes, at + 32, 1);
        put64(&mut bytes, at + 40, 1);
        put64(&mut bytes, at + 48, 1);
    }
    bytes
}

#[test]
fn pe_headers_and_disassembly_use_file_va_and_declared_x86_profile() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("тест-PE.exe");
    let bytes = pe();
    fs::write(&path, &bytes).unwrap();
    let headers = text(&invoke(&path, &["--headers"]));
    assert!(headers.contains("Format: PE32"));
    assert!(headers.contains("Machine: x86; 32-bit; little-endian"));
    assert!(headers.contains("Optional.AddressOfEntryPoint = 0x1000; FO 00000000000000A8+4"));
    let code = text(&invoke(&path, &["--disassemble", "--entry"]));
    assert!(code.contains("Profile: x86-32; little-endian; backend iced-x86"));
    assert!(code.contains("FO 0000000000000200 VA 0000000000401000  90  nop"));
    assert!(code.contains("-> VA 0000000000401000 (x86-32)"));
    let dump = text(&invoke(&path, &["--dump", "--offset=.401000"]));
    assert!(dump.starts_with("0000000000000200  90 EB FD C3"));
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

#[test]
fn disassembly_of_an_object_file_follows_its_relocations() {
    use object_images::{Object, Relocation, Section, Symbol, linked_object};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("object.o");
    // call far; call near; call with an unknown relocation; jmp to itself
    let code = [
        0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xeb, 0xfe,
    ];
    let section = |name, code, relocated| Section {
        name,
        code,
        relocated,
    };
    let entry = |site, symbol| Relocation {
        section: 0,
        site,
        kind: 4,
        symbol,
        addend: Some(-4),
    };
    let symbol = |name, section| Symbol {
        name,
        kind: 0x10,
        other: 0,
        section,
        value: 0,
    };
    let object = Object {
        machine: 62,
        wide: true,
        big: false,
        flags: 0,
    };
    let image = linked_object(
        object,
        &[
            section(".text", &code, &[11]),
            section(".text.near", &[0xc3], &[]),
        ],
        &[entry(1, 1), entry(6, 2)],
        &[symbol(b"far\x1b", 0), symbol(b"near", 2)],
    );
    fs::write(&path, &image).unwrap();
    let listing = text(&invoke(&path, &["--disassemble", "--offset", "40"]));
    let rows: Vec<&str> = listing
        .lines()
        .filter(|line| line.starts_with("FO "))
        .take(5)
        .map(|line| line.rsplit_once("  ").map_or(line, |(_, end)| end))
        .collect();
    assert_eq!(
        rows,
        [
            "call far\\x1B",
            "-> FO 0000000000000051 (x86-64)",
            "call 0x000000000000004f",
            "-> FO 000000000000004F (x86-64)",
            "ret",
        ],
        "{listing}"
    );
}

/// #1361: the rows of a Mach-O object have addresses, but a relocation can
/// hide where a call leads.
#[test]
fn a_macho_call_with_an_unknown_target_has_no_destination() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("object.o");
    // call Far, call and call Near with a relocation of the type GOT, ret
    let mut code = vec![0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0, 0xe8, 0, 0, 0, 0];
    code.push(0xc3);
    let links = [[11, 0x4d00_0001], [6, 0x2d00_0001], [1, 0x2d00_0000]];
    let image = macho_objects::macho_object(
        0x0100_0007,
        [&code, &[0xc3]],
        [&links, &[]],
        &[(b"_far", 1, 0, 0), (b"_near", 0x0f, 2, 16)],
    );
    fs::write(&path, image).unwrap();
    let listing = text(&invoke(&path, &["--disassemble", "--offset", ".0"]));
    for row in [
        "E800000000  call _far\n",
        "E800000000  call 0x0000000000000010  -> VA 0000000000000010 (x86-64)\n",
        "E800000000  call 0x000000000000000f\n",
    ] {
        assert!(listing.contains(row), "{row}\n{listing}");
    }
}

#[test]
fn a_coff_object_is_identified_and_disassembled() {
    use coff_objects::{code_section, coff_object, external_symbol, first_section};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("object.obj");
    // bl Far, b Near, ret
    let code = [0, 0, 0, 0x94, 0, 0, 0, 0x14, 0xc0, 0x03, 0x5f, 0xd6];
    let sections = [
        code_section(b".text", &code, &[(0, 0, 3), (4, 1, 3)]),
        code_section(b".text$near", &[0xc0, 0x03, 0x5f, 0xd6], &[]),
    ];
    let symbols = [
        external_symbol(b"Far", 0, 0),
        external_symbol(b"Near", 2, 0),
    ];
    for big in [false, true] {
        let image = coff_object(0xaa64, big, &sections, &symbols);
        fs::write(&path, &image).unwrap();
        let start = first_section(big, 2);
        let listing = text(&invoke(
            &path,
            &["--disassemble", "--offset", &format!("{start:X}")],
        ));
        assert!(listing.contains("Profile: aarch64; little-endian"));
        assert!(listing.contains("Image: COFF object; declared AArch64"));
        let target = start + 12;
        for row in [
            "00000094  bl Far\n".to_owned(),
            format!("00000014  b 0x{target:x}  -> FO {target:016X} (aarch64)\n"),
        ] {
            assert!(listing.contains(&row), "{row}\n{listing}");
        }
        let identity = text(&invoke(&path, &["--identify"]));
        for row in [
            "  Format      COFF object\n",
            "  Kind        object file\n",
            "  Machine     AArch64\n",
            "  Sections    2\n",
        ] {
            assert!(identity.contains(row), "{row}\n{identity}");
        }
        assert_eq!(fs::read(&path).unwrap(), image);
    }
}

#[test]
fn an_object_file_is_assembled_and_searched() {
    use coff_objects::{CoffSection, DATA, code_section, coff_object, external_symbol};

    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("object.obj");
    // bl Far, b Near, ret. The code starts at an odd file offset.
    let code = [0, 0, 0, 0x94, 0, 0, 0, 0x14, 0xc0, 0x03, 0x5f, 0xd6];
    let sections = [
        CoffSection {
            flags: DATA,
            ..code_section(b".data", &[0], &[])
        },
        code_section(b".text", &code, &[(0, 0, 3), (4, 1, 3)]),
        code_section(b".text$near", &[0xc0, 0x03, 0x5f, 0xd6], &[]),
    ];
    let symbols = [
        external_symbol(b"Far", 0, 0),
        external_symbol(b"Near", 3, 0),
    ];
    for big in [false, true] {
        let image = coff_object(0xaa64, big, &sections, &symbols);
        fs::write(&path, &image).unwrap();
        let start = coff_objects::first_section(big, 3) + 1;
        let assembled = |at: u64, source: &str| {
            let offset = format!("{at:X}");
            invoke(&path, &["--assemble", source, "--offset", &offset])
        };
        assert_eq!(text(&assembled(start, "nop")), "1F 20 03 D5\n");
        // The linker adds the place of `Near` to the stored distance.
        let near = format!("bl {:X}", start + 12);
        assert_eq!(text(&assembled(start + 4, &near)), "00 00 00 94\n");
        for (at, source, reason) in [
            (start, near.as_str(), "sets the target of this branch: Far"),
            (start + 2, "nop", "four-byte aligned"),
        ] {
            let output = assembled(at, source);
            assert!(!output.status.success());
            let error = String::from_utf8_lossy(&output.stderr);
            assert!(error.contains(reason), "{error}");
        }
        let found = text(&invoke(
            &path,
            &["--search-instructions", "ret", "--search-limit", "4"],
        ));
        let matches: Vec<_> = found
            .lines()
            .filter(|line| line.starts_with("Match "))
            .collect();
        let expected = [start + 8, start + 12].map(|at| format!("Match FO {at:016X}+4"));
        assert_eq!(matches, expected);
        assert_eq!(fs::read(&path).unwrap(), image);
    }
}

#[test]
fn aarch64_macho_is_decoded_independently_of_the_host_cpu() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("arm64-macho");
    fs::write(&path, macho(0x0100_000c)).unwrap();
    let output = text(&invoke(&path, &["--disassemble", "--entry"]));
    assert!(output.contains("Profile: aarch64; little-endian; backend yaxpeax-arm"));
    assert!(output.contains("FO 0000000000000100 VA 0000000100000100  1F2003D5  nop"));
    assert!(output.contains("-> VA 0000000100000100 (aarch64)"));
    assert!(output.contains("Image: Mach-O64; declared AArch64"));
}

#[test]
fn universal_slice_selection_reports_global_file_offsets_and_selected_cpu() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("universal");
    fs::write(&path, fat()).unwrap();
    let first = text(&invoke(&path, &["--disassemble", "--entry"]));
    assert!(first.contains("Selected slice: 0 of 2"));
    assert!(first.contains("Profile: x86-64"));
    let second = text(&invoke(&path, &["--disassemble", "--slice=1", "--entry"]));
    assert!(second.contains("Selected slice: 1 of 2"));
    assert!(second.contains("Profile: aarch64"));
    assert!(second.contains("FO 0000000000000500 VA 0000000100000100"));
    let invalid = invoke(&path, &["--headers", "--slice=2"]);
    assert!(!invalid.status.success());
    assert!(String::from_utf8_lossy(&invalid.stderr).contains("slice 2 is unavailable"));
    let ranges = text(&invoke(&path, &["--ranges", "--slice=1"]));
    assert!(ranges.contains("image FO 0000000000000400+200; selected slice Some(1)"));
    assert!(ranges.contains("FO 0000000000000400+200  Load-backed bytes"));
    assert!(ranges.contains("VA 0000000100000200+E00  Zero-fill"));
    assert!(!ranges.contains("FO 0000000000000200"));
}

#[test]
fn raw_code_disassembles_with_its_detected_architecture() {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/raw_code");
    let run = |name: &str, arguments: &[&str]| {
        let path = fixtures.join(name);
        let arguments: Vec<_> = ["--disassemble"].iter().chain(arguments).copied().collect();
        text(&invoke(&path, &arguments))
    };
    for (name, profile, found) in [
        ("a32-v7.bin", "Profile: arm;", "Raw code: A32, confidence "),
        (
            "thumb-v7m.bin",
            "Profile: thumb;",
            "Raw code: Thumb, confidence ",
        ),
        (
            "aarch64.bin",
            "Profile: aarch64;",
            "Raw code: AArch64, confidence ",
        ),
        (
            "riscv32-c.bin",
            "Profile: x86-32;",
            "Raw code: RISC-V RV32, confidence 100%; no decoder\n",
        ),
    ] {
        let output = run(name, &[]);
        assert!(output.starts_with(profile), "{name}: {output}");
        assert!(output.contains(found), "{name}: {output}");
    }
    assert!(!run("x86-32.bin", &[]).contains("Raw code:"));
    // Any --arch turns detection off for the launch.
    for (arch, profile) in [
        ("--arch=x86-64", "Profile: x86-64;"),
        ("--arch=auto", "Profile: x86-32;"),
    ] {
        let output = run("aarch64.bin", &[arch]);
        assert!(output.starts_with(profile), "{arch}: {output}");
        assert!(!output.contains("Raw code:"), "{arch}: {output}");
    }
}

#[test]
fn ordinary_raw_disassembles_and_explicit_architecture_obeys_base_and_byte_order() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("raw.bin");
    fs::write(&path, [0x90, 0xeb, 0xfd, 0x0f]).unwrap();
    let automatic = text(&invoke(&path, &["--disassemble"]));
    assert!(automatic.contains("Profile: x86-32"));
    assert!(automatic.contains("90  nop"));
    assert!(automatic.contains("-> VA 0000000000000000 (x86-32)"));
    assert!(!invoke(&path, &["--disassemble", "--raw"]).status.success());
    let output = text(&invoke(
        &path,
        &["--disassemble", "--raw", "--arch=x86-64", "--base=4096t"],
    ));
    assert!(output.contains("raw; explicit override"));
    assert!(output.contains("Raw base: VA 0000000000001000"));
    assert!(output.contains("-> VA 0000000000001000 (x86-64)"));
    assert!(output.contains("#TRUNC"));
    let unsupported = text(&invoke(
        &path,
        &["--disassemble", "--raw", "--arch=aarch64", "--endian=big"],
    ));
    assert!(unsupported.contains("unsupported instruction endianness"));

    let bytes = [0xe6, 0xbf, 0x0f, 0x31, 0xea, 0xff, 0xff, 0xfd];
    fs::write(&path, bytes).unwrap();
    let arm = text(&invoke(
        &path,
        &[
            "--disassemble",
            "--raw",
            "--arch=arm",
            "--endian=big",
            "--base=0x1000",
        ],
    ));
    assert!(arm.contains("Profile: arm; big-endian"));
    assert!(arm.contains("E6BF0F31  rev r0, r1"));
    assert!(arm.contains("EAFFFFFD  b 0x1000  -> VA 0000000000001000 (arm)"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cli_disassembly_distinguishes_arm_literal_pc_slot_and_thumb_destination() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("interworking.bin");
    let mut bytes = vec![0; 0x28];
    put32(&mut bytes, 0, 0xe59f_f008); // ldr pc, [pc, #8]
    put32(&mut bytes, 0x10, 0x1021);
    put16(&mut bytes, 0x20, 0xbf00);
    fs::write(&path, &bytes).unwrap();
    let report = text(&invoke(
        &path,
        &["--disassemble", "--arch=arm", "--base=0x1000"],
    ));
    let entry = report
        .lines()
        .find(|line| line.contains("08F09FE5"))
        .unwrap();
    assert!(entry.contains("[slot VA 0000000000001010+4]"), "{entry}");
    assert!(entry.contains("-> VA 0000000000001020 (thumb)"), "{entry}");
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cpu_catalog_reports_explicit_stack_operands_boundaries_and_conditions() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("x87.bin");
    let bytes = [0xdc, 0xd1, 0xd9, 0x30, 0xdf, 0xc7, 0xdf];
    fs::write(&path, bytes).unwrap();
    for mode in ["x86-16", "x86-32", "x86-64"] {
        let report = text(&invoke(
            &path,
            &["--disassemble", "--arch", mode, "--cpu=intel-x87"],
        ));
        assert!(report.contains("CPU: intel-x87 (catalog v4)"), "{report}");
        assert!(report.contains("DCD1  fcom st(1) ; Intel reserved alias"));
        assert!(report.contains("DFC7  ffreep st(7) ; Intel free + pop"));
        assert!(report.contains("0000000000000006  DF  #TRUNC"));
        let strict = text(&invoke(
            &path,
            &["--disassemble", "--arch", mode, "--cpu", "x86-strict"],
        ));
        assert!(strict.contains("DFC7  db 0xdf, 0xc7 ; reserved x87"));
        let model = text(&invoke(
            &path,
            &["--disassemble", "--arch", mode, "--cpu=intel-90672"],
        ));
        assert_eq!(model.contains(" ; real/v86 FDP risk"), mode == "x86-16");
        assert!(!model.contains("ffreep"));
        for amd in ["amd-x87", "amd-800f12", "amd-f17-m31-s0"] {
            let report = text(&invoke(
                &path,
                &["--disassemble", "--arch", mode, "--cpu", amd],
            ));
            assert!(
                report.contains("DFC7  db 0xdf, 0xc7 ; AMD reserved x87"),
                "{report}"
            );
            assert!(report.contains("DCD1  db 0xdc, 0xd1 ; AMD reserved x87"));
            assert!(!report.contains("FDP risk") && !report.contains("Intel"));
        }
        let rome = text(&invoke(
            &path,
            &["--disassemble", "--arch", mode, "--cpu=amd-f17-m31-s0"],
        ));
        assert!(rome.contains("CPU: amd-830f10 (catalog v4)"), "{rome}");
    }
    for bad in [
        &["--disassemble", "--cpu=intel-90673"][..],
        &["--disassemble", "--arch=arm", "--cpu=intel-x87"],
        &["--disassemble", "--arch=arm", "--cpu=amd-x87"],
        &["--disassemble", "--cpu=intel-x87", "--cpu=x86-strict"],
        &["--disassemble", "--cpu=amd-10800f12"],
        &["--disassemble", "--cpu=amd-f17-m100-s2"],
        &["--disassemble", "--cpu=amd-x86"],
    ] {
        assert!(!invoke(&path, bad).status.success());
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cpu_catalog_reports_arm_core_notes_only_for_their_architecture() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("arm.bin");
    // LDREXEQ r0, [r1]; PACIASP; then a three-byte tail.
    let bytes = [
        0x9f, 0x0f, 0x91, 0x01, 0x3f, 0x23, 0x03, 0xd5, 0x01, 0x00, 0x00,
    ];
    fs::write(&path, bytes).unwrap();
    let a9 = text(&invoke(
        &path,
        &["--disassemble", "--arch=arm", "--cpu=cortex-a9-r2p0"],
    ));
    assert!(a9.contains("CPU: cortex-a9-r2p0 (catalog v4)"), "{a9}");
    assert!(
        a9.contains("9F0F9101  ldrexeq r0, [r1] ; LDREXcc monitor risk"),
        "{a9}"
    );
    let fixed = text(&invoke(
        &path,
        &["--disassemble", "--arch=arm", "--cpu=cortex-a9-r3p0"],
    ));
    assert!(fixed.contains("9F0F9101  ldrexeq r0, [r1]\n"), "{fixed}");
    let a53 = text(&invoke(
        &path,
        &["--disassemble", "--arch=aarch64", "--cpu=cortex-a53-r0p4"],
    ));
    assert!(a53.contains("CPU: cortex-a53-r0p4 (catalog v4)"), "{a53}");
    assert!(
        a53.contains("3F2303D5  paciasp ; NOP without PAuth"),
        "{a53}"
    );
    assert!(a53.contains("010000  "), "{a53}");
    for (bad, message) in [
        (
            &["--disassemble", "--arch=x86-32", "--cpu=cortex-a53-r0p4"][..],
            "--cpu cortex-a53 and cortex-a710 apply to AArch64 Decode",
        ),
        (
            &["--disassemble", "--arch=thumb", "--cpu=cortex-a710-r2p0"],
            "--cpu cortex-a53 and cortex-a710 apply to AArch64 Decode",
        ),
        (
            &["--disassemble", "--arch=aarch64", "--cpu=cortex-a9-r2p0"],
            "--cpu cortex-a9 applies to ARM and Thumb Decode, as armv7 or without --arm-revision",
        ),
        (
            &[
                "--disassemble",
                "--arch=arm",
                "--arm-revision=armv6t2",
                "--cpu=cortex-a9-r2p0",
            ],
            "--cpu cortex-a9 applies to ARM and Thumb Decode, as armv7 or without --arm-revision",
        ),
        (
            &["--disassemble", "--arch=aarch64", "--cpu=amd-x87"],
            "--cpu applies to x86 Decode",
        ),
        (
            &["--disassemble", "--arch=arm", "--cpu=cortex-a9"],
            "expected",
        ),
        (
            &["--disassemble", "--arch=arm", "--cpu=cortex-a9-r16p0"],
            "expected",
        ),
    ] {
        let output = invoke(&path, bad);
        assert!(!output.status.success(), "{bad:?}");
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(error.contains(message), "{bad:?}: {error}");
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cli_reports_the_active_arm_revision_and_preserves_rejected_opcode_bytes() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("thumb.bin");
    let bytes = [0x08, 0xba, 0x41, 0xf2, 0x34, 0x20, 0x70, 0x47];
    fs::write(&path, bytes).unwrap();
    let v6 = text(&invoke(
        &path,
        &["--disassemble", "--arch=thumb", "--arm-revision=armv6"],
    ));
    assert!(v6.contains("ARM revision: armv6\n"));
    assert!(v6.contains("08BA  rev r0, r1"));
    assert!(v6.contains("41F2  Thumb BL prefix without its suffix"));
    assert!(v6.contains("VA 0000000000000004  3420  movs r0, 0x34"));
    assert!(v6.contains("7047  bx lr"));
    let thumb2 = text(&invoke(
        &path,
        &["--disassemble", "--arch=thumb", "--arm-revision=armv6t2"],
    ));
    assert!(thumb2.contains("ARM revision: armv6t2\n"));
    assert!(thumb2.contains("41F23420  mov"));
    assert!(!thumb2.contains("requires"));
    for options in [
        &["--disassemble", "--arch=x86-64", "--arm-revision=armv6"][..],
        &["--disassemble", "--arm-revision=armv6"][..],
    ] {
        let invalid = invoke(&path, options);
        assert!(!invalid.status.success());
        assert!(
            String::from_utf8_lossy(&invalid.stderr)
                .contains("--arm-revision applies to ARM and Thumb")
        );
    }
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cli_thumb_resynchronization_validates_it_even_with_unknown_context() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("thumb-it.bin");
    for (order, opcodes, invalid) in [
        ("little", [0xe3, 0xbf, 0x40, 0x1c], "E3BF"),
        ("big", [0xbf, 0xe3, 0x1c, 0x40], "BFE3"),
    ] {
        for offset in 0..=1 {
            let mut original = vec![0; offset];
            original.extend_from_slice(&opcodes);
            fs::write(&path, &original).unwrap();
            let report = text(&invoke(
                &path,
                &[
                    "--disassemble",
                    "--arch=thumb",
                    "--arm-revision=armv6t2",
                    "--endian",
                    order,
                    "--offset",
                    &offset.to_string(),
                ],
            ));
            assert!(
                report.contains(&format!(
                    "{invalid}  #UD ; invalid Thumb IT condition or mask"
                )),
                "{report}"
            );
            assert!(report.contains("adds r0, r0, 0x1"), "{report}");
            assert!(report.contains("Thumb IT context unknown"), "{report}");
            assert_eq!(fs::read(&path).unwrap(), original);
        }
    }
}

#[test]
fn malformed_metadata_fails_clearly_while_raw_dump_and_manual_decode_remain_available() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("malformed.exe");
    let bytes = pe()[..0x100].to_vec();
    fs::write(&path, &bytes).unwrap();
    let headers = invoke(&path, &["--headers"]);
    assert!(!headers.status.success());
    assert!(headers.stdout.is_empty());
    assert!(String::from_utf8_lossy(&headers.stderr).contains("use --dump for raw bytes"));
    assert!(text(&invoke(&path, &["--dump"])).starts_with("0000000000000000  4D 5A"));
    let disassembly = text(&invoke(&path, &["--disassemble", "--arch=x86-32"]));
    assert!(disassembly.contains("Format fallback:"));
    assert_eq!(fs::read(path).unwrap(), bytes);
}

#[test]
fn cli_output_budgets_report_omitted_metadata_and_limit_disassembly_rows() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("many-regions.elf");
    let mut bytes = many_regions_elf();
    bytes[0x20f8] = 0xa5;
    fs::write(&path, &bytes).unwrap();
    let output = text(&invoke(&path, &["--headers"]));
    assert!(output.contains("36 additional regions omitted"));
    assert!(output.contains("additional fields omitted"));
    assert!(output.contains("Next: --headers --header-page 1"));
    assert!(output.lines().count() < 150);
    let headers = text(&invoke(&path, &["--headers", "--header-page=1"]));
    assert!(headers.contains("Header tables page 1"));
    assert!(headers.contains("  [99]"));
    assert!(!headers.contains("  [0]"));
    let first = text(&invoke(&path, &["--ranges"]));
    assert!(first.contains("Next: --ranges --range-page 1"));
    assert!(first.contains("  [63]"));
    assert!(!first.contains("  [64]"));
    let second = text(&invoke(&path, &["--ranges", "--range-page=1"]));
    assert!(second.contains("  [64] FO 00000000000020F8+1"), "{second}");
    assert!(!second.contains("  [63]"));
    let raw = invoke(&path, &["--range-bytes", "64"]);
    assert!(
        raw.status.success(),
        "{}",
        String::from_utf8_lossy(&raw.stderr)
    );
    assert_eq!(raw.stdout, [0xa5]);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert!(
        !invoke(&path, &["--ranges", "--range-page=999"])
            .status
            .success()
    );
    fs::write(&path, vec![0x90; 4096]).unwrap();
    let code = text(&invoke(&path, &["--disassemble", "--raw", "--arch=x86-64"]));
    assert_eq!(
        code.lines().filter(|line| line.starts_with("FO ")).count(),
        32
    );
}

#[test]
fn conflicting_flags_and_unknown_architectures_fail_before_opening_a_file() {
    for arguments in [
        &["--headers", "--dump"][..],
        &["--disassemble", "--headers"],
        &["--entry", "--offset=0"],
        &["--raw", "--slice=0"],
        &["--base=0", "--slice=0"],
        &["--arch=mips"],
        &["--slice=-1"],
    ] {
        let output = invoke(
            Path::new("not-opened-because-arguments-are-invalid"),
            arguments,
        );
        assert!(!output.status.success());
        assert!(!String::from_utf8_lossy(&output.stderr).contains("cannot open"));
    }
}

#[test]
fn executable_metadata_and_error_messages_do_not_inject_terminal_controls() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("control-name.exe");
    let mut bytes = pe();
    bytes[0xf8..0x100].copy_from_slice(b"\x1b[31m\n\r\0");
    fs::write(&path, bytes).unwrap();
    let headers = text(&invoke(&path, &["--headers"]));
    assert!(headers.contains(r"\x1B[31m\x0A\x0D"));
    let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args([OsStr::new("--arch=\x1b[31m"), path.as_os_str()])
        .output()
        .unwrap();
    assert!(!output.status.success());
    assert!(!output.stderr.contains(&0x1b));
}

#[test]
fn arm64_big_endian_elf_disassembly_uses_little_endian_code_and_checked_addresses() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("checked-be-arm64.elf");
    fs::write(&path, aarch64_images::arm64_elf(true)).unwrap();

    let disassembly = text(&invoke(&path, &["--disassemble", "--entry"]));
    assert!(
        disassembly.contains("Profile: aarch64; little-endian"),
        "{disassembly}"
    );
    assert!(
        disassembly.contains("Image data byte order: big-endian"),
        "{disassembly}"
    );
    assert!(disassembly.contains("adr x0, 0x140002020"), "{disassembly}");
    assert!(
        disassembly.contains("adrp x1, 0x140002000"),
        "{disassembly}"
    );
    assert!(disassembly.contains("ldr x3, 0x140002030"), "{disassembly}");

    let headers = text(&invoke(&path, &["--headers"]));
    assert!(headers.contains("64-bit; big-endian"), "{headers}");

    let overridden = text(&invoke(
        &path,
        &["--disassemble", "--entry", "--endian", "big"],
    ));
    assert!(
        overridden.contains("unsupported instruction endianness"),
        "{overridden}"
    );
}

#[test]
fn arm64_macho_elf_and_raw_mode_share_scalable_vector_decoding() {
    // LLVM MC 23.1.6. SVE, SVE2, and scalable-vector memory.
    let code = [
        0x2598_e3e0_u32,
        0x0421_3840,
        0xa51e_43ff,
        0xe57e_43ff,
        0xa5e7_f7fe,
        0xa488_3fff,
        0xc560_a3c0,
        0xe57f_a3e0,
        0xc460_4009,
        0xe59f_3fff,
        0x85a0_03ef,
        0x2503_4022,
        0x250e_7baf,
        0x25ff_17df,
        0x25fd_339d,
    ]
    .into_iter()
    .flat_map(u32::to_le_bytes)
    .collect::<Vec<_>>();
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("generated-arm64.macho");
    let mut image = macho(0x0100_000c);
    image[0x100..0x100 + code.len()].copy_from_slice(&code);
    fs::write(&path, image).unwrap();
    let mapped = text(&invoke(&path, &["--disassemble", "--entry"]));
    let raw = text(&invoke(
        &path,
        &[
            "--disassemble",
            "--raw",
            "--arch",
            "aarch64",
            "--offset",
            "100",
        ],
    ));
    let elf_path = temporary.path().join("generated-arm64-be.elf");
    let mut elf = aarch64_images::arm64_elf(true);
    let at = aarch64_images::ARM64_CODE_OFFSET as usize;
    elf[at..at + code.len()].copy_from_slice(&code);
    fs::write(&elf_path, elf).unwrap();
    let big_endian = text(&invoke(&elf_path, &["--disassemble", "--entry"]));
    for report in [mapped, raw, big_endian] {
        for expected in [
            "E0E39825  ptrue p0.s",
            "40382104  eor3 z0.d, z0.d, z1.d, z2.d",
            "FF431EA5  ld1sh { z31.d }, p0/z, [sp, x30, lsl #1]",
            "FF437EE5  st1w { z31.d }, p0, [sp, x30, lsl #2]",
            "FEF7E7A5  ld4d { z30.d, z31.d, z0.d, z1.d }, p5/z, [sp, #28, mul vl]",
            "FF3F88A4  ld1rqh { z31.h }, p7/z, [sp, #-128]",
            "C0A360C5  ldff1sw { z0.d }, p0/z, [x30, z0.d, lsl #2]",
            "E0A37FE5  st1w { z0.s }, p0, [z31.s, #124]",
            "094060C4  prfw pstl1strm, p0, [x0, z0.d, sxtw #2]",
            "FF3F9FE5  stnt1d { z31.d }, p7, [z31.d]",
            "EF03A085  ldr p15, [sp, #-256, mul vl]",
            "22400325  and p2.b, p0/z, p1.b, p3.b",
            "AF7B0E25  not p15.b, p14/z, p13.b",
            "DF17FF25  whilele p15.d, x30, xzr",
            "9D33FD25  whilerw p13.d, x28, x29",
        ] {
            assert!(report.contains(expected), "{expected}: {report}");
        }
    }
}

#[test]
fn arm64e_macho_keeps_authentication_modifiers_separate_from_branch_targets() {
    let temporary = tempfile::tempdir().unwrap();
    let path = temporary.path().join("generated-arm64e.macho");
    let mut image = macho(0x0100_000c);
    put32(&mut image, 8, 2); // CPU_SUBTYPE_ARM64E
    // Apple clang arm64e call/return forms and LLVM MC PAuth_LR forms.
    for (index, word) in [
        0xd503_237f, // pacibsp
        0xd63f_091f, // blraaz x8
        0xd65f_0fff, // retab
        0xf380_001f, // autiasppc #0
        0x5520_003f, // retabsppc #-4
        0xdac1_97fe, // autibsppcr xzr
    ]
    .into_iter()
    .enumerate()
    {
        put32(&mut image, 0x100 + index * 4, word);
    }
    fs::write(&path, image).unwrap();
    let report = text(&invoke(&path, &["--disassemble", "--entry"]));
    assert!(
        report.contains("Image: Mach-O64; declared AArch64"),
        "{report}"
    );
    for expected in [
        "7F2303D5  pacibsp",
        "1F093FD6  blraaz x8",
        "FF0F5FD6  retab",
        "1F0080F3  autiasppc 0x10000010c",
        "3F002055  retabsppc 0x10000010c",
        "FE97C1DA  autibsppcr xzr",
    ] {
        assert!(
            report.lines().any(|line| line.ends_with(expected)),
            "{expected}: {report}"
        );
    }
}

#[test]
fn pe_section_goto_preserves_headless_absolute_and_file_start_coordinates() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("goto.exe");
    let original = pe_navigation::pe32();
    fs::write(&path, &original).unwrap();
    let mtime = fs::metadata(&path).unwrap().modified().unwrap();
    let raw = text(&invoke(&path, &["--dump", "--offset=220"]));
    let absolute = text(&invoke(&path, &["--dump", "--offset=.401020"]));
    assert_eq!(raw, absolute);
    assert!(raw.starts_with("0000000000000220  EB 04"));
    let headers = text(&invoke(&path, &["--headers"]));
    assert!(headers.contains("Optional.SectionAlignment = 0x1000; FO 00000000000000B8+4"));
    assert_eq!(raw, text(&invoke(&path, &["--dump", "--offset=.1020"])));
    assert_eq!(
        text(&invoke(&path, &["--dump", "--offset=.20"])),
        text(&invoke(&path, &["--dump", "--offset=20"])),
    );
    let outside = invoke(&path, &["--dump", "--offset=..20"]);
    assert!(!outside.status.success());
    assert!(String::from_utf8_lossy(&outside.stderr).contains("outside a backed PE section"));
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), mtime);
}
