use super::*;
use hiewbie_decoder_guest::Status;

#[test]
fn previews_stop_after_a_transfer_even_if_it_has_no_static_target() {
    let mut bytes = [0; 3 * SLOT];
    for slot in bytes.as_chunks_mut::<SLOT>().0 {
        slot[..2].copy_from_slice(&0x7918u16.to_le_bytes());
    }
    assert!(first_block(&bytes) >= 3);
    for op in [0x7947u16, 0x1947, 0x7943, 0x794d, 0x7950] {
        bytes[SLOT..SLOT + 2].copy_from_slice(&op.to_le_bytes());
        assert_eq!(first_block(&bytes), 2);
        assert_eq!(first_block(&bytes[SLOT..]), 1);
        assert!(first_block(&bytes[..2 * SLOT - 1]) >= 2);
    }
}

fn read(bytes: &[u8], address: u64, big_endian: bool) -> Instruction {
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile: None,
        big_endian,
    };
    let mut out = Instruction::new();
    decode(&code, &mut out);
    out
}

fn form(a: u32, b: u32, c: u32) -> Instruction {
    scheduled(a, b, c, 0x000fe200)
}

fn scheduled(a: u32, b: u32, c: u32, control: u32) -> Instruction {
    let mut bytes = [0; SLOT];
    for (field, value) in bytes
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([a, b, c, control])
    {
        field.copy_from_slice(&value.to_le_bytes());
    }
    read(&bytes, 0x100, false)
}

#[test]
fn all_checked_in_code_sections_keep_their_slots_and_edges() {
    // The full reference comparison needs the offline CUDA tools. These
    // inputs and their measured branch pairs are also available in CI.
    let paths = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
    let calls = include_bytes!("../../../tests/fixtures/gpu/sample.cubin");
    let arrays = include_bytes!("../../../tests/fixtures/gpu/arrays.cubin");
    let lanes = include_bytes!("../../../tests/fixtures/gpu/lanes.cubin");
    let mut edges = Vec::new();
    for (start, code) in [
        (0x880, &paths[0x880..0xa00]),
        (0xa00, &paths[0xa00..0xd00]),
        (0xb00, &calls[0xb00..0xc00]),
        (0xc00, &calls[0xc00..0xd00]),
        (0xd00, &calls[0xd00..0xe80]),
        (0x900, &arrays[0x900..0xa80]),
        (0xa80, &arrays[0xa80..0xc80]),
        (0xd80, &lanes[0xd80..0xf00]),
        (0xf00, &lanes[0xf00..0x1380]),
        (0x1380, &lanes[0x1380..0x1580]),
        (0x1580, &lanes[0x1580..0x1780]),
    ] {
        for (i, slot) in code.chunks(SLOT).enumerate() {
            let pc = start + (i * SLOT) as u64;
            let out = read(slot, pc, false);
            assert_eq!(out.status(), Status::Ok, "{pc:X}");
            assert_eq!(out.length(), SLOT, "{pc:X}");
            for &(kind, target) in out.targets() {
                edges.push((pc, kind, target));
            }
        }
    }
    assert_eq!(
        edges,
        [
            (0x930, Kind::Jump, 0x930),
            (0xac0, Kind::Branch, 0xb80),
            (0xb70, Kind::Branch, 0xaf0),
            (0xb90, Kind::Branch, 0xc00),
            (0xc10, Kind::Branch, 0xc50),
            (0xc70, Kind::Jump, 0xc70),
            (0xb50, Kind::Jump, 0xb50),
            (0xc20, Kind::Jump, 0xc20),
            (0xdc0, Kind::Jump, 0xdc0),
            (0x9f0, Kind::Jump, 0x9f0),
            (0xbb0, Kind::Jump, 0xbb0),
            (0xe40, Kind::Jump, 0xe40),
            (0xfe0, Kind::Branch, 0x1290),
            (0x1050, Kind::Branch, 0x1180),
            (0x1170, Kind::Branch, 0x1070),
            (0x1190, Kind::Branch, 0x1240),
            (0x1250, Kind::Branch, 0x1290),
            (0x12b0, Kind::Jump, 0x12b0),
            (0x14e0, Kind::Jump, 0x14e0),
            (0x16b0, Kind::Jump, 0x16b0),
        ]
    );
}

