//! The `opcode-table` example: a decoder whose instruction set is a text file
//! of the user.

use hiewbie_core::extensions::{Artifact, Descriptor};
use hiewbie_core::instructions::{ContributedStatus, MAX_DECODER_CONFIG_BYTES, TargetKind};

use super::microcode::{configure, decode};
use super::*;

const PLUGIN: &[u8] = include_bytes!("../../../../examples/plugins/opcode-table/opcode-table.hxe");
const TOY: &str = "\
# Toy 16: one 16-bit word for each instruction.
name Toy 16
record 2 big

FFFF 0000 nop
F000 1000 ldi r{8:4}, {x0:8}
FF00 2000 add r{4:4}, r{0:4}
F000 4000 jmp {@0:12}
";

fn manifest() -> AnalysisManifest {
    let Descriptor::Analysis(manifest) = Artifact::parse(PLUGIN).unwrap().descriptor else {
        panic!("expected a plugin");
    };
    *manifest
}

fn plugin() -> Plugin {
    Plugin::load(PLUGIN, &manifest()).unwrap()
}

#[test]
fn the_first_line_that_describes_a_record_gives_its_text() {
    let plugin = plugin();
    let setup = configure(&plugin, TOY).unwrap();
    assert_eq!((&setup.title[..], setup.record), ("Toy 16", 2));
    // The window starts at record 3, so record 5 is two records behind it.
    let bytes = [0, 0, 0x1a, 0xff, 0x20, 0x1f, 0x40, 5, 0x50, 0, 0x10];
    let rows = decode(&plugin, &setup, &bytes, 3);
    let texts: Vec<_> = rows.iter().map(|row| &row.text[..]).collect();
    assert_eq!(
        texts,
        ["nop", "ldi r10, 0xff", "add r1, r15", "jmp 0x1004", "", ""]
    );
    let targets: Vec<_> = rows[3]
        .targets
        .iter()
        .map(|target| (target.kind, target.address.get()))
        .collect();
    assert_eq!(targets, [(TargetKind::Jump, 0x1004)]);
    assert_eq!(rows[4].status, ContributedStatus::Unknown);
    assert_eq!(rows[5].status, ContributedStatus::Truncated);

    // The low byte comes first unless the table says otherwise.
    for order in ["record 2", "record 2 little"] {
        let setup = configure(&plugin, &TOY.replace("record 2 big", order)).unwrap();
        let rows = decode(&plugin, &setup, &[0xff, 0x1a], 0);
        assert_eq!(rows[0].text, "ldi r10, 0xff");
    }
    // A record of eight bytes uses all bits.
    let wide = "name Wide\nrecord 8 big\nF000000000000000 F000000000000000 mov {0:60}, {x0:60}\n";
    let setup = configure(&plugin, wide).unwrap();
    let rows = decode(&plugin, &setup, &[0xff; 8], 0);
    assert_eq!(rows[0].text, "mov 1152921504606846975, 0xfffffffffffffff");
}

/// #1368: one such record stopped the decoder for the whole file.
#[test]
fn a_jump_that_leaves_the_address_space_has_no_target() {
    let plugin = plugin();
    let table = "name Toy VM\nrecord 8 big\n\
                 FF00000000000000 0000000000000000 halt\n\
                 FF00000000000000 1000000000000000 push {x0:32}\n\
                 FF00000000000000 2000000000000000 jmp {@0:32}\n\
                 FF00000000000000 3000000000000000 far {@0:56}\n";
    let setup = configure(&plugin, table).unwrap();
    let bytes: Vec<u8> = [
        0x1000_0000_0000_0005_u64,
        0x2000_0000_0000_0003,
        0x2000_0000_ffff_ffff,
        0x30ff_ffff_ffff_ffff,
        0x1000_0000_0000_0007,
        0,
    ]
    .into_iter()
    .flat_map(u64::to_be_bytes)
    .collect();
    let rows = decode(&plugin, &setup, &bytes, 0);
    let known = |row: &hiewbie_core::instructions::ContributedInstruction| {
        row.status == ContributedStatus::Decoded
    };
    assert!(rows.iter().all(known), "{rows:?}");
    let targets: Vec<usize> = rows.iter().map(|row| row.targets.len()).collect();
    assert_eq!(targets, [0, 1, 0, 0, 0, 0]);
    assert!(rows[2].text.starts_with("jmp 0x"), "{}", rows[2].text);
    assert_eq!(rows[4].text, "push 0x7");
    assert_eq!(rows[5].text, "halt");
}

