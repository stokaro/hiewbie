use super::*;
use hiewbie_decoder_guest::Status;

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
    let mut bytes = [0; SLOT];
    for (field, value) in bytes
        .as_chunks_mut::<4>()
        .0
        .iter_mut()
        .zip([a, b, c, 0x000fe200])
    {
        field.copy_from_slice(&value.to_le_bytes());
    }
    read(&bytes, 0x100, false)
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