#[test]
fn branches_use_the_requested_position_and_the_correct_kind() {
    let image = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
    let bytes = &image[0xb70..0xb80];
    for (at, to) in [
        (0xb70, 0xaf0),
        (0x170, 0xf0),
        (0x1_0000_0170, 0x1_0000_00f0),
    ] {
        let out = read(bytes, at, false);
        assert_eq!(out.targets(), &[(Kind::Branch, to)]);
        assert_eq!(out.length(), SLOT);
        assert!(out.text().starts_with("@P1 BRA "));
    }
    for p in 0..16 {
        let out = form(0x947 | p << 12, 4, 0x0380_0000);
        let kind = if p == 7 { Kind::Jump } else { Kind::Branch };
        assert_eq!(out.targets(), &[(kind, 0x510)]);
    }
    assert_eq!(form(0xe947, 4, 0x0380_0000).text(), "@!P6 BRA 0x510");
    assert_eq!(form(0x094d, 0, 0x0380_0000).text(), "@P0 EXIT");
}

#[test]
fn unsupported_bits_partial_words_and_bad_addresses_keep_their_bytes() {
    let image = include_bytes!("../../../tests/fixtures/gpu/sass-sm90.cubin");
    let bytes = &image[0xb70..0xb80];
    for n in 1..16 {
        let out = read(&bytes[..n], 0xb70, false);
        assert_eq!(out.status(), Status::Truncated);
        assert_eq!(out.length(), n);
        assert!(out.targets().is_empty());
    }
    for out in [
        read(&[0xff; SLOT], 0, false),
        read(&[0; SLOT], 0, false),
        read(bytes, 0xb70, true),
        read(bytes, 0xb71, false),
        read(bytes, u64::MAX - 15, false),
        read(bytes, 0, false),
        form(0x7947, 4, 0x0383_ffff),
        form(0x17947, 4, 0x0380_0000),
        form(0x7947, 3, 0x0380_0000),
        form(0x7943, 1, 0x03c0_0000),
    ] {
        assert_eq!(out.status(), Status::Unknown);
        assert_eq!(out.length(), SLOT);
        assert!(out.targets().is_empty());
        assert_eq!(out.text(), "");
    }
}

#[test]
fn absolute_calls_display_the_stored_operand_without_a_file_target() {
    for (a, b, c, text) in [
        (0x7943, 0, 0x03c0_0000, "CALL.ABS.NOINC 0x0"),
        (0x47943, 0, 0x03c0_0000, "CALL.ABS.NOINC 0x10"),
        (0x7943, 4, 0x03c0_0000, "CALL.ABS.NOINC 0x400"),
        (0x7943, 0, 0x03c0_0001, "CALL.ABS.NOINC 0x10000000000"),
    ] {
        let out = form(a, b, c);
        assert_eq!(out.text(), text);
        assert!(out.targets().is_empty());
    }
}

#[test]
fn reuse_and_predicate_fields_are_independent() {
    for (a, b, c, text) in [
        (
            0x04037c10,
            5,
            0x08ffe4ff,
            "IADD3.X R3,R4.reuse,UR5,RZ,P1,!PT",
        ),
        (0x00027c10, 4, 0x0ff3e0ff, "IADD3 R2,P1,R0.reuse,UR4,RZ"),
        (0x00047819, 2, 0x6ff, "SHF.L.U32 R4,R0.reuse,0x2,RZ"),
        (
            0x04009824,
            4,
            0x078e00ff,
            "@!P1 IMAD.SHL.U32 R0,R4.reuse,0x4,RZ",
        ),
        (0x07008210, 4, 0x07ffe0ff, "@!P0 IADD3 R0,R7.reuse,R4,RZ"),
        (
            0x06ff7812,
            1,
            0x0782c0ff,
            "LOP3.LUT P1,RZ,R6.reuse,0x1,RZ,0xc0,!PT",
        ),
    ] {
        assert_eq!(scheduled(a, b, c, 0x040fe200).text(), text);
        assert_eq!(
            scheduled(a, b, c, 0x020fe200).text(),
            text.replace(".reuse", "")
        );
        assert_eq!(scheduled(a, b, c, 0x080fe200).status(), Status::Unknown);
    }
}

