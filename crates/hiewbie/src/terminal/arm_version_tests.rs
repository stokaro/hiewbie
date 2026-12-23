//! The ARM architecture version in the Decode title, in its rows and in the
//! decoder window.
use super::*;
use hiewbie_core::instructions::ArmRevision;

const SIZES: [(u16, u16); 2] = [(80, 25), (100, 35)];

fn code(image: &[u8], mode: DecodeMode) -> Ui<MemorySource> {
    let mut app = ui(image);
    for command in [
        Command::SetRaw(true),
        Command::SetDecodeMode(Some(mode)),
        Command::SetMode(ViewMode::Code),
    ] {
        app.dispatch(command);
    }
    app
}

/// The title field between the state and the file position, and the rows
/// from the opcode bytes on.
fn shown(app: &mut Ui<MemorySource>, width: u16, height: u16) -> (String, Vec<String>) {
    let output = screen(app, width, height);
    let mut lines = output.lines();
    let title = lines.next().unwrap();
    let field = title.split("--------").nth(1).unwrap();
    let field = field.split('│').next().unwrap().trim().to_owned();
    let rows = lines
        .map(|line| line.chars().skip(12).collect::<String>().trim_end().into())
        .collect();
    (field, rows)
}

#[test]
fn the_decoder_window_steps_through_the_versions_shown_in_the_title() {
    // ldrd r2, r3, [r1, #8] is ARMv5TE; nop is ARMv6K; dmb sy is ARMv7.
    let arm = [
        [0xd8, 0x20, 0xc1, 0xe1],
        [0x00, 0xf0, 0x20, 0xe3],
        [0x5f, 0xf0, 0x7f, 0xf5],
    ]
    .concat();
    // sxth r0, r1 is ARMv6; mov.w r0, r1 is ARMv6T2.
    let thumb = [[0x08, 0xb2], [0x4f, 0xea], [0x01, 0x00]].concat();
    for (mode, image, titles) in [
        (
            DecodeMode::Arm,
            &arm,
            [
                "ARMv4T", "ARMv5T", "ARMv5TE", "ARMv5TEJ", "ARMv6", "ARMv6K", "ARMv6T2", "ARMv7",
                "ARMv8", "ARM",
            ],
        ),
        (
            DecodeMode::Thumb,
            &thumb,
            [
                "THM v4T", "THM v5T", "THM v5TE", "THMv5TEJ", "THM v6", "THM v6K", "THM v6T2",
                "THM v7", "THM v8", "THM",
            ],
        ),
    ] {
        for (width, height) in SIZES {
            let mut app = code(image, mode);
            assert_eq!(app.editor.arm_revision_override(), None);
            for (index, title) in titles.into_iter().enumerate() {
                control(&mut app, KeyCode::Char('a'));
                key(&mut app, KeyCode::F(5));
                key(&mut app, KeyCode::Esc);
                let revision = ArmRevision::ALL.get(index).copied();
                assert_eq!(app.editor.arm_revision_override(), revision);
                let (field, rows) = shown(&mut app, width, height);
                assert_eq!(field, format!("{title}     00000000"), "{width}x{height}");
                let supports = |version| revision.is_none_or(|revision| revision.includes(version));
                let expected = if mode == DecodeMode::Arm {
                    vec![
                        if supports(ArmRevision::V5TE) {
                            "D820C1E1                       ldrd        r2,r3,[r1,#8]"
                        } else {
                            "D820C1E1                       unsupported: requires ARMv5TE"
                        },
                        if supports(ArmRevision::V6K) || supports(ArmRevision::V6T2) {
                            "00F020E3                       nop"
                        } else {
                            "00F020E3                       msr         CPSR,#0"
                        },
                        if supports(ArmRevision::V7) {
                            "5FF07FF5                       dmb         sy"
                        } else if revision == Some(ArmRevision::V4T) {
                            "5FF07FF5                       db 0x5f, 0xf0, 0x7f, 0xf5 ;"
                        } else {
                            "5FF07FF5                       unsupported: requires ARMv7"
                        },
                    ]
                } else {
                    vec![
                        if supports(ArmRevision::V6) {
                            "08B2                           sxth        r0,r1"
                        } else {
                            "08B2                           unsupported: requires ARMv6"
                        },
                        if supports(ArmRevision::V6T2) {
                            "4FEA0100                       mov.w       r0,r1"
                        } else {
                            "4FEA "
                        },
                    ]
                };
                for (row, expected) in rows.iter().zip(expected) {
                    assert!(row.starts_with(expected), "{width} {title}: {row}");
                }
            }
            assert_unchanged(&mut app, image);
        }
    }
}

#[test]
fn rows_outside_a_version_keep_hiew_columns_and_fit_80_columns() {
    let words: [(u32, &str, &str); 10] = [
        // HIEW 8.63 reads A32 as ARMv5 and shows the first four like this.
        (0xe320_f000, "msr         CPSR,#0", "nop"),
        (0xe133_000e, "teq         r3,lr", "teq         r3,lr"),
        (
            0xe133_900e,
            "teq         r3,lr ; UNPREDICTABLE",
            "db 0x0e, 0x90, 0x33, 0xe1 ; A32 test",
        ),
        (
            0xe301_20ff,
            "unsupported: requires ARMv6T2",
            "movw        r2,#010FF",
        ),
        (0xee30_0a81, "vadd.f32    s0,s1,s2", "vadd.f32    s0,s1,s2"),
        // A mnemonic as wide as its column keeps one space.
        (
            0xeebe_0acc,
            "unsupported: requires ARMv7",
            "vcvt.s32.f32 s0,s0,#8",
        ),
        (
            0xf2f8_0f50,
            "unsupported: requires ARMv7",
            "vcvt.s32.f32 q8,q0,#8",
        ),
        (
            0xeeb7_0a00,
            "unsupported: requires ARMv7",
            "vmov.f32    s0,#1.0",
        ),
        (0xe100_0071, "unsupported: requires ARMv8", "hlt         1"),
        (
            0xee13_26a4,
            "cdp         p6,1,c2,c3,c4,5",
            "unsupported: not in ARMv8",
        ),
    ];
    let image: Vec<u8> = words.iter().flat_map(|row| row.0.to_le_bytes()).collect();
    for (width, height) in SIZES {
        let mut app = code(&image, DecodeMode::Arm);
        for (revision, column) in [(ArmRevision::V5TE, 0), (ArmRevision::V8, 1)] {
            app.dispatch(Command::SetArmRevision(Some(revision)));
            let (_, rows) = shown(&mut app, width, height);
            for (row, (_, old, new)) in rows.iter().zip(words) {
                let expected = [old, new][column];
                let text = row[31..].trim_end();
                if expected.starts_with("db ") {
                    assert!(text.starts_with(expected), "{width} {revision}: {text}");
                } else {
                    assert_eq!(text, expected, "{width} {revision}");
                }
            }
        }
        assert_unchanged(&mut app, &image);
    }
}

#[test]
fn a_narrow_title_leaves_the_version_out() {
    for (mode, short) in [(DecodeMode::Arm, "ARM"), (DecodeMode::Thumb, "THM")] {
        let mut app = code(&[0; 8], mode);
        for revision in ArmRevision::ALL {
            app.dispatch(Command::SetArmRevision(Some(revision)));
            let output = screen(&mut app, 15, 12);
            let title = output.lines().next().unwrap();
            assert!(title.contains(&format!("{short} 0000")), "{title}");
        }
    }
}
