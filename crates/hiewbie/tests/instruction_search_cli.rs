use std::fs;
use std::path::Path;
use std::process::{Command, Output};

#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[allow(dead_code)]
#[path = "../../../tests/fixtures/symbol_images.rs"]
mod symbol_images;

fn search(path: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(args)
        .arg(path)
        .output()
        .unwrap()
}

fn matches(path: &Path, args: &[&str]) -> String {
    let output = search(path, args);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn h19_instruction_masks_report_physical_spans_and_honor_both_range_edges() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("masks.bin");
    let bytes: Vec<u8> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/h19-instruction-masks.json"
    ))
    .unwrap();
    fs::write(&source, &bytes).unwrap();
    let stamp = fs::metadata(&source).unwrap().modified().unwrap();
    let mut args = vec![
        "--raw",
        "--arch",
        "x86-16",
        "--search-instructions",
        "*ret*",
        "--search-limit",
        "8",
        "--search-range",
        "1:9",
    ];
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000001+1\nMatch FO 0000000000000003+3\nMatch FO 0000000000000007+1\n"
    );
    args[4] = "nop/ret*";
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000002+4\nMatch FO 0000000000000006+2\n"
    );
    args.push("--search-backward");
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000006+2\nMatch FO 0000000000000002+4\n"
    );
    args[8] = "2:5";
    assert_eq!(matches(&source, &args), "No match\n");
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), stamp);

    // A branch hint and the operand size have no name in the row.
    fs::write(
        &source,
        [0x2e, 0x74, 0x05, 0x3e, 0x75, 0x05, 0x66, 0xf3, 0xc3],
    )
    .unwrap();
    for (query, expected) in [
        ("jz*", "Match FO 0000000000000000+3\n"),
        ("jnz*/retn*", "Match FO 0000000000000003+6\n"),
    ] {
        let args = ["--raw", "--arch", "x86-32", "--search-instructions", query];
        assert_eq!(matches(&source, &args), expected, "{query}");
    }

    // it ne; movne r0, 1; push {r4, lr}; movs r0, 1
    let thumb = vec![0x18, 0xbf, 0x01, 0x20, 0x10, 0xb5, 0x01, 0x20];
    fs::write(&source, thumb).unwrap();
    for (query, expected) in [
        ("movne*", "Match FO 0000000000000002+2\n"),
        ("movs*", "Match FO 0000000000000006+2\n"),
        ("push*/movs*", "Match FO 0000000000000004+4\n"),
        ("push ?r4*", "Match FO 0000000000000004+2\n"),
    ] {
        let args = ["--raw", "--arch", "thumb", "--search-instructions", query];
        assert_eq!(matches(&source, &args), expected, "{query}");
    }

    for (fixture, query, expected) in [
        (
            vec![0x40, 0x41, 0x42, 0x43, 0x44, 0xc3],
            "inc*/inc*",
            "Match FO 0000000000000000+2\nMatch FO 0000000000000001+2\nMatch FO 0000000000000002+2\nMatch FO 0000000000000003+2\n",
        ),
        (
            vec![0x90; 36],
            "*",
            "Match FO 0000000000000000+15\nMatch FO 000000000000000F+15\nMatch FO 000000000000001E+6\n",
        ),
    ] {
        fs::write(&source, &fixture).unwrap();
        let stamp = fs::metadata(&source).unwrap().modified().unwrap();
        args[4] = query;
        assert_eq!(matches(&source, &args[..7]), expected);
        assert_eq!(fs::read(&source).unwrap(), fixture);
        assert_eq!(fs::metadata(&source).unwrap().modified().unwrap(), stamp);
    }
}