#[test]
fn unmeasured_modifiers_do_not_produce_an_instruction() {
    for out in [
        scheduled(0x7918, 0, 0, 0x040fe200),
        form(0x00007b1d, 0, 0x00010001),
        form(0x00037919, 0, 0x2201),
        form(0x04027221, 6, 0x400),
        form(0x04027221, 0x100, 0x200),
        form(0x04027c20, 64, 0x08400000),
        form(0x04037c10, 5, 0x08ffe5ff),
        form(0x04007824, 4, 0x078e10ff),
    ] {
        assert_eq!(out.status(), Status::Unknown);
        assert_eq!(out.length(), SLOT);
        assert!(out.targets().is_empty());
        assert_eq!(out.text(), "");
    }
}

#[test]
fn fields_control_the_operands() {
    // Additional field combinations checked with the offline reference.
    for (a, b, c, text) in [
        (
            0x02347812,
            0x33,
            0x0780c0ff,
            "LOP3.LUT P0,R52,R2,0x33,RZ,0xc0,!PT",
        ),
        (
            0x0000781c,
            0,
            0x03f0e270,
            "PLOP3.LUT P0,PT,PT,PT,PT,0x10,0x0",
        ),
        (0x04087290, 0x0a, 0x0fffe006, "UIADD3 UR8,UR4,UR10,UR6"),
        (
            0x0408f290,
            0x0a,
            0x0fffe006,
            "@!UPT UIADD3 UR8,UR4,UR10,UR6",
        ),
        (
            0x06087890,
            0xffffffff,
            0x0fffe03f,
            "UIADD3 UR8,UR6,-0x1,URZ",
        ),
        (0x02047890, 0x5, 0x0fffe03f, "UIADD3 UR4,UR2,0x5,URZ"),
        (0x06007c0c, 0x2, 0x0bf01270, "ISETP.LT.AND P0,PT,R6,UR2,PT"),
        (
            0x07007c0c,
            0x5,
            0x0bf06070,
            "ISETP.GE.U32.AND P0,PT,R7,UR5,PT",
        ),
        (0x04097824, 0x1, 0x078e0206, "IMAD.IADD R9,R4,0x1,R6"),
        (0x0707b824, 1, 0x078e0208, "@!P3 IMAD.IADD R7,R7,0x1,R8"),
        (0x0000720c, 5, 0x03f06070, "ISETP.GE.U32.AND P0,PT,R0,R5,PT"),
        (0x0000780c, 3, 0x03f44270, "ISETP.GT.AND P2,PT,R0,0x3,PT"),
        (0x06ff7812, 1, 0x078ec0ff, "LOP3.LUT RZ,R6,0x1,RZ,0xc0,!PT"),
        (0x04027810, 16, 0x07ffe0ff, "IADD3 R2,R4,0x10,RZ"),
        (0x04047810, 16, 0x07f7e0ff, "IADD3 R4,P3,R4,0x10,RZ"),
        (0xff057224, 255, 0x018e0605, "IMAD.X R5,RZ,RZ,R5,P3"),
        (0xff057224, 255, 0x078e0006, "IMAD.MOV.U32 R5,RZ,RZ,R6"),
        (0x04047827, 4, 0x078e00ff, "IMAD.HI.U32 R4,R4,0x4,RZ"),
        (0x00007202, 0xff, 0xf00, "MOV R0,RZ"),
        (0x00037919, 0, 0x2200, "S2R R3,SR_TID.Y"),
        (0x00037919, 0, 0x2300, "S2R R3,SR_TID.Z"),
        (0x00007b1d, 0, 0x10000, "BAR.SYNC.DEFER_BLOCKING 0x0"),
        (0x05057221, 6, 0x100, "FADD R5,-R5,R6"),
        (0x06077221, 0x800000ff, 0x200, "FADD R7,|R6|,-RZ"),
        (0x04027221, 0x80000006, 0x300, "FADD R2,-|R4|,-R6"),
        (0x05067c20, 8, 0x08400000, "FMUL R6,R5,UR8"),
        (0x00057802, 0xff, 0xf00, "MOV R5,0xff"),
        (0x18007950, 0, 0x03e00000, "RET.ABS.NODEC R24 0x0"),
        (
            0x08007986,
            0x100b,
            0x0c101924,
            "STG.E desc[UR36][R8.64+0x10],R11",
        ),
        (
            0x08067981,
            0x1024,
            0x0c1f5900,
            "LDG.E.STRONG.SYS R6,desc[UR36][R8.64+0x10]",
        ),
    ] {
        assert_eq!(form(a, b, c).text(), text);
    }
}
