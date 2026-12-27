use iced_x86::{Decoder, DecoderOptions, Mnemonic, Register};

use super::*;
use DecodeMode::{X86_16, X86_32, X86_64};

fn at(source: &str, mode: DecodeMode, address: u64) -> Result<Vec<Vec<u8>>, AssemblyError> {
    assemble_x86(
        source,
        mode,
        Endian::Little,
        VirtualAddress::new(address),
        |_| None,
    )
}

/// Code shows the address that a RIP operand means, with a dot beside file
/// offsets.
#[test]
fn a_high_address_without_registers_is_relative_to_rip() {
    const IP: u64 = 0x1_4000_1000;
    for (source, expected) in [
        ("mov ecx,[00000001`40002010]", "8B 0D 0A 10 00 00"),
        ("mov ecx,[.1`40002010]", "8B 0D 0A 10 00 00"),
        ("mov ecx,[.140000FF0]", "8B 0D EA FF FF FF"),
        ("cmp d,[1`40002010],5", "83 3D 09 10 00 00 05"),
        ("mov ecx,fs:[1`40002010]", "64 8B 0D 09 10 00 00"),
        ("mov ecx,[2010]", "8B 0C 25 10 20 00 00"),
        ("mov ecx,[.2010]", "8B 0C 25 10 20 00 00"),
    ] {
        assert_eq!(
            at(source, X86_64, IP).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }
    for source in ["mov ecx,[2`40002010]", "mov ecx,[rax+140002010]"] {
        let result = at(source, X86_64, IP);
        assert!(
            matches!(result, Err(AssemblyError::OutOfRange(_))),
            "{source}"
        );
    }
    assert!(at("mov ecx,[.]", X86_64, IP).is_err());
    // The mark is a dot, and `VA` is no other form of it.
    assert!(at("mov ecx,[VA 2010]", X86_64, IP).is_err());
    assert!(at("mov ecx,[1`40002010]", X86_32, 0x1000).is_err());
}

/// A number of more than 16 bits has only an encoding with a prefix.
#[test]
fn sixteen_bit_code_takes_numbers_of_32_bits() {
    for (source, expected) in [
        ("mov al,[201024]", "67 A0 24 10 20 00"),
        ("mov [201024],bl", "67 88 1D 24 10 20 00"),
        ("mov ax,es:[201024]", "26 67 A1 24 10 20 00"),
        ("inc b,[201024]", "67 FE 05 24 10 20 00"),
        ("push 20102405", "66 68 05 24 10 20"),
        ("jmpf 0008:00100000", "66 EA 00 00 10 00 08 00"),
        ("callf 0008:00100000", "66 9A 00 00 10 00 08 00"),
        // The usual sizes for shorter numbers.
        ("mov al,[1024]", "A0 24 10"),
        ("push 2405", "68 05 24"),
        ("jmpf 0008:1000", "EA 00 10 08 00"),
    ] {
        assert_eq!(
            at(source, X86_16, 0x100).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }
    for source in ["mov al,[100000000]", "push 100000000", "jmp 100000"] {
        let result = at(source, X86_16, 0x100);
        assert!(
            matches!(result, Err(AssemblyError::OutOfRange(_))),
            "{source} {result:?}"
        );
    }
}

/// Expected bytes from the Intel and AMD instruction references.
#[test]
fn system_and_sse4a_instructions_have_their_encodings() {
    for (source, expected) in [
        ("wrmsr", "0F 30"),
        ("rdmsr", "0F 32"),
        ("rdpmc", "0F 33"),
        ("rsm", "0F AA"),
        ("getsec", "0F 37"),
        ("femms", "0F 0E"),
        ("vmcall", "0F 01 C1"),
        ("vmlaunch", "0F 01 C2"),
        ("vmread [rbx],rax", "0F 78 03"),
        ("vmwrite rax,[rbx]", "0F 79 03"),
        ("cldemote [rax]", "0F 1C 00"),
        ("prefetchw [rax]", "0F 0D 08"),
        ("tzcnt eax,ecx", "F3 0F BC C1"),
        ("extrq xmm1,4,8", "66 0F 78 C1 04 08"),
        ("extrq xmm1,xmm2", "66 0F 79 CA"),
        ("insertq xmm1,xmm2,4,8", "F2 0F 78 CA 04 08"),
        ("movntss [rax],xmm1", "F3 0F 2B 08"),
        ("movntsd [rax],xmm1", "F2 0F 2B 08"),
        ("maskmovq mm0,mm1", "0F F7 C1"),
        ("maskmovdqu xmm1,xmm2", "66 0F F7 CA"),
        ("repne movsb", "F2 A4"),
        ("repne stosd", "F2 AB"),
    ] {
        assert_eq!(
            at(source, X86_64, 0x1000).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }
    // Both far returns of 64-bit code have the same name.
    assert_eq!(
        at("retf", X86_64, 0x1000).unwrap(),
        [bytes("CB"), bytes("48 CB")]
    );
    assert_eq!(
        at("retf 10", X86_64, 0x1000).unwrap(),
        [bytes("CA 10 00"), bytes("48 CA 10 00")]
    );
}

/// #1582: Decode shows every segment prefix, so its rows can be typed again.
#[test]
fn a_typed_segment_gives_the_prefix_that_decode_shows() {
    let mut checked = 0;
    for row in include_str!("../../../../tests/fixtures/x86-segment-prefixes-hiew-8.63.tsv")
        .lines()
        .filter(|row| !row.starts_with('#'))
    {
        let [bits, address, hex, text]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        if !text.contains("s:[") {
            continue;
        }
        let mode: DecodeMode = format!("x86-{bits}").parse().unwrap();
        let address = u64::from_str_radix(address, 16).unwrap();
        let operand = |bytes: &[u8]| {
            let decoded =
                Decoder::with_ip(mode.bitness(), bytes, address, DecoderOptions::NONE).decode();
            (
                decoded.mnemonic(),
                decoded.segment_prefix(),
                if decoded.is_ip_rel_memory_operand() {
                    Register::None
                } else {
                    decoded.memory_base()
                },
                decoded.memory_index(),
                decoded.memory_displacement64(),
            )
        };
        let source = text.replace('`', "");
        let encodings = at(&source, mode, address).unwrap_or_else(|error| panic!("{row}: {error}"));
        let stored = operand(&compact_bytes(hex));
        for encoding in &encodings {
            assert_eq!(operand(encoding), stored, "{row}: {encoding:02X?}");
        }
        checked += 1;
    }
    assert!(checked > 400, "{checked}");
}

#[test]
fn dollar_in_assembly_is_the_current_instruction_address() {
    assert_eq!(at("jmps $", X86_32, 0x1000).unwrap(), [bytes("EB FE")]);
    assert_eq!(
        at("mov eax,$", X86_32, 0x1234).unwrap()[0],
        bytes("B8 34 12 00 00")
    );
    assert_eq!(
        at("mov eax,$", X86_32, 0x5678).unwrap()[0],
        bytes("B8 78 56 00 00")
    );
    assert_eq!(
        assemble(
            "b $",
            DecodeMode::Aarch64,
            Endian::Little,
            VirtualAddress::new(0x1000),
            |_| None,
        )
        .unwrap(),
        [bytes("00 00 00 14")]
    );
    // After `@` it is the name of a symbol.
    let named = |source| {
        assemble(
            source,
            X86_32,
            Endian::Little,
            VirtualAddress::new(0x1000),
            |name| (name == "$").then_some(VirtualAddress::new(0x1010)),
        )
    };
    assert_eq!(named("jmps $").unwrap(), [bytes("EB FE")]);
    assert_eq!(named("jmps @$").unwrap(), [bytes("EB 0E")]);
}

fn compact_bytes(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(&text[start..start + 2], 16).unwrap())
        .collect()
}

fn bytes(text: &str) -> Vec<u8> {
    text.split_ascii_whitespace()
        .map(|byte| u8::from_str_radix(byte, 16).unwrap())
        .collect()
}

#[test]
fn h20_x86_quotes_pack_the_first_byte_as_the_most_significant_digit() {
    for (mode, source, expected) in [
        (X86_16, r#"mov ax,"AB""#, "B8 42 41"),
        (X86_16, r#"mov ax,[bx+"AB"]"#, "8B 87 42 41"),
        (X86_32, r#"mov eax,"sign""#, "B8 6E 67 69 73"),
        (X86_32, r#"mov eax,"""#, "B8 00 00 00 00"),
        (X86_32, r#"mov eax,"ABC""#, "B8 43 42 41 00"),
        (X86_32, r#"mov eax,"AB"+1"#, "B8 43 41 00 00"),
        (X86_32, r#"mov eax,"A,+;" ; note"#, "B8 3B 2B 2C 41"),
        (X86_32, "mov eax,'sign'", "B8 73 69 67 6E"),
        (
            X86_64,
            r#"mov rax,"ABCDEFGH""#,
            "48 B8 48 47 46 45 44 43 42 41",
        ),
        (X86_64, r#"mov eax,"AB"-1"#, "B8 41 41 00 00"),
    ] {
        assert_eq!(at(source, mode, 0).unwrap()[0], bytes(expected), "{source}");
    }
    for source in [r#"mov eax,"A""B""#, r#"mov eax,"AB"#, "mov eax,''"] {
        assert_eq!(
            at(source, X86_32, 0),
            Err(AssemblyError::Syntax("Invalid quoted immediate"))
        );
    }
    for source in [
        r#"mov al,"AB""#,
        r#"mov eax,"ABCDE""#,
        r#"mov rax,"ABCDEFGHI""#,
    ] {
        assert!(
            matches!(at(source, X86_64, 0), Err(AssemblyError::OutOfRange(_))),
            "{source}"
        );
    }

    // A64 rejects quotes before calling the shared expression parser.
    for source in [r#"movz x1,"AB""#, "movz x1,'AB'", r#"movz x1,"""#] {
        assert_eq!(
            assemble(
                source,
                DecodeMode::Aarch64,
                Endian::Little,
                VirtualAddress::new(0),
                |_| None
            ),
            Err(AssemblyError::Syntax(
                "Expected one ASCII AArch64 instruction"
            ))
        );
    }
}

#[test]
fn h20_x86_constant_expressions_and_width_inference() {
    for (source, expected) in [
        ("mov eax,010", "B8 10 00 00 00"),
        ("mov eax,10b", "B8 0B 01 00 00"),
        ("mov eax,10d", "B8 0D 01 00 00"),
        ("mov eax,0x10+10h-10t", "B8 16 00 00 00"),
        ("mov eax,1-2", "B8 FF FF FF FF"),
        ("mov [eax],cl", "88 08"),
        (r#"mov ecx,[ebx+"*"]"#, "8B 4B 2A"),
        ("mov d,[eax],1", "C7 00 01 00 00 00"),
        ("mov eax,[ebx][ecx]*2[4]", "8B 44 4B 04"),
    ] {
        assert_eq!(
            at(source, X86_32, 0).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }
    for expression in [
        "2*3", "1+2*3", "8/2", "11%5", "1<<3", "8>>1", "3&1", "1|2", "3^1", "~1", "(1+2)",
        "1 shl 2",
    ] {
        assert_eq!(
            at(&format!("mov eax,{expression}"), X86_32, 0),
            Err(AssemblyError::Syntax("Invalid numeric operand or symbol")),
            "{expression}"
        );
    }
    for source in ["mov [eax],1", "inc [eax]"] {
        assert_eq!(
            at(source, X86_32, 0),
            Err(AssemblyError::AmbiguousMemorySize)
        );
    }
    assert_eq!(
        at("mov eax,@TEST", X86_32, 0),
        Err(AssemblyError::UnresolvedSymbol("TEST".into()))
    );
}

#[test]
fn h20_x86_aliases_and_command_select() {
    for (name, opcode) in [
        ("jc", 0x72),
        ("jb", 0x72),
        ("jnae", 0x72),
        ("jnc", 0x73),
        ("jae", 0x73),
        ("jnb", 0x73),
        ("jna", 0x76),
        ("jnbe", 0x77),
        ("jpe", 0x7a),
        ("jpo", 0x7b),
        ("jnge", 0x7c),
        ("jnl", 0x7d),
        ("jng", 0x7e),
        ("jnle", 0x7f),
        ("loopz", 0xe1),
        ("loopnz", 0xe0),
    ] {
        for mode in [X86_16, X86_32, X86_64] {
            assert_eq!(
                at(&format!("{name} 10"), mode, 0).unwrap()[0],
                [opcode, 14],
                "{name} {mode}"
            );
        }
    }
    for (source, expected) in [
        ("sal eax,1", &["D1 F0", "C1 F0 01"][..]),
        ("shl eax,1", &["D1 E0", "C1 E0 01"]),
        ("setz al", &["0F 94 C0"]),
        ("setnz cl", &["0F 95 C1"]),
        ("setc al", &["0F 92 C0"]),
        ("setnae al", &["0F 92 C0"]),
        ("setpo al", &["0F 9B C0"]),
        ("cmovz eax,ebx", &["0F 44 C3"]),
        ("setb al", &["0F 92 C0"]),
        ("setnc al", &["0F 93 C0"]),
        ("setae al", &["0F 93 C0"]),
        ("sete al", &["0F 94 C0"]),
        ("setne cl", &["0F 95 C1"]),
        ("cmovc eax,ebx", &["0F 42 C3"]),
        ("cmovb eax,ebx", &["0F 42 C3"]),
        ("cmovnc eax,ebx", &["0F 43 C3"]),
        ("cmovae eax,ebx", &["0F 43 C3"]),
        ("cmovnz eax,ebx", &["0F 45 C3"]),
        ("cmovne eax,ebx", &["0F 45 C3"]),
        ("setalc", &["D6"]),
        ("salc", &["D6"]),
        ("lar eax,cx", &["0F 02 C1"]),
        ("lsl eax,cx", &["0F 03 C1"]),
        ("mov es,ecx", &["8E C1"]),
        ("cmovpe eax,ebx", &["0F 4A C3"]),
        ("cmovng eax,ebx", &["0F 4E C3"]),
        ("sal eax,cl", &["D3 F0"]),
        ("mov eax,ebx", &["89 D8", "8B C3"]),
        ("xchg eax,ebx", &["87 D8"]),
        ("xchg ebx,eax", &["93", "87 C3"]),
        ("jz 10", &["74 0E", "0F 84 0A 00 00 00"]),
        (
            "add eax,1",
            &["83 C0 01", "05 01 00 00 00", "81 C0 01 00 00 00"],
        ),
        ("add eax,100", &["05 00 01 00 00", "81 C0 00 01 00 00"]),
        (
            r#"mov eax,"sign""#,
            &["B8 6E 67 69 73", "C7 C0 6E 67 69 73"],
        ),
    ] {
        assert_eq!(
            at(source, X86_32, 0).unwrap(),
            expected.iter().map(|s| bytes(s)).collect::<Vec<_>>(),
            "{source}"
        );
    }
}

/// #1401: Decode shows no size for the 32-bit source of these conversions.
#[test]
fn a_conversion_without_a_size_reads_a_32_bit_integer() {
    for (source, expected) in [
        ("cvtsi2sd xmm3,[rcx][010]", "F2 0F 2A 59 10"),
        ("cvtsi2ss xmm3,[rcx][010]", "F3 0F 2A 59 10"),
        ("cvtsi2sd xmm3,d,[rcx][010]", "F2 0F 2A 59 10"),
        ("cvtsi2sd xmm3,q,[rcx][010]", "F2 48 0F 2A 59 10"),
        ("cvtsi2ss xmm3,q,[rcx][010]", "F3 48 0F 2A 59 10"),
    ] {
        let forms = at(source, DecodeMode::X86_64, 0).unwrap();
        assert_eq!(forms[0], bytes(expected), "{source}");
    }
}

#[test]
fn h20_x86_family_text_examples() {
    for (source, expected) in [
        ("mov al,1", "B0 01"),
        ("jmps 10", "EB 0E"),
        ("rep movsb", "F3 A4"),
        ("cpuid", "0F A2"),
        ("fadd st(0),st(1)", "D8 C1"),
        ("paddb mm1,mm2", "0F FC CA"),
        ("addps xmm1,xmm2", "0F 58 CA"),
        ("addpd xmm1,xmm2", "66 0F 58 CA"),
        ("addsubps xmm1,xmm2", "F2 0F D0 CA"),
        ("pabsb xmm1,xmm2", "66 0F 38 1C CA"),
        ("ptest xmm1,xmm2", "66 0F 38 17 CA"),
        ("pcmpgtq xmm1,xmm2", "66 0F 38 37 CA"),
        ("aesenc xmm1,xmm2", "66 0F 38 DC CA"),
        ("pclmulqdq xmm1,xmm2,0", "66 0F 3A 44 CA 00"),
        ("vaddps xmm1,xmm2,xmm3", "C5 E8 58 CB"),
        ("vaddps ymm1,ymm2,ymm3", "C5 EC 58 CB"),
        ("vaesenc xmm1,xmm2,xmm3", "C4 E2 69 DC CB"),
        ("vpclmulqdq xmm1,xmm2,xmm3,11", "C4 E3 69 44 CB 11"),
        ("vfmadd132ps xmm1,xmm2,xmm3", "C4 E2 69 98 CB"),
    ] {
        for mode in [X86_16, X86_32, X86_64] {
            let forms = at(source, mode, 0).unwrap_or_else(|e| panic!("{source} {mode}: {e}"));
            assert_eq!(forms[0], bytes(expected), "{source} {mode}");
        }
    }
    for (mode, source, expected) in [
        (X86_16, "vaddps xmm1,xmm2,[bx]", "C5 E8 58 0F"),
        (X86_16, "vaddps xmm1,xmm2,[eax]", "67 C5 E8 58 08"),
        (X86_16, "popcnt ax,cx", "F3 0F B8 C1"),
        (X86_16, "jmp 1234:5678", "EA 78 56 34 12"),
        (X86_32, "jmp 1234:5678", "EA 78 56 00 00 34 12"),
        (X86_16, "xchg ax,bx", "87 D8"),
        (X86_16, "xchg bx,ax", "93"),
        (X86_32, "retn", "C3"),
        (X86_32, "popcnt eax,ecx", "F3 0F B8 C1"),
        (X86_64, "popcnt eax,ecx", "F3 0F B8 C1"),
    ] {
        assert_eq!(
            at(source, mode, 0).unwrap()[0],
            bytes(expected),
            "{source} {mode}"
        );
    }
}

#[test]
fn textual_forms_encode_independently_known_bytes() {
    for (mode, source, expected) in [
        (X86_16, "mov ax,10t", "B8 0A 00"),
        (X86_16, "mov bx,[bp+si-8]", "8B 5A F8"),
        (X86_16, "mov cx,[123+23-46h]", "8B 0E 00 01"),
        (X86_32, "mov eax,12345678", "B8 78 56 34 12"),
        (X86_32, "MOV eax,\"sign\"", "B8 6E 67 69 73"),
        (X86_32, "mov eax,\"a,+;\" ; comment", "B8 3B 2B 2C 61"),
        (X86_32, "cmp eax,80", "3D 80 00 00 00"),
        (X86_32, "cmp eax,0FFFFFFFFh", "83 F8 FF"),
        (X86_32, "jmpf f,[eax]", "FF 28"),
        (X86_32, "jmpf d,[eax]", "66 FF 28"),
        (X86_32, "callf f,[eax]", "FF 18"),
        (X86_16, "lock add w,[bx],1", "F0 83 07 01"),
        (X86_32, "jmp 1234:12345678", "EA 78 56 34 12 34 12"),
        (X86_32, "fadd st(0),st(1)", "D8 C1"),
        (X86_32, "paddb mm1,mm2", "0F FC CA"),
        (X86_32, "addps xmm1,xmm2", "0F 58 CA"),
        (X86_32, "aesenc xmm1,xmm2", "66 0F 38 DC CA"),
        (X86_32, "pclmulqdq xmm1,xmm2,0", "66 0F 3A 44 CA 00"),
        (X86_32, "popcnt eax,ecx", "F3 0F B8 C1"),
        (X86_32, "vaddps xmm1,xmm2,xmm3", "C5 E8 58 CB"),
        (X86_32, "vaddps ymm1,ymm2,ymm3", "C5 EC 58 CB"),
        (X86_32, "enter 10,0", "C8 10 00 00"),
        (X86_64, "mov eax,DWORD PTR [rbx - 8]", "8B 43 F8"),
        (X86_64, "lea rax,[rbx+rcx*4-8]", "48 8D 44 8B F8"),
        (
            X86_64,
            "mov rax,11223344`55667788",
            "48 B8 88 77 66 55 44 33 22 11",
        ),
        (X86_64, "mov eax,[rip - 4]", "8B 05 FC FF FF FF"),
        (X86_64, "add rax,0FFFFFFFFFFFFFFFFh", "48 83 C0 FF"),
        (X86_64, "rep movsb", "F3 A4"),
        (X86_64, "lock add dword [rcx],1", "F0 83 01 01"),
        (X86_64, "vblendps xmm1,xmm2,xmm3,5", "C4 E3 69 0C CB 05"),
    ] {
        let actual = at(source, mode, 0x1000).unwrap_or_else(|error| panic!("{source}: {error}"));
        assert_eq!(
            actual[0],
            bytes(expected),
            "{mode}: {source}. Candidates {actual:?}"
        );
    }
}

#[test]
fn sse_and_avx_comparison_aliases_encode_their_predicates() {
    // The four prefix values select PS, PD, SS, and SD. Format independently
    // constructed instructions to exercise the names users see in Decode.
    let mut formatter = iced_x86::IntelFormatter::new();
    use iced_x86::Formatter;
    for (mode, vex, predicates) in [
        (X86_16, false, 8),
        (X86_32, false, 8),
        (X86_64, false, 8),
        (X86_16, true, 32),
        (X86_32, true, 32),
        (X86_64, true, 32),
    ] {
        for (prefix, legacy) in [None, Some(0x66), Some(0xf3), Some(0xf2)]
            .into_iter()
            .enumerate()
        {
            for predicate in 0..predicates {
                let mut expected = if vex {
                    vec![0xc5, 0xe8 | prefix as u8, 0xc2, 0xcb]
                } else {
                    let mut bytes: Vec<_> = legacy.into_iter().collect();
                    bytes.extend_from_slice(&[0x0f, 0xc2, 0xca]);
                    bytes
                };
                expected.push(predicate);
                let instruction =
                    Decoder::new(mode.bitness(), &expected, DecoderOptions::NONE).decode();
                let mut alias = String::new();
                formatter.format(&instruction, &mut alias);
                assert!(!instruction.is_invalid(), "{mode}: {expected:02X?}");
                assert!(
                    at(&alias, mode, 0x401000).unwrap().contains(&expected),
                    "{mode}: {alias}, expected {expected:02X?}"
                );
            }
        }
    }
}

#[test]
fn comparison_aliases_support_checked_memory_and_reject_an_extra_predicate() {
    // LLVM MC 23.1.6 verifies the opcode, register selection, and predicate.
    for (source, expected) in [
        (
            "VCMPGE_OQPS xmm1,xmm2,[rip+10] ; égal",
            "C5 E8 C2 0D 10 00 00 00 1D",
        ),
        (
            "vcmpfalse_osss xmm15,xmm9,[r13][-20]",
            "C4 41 32 C2 7D E0 1B",
        ),
        ("cmpunordpd xmm4,[r10+20]", "66 41 0F C2 62 20 03"),
        ("vcmpeq_uspd ymm9,ymm3,[r11+38]", "C4 41 65 C2 4B 38 18"),
    ] {
        assert_eq!(
            at(source, X86_64, 0x140001000).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }

    for source in [
        "cmpeqps xmm1,xmm2,1",
        "vcmpge_oqps xmm1,xmm2",
        "vcmpge_oqps xmm1,xmm2,xmm3,1d",
    ] {
        assert!(
            matches!(at(source, X86_64, 0), Err(AssemblyError::Syntax(_))),
            "{source}"
        );
    }
    assert!(matches!(
        at("cmpge_oqps xmm1,xmm2", X86_64, 0),
        Err(AssemblyError::UnknownMnemonic(_))
    ));
    assert_eq!(
        at("vcmpge_oqps xmm1,xmm2,xmm3", X86_16, 0).unwrap()[0],
        bytes("C5 E8 C2 CB 1D")
    );
    assert!(at("lock vcmpge_oqps xmm1,xmm2,xmm3", X86_64, 0).is_err());
}

#[test]
fn distinct_legacy_encodings_are_stable() {
    let expected = [
        bytes("83 F8 FF"),
        bytes("3D FF FF FF FF"),
        bytes("81 F8 FF FF FF FF"),
    ];
    assert_eq!(at("cmp eax,FFFFFFFF", X86_32, 0).unwrap(), expected);
    assert_eq!(at("cmp eax,FFFFFFFF", X86_32, 0x1000).unwrap(), expected);
}

#[test]
fn hiew_memory_groups_match_independent_intel_encodings() {
    // Corresponding Intel memory expressions were assembled by LLVM MC 23.1.6.
    for (mode, source, expected) in [
        (X86_16, "mov bx,[bp][si][-8]", "8B 5A F8"),
        (X86_32, "mov eax, fs:[ebx][ecx]*4[053]", "64 8B 44 8B 53"),
        (X86_64, "and [rdi][rcx]*2[053],al", "20 44 4F 53"),
        (X86_64, "and gs:[rdx][075],dh", "65 20 72 75"),
        (X86_64, "lea rax,[rbx][rcx*4][-8]", "48 8D 44 8B F8"),
        (X86_64, "lea rax,[rcx]*8[012]", "48 8D 04 CD 12 00 00 00"),
    ] {
        assert_eq!(
            at(source, mode, 0x401000).unwrap()[0],
            bytes(expected),
            "{source}"
        );
    }
    for source in [
        "mov eax,[rax][rcx]*3[4]",
        "mov eax,[rcx]*2+4",
        "mov eax,[rcx+4]*2",
        "mov eax,[rax][]",
        "mov eax,[rax[rcx]]",
        "mov eax,[rax]12[4]",
        "mov eax,[rax][4",
    ] {
        assert!(
            matches!(at(source, X86_64, 0), Err(AssemblyError::Syntax(_))),
            "{source}"
        );
    }
}

#[test]
fn base_relative_displacement_widths_keep_the_shortest_encoding_first() {
    // The address size determines the full displacement field width. The
    // 32- and 64-bit rows were cross-checked with LLVM MC 23.1.6.
    for (mode, source, expected) in [
        (
            X86_16,
            "mov ax,[bx+si]",
            &["8B 00", "8B 40 00", "8B 80 00 00"][..],
        ),
        (X86_16, "mov ax,[bp]", &["8B 46 00", "8B 86 00 00"]),
        (
            X86_32,
            "mov eax,[ebx]",
            &["8B 03", "8B 43 00", "8B 83 00 00 00 00"],
        ),
        (
            X86_32,
            "mov eax,[ebx-4]",
            &["8B 43 FC", "8B 83 FC FF FF FF"],
        ),
        (X86_32, "mov eax,[ebx+80]", &["8B 83 80 00 00 00"]),
        (X86_32, "mov eax,[esi*4]", &["8B 04 B5 00 00 00 00"]),
        (
            X86_64,
            "mov rax,[r13]",
            &["49 8B 45 00", "49 8B 85 00 00 00 00"],
        ),
        (
            X86_64,
            "mov eax,[ebx]",
            &["67 8B 03", "67 8B 43 00", "67 8B 83 00 00 00 00"],
        ),
    ] {
        let expected = expected
            .iter()
            .map(|value| bytes(value))
            .collect::<Vec<_>>();
        assert_eq!(
            at(source, mode, 0x401000).unwrap(),
            expected,
            "{mode}: {source}"
        );
    }

    let candidates = at("vaddps xmm1,xmm2,[rbx]", X86_64, 0x140001000).unwrap();
    assert_eq!(
        candidates,
        [
            bytes("C5 E8 58 0B"),
            bytes("C4 E1 68 58 0B"),
            bytes("C4 E1 E8 58 0B"),
            bytes("C5 E8 58 4B 00"),
            bytes("C4 E1 68 58 4B 00"),
            bytes("C4 E1 E8 58 4B 00"),
            bytes("C5 E8 58 8B 00 00 00 00"),
            bytes("C4 E1 68 58 8B 00 00 00 00"),
            bytes("C4 E1 E8 58 8B 00 00 00 00"),
        ]
    );
}

#[test]
fn memory_nops_and_near_indirect_branches_have_mode_default_widths() {
    // Known answers from LLVM MC 23.1.6 using explicitly sized Intel operands.
    for (mode, source, expected) in [
        (X86_16, "nop [bx][si]", "0F 1F 00"),
        (X86_16, "call [bx][si]", "FF 10"),
        (X86_16, "jmp [bx][si]", "FF 20"),
        (X86_32, "nop [eax]", "0F 1F 00"),
        (X86_32, "nop w,[eax]", "66 0F 1F 00"),
        (X86_32, "call [eax]", "FF 10"),
        (X86_32, "call w,[eax]", "66 FF 10"),
        (X86_32, "jmp [eax]", "FF 20"),
        (X86_32, "jmp w,[eax]", "66 FF 20"),
        (X86_64, "nop [rax]", "0F 1F 00"),
        (X86_64, "nop [rip]", "0F 1F 05 00 00 00 00"),
        (X86_64, "call [rax]", "FF 10"),
        (X86_64, "jmp [rax]", "FF 20"),
    ] {
        let candidates = at(source, mode, 0x401000).unwrap();
        assert_eq!(candidates[0], bytes(expected), "{mode}: {source}");
    }
    for source in ["callf [eax]", "jmpf [eax]", "cmp [eax],1"] {
        assert_eq!(
            at(source, X86_32, 0),
            Err(AssemblyError::AmbiguousMemorySize)
        );
    }
    assert!(matches!(
        at("nop byte ptr [eax]", X86_32, 0),
        Err(AssemblyError::UnsupportedForm(_))
    ));
}

#[test]
fn instruction_pointer_relative_memory_keeps_its_address_size_and_displacement() {
    // LLVM MC 23.1.6 for the four Intel expressions below.
    for (source, expected, target) in [
        ("mov eax,[rip-4]", "8B 05 FC FF FF FF", 0x1_0000_0002),
        ("mov eax,[rip][+4]", "8B 05 04 00 00 00", 0x1_0000_000A),
        ("mov eax,[eip-8]", "67 8B 05 F8 FF FF FF", 0xFFFF_FFFF),
        ("mov eax,[eip+4]", "67 8B 05 04 00 00 00", 0xB),
    ] {
        let address = 0x1_0000_0000;
        let candidates = at(source, X86_64, address).unwrap();
        assert_eq!(candidates, [bytes(expected)], "{source}");
        let decoded = Decoder::with_ip(64, &candidates[0], address, DecoderOptions::NONE).decode();
        assert_eq!(decoded.ip_rel_memory_address(), target, "{source}");
    }
    assert!(matches!(
        at("mov eax,[eip-80000001]", X86_64, 0),
        Err(AssemblyError::OutOfRange(_))
    ));
    assert!(at("mov eax,[eip+4]", X86_32, 0).is_err());
    assert!(at("mov eax,[eip+ecx]", X86_64, 0).is_err());
}

#[test]
fn avx_aes_and_carryless_multiply_use_the_128_bit_vex_profile() {
    let fixture = include_str!("../../../../tests/fixtures/x86-avx-arithmetic-hiew-8.63.tsv");
    let mut cases = 0;
    for line in fixture.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let mode = match fields[0] {
            "32" => X86_32,
            "64" => X86_64,
            _ => continue,
        };
        let observed_wig = matches!(fields[4], "C4E2F9DB4CB3E0" | "C4E3F9DFCA1B");
        if !fields[3].starts_with("vaes")
            || fields[4] != fields[5]
            || (fields[1] != "legal" && !observed_wig)
        {
            continue;
        }
        let address = u64::from_str_radix(fields[2], 16).unwrap();
        let expected = compact_bytes(fields[4]);
        let candidates =
            at(fields[6], mode, address).unwrap_or_else(|error| panic!("{line}: {error}"));
        assert!(candidates.contains(&expected), "{line}: {candidates:02X?}");
        cases += 1;
    }
    assert_eq!(cases, 24);

    for mode in [X86_32, X86_64] {
        assert_eq!(
            at("vpclmulqdq xmm1,xmm2,xmm3,11", mode, 0).unwrap()[0],
            bytes("C4 E3 69 44 CB 11")
        );
        assert!(at("vaesenc ymm1,ymm2,ymm3", mode, 0).is_err());
        assert!(at("vpclmulqdq ymm1,ymm2,ymm3,11", mode, 0).is_err());
    }
}

#[test]
fn avx_alternatives_preserve_the_encoding_order_and_relative_displacements() {
    assert_eq!(
        at("vaddps xmm1,xmm2,xmm3", X86_32, 0).unwrap(),
        [
            bytes("C5 E8 58 CB"),
            bytes("C4 E1 68 58 CB"),
            bytes("C4 E1 E8 58 CB")
        ]
    );
    for address in [0x1000, 0x1_4000_1000] {
        let candidates = at("vaddps xmm1,xmm2,[rip-8]", X86_64, address).unwrap();
        assert_eq!(
            candidates,
            [
                bytes("C5 E8 58 0D F8 FF FF FF"),
                bytes("C4 E1 68 58 0D F8 FF FF FF"),
                bytes("C4 E1 E8 58 0D F8 FF FF FF")
            ]
        );
        for encoded in &candidates {
            let decoded = Decoder::with_ip(64, encoded, address, DecoderOptions::NONE).decode();
            assert_eq!(
                decoded.ip_rel_memory_address(),
                address + encoded.len() as u64 - 8
            );
        }
    }
}

#[test]
fn avx_lane_sources_accept_reference_comments_without_relaxing_instruction_syntax() {
    let fixture = include_str!("../../../../tests/fixtures/x86-avx-lanes-hiew-8.63.tsv");
    let mut cases = 0;
    for line in fixture.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let mode = match fields[0] {
            "32" => X86_32,
            "64" => X86_64,
            _ => continue,
        };
        if fields[1] != "legal" || fields[4] != fields[5] || fields[6].is_ascii() {
            continue;
        }
        let address = u64::from_str_radix(fields[2], 16).unwrap();
        let expected = compact_bytes(fields[4]);
        let candidates =
            at(fields[6], mode, address).unwrap_or_else(|error| panic!("{line}: {error}"));
        assert!(candidates.contains(&expected), "{line}: {candidates:02X?}");
        cases += 1;
    }
    assert!(cases >= 80);
    for source in ["náv", "mov eax,\"é;\"", "nop ; é\nnop", "nop ; \x7f"] {
        assert!(matches!(
            at(source, X86_32, 0),
            Err(AssemblyError::Syntax(_))
        ));
    }
    assert_eq!(
        at("mov eax,\"a;+b\" ; é", X86_32, 0).unwrap()[0],
        bytes("B8 62 2B 3B 61")
    );
}

#[test]
fn fma3_encodes_the_witnessed_register_and_memory_forms() {
    let fixture = include_str!("../../../../tests/fixtures/x86-fma3-hiew-8.63.tsv");
    let mut cases = 0;
    let mut display_cases = 0;
    for line in fixture.lines().filter(|line| !line.starts_with('#')) {
        let fields: Vec<_> = line.split('\t').collect();
        let (mode, address) = match fields[0] {
            "32" => (X86_32, 0x401000),
            "64" => (X86_64, 0x140001000),
            _ => continue,
        };
        if !matches!(fields[1], "register" | "memory" | "x64") || fields[4] != fields[5] {
            continue;
        }
        // The reference lists a resolved address for these six RIP operands.
        // Use the independent LLVM expression with an explicit decimal suffix.
        let relative;
        let source = if fields[3].contains("[rip ") {
            relative = fields[3].replace(" 32]", " 32t]");
            &relative
        } else {
            display_cases += 1;
            fields[6]
        };
        let expected = compact_bytes(fields[4]);
        let candidates =
            at(source, mode, address).unwrap_or_else(|error| panic!("{line}: {error}"));
        assert!(candidates.contains(&expected), "{line}: {candidates:02X?}");
        cases += 1;
    }
    assert_eq!(cases, 402);
    assert_eq!(display_cases, 396);
    for (mode, source) in [
        (X86_64, "vfmadd132ps zmm1,zmm2,zmm3"),
        (X86_64, "vfmaddps ymm1,ymm2,ymm3,ymm4"),
    ] {
        assert!(matches!(
            at(source, mode, 0),
            Err(AssemblyError::UnsupportedForm(_))
        ));
    }
}

#[test]
fn near_and_short_branches_use_the_actual_address_in_every_mode() {
    for (mode, near, condition) in [
        (X86_16, "E9 0D 00", "0F 84 0C 00"),
        (X86_32, "E9 0B 00 00 00", "0F 84 0A 00 00 00"),
        (X86_64, "E9 0B 00 00 00", "0F 84 0A 00 00 00"),
    ] {
        assert_eq!(at("jmp 1010", mode, 0x1000).unwrap(), [bytes(near)]);
        assert_eq!(at("jmps 1010", mode, 0x1001).unwrap(), [bytes("EB 0D")]);
        assert_eq!(
            at("jz 1010", mode, 0x1000).unwrap(),
            [bytes("74 0E"), bytes(condition)]
        );
        assert_eq!(at("jmps 1081", mode, 0x1000).unwrap(), [bytes("EB 7F")]);
        assert!(matches!(
            at("jmps 1082", mode, 0x1000),
            Err(AssemblyError::OutOfRange(_))
        ));
        assert_eq!(at("jmps F82", mode, 0x1000).unwrap(), [bytes("EB 80")]);
        assert!(matches!(
            at("jmps F81", mode, 0x1000),
            Err(AssemblyError::OutOfRange(_))
        ));
    }
    assert_eq!(
        at("jmp 200010", X86_16, 0x200000).unwrap(),
        [bytes("E9 0D 00")]
    );
    assert!(matches!(
        at("jmp 200010", X86_16, 0),
        Err(AssemblyError::OutOfRange(_))
    ));
    assert!(matches!(
        at("jmp 0", X86_64, u64::MAX - 1),
        Err(AssemblyError::OutOfRange(_))
    ));
    assert!(matches!(
        at("jmp 0", X86_32, 0x100000000),
        Err(AssemblyError::OutOfRange(_))
    ));
}

#[test]
fn named_addresses_and_ambiguous_names_are_explicit() {
    let encode = |source| {
        assemble_x86(
            source,
            X86_64,
            Endian::Little,
            VirtualAddress::new(0x140001000),
            |name| match name {
                "entry" => Some(VirtualAddress::new(0x140001010)),
                "face" => Some(VirtualAddress::new(0x14000100A)),
                _ => None,
            },
        )
    };
    assert_eq!(encode("jmp entry+1").unwrap(), [bytes("E9 0C 00 00 00")]);
    assert_eq!(encode("jmps @face").unwrap(), [bytes("EB 08")]);
    assert_eq!(
        encode("jmp Entry"),
        Err(AssemblyError::UnresolvedSymbol("Entry".into()))
    );
}

#[test]
fn nop_variants_match_the_observed_lengths_and_decode_as_one_instruction_each() {
    for (mode, count) in [(X86_16, 1), (X86_32, 9), (X86_64, 9)] {
        let choices = at("nop", mode, 0).unwrap();
        assert_eq!(choices.len(), count);
        assert_eq!(choices[0], bytes("90"));
        for (index, choice) in choices.iter().enumerate() {
            assert_eq!(choice.len(), index + 1);
            let decoded = Decoder::new(mode.bitness(), choice, DecoderOptions::NONE).decode();
            assert_eq!(decoded.len(), choice.len());
            assert_eq!(decoded.mnemonic(), Mnemonic::Nop);
        }
    }
    assert_eq!(at("nop", X86_64, u64::MAX - 1).unwrap(), [bytes("90")]);
}

#[test]
fn malformed_and_unsupported_sources_return_specific_errors() {
    assert_eq!(
        at("add [rax],1", X86_64, 0),
        Err(AssemblyError::AmbiguousMemorySize)
    );
    assert_eq!(
        at("badopcode", X86_64, 0),
        Err(AssemblyError::UnknownMnemonic("badopcode".into()))
    );
    assert!(matches!(
        at("mov eax,100000000", X86_32, 0),
        Err(AssemblyError::OutOfRange(_))
    ));
    assert!(matches!(
        at("vpxor ymm1,ymm2,ymm3", X86_64, 0),
        Err(AssemblyError::UnsupportedForm(_))
    ));
    assert!(matches!(
        at("vaddps xmm8,xmm2,xmm3", X86_16, 0),
        Err(AssemblyError::UnsupportedForm(_))
    ));
    assert!(matches!(
        at("vaddps zmm1,zmm2,zmm3", X86_64, 0),
        Err(AssemblyError::UnsupportedForm(_))
    ));
    for source in [
        "mov eax,,1",
        "mov [rax+],1",
        "mov [rax+rbx*3],1",
        "mov eax,--1",
        "mov eax,\"unmatched",
        "nop\nint3",
        "nop\r",
        "möv ax,12",
        "nop 1,2,3,4,5,6",
        "[rax+rbx",
        "mov eax,[",
        "nop\0",
    ] {
        assert!(at(source, X86_64, 0).is_err(), "{source}");
    }
    assert_eq!(
        at(&" ".repeat(MAX_SOURCE_BYTES + 1), X86_64, 0),
        Err(AssemblyError::SourceLimit)
    );
    assert_eq!(
        assemble_x86("nop", X86_32, Endian::Big, VirtualAddress::new(0), |_| None),
        Err(AssemblyError::UnsupportedProfile)
    );
    assert_eq!(
        at("nop", DecodeMode::Aarch64, 0),
        Err(AssemblyError::UnsupportedProfile)
    );
}

/// The assembler fixes that HIEW 8.70 and 8.75 announce (#195).
#[test]
fn default_encodings_have_no_spare_prefix_or_base_register() {
    for (mode, source, expected) in [
        // 8.75: the default form of PUSH and POP with FS and GS.
        (X86_16, "push fs", "0F A0"),
        (X86_16, "pop gs", "0F A9"),
        (X86_32, "push fs", "0F A0"),
        (X86_32, "pop fs", "0F A1"),
        (X86_32, "push gs", "0F A8"),
        (X86_32, "pop gs", "0F A9"),
        (X86_64, "push fs", "0F A0"),
        (X86_64, "pop gs", "0F A9"),
        // 8.70: opcode group 83 without an added [ebp].
        (X86_32, "add esp,8", "83 C4 08"),
        (X86_32, "sub d,[ecx],1", "83 29 01"),
        (X86_32, "cmp d,[ecx][edx],1", "83 3C 11 01"),
        (X86_32, "and d,[ecx*4][01234],7", "83 24 8D 34 12 00 00 07"),
        (X86_32, "or d,[01234],1", "83 0D 34 12 00 00 01"),
        // 8.70: FPU opcodes without a 66 prefix.
        (X86_16, "fld d,[bx]", "D9 07"),
        (X86_16, "fnstcw w,[bx]", "D9 3F"),
        (X86_32, "fld d,[ecx]", "D9 01"),
        (X86_32, "fld t,[ecx]", "DB 29"),
        (X86_32, "fstp q,[ecx]", "DD 19"),
        (X86_32, "fiadd w,[ecx]", "DE 01"),
        (X86_32, "fild w,[ecx]", "DF 01"),
        (X86_32, "fldcw w,[ecx]", "D9 29"),
        (X86_32, "fnstsw w,[ecx]", "DD 39"),
    ] {
        let forms = at(source, mode, 0x1000).unwrap_or_else(|e| panic!("{source} {mode}: {e}"));
        assert_eq!(forms[0], bytes(expected), "{source} {mode}: {forms:?}");
    }
}
