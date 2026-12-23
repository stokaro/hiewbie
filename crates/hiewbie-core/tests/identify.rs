//! Descriptions of generated files. The expected text comes from `file` 5.48,
//! which described the same bytes. To repeat that, write the samples out with
//! `HIEWBIE_WRITE_IDENTIFY_SAMPLES=DIR cargo test -p hiewbie-core --test identify`.
//! One difference is intended: a line break inside a description is left out.

use std::path::PathBuf;

use identity::Elf;

use hiewbie_core::{Document, FileOffset, MemorySource, magic, summary};

#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos;
#[path = "../../../tests/fixtures/elf_structures.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod elf;
#[path = "../../../tests/fixtures/identity_images.rs"]
mod identity;
#[path = "../../../tests/fixtures/linear_images.rs"]
mod linear;
#[path = "../../../tests/fixtures/macho_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod macho;
#[path = "../../../tests/fixtures/ne_images.rs"]
#[allow(dead_code, reason = "shared fixtures")]
mod ne;
#[path = "../../../tests/fixtures/pe_loader.rs"]
mod pe;

const X86_64: u32 = 0x0100_0007;
const POWERPC: u32 = 18;

/// The relocation table of a program with a second header starts at 40h.
fn stub(mut bytes: Vec<u8>) -> Vec<u8> {
    bytes[0x18] = 0x40;
    bytes
}

/// A Windows console program.
fn console(bits: u8) -> Vec<u8> {
    let mut bytes = pe::image(bits, false);
    pe::word(&mut bytes, 0x98 + 68, 3);
    bytes
}

/// A program with the bytes that a packer leaves after the MZ header.
fn packed(at: usize, signature: &[u8]) -> Vec<u8> {
    let mut bytes = dos::mz();
    bytes[at..at + signature.len()].copy_from_slice(signature);
    bytes
}

fn png() -> Vec<u8> {
    let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    bytes.extend(656_u32.to_be_bytes());
    bytes.extend(439_u32.to_be_bytes());
    bytes.extend([8, 2, 0, 0, 0]);
    bytes
}

/// One stored file with its central directory.
fn zip() -> Vec<u8> {
    let mut common = 20_u16.to_le_bytes().to_vec();
    common.extend([0; 4]);
    // 2026-12-23 10:20:30
    common.extend((10_u16 << 11 | 20 << 5 | 15).to_le_bytes());
    common.extend((46_u16 << 9 | 12 << 5 | 23).to_le_bytes());
    common.extend(0xcbf5_3a1c_u32.to_le_bytes());
    common.extend(5_u32.to_le_bytes());
    common.extend(5_u32.to_le_bytes());
    common.extend(5_u16.to_le_bytes());
    common.extend(0_u16.to_le_bytes());

    let mut bytes = b"PK\x03\x04".to_vec();
    bytes.extend(&common);
    bytes.extend(b"a.txt12345");
    let directory = u32::try_from(bytes.len()).unwrap();
    bytes.extend(b"PK\x01\x02\x14\x03");
    bytes.extend(&common);
    bytes.extend([0; 14]);
    bytes.extend(b"a.txt");
    let size = u32::try_from(bytes.len()).unwrap() - directory;
    bytes.extend(b"PK\x05\x06\0\0\0\0\x01\0\x01\0");
    bytes.extend(size.to_le_bytes());
    bytes.extend(directory.to_le_bytes());
    bytes.extend([0; 2]);
    bytes
}