#[test]
fn instruction_search_cli_repeats_relative_sequences_in_both_directions() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("semantic-search.bin");
    let mut bytes = vec![0x90; 0x3f];
    bytes[0x11..0x17].copy_from_slice(&[0xe9, 0x6a, 0, 0, 0, 0xc3]);
    bytes[0x25..0x2b].copy_from_slice(&[0xe9, 0x56, 0, 0, 0, 0xc3]);
    bytes[0x39..0x3f].copy_from_slice(&[0xe9, 0x42, 0, 0, 0, 0xc3]);
    fs::write(&source, &bytes).unwrap();
    let original_mtime = fs::metadata(&source).unwrap().modified().unwrap();
    let mut args = vec![
        "--raw",
        "--arch",
        "x86-32",
        "--search-instructions",
        "jmp 80 / ret",
    ];

    assert_eq!(matches(&source, &args), "Match FO 0000000000000011+6\n");
    args.extend(["--search-limit", "8"]);
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000011+6\nMatch FO 0000000000000025+6\nMatch FO 0000000000000039+6\n"
    );
    args.push("--search-backward");
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000039+6\nMatch FO 0000000000000025+6\nMatch FO 0000000000000011+6\n"
    );
    args.extend(["--search-range", "11:2A"]);
    assert_eq!(matches(&source, &args), "Match FO 0000000000000011+6\n");
    assert_eq!(fs::read(&source).unwrap(), bytes);
    assert_eq!(
        fs::metadata(&source).unwrap().modified().unwrap(),
        original_mtime
    );
}

#[test]
fn instruction_search_cli_distinguishes_command_starts_and_byte_steps() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("embedded-opcode.bin");
    fs::write(&source, [0xb8, 0xc3, 0, 0, 0, 0x90, 0xc3]).unwrap();
    let mut args = vec![
        "--raw",
        "--arch",
        "x86-32",
        "--search-instructions",
        "ret",
        "--search-limit",
        "4",
    ];
    assert_eq!(matches(&source, &args), "Match FO 0000000000000006+1\n");
    args.push("--search-by-byte");
    assert_eq!(
        matches(&source, &args),
        "Match FO 0000000000000001+1\nMatch FO 0000000000000006+1\n"
    );
    args.extend(["--offset", "2", "--search-range", "2:6"]);
    assert_eq!(matches(&source, &args), "No match\n");
}