#[test]
fn a_wrong_table_names_its_line() {
    let plugin = plugin();
    let sixty = "x".repeat(60);
    for (table, reason) in [
        ("", "The table has no name line"),
        ("name A", "The table has no record line"),
        (
            "name A\nFF 1 x",
            "Line 2: the record line comes before the instructions",
        ),
        (
            "name A\n\nrecord 9",
            "Line 3: a record line has 1 to 8 bytes, and big or little",
        ),
        (
            "name A\nrecord 1\n1FF 0 x",
            "Line 3: needs a mask and a value, in hexadecimal and not longer than a record",
        ),
        (
            "name A\nrecord 1\nF0 1 x",
            "Line 3: the value has bits that are not in the mask",
        ),
        (
            "name A\nrecord 1\nF0 10",
            "Line 3: the text of the instruction is missing",
        ),
        (
            "name A\nrecord 1\nF0 10 x {5:4}",
            "Line 3: a field is {shift:width}, {xshift:width} or {@shift:width} in a record",
        ),
        (
            "name A\nrecord 1\nF0 10 x {0:4",
            "Line 3: a brace without its pair",
        ),
        (
            "name \u{e9}",
            "Line 1: only ASCII text without tabs, except in a comment",
        ),
        (
            &format!("name {sixty}y"),
            "Line 1: a name has 1 to 60 characters",
        ),
        (
            &format!("name A\nrecord 8\n0 0 {sixty} {{@0:8}}, {{0:8}}"),
            "Line 3: a row could have more than 80 characters",
        ),
    ] {
        assert_eq!(configure(&plugin, table).unwrap_err(), reason, "{table}");
    }
}

/// The most instructions that a table can have. Only the last one describes
/// a zero.
fn largest() -> String {
    let mut table = String::from("name Large\nrecord 1\n");
    for _ in 1..1024 {
        table.push_str("FF 1 never\n");
    }
    table.push_str("FF 0 zero\n");
    table
}

#[test]
fn the_largest_table_decodes_and_counts_within_the_budget() {
    let plugin = plugin();
    let large = largest();
    let setup = configure(&plugin, &large).unwrap();
    let rows = decode(&plugin, &setup, &[0; 64], 0);
    assert_eq!(rows.len(), 64);
    assert_eq!(rows[63].text, "zero");
    assert_eq!(
        configure(&plugin, &format!("{large}FF 0 more\n")).unwrap_err(),
        "Line 1027: a table has at most 1024 instructions"
    );
    // A comment fills the file up to the limit.
    let full = format!("{large}#{}", " ".repeat(MAX_DECODER_CONFIG_BYTES));
    let full = &full[..MAX_DECODER_CONFIG_BYTES];
    assert_eq!(configure(&plugin, full), Ok(setup));

    let report = usage(&plugin, &large, &[0; 65536]);
    assert_eq!(
        report.message.as_deref(),
        Some("Large: 0 of 4096 records have no line in the table")
    );
    assert_eq!(report.view.len(), 1025);
    assert_eq!(report.view[1024].text, "4096  zero");
}

fn usage(plugin: &Plugin, table: &str, bytes: &[u8]) -> Report {
    let mut editor = editor(bytes.to_vec());
    let given = Given {
        arguments: vec![table.as_bytes().to_vec()],
        ..Given::default()
    };
    let Started { mut analysis, .. } = start(plugin, &manifest(), &mut editor, given).unwrap();
    analysis
        .run(&AtomicBool::new(false), &mut |offset, out: &mut [u8]| {
            let at = offset as usize;
            out.copy_from_slice(&bytes[at..at + out.len()]);
            Ok(())
        })
        .unwrap()
}

#[test]
fn the_command_counts_the_records_of_each_line() {
    let plugin = plugin();
    // Two nop, one ldi, one unknown word, one jmp and an odd byte.
    let report = usage(
        &plugin,
        TOY,
        &[0, 0, 0x1a, 0xff, 0x50, 0, 0, 0, 0x40, 5, 0x10],
    );
    let rows: Vec<_> = report
        .view
        .iter()
        .map(|row| (&row.text[..], row.link))
        .collect();
    assert_eq!(
        rows,
        [
            ("1     no line of the table", Some((4, 2))),
            ("2     nop", Some((0, 2))),
            ("1     ldi r{8:4}, {x0:8}", Some((2, 2))),
            ("0     add r{4:4}, r{0:4}", None),
            ("1     jmp {@0:12}", Some((8, 2))),
        ]
    );
    assert_eq!(
        report.message.as_deref(),
        Some("Toy 16: 1 of 5 records have no line in the table")
    );
    // The command says what is wrong with a table too.
    let wrong = usage(&plugin, "name A", b"bytes");
    assert_eq!(
        wrong.message.as_deref(),
        Some("The table has no record line")
    );
    assert!(wrong.view.is_empty());
}