fn tar() -> Vec<u8> {
    let mut bytes = vec![0; 1024];
    bytes[..5].copy_from_slice(b"a.txt");
    bytes[100..108].copy_from_slice(b"0000644\0");
    bytes[108..116].copy_from_slice(b"0000000\0");
    bytes[116..124].copy_from_slice(b"0000000\0");
    bytes[124..136].copy_from_slice(b"00000000000\0");
    bytes[136..148].copy_from_slice(b"00000000000\0");
    bytes[148..156].copy_from_slice(b"        ");
    bytes[156] = b'0';
    bytes[257..265].copy_from_slice(b"ustar\x0000");
    let sum: u32 = bytes[..512].iter().copied().map(u32::from).sum();
    bytes[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    bytes
}

fn samples() -> Vec<(&'static str, Vec<u8>, &'static str)> {
    let long = "x".repeat(400) + "\n";
    let utf16: Vec<u8> = "\u{feff}hello\r\n"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    vec![
        ("empty", Vec::new(), "empty"),
        ("one-byte", b"M".to_vec(), "very short file (no magic)"),
        ("zeros", vec![0; 300], "data"),
        (
            "unknown",
            b"\x01\x02\x03\x9a\xfe\x81\0\x07".to_vec(),
            "data",
        ),
        ("mz", dos::mz(), "MS-DOS executable, MZ for MS-DOS"),
        (
            "mz-lzexe-90",
            packed(0x1c, b"LZ09"),
            "MS-DOS executable, MZ for MS-DOS, LZEXE v0.90 compressed",
        ),
        (
            "mz-lzexe-91",
            packed(0x1c, b"LZ91"),
            "MS-DOS executable, MZ for MS-DOS, LZEXE v0.91 compressed",
        ),
        (
            "mz-pklite",
            packed(0x1e, b"PKLITE Copr."),
            "MS-DOS executable, MZ for MS-DOS, Self-extracting PKZIP archive",
        ),
        (
            "ne",
            stub(ne::ne()),
            "MS-DOS executable, NE version 5 for MS Windows 1.x/2.x (real mode only) (EXE)",
        ),
        (
            "ne-os2",
            stub(ne::with_iterated(true)),
            "MS-DOS executable, NE version 5 for OS/2 1.x (EXE)",
        ),
        (
            "le",
            stub(linear::sample(false)),
            "MS-DOS executable, LE for MS Windows 0.00",
        ),
        (
            "lx",
            linear::sample(true),
            "MS-DOS executable, LX for OS/2 (EXE), Intel i386",
        ),
        (
            "pe32",
            console(32),
            "PE32 executable for MS Windows 0.00 (console), Intel i386",
        ),
        (
            "pe64",
            console(64),
            "PE32+ executable for MS Windows 0.00 (console), x86-64",
        ),
        (
            "pe64-signed",
            identity::signed_pe_with_overlay(64),
            "PE32+ executable for MS Windows 6.01 (console), x86-64, 2 sections",
        ),
        (
            "pe32-dotnet",
            identity::pe(32),
            "PE32 executable for MS Windows 6.01 (console), Intel i386 Mono/.Net assembly, 2 sections",
        ),
        (
            "elf32-big-object",
            elf::elf(32, true, 1),
            "ELF 32-bit MSB relocatable, Intel i386, version 1 (SYSV), not stripped",
        ),
        (
            "elf64-program",
            elf::elf(64, false, 2),
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, not stripped",
        ),
        (
            "elf64-shared",
            elf::elf(64, false, 3),
            "ELF 64-bit LSB shared object, x86-64, version 1 (SYSV), statically linked, not stripped",
        ),
        (
            "macho-x86-64",
            macho::main_entry(X86_64, false),
            "Mach-O 64-bit x86_64 subarchitecture=0 executable",
        ),
        (
            "macho-powerpc",
            macho::object(POWERPC, true, &[]),
            "Mach-O ppc object",
        ),
        (
            "macho-universal",
            macho::fat_objects(false, true),
            "Mach-O universal binary with 2 architectures: [x86_64 subarchitecture=0: Mach-O 64-bit x86_64 subarchitecture=0 object] [arm64: Mach-O 64-bit arm64 object]",
        ),
        (
            "png",
            png(),
            "PNG image data, 656 x 439, 8-bit/color RGB, non-interlaced",
        ),
        (
            "zip",
            zip(),
            "Zip archive data, made by v2.0 UNIX, extract using at least v2.0, last modified Dec 23 2026 10:20:30, uncompressed size 5, method=store",
        ),
        ("tar", tar(), "POSIX tar archive"),
        (
            "gzip",
            b"\x1f\x8b\x08\0\0\0\0\0\0\x03\x03\0\0\0\0\0\0\0\0\0".to_vec(),
            "gzip compressed data, from Unix, original size modulo 2^32 0",
        ),
        (
            "pdf",
            b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n1 0 obj\n".to_vec(),
            "PDF document, version 1.7",
        ),
        (
            "json",
            b"{\"a\": [1, 2, null]}\n".to_vec(),
            "JSON text data",
        ),
        (
            "json-lines",
            b"{\"a\": 1}\n{\"a\": 2}\n".to_vec(),
            "New Line Delimited JSON text data",
        ),
        (
            "csv",
            b"a,b,c\n1,2,3\n4,5,6\n7,8,9\n".to_vec(),
            "CSV ASCII text",
        ),
        ("ascii", b"hello\nworld\n".to_vec(), "ASCII text"),
        (
            "ascii-mixed-ends",
            b"a\r\nb\nc\r\n".to_vec(),
            "ASCII text, with CRLF, LF line terminators",
        ),
        (
            "ascii-long-line",
            long.into_bytes(),
            "ASCII text, with very long lines (400)",
        ),
        (
            "utf-8",
            "привет\n".as_bytes().to_vec(),
            "Unicode text, UTF-8 text",
        ),
        (
            "utf-8-bom",
            b"\xef\xbb\xbfhello\n".to_vec(),
            "Unicode text, UTF-8 (with BOM) text",
        ),
        (
            "utf-16",
            utf16,
            "Unicode text, UTF-16, little-endian text, with CRLF line terminators",
        ),
        ("latin-1", b"caf\xe9 au lait\n".to_vec(), "ISO-8859 text"),
        (
            "escapes",
            b"\x1b[1mbold\x1b[0m\n".to_vec(),
            "ASCII text, with escape sequences",
        ),
        (
            "shell",
            b"#!/bin/sh\necho hi\n".to_vec(),
            "POSIX shell script, ASCII text executable",
        ),
        (
            "python",
            b"#!/usr/bin/env python3\nimport os\n".to_vec(),
            "Python script, ASCII text executable",
        ),
        (
            "c-source",
            b"#include <stdio.h>\nint main(void) { return 0; }\n".to_vec(),
            "C source, ASCII text",
        ),
        (
            "html",
            b"<!DOCTYPE html>\n<html><body>x</body></html>\n".to_vec(),
            "HTML document, ASCII text",
        ),
        (
            "xml",
            b"<?xml version=\"1.0\"?>\n<a/>\n".to_vec(),
            "XML 1.0 document, ASCII text",
        ),
    ]
}

/// Link details and notes, which are not part of the rules.
fn elf_samples() -> Vec<(String, Vec<u8>, &'static str)> {
    let words = |values: &[u32]| -> Vec<u8> {
        values
            .iter()
            .flat_map(|value| value.to_le_bytes())
            .collect()
    };
    let program = Elf {
        interpreter: Some("/lib64/ld-linux-x86-64.so.2"),
        libraries: Some(&["libc.so.6"]),
        shared: true,
        pie: true,
        sections: true,
        ..Elf::default()
    };
    let mut kit = words(&[29]);
    kit.extend(b"r21e");
    kit.resize(68, 0);
    kit.extend(b"7075529");
    kit.resize(132, 0);
    let mut samples = vec![
        ("bare", Elf::default().image(), "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, no section header"),
        ("program", program.image(), "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2, stripped"),
        (
            "gnu-linux",
            Elf {
                symbols: true,
                notes: &[
                    ("GNU", 1, &words(&[0, 3, 2, 0])),
                    ("GNU", 3, &[0xa5; 20]),
                ],
                ..program
            }
            .image(),
            "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2, for GNU/Linux 3.2.0, BuildID[sha1]=a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5, not stripped",
        ),
        (
            "without-sections",
            Elf {
                sections: false,
                notes: &[
                    ("GNU", 3, &[0x5a; 16]),
                    ("GNU", 1, &words(&[1, 0, 2, 0])),
                ],
                ..program
            }
            .image(),
            "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), BuildID[md5/uuid]=5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a5a, for GNU/Hurd 0.2.0, dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2, no section header",
        ),
        (
            "static-pie",
            Elf {
                interpreter: None,
                libraries: Some(&[]),
                debug_info: true,
                notes: &[("GNU", 3, &[0x11; 8])],
                ..program
            }
            .image(),
            "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), static-pie linked, BuildID[xxHash]=1111111111111111, with debug_info, not stripped",
        ),
        (
            "library",
            Elf {
                interpreter: None,
                pie: false,
                notes: &[("GNU", 3, &[1, 2, 3, 4])],
                ..program
            }
            .image(),
            "ELF 64-bit LSB shared object, x86-64, version 1 (SYSV), dynamically linked, BuildID[unknown]=01020304, stripped",
        ),
        (
            "object",
            Elf {
                object: true,
                sections: true,
                symbols: true,
                ..Elf::default()
            }
            .image(),
            "ELF 64-bit LSB relocatable, x86-64, version 1 (SYSV), not stripped",
        ),
        (
            "go",
            Elf {
                sections: true,
                notes: &[("Go\0", 4, b"abc_123/def")],
                ..Elf::default()
            }
            .image(),
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, Go BuildID=abc_123/def, stripped",
        ),
        (
            "android",
            Elf {
                interpreter: Some("/system/bin/linker64"),
                notes: &[("Android", 1, &kit)],
                ..program
            }
            .image(),
            "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter /system/bin/linker64, for Android 29, built by NDK r21e (7075529), stripped",
        ),
        (
            "big-endian",
            Elf {
                big: true,
                notes: &[("OpenBSD", 1, &[0; 4])],
                ..program
            }
            .image(),
            "ELF 64-bit MSB pie executable, 64-bit PowerPC or cisco 7500, Unspecified or Power ELF V1 ABI, version 1 (SYSV), dynamically linked, interpreter /lib64/ld-linux-x86-64.so.2, for OpenBSD, stripped",
        ),
        (
            "empty-interpreter",
            Elf {
                interpreter: Some(""),
                ..program
            }
            .image(),
            "ELF 64-bit LSB pie executable, x86-64, version 1 (SYSV), dynamically linked, interpreter *empty*, stripped",
        ),
    ]
    .into_iter()
    .map(|(name, bytes, expected)| (format!("elf-{name}"), bytes, expected))
    .collect::<Vec<_>>();
    for (owner, version, expected) in [
        (
            "FreeBSD",
            1_400_097,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 14.0 (1400097), stripped",
        ),
        (
            "FreeBSD",
            1_302_001,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 13.2, stripped",
        ),
        (
            "FreeBSD",
            503_010,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 5.3.1, stripped",
        ),
        (
            "FreeBSD",
            491_000,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 4.10, stripped",
        ),
        (
            "FreeBSD",
            460_002,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 4.6.2, stripped",
        ),
        (
            "FreeBSD",
            451_000,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for FreeBSD 4.5.1, stripped",
        ),
        (
            "NetBSD",
            1_000_000_100,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for NetBSD 10.0.1, stripped",
        ),
        (
            "NetBSD",
            999_010_000,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for NetBSD 9.99.100, stripped",
        ),
        (
            "NetBSD",
            502_000_300,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for NetBSD 5.2.3, stripped",
        ),
        (
            "NetBSD",
            499_280_000,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for NetBSD 4.99ZB, stripped",
        ),
        (
            "NetBSD",
            199_905,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for NetBSD, stripped",
        ),
        (
            "DragonFly",
            600_400,
            "ELF 64-bit LSB executable, x86-64, version 1 (SYSV), statically linked, for DragonFly 6.0.400, stripped",
        ),
    ] {
        let image = Elf {
            sections: true,
            notes: &[(owner, 1, &words(&[version]))],
            ..Elf::default()
        };
        samples.push((format!("elf-{owner}-{version}"), image.image(), expected));
    }
    samples
}

fn all_samples() -> Vec<(String, Vec<u8>, &'static str)> {
    samples()
        .into_iter()
        .map(|(name, bytes, expected)| (name.to_owned(), bytes, expected))
        .chain(elf_samples())
        .collect()
}

fn identify(bytes: &[u8]) -> magic::FileType {
    let mut document = Document::new(MemorySource::new(bytes.to_vec()));
    let found = magic::identify(&mut document);
    if let Some(summary) = summary::summarize(&mut document) {
        assert!(!summary.facts.is_empty() || !summary.notes.is_empty());
    }
    assert!(!document.is_dirty());
    let mut kept = vec![0; bytes.len()];
    let count = document.read_at(FileOffset::new(0), &mut kept).unwrap();
    assert_eq!(&kept[..count], &bytes[..count]);
    found
}

#[test]
fn generated_files_are_described_as_file_does() {
    let folder = std::env::var_os("HIEWBIE_WRITE_IDENTIFY_SAMPLES").map(PathBuf::from);
    let mut wrong = Vec::new();
    for (name, bytes, expected) in all_samples() {
        if let Some(folder) = &folder {
            std::fs::write(folder.join(&name), &bytes).unwrap();
        }
        let found = identify(&bytes);
        assert_eq!(found.limit, None, "{name}");
        if found.description != expected {
            wrong.push(format!("{name}\t{}", found.description));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn damaged_files_always_get_an_answer() {
    for (name, bytes, _) in all_samples() {
        let step = (bytes.len() / 12).max(1);
        for length in (0..bytes.len().min(6)).chain((6..bytes.len()).step_by(step)) {
            let found = identify(&bytes[..length]);
            assert!(!found.description.is_empty(), "{name} cut at {length}");
        }
        for (at, value) in (0..bytes.len())
            .step_by(step)
            .zip([0xff, 0, 0x7f].into_iter().cycle())
        {
            let mut changed = bytes.clone();
            changed[at] = value;
            let found = identify(&changed);
            assert!(
                !found.description.is_empty() && !found.description.contains(char::is_control),
                "{name} with {value:#x} at {at}: {found:?}"
            );
        }
    }
}