#[test]
fn instruction_search_cli_keeps_aarch64_virtual_targets_and_validates_input() {
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("arm64-branches.bin");
    let bytes = [0x1400_0008u32, 0xd65f_03c0, 0x1400_0006, 0xd65f_03c0]
        .into_iter()
        .flat_map(u32::to_le_bytes)
        .collect::<Vec<_>>();
    fs::write(&source, bytes).unwrap();
    assert_eq!(
        matches(
            &source,
            &[
                "--arch",
                "aarch64",
                "--base",
                "400000",
                "--search-instructions",
                "b 400020 / ret",
                "--search-limit",
                "2",
            ]
        ),
        "Match FO 0000000000000000+8\nMatch FO 0000000000000008+8\n"
    );
    assert_eq!(
        matches(
            &source,
            &[
                "--arch",
                "aarch64",
                "--base",
                "400000",
                "--search-instructions",
                "b 400020 / ret",
                "--search-backward",
                "--search-limit",
                "2",
            ]
        ),
        "Match FO 0000000000000008+8\nMatch FO 0000000000000000+8\n"
    );

    for (args, reason) in [
        (&["--search-by-byte"][..], "require --search-instructions"),
        (
            &["--search-instructions", "ret", "--search-limit", "65"],
            "from 1 to 64",
        ),
        (
            &["--search-instructions", "ret", "--search-range", ".0:10"],
            "file offsets",
        ),
        (
            &["--search-instructions", "ret", "--search-range", "0:11"],
            "beyond EOF",
        ),
        (
            &[
                "--search-instructions",
                "ret//ret",
                "--raw",
                "--arch",
                "x86-32",
            ],
            "empty item",
        ),
        (
            &["--search-instructions", "ret", "--raw", "--arch", "thumb"],
            "illegal instruction: ret",
        ),
        (
            &[
                "--search-instructions",
                "ret",
                "--raw",
                "--arch",
                "aarch64",
                "--endian",
                "big",
            ],
            "no assembler for this architecture and byte order",
        ),
    ] {
        let output = search(&source, args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        let stderr = String::from_utf8(output.stderr).unwrap();
        assert!(
            stderr
                .to_lowercase()
                .contains(reason.to_lowercase().as_str()),
            "{args:?}: {stderr}"
        );
    }
}

#[test]
fn instruction_search_cli_keeps_entry_branch_width_across_mapped_sections() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("mapped-near-search.exe");
    let mut image = symbol_images::pe64();
    // Two executable sections with a raw gap. Their preferred addresses
    // differ by 1000h, independently of their 200h file-offset difference.
    image[0x86..0x88].copy_from_slice(&2_u16.to_le_bytes());
    image[0xd0..0xd4].copy_from_slice(&0x3000_u32.to_le_bytes());
    image[0x108..0x188].fill(0);
    image[0x190..0x194].copy_from_slice(&0x100_u32.to_le_bytes());
    image[0x198..0x19c].copy_from_slice(&0x100_u32.to_le_bytes());
    image[0x1b0..0x1b6].copy_from_slice(b".more\0");
    for (offset, value) in [
        (0x1b8, 0x100_u32),
        (0x1bc, 0x2000),
        (0x1c0, 0x100),
        (0x1c4, 0x400),
        (0x1d4, 0x6000_0020),
    ] {
        image[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    image[0x200..0x500].fill(0xcc);
    image[0x210..0x217].copy_from_slice(&[0x0f, 0x84, 0xfa, 0x0f, 0, 0, 0xc3]);
    image[0x320..0x327].copy_from_slice(&[0x0f, 0x84, 0xea, 0x0e, 0, 0, 0xc3]);
    image[0x408..0x40f].copy_from_slice(&[0x0f, 0x84, 2, 0, 0, 0, 0xc3]);
    image[0x421..0x424].copy_from_slice(&[0x74, 0xed, 0xc3]);
    fs::write(&file, &image).unwrap();
    assert_eq!(
        matches(
            &file,
            &[
                "--search-instructions",
                "jz 140002010 / ret",
                "--entry",
                "--search-limit",
                "4",
            ]
        ),
        "Match FO 0000000000000210+7\nMatch FO 0000000000000408+7\n"
    );
    assert_eq!(fs::read(&file).unwrap(), image);
}

#[test]
fn instruction_search_cli_reports_checked_mappings_and_matches_over_a_read_step() {
    let directory = tempfile::tempdir().unwrap();
    let file = directory.path().join("mapped-aarch64.elf");
    let target = format!("b {:X} / nop", aarch64_images::ARM64_BASE + 0x18);
    for big_endian in [false, true] {
        let mut bytes = aarch64_images::arm64_elf(big_endian);
        // The extra tail and the file header are outside the executable mapping.
        bytes.extend([0xcc; 16]);
        fs::write(&file, &bytes).unwrap();
        for extra in [
            &["--entry"][..],
            &[],
            &["--search-backward"],
            &["--offset", "E0"],
        ] {
            let mut args = vec!["--search-instructions", &target];
            args.extend_from_slice(extra);
            assert_eq!(
                matches(&file, &args),
                "Match FO 0000000000000110+8\n",
                "{big_endian}, {extra:?}"
            );
        }
        assert_eq!(
            matches(
                &file,
                &["--search-instructions", &target, "--search-range", "0:100"]
            ),
            "No match\n"
        );
        assert_eq!(fs::read(&file).unwrap(), bytes);
    }

    let file = directory.path().join("instruction-across-step.bin");
    let offset = hiewbie_core::MAX_READ_BYTES - 3;
    let mut bytes = vec![0x90; offset + 6];
    bytes[offset..].copy_from_slice(&[0xe9, 0x7e, 0, 0, 0, 0xc3]);
    fs::write(&file, bytes).unwrap();
    assert_eq!(
        matches(
            &file,
            &[
                "--raw",
                "--arch",
                "x86-32",
                "--search-instructions",
                "jmp 10080 / ret"
            ]
        ),
        format!("Match FO {offset:016X}+6\n")
    );
}
