use hiewbie_decoder_guest::{Code, Instruction, Kind, Status};

use crate::Source;
use crate::asm::{self, Outcome};
use crate::decode::{self, ATMEGA328P, FULL, NOT_IN_ATMEGA328P, SPM_INCREMENT};
use crate::map;
use crate::panel::{Key, Panel, View};

#[path = "../../../tests/fixtures/avr_images.rs"]
mod images;

/// The addresses of the round trips: the start, the end of the Flash of the
/// ATmega328P and a place behind it.
const ADDRESSES: [u64; 3] = [0, 0x7ffe, 0x10000];
const VIEW: View = View { rows: 25 };

/// Assemble as the editor does in a view that shows addresses: the address of
/// a plain number is the number.
fn assemble(source: &str, address: u64, profile: usize) -> Result<Vec<u8>, String> {
    match asm::assemble(source, address, profile, None)? {
        Outcome::Bytes(bytes) => Ok(bytes),
        Outcome::Number(number) => match asm::assemble(source, address, profile, Some(number))? {
            Outcome::Bytes(bytes) => Ok(bytes),
            Outcome::Number(_) => Err("asked twice".into()),
        },
    }
}

fn reply(source: &[u8], address: u64, profile: usize) -> String {
    asm::reply(source, address, profile, None)
}

#[test]
fn a_dotted_address_reads_as_the_rows_write_it() {
    for source in ["rjmp .68", "rjmp .000000068", "rjmp VA 000000068"] {
        assert_eq!(
            assemble(source, 0, ATMEGA328P),
            Ok(vec![0x33, 0xc0]),
            "{source}"
        );
    }
}

#[test]
fn a_plain_destination_takes_the_address_that_the_editor_gives() {
    let ask = |source: &str| asm::assemble(source, 0x100, ATMEGA328P, None);
    assert_eq!(ask("rjmp 68"), Ok(Outcome::Number(0x68)));
    assert_eq!(ask("brbs 1,0x68"), Ok(Outcome::Number(0x68)));
    assert_eq!(ask("jmp -10"), Ok(Outcome::Number(-0x10)));
    assert_eq!(asm::reply(b"call 1c", 0, ATMEGA328P, None), "N 1c\n");
    assert_eq!(asm::reply(b"rjmp -2", 0, ATMEGA328P, None), "N -2\n");
    // The editor moved the number: the row of the file offset 68h has 1000h.
    assert_eq!(
        asm::assemble("jmp 68", 0x100, ATMEGA328P, Some(0x1000)),
        Ok(Outcome::Bytes(vec![0x0c, 0x94, 0x00, 0x08]))
    );
    assert_eq!(
        asm::assemble("jmp 68", 0x100, ATMEGA328P, Some(-1)),
        Err("Bad number: 68".into())
    );
    // Marked addresses and `$` need no question, and no other operand does.
    for source in [
        "jmp .68",
        "jmp VA 0x68",
        "jmp va 68",
        "rjmp $+2",
        "ldi r16,68",
        "lds r0,100",
    ] {
        assert!(
            matches!(
                asm::assemble(source, 0x100, ATMEGA328P, None),
                Ok(Outcome::Bytes(_))
            ),
            "{source}"
        );
    }
}

struct Bytes(Vec<u8>);

impl Source for Bytes {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).unwrap();
        to.copy_from_slice(self.0.get(start..start + to.len()).ok_or("outside")?);
        Ok(())
    }
}

fn one(bytes: &[u8], address: u64, profile: usize) -> Instruction {
    let mut out = Instruction::new();
    let code = Code {
        bytes,
        before: &[],
        previous: None,
        address,
        profile: Some(profile),
        big_endian: false,
    };
    decode::decode(&code, &mut out);
    out
}

/// The bytes of two words.
fn words(first: u16, second: u16) -> [u8; 4] {
    let [a, b] = first.to_le_bytes();
    let [c, d] = second.to_le_bytes();
    [a, b, c, d]
}

fn mnemonic(out: &Instruction) -> &str {
    out.text().split(' ').next().unwrap()
}

fn lines(table: &'static str) -> impl Iterator<Item = &'static str> {
    table
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
}

fn unhex(text: &str) -> Vec<u8> {
    assert!(text.len().is_multiple_of(2), "{text}");
    (0..text.len() / 2)
        .map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).unwrap())
        .collect()
}

fn profile_of(name: &str) -> usize {
    match name {
        "atmega328p" => ATMEGA328P,
        "full" => FULL,
        _ => panic!("unknown profile {name}"),
    }
}

fn address_of(text: &str) -> u64 {
    u64::from_str_radix(text.strip_prefix("0x").unwrap_or(text), 16).unwrap()
}

#[test]
fn the_decoder_gives_the_rows_of_the_vectors() {
    let mut rows = 0;
    for line in lines(include_str!("../../../tests/fixtures/avr-decode.tsv")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [profile, address, hex, status, text] = fields[..] else {
            panic!("{line}");
        };
        let bytes = unhex(hex);
        let out = one(&bytes, address_of(address), profile_of(profile));
        let got = match out.status() {
            Status::Ok => "ok",
            Status::Undefined => "undefined",
            Status::Unknown => "unknown",
            Status::Truncated => "truncated",
        };
        assert_eq!((got, out.text()), (status, text), "{line}");
        // An unknown row takes one byte of what the vector gives.
        let length = if status == "unknown" { 1 } else { bytes.len() };
        assert_eq!(out.length(), length, "{line}");
        rows += 1;
    }
    assert!(rows > 100, "{rows}");
}

#[test]
fn every_first_word_has_the_mnemonic_of_the_run_table() {
    let mut next = 0_u32;
    let (mut reserved, mut undefined) = (0, 0);
    for line in lines(include_str!("../../../tests/fixtures/avr-mnemonics.tsv")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [first, last, name] = fields[..] else {
            panic!("{line}");
        };
        let (first, last) = (address_of(first) as u32, address_of(last) as u32);
        assert_eq!(first, next, "{line}");
        assert!(last >= first, "{line}");
        next = last + 1;
        for word in first..=last {
            let word = u16::try_from(word).unwrap();
            let out = one(&words(word, 0), 0, FULL);
            if name == "reserved" {
                assert_eq!(
                    (out.status(), out.text(), out.length()),
                    (Status::Undefined, "reserved", 2),
                    "{word:04x}"
                );
                reserved += 1;
            } else if out.text() == "the result is undefined" {
                assert_eq!((out.status(), out.length()), (Status::Undefined, 2));
                assert!(["ld", "st", "lpm", "elpm"].contains(&name), "{word:04x}");
                undefined += 1;
            } else {
                assert_eq!(
                    (out.status(), mnemonic(&out)),
                    (Status::Ok, name),
                    "{word:04x}"
                );
            }
        }
    }
    assert_eq!(next, 0x1_0000);
    assert_eq!((reserved, undefined), (1554, 28));
}

#[test]
fn the_atmega328p_lacks_only_some_instructions_and_the_far_targets() {
    let mut absent = std::collections::BTreeSet::new();
    let mut far = 0;
    for word in 0..=u16::MAX {
        for second in [0, 0x3fff, 0x4000, 0xffff] {
            let bytes = words(word, second);
            let full = one(&bytes, 0, FULL);
            let small = one(&bytes, 0, ATMEGA328P);
            assert_eq!(small.length(), full.length(), "{word:04x} {second:04x}");
            if (small.status(), small.text()) == (full.status(), full.text()) {
                continue;
            }
            let target = full.targets().first().map(|&(_, target)| target);
            match small.text() {
                "not in ATmega328P" => {
                    let name = if full.text() == "the result is undefined" {
                        // ELPM into a register of Z.
                        "elpm"
                    } else {
                        mnemonic(&full)
                    };
                    assert!(
                        NOT_IN_ATMEGA328P.contains(&name) || word == SPM_INCREMENT,
                        "{word:04x} {name}"
                    );
                    absent.insert(name.to_owned());
                }
                "the target is beyond the 32 KiB flash" => {
                    assert!(["jmp", "call"].contains(&mnemonic(&full)), "{word:04x}");
                    assert!(target.unwrap() >= 0x8000);
                    assert_eq!(small.length(), 4);
                    far += 1;
                }
                // A relative jump wraps at the end of the Flash.
                _ => {
                    assert_eq!(mnemonic(&small), mnemonic(&full), "{word:04x}");
                    assert_eq!(small.status(), Status::Ok);
                    let small = small.targets().first().unwrap().1;
                    assert_eq!(small, target.unwrap() % 0x8000, "{word:04x}");
                }
            }
        }
    }
    let mut names: Vec<&str> = NOT_IN_ATMEGA328P.to_vec();
    names.push("spm");
    names.sort_unstable();
    assert_eq!(absent.iter().collect::<Vec<_>>(), names);
    assert!(far > 0);
}

#[test]
fn a_row_assembles_to_its_own_bytes() {
    let mut rows = 0;
    for profile in [ATMEGA328P, FULL] {
        for address in ADDRESSES {
            for word in 0..=u16::MAX {
                for second in [0, 0x0100, 0x3fff, 0xffff] {
                    let bytes = words(word, second);
                    let out = one(&bytes, address, profile);
                    if out.status() != Status::Ok {
                        continue;
                    }
                    let want = &bytes[..out.length()];
                    let text = out.text();
                    let plain = text.split(" ;").next().unwrap();
                    for text in [text, plain] {
                        assert_eq!(
                            assemble(text, address, profile).as_deref(),
                            Ok(want),
                            "{text} at {address:x}, {word:04x} {second:04x}"
                        );
                    }
                    rows += 1;
                    // The second word means nothing to a short instruction.
                    if out.length() == 2 {
                        break;
                    }
                }
            }
        }
    }
    assert!(rows > 6 * 60_000, "{rows}");
}

#[test]
fn a_cut_or_odd_instruction_has_no_text_of_an_instruction() {
    for bytes in [&[][..], &[0x0c], &[0x0c, 0x94], &[0x80, 0x91, 0]] {
        let out = one(bytes, 0, ATMEGA328P);
        assert_eq!(
            (out.status(), out.length(), out.text()),
            (Status::Truncated, bytes.len(), "")
        );
    }
    let out = one(&[0x08, 0x95], 1, ATMEGA328P);
    assert_eq!(
        (out.status(), out.length(), out.text()),
        (
            Status::Unknown,
            1,
            "AVR instructions start at even addresses"
        )
    );
    // Erased Flash.
    let out = one(&[0xff, 0xff], 0, FULL);
    assert_eq!((out.status(), out.text()), (Status::Undefined, "reserved"));
}

#[test]
fn only_jumps_calls_and_branches_have_targets() {
    for (bytes, address, targets) in [
        (&[0x01, 0xc0][..], 0, vec![(Kind::Jump, 4)]),
        (&[0x01, 0xd0], 0, vec![(Kind::Call, 4)]),
        (&[0x09, 0xf0], 0x86, vec![(Kind::Branch, 0x8a)]),
        (&[0x0c, 0x94, 0x34, 0], 0, vec![(Kind::Jump, 0x68)]),
        (&[0x0e, 0x94, 0x1a, 0x09], 0, vec![(Kind::Call, 0x1234)]),
        // Skips, computed jumps, returns, data and I/O.
        (&[0x99, 0x9b], 0, vec![]),
        (&[0x09, 0x94], 0, vec![]),
        (&[0x09, 0x95], 0, vec![]),
        (&[0x08, 0x95], 0, vec![]),
        (&[0x80, 0x91, 0, 1], 0, vec![]),
        (&[0x1f, 0xb6], 0, vec![]),
    ] {
        let out = one(bytes, address, ATMEGA328P);
        assert_eq!(out.targets(), targets, "{}", out.text());
    }
}

#[test]
fn an_elf_of_avr5_has_the_atmega328p_and_the_others_all_instructions() {
    for (flags, profile) in [(5, 0), (0x85, 0), (0, 1), (6, 1), (25, 1), (0x66, 1)] {
        assert_eq!(decode::profile(1, 0, flags, 0), profile, "{flags:x}");
    }
}

#[test]
fn the_assembler_gives_the_bytes_of_the_vectors() {
    let mut rows = 0;
    for line in lines(include_str!("../../../tests/fixtures/avr-assemble.tsv")) {
        let fields: Vec<&str> = line.split('\t').collect();
        let [profile, address, source, hex] = fields[..] else {
            panic!("{line}");
        };
        let got = assemble(source, address_of(address), profile_of(profile));
        assert_eq!(got, Ok(unhex(hex)), "{line}");
        rows += 1;
    }
    assert!(rows > 100, "{rows}");
}

#[test]
fn the_assembler_refuses_the_sources_of_the_vectors() {
    let table = include_str!("../../../tests/fixtures/avr-assemble.tsv");
    let mut rows = 0;
    for line in table.lines() {
        let Some(row) = line.strip_prefix("#refused\t") else {
            continue;
        };
        let fields: Vec<&str> = row.split('\t').collect();
        let [profile, address, source, reason] = fields[..] else {
            panic!("{line}");
        };
        let got = assemble(source, address_of(address), profile_of(profile));
        assert_eq!(got, Err(reason.to_owned()), "{line}");
        rows += 1;
    }
    assert!(rows > 50, "{rows}");
}

/// The reason for `source` at the address 4, for the ATmega328P.
fn refused(source: &str) -> String {
    match assemble(source, 4, ATMEGA328P) {
        Ok(bytes) => panic!("{source} gives {bytes:02x?}"),
        Err(reason) => reason,
    }
}

#[test]
fn a_refused_instruction_says_why() {
    for (source, reason) in [
        ("frob r1", "Illegal instruction: frob"),
        ("LDIX r16,1", "Illegal instruction: ldix"),
        ("elpm", "elpm is not in ATmega328P"),
        ("elpm r0,Z+", "elpm is not in ATmega328P"),
        ("eijmp", "eijmp is not in ATmega328P"),
        ("eicall", "eicall is not in ATmega328P"),
        ("des 1", "des is not in ATmega328P"),
        ("xch Z,r1", "xch is not in ATmega328P"),
        ("las Z,r1", "las is not in ATmega328P"),
        ("lac Z,r1", "lac is not in ATmega328P"),
        ("lat Z,r1", "lat is not in ATmega328P"),
        ("spm Z+", "spm Z+ is not in ATmega328P"),
        ("ret r1", "ret takes no operands"),
        ("push", "push takes 1 operand"),
        ("add r1", "add takes 2 operands"),
        ("add r1,r2,r3", "add takes 2 operands"),
        ("lpm r1", "lpm takes 2 operands"),
        ("spm Z+,r1", "spm takes 1 operand"),
        ("ldi r32,1", "Unknown register: r32"),
        ("ldi 16,1", "Unknown register: 16"),
        ("adiw r25:r23,1", "Unknown register: r25:r23"),
        ("ldi r15,1", "ldi needs a register from r16 to r31"),
        ("cbr r0,1", "cbr needs a register from r16 to r31"),
        ("ser r1", "ser needs a register from r16 to r31"),
        ("muls r15,r16", "muls needs a register from r16 to r31"),
        ("mulsu r24,r16", "mulsu needs a register from r16 to r23"),
        ("fmul r16,r15", "fmul needs a register from r16 to r23"),
        ("movw r1,r2", "movw needs even registers"),
        ("movw r2,r1", "movw needs even registers"),
        ("adiw r23,1", "adiw needs r24, r26, r28 or r30"),
        ("sbiw r0,1", "sbiw needs r24, r26, r28 or r30"),
        ("ld r1,W", "Unknown pointer: W"),
        ("ld r1,X+1", "Unknown pointer: X+1"),
        ("st Q,r1", "Unknown pointer: Q"),
        ("ldd r1,X+1", "Unknown pointer: X+1"),
        ("ldd r1,Y", "Unknown pointer: Y"),
        ("lpm r1,Y", "Unknown pointer: Y"),
        ("spm Z", "Unknown pointer: Z"),
        ("ld r1,Y+1", "Use ldd or std for a displacement"),
        ("st Z+2,r1", "Use ldd or std for a displacement"),
        ("ldi r16,", "ldi takes 2 operands"),
        ("ld r0,", "ld takes 2 operands"),
        ("ldi ,1", "ldi takes 2 operands"),
        ("lpm ,", "lpm takes 2 operands"),
        ("ldi r16,1g", "Bad number: 1g"),
        ("ldi r16,0b1", "Bad number: 0b1"),
        ("ldi r16,0x", "Bad number: 0x"),
        ("ldi r16,h", "Bad number: h"),
        ("ldi r16,lo8(1)", "Bad number: lo8(1)"),
        ("rjmp label", "Bad number: label"),
        ("rjmp -2", "Bad number: -2"),
        ("rjmp $2", "Bad number: $2"),
        ("rjmp $+-2", "Bad number: $+-2"),
        ("rjmp .123456788", "Target is beyond the 32 KiB flash"),
        ("rjmp .g", "Bad number: .g"),
        ("ldi r16,100", "Value must be from -0x80 to 0xff"),
        ("ldi r16,-81", "Value must be from -0x80 to 0xff"),
        (
            "ldi r16,99999999999999999999",
            "Value must be from -0x80 to 0xff",
        ),
        ("cbr r16,-1", "Value must be from 0 to 0xff"),
        ("adiw r24,40", "Value must be from 0 to 0x3f"),
        ("lds r1,10000", "Data address must be from 0 to 0xffff"),
        ("sts -1,r1", "Data address must be from 0 to 0xffff"),
        ("in r1,40", "I/O address must be from 0 to 0x3f"),
        ("out -1,r1", "I/O address must be from 0 to 0x3f"),
        ("sbi 20,0", "I/O address must be from 0 to 0x1f"),
        ("sbi 1,8", "Bit number must be from 0 to 7"),
        ("sbrc r1,-1", "Bit number must be from 0 to 7"),
        ("bset 8", "Bit number must be from 0 to 7"),
        ("brbs 8,4", "Bit number must be from 0 to 7"),
        ("ldd r1,Y+40", "Displacement must be from 0 to 0x3f"),
        ("std Z+-1,r1", "Displacement must be from 0 to 0x3f"),
        ("ld r26,X+", "The result of this form is undefined"),
        ("st -Y,r28", "The result of this form is undefined"),
        ("lpm r31,Z+", "The result of this form is undefined"),
        ("rjmp 5", "Target is odd"),
        ("jmp $+1", "Target is odd"),
        ("breq .7", "Target is odd"),
        ("jmp 8000", "Target is beyond the 32 KiB flash"),
        ("call .8000", "Target is beyond the 32 KiB flash"),
        ("rjmp 8000", "Target is beyond the 32 KiB flash"),
        ("breq 8000", "Target is beyond the 32 KiB flash"),
        ("jmp $-6", "Jump target is out of range"),
        ("rjmp 2000", "Jump target is out of range"),
        ("rcall 1006", "Jump target is out of range"),
        ("breq 100", "Branch target is out of range"),
        ("brbc 1,$-80", "Branch target is out of range"),
        ("rjmp .+2", "Write $+n or a Flash byte address, not .+n"),
        ("breq .-2", "Write $+n or a Flash byte address, not .+n"),
        ("", "Type one instruction"),
        ("; ret", "Type one instruction"),
    ] {
        assert_eq!(refused(source), reason, "{source}");
    }
    assert_eq!(
        assemble("jmp 800000", 0, FULL).unwrap_err(),
        "Target is beyond the 8 MiB flash"
    );
    // A target that is not in the Flash is not wrapped into another one.
    for (source, address, profile, reason) in [
        ("rjmp $-10000", 0, ATMEGA328P, "Jump target is out of range"),
        ("rjmp $-7ffe", 0, ATMEGA328P, "Jump target is out of range"),
        ("rcall $-8000", 0, ATMEGA328P, "Jump target is out of range"),
        (
            "breq $-8000",
            0,
            ATMEGA328P,
            "Branch target is out of range",
        ),
        (
            "rjmp $-100000000",
            0,
            ATMEGA328P,
            "Jump target is out of range",
        ),
        (
            "rjmp 808002",
            0x8000,
            ATMEGA328P,
            "Target is beyond the 32 KiB flash",
        ),
        (
            "rjmp 1800010",
            0x80_0000 - 2,
            FULL,
            "Target is beyond the 8 MiB flash",
        ),
    ] {
        assert_eq!(
            assemble(source, address, profile),
            Err(reason.to_owned()),
            "{source}"
        );
    }
    assert_eq!(
        assemble("ret", 3, FULL).unwrap_err(),
        "AVR instructions start at even addresses"
    );
    // The reason stays short and printable.
    let long = refused(&format!("ldi r16,{}", "g".repeat(300)));
    assert_eq!(long, format!("Bad number: {}", "g".repeat(40)));
    assert!(refused(&"q".repeat(300)).len() <= 200);
    assert_eq!(refused("\u{e9} r1"), "Illegal instruction: ?");
}

#[test]
fn the_syntax_takes_the_forms_of_hiewbie() {
    for (source, same) in [
        ("LDI R16 , 0X2A ; 42", "ldi r16,0x2a"),
        ("ldi r16,2ah", "ldi r16,2a"),
        ("ldi r16,42t", "ldi r16,2a"),
        ("ldi r16,-1", "ldi r16,0xff"),
        ("ser r16", "ldi r16,0xff"),
        ("cbr r16,0f", "andi r16,0xf0"),
        ("sbr r16,1", "ori r16,1"),
        ("clr r5", "eor r5,r5"),
        ("tst r25", "and r25,r25"),
        ("lsl r16", "add r16,r16"),
        ("rol r1", "adc r1,r1"),
        ("brlo 8", "brcs 8"),
        ("brsh 8", "brcc 8"),
        ("brbs 1,8", "breq 8"),
        ("brbc 1,8", "brne 8"),
        ("bset 7", "sei"),
        ("bclr 0", "clc"),
        ("ldi XL,1", "ldi r26,1"),
        ("mov zh,YL", "mov r31,r28"),
        ("movw X,r25:r24", "movw r26,r24"),
        ("adiw r25 : r24,1", "adiw r24,1"),
        ("adiw Z,1", "adiw r30,1"),
        ("ld r1,y+", "ld r1,Y+"),
        ("ldd r1,z+0", "ld r1,Z"),
        ("std Y+0,r1", "st Y,r1"),
        ("rjmp $", "rjmp 4"),
        ("rjmp $+2", "rjmp 6"),
        ("rjmp $-2t", "rjmp 2"),
        ("rjmp .00000008", "rjmp 8"),
        ("jmp .68", "jmp 68"),
    ] {
        let want = assemble(same, 4, ATMEGA328P).unwrap();
        assert_eq!(assemble(source, 4, ATMEGA328P), Ok(want), "{source}");
    }
    // The program counter wraps at both ends of the Flash.
    assert_eq!(assemble("rjmp 7ffe", 0, ATMEGA328P), Ok(vec![0xfe, 0xcf]));
    assert_eq!(assemble("rjmp 0", 0x7ffe, ATMEGA328P), Ok(vec![0, 0xc0]));
    assert_eq!(assemble("rjmp $-4", 0, ATMEGA328P), Ok(vec![0xfd, 0xcf]));
    // Behind the Flash of the profile the whole address space counts.
    assert_eq!(
        assemble("rjmp 10004", 0x10000, ATMEGA328P),
        Ok(vec![1, 0xc0])
    );
    assert_eq!(assemble("spm Z+", 0, FULL), Ok(vec![0xf8, 0x95]));
}

#[test]
fn the_reply_is_one_candidate_or_one_reason() {
    assert_eq!(reply(b"ldi r16,2a", 0, ATMEGA328P), "B 0AE2\n");
    assert_eq!(reply(b"call .1234", 0, ATMEGA328P), "B 0E941A09\n");
    assert_eq!(reply(b"call 1234", 0, ATMEGA328P), "N 1234\n");
    assert_eq!(
        reply(b"ldi r15,1", 0, ATMEGA328P),
        "E ldi needs a register from r16 to r31\n"
    );
    assert_eq!(reply(&[0xff], 0, ATMEGA328P), "E Type one instruction\n");
}

#[test]
fn junk_never_stops_the_assembler() {
    let mut state = 0x2545_f491_u32;
    let mut step = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        state
    };
    const PARTS: [&str; 24] = [
        "ldi",
        "jmp",
        "rjmp",
        "ldd",
        "lpm",
        "brbs",
        "movw",
        " ",
        ",",
        "r",
        "16",
        "0x",
        "Y+",
        "-",
        "$",
        ".",
        ";",
        ":",
        "Z",
        "h",
        "t",
        "ffffffffffffffffffff",
        "\u{e9}",
        "\t",
    ];
    for _ in 0..20_000 {
        let mut source = String::new();
        for _ in 0..step() % 12 {
            let pick = step();
            match pick % 4 {
                0 => source.push(char::from((pick >> 8) as u8)),
                _ => source.push_str(PARTS[(pick >> 8) as usize % PARTS.len()]),
            }
        }
        let address = u64::from(step()) * u64::from(step() % 3);
        let line = reply(source.as_bytes(), address, step() as usize % 3);
        assert!(line.ends_with('\n') && line.len() <= 203, "{line}");
        assert!(line.trim_end().bytes().all(|b| (0x20..0x7f).contains(&b)));
    }
}

#[test]
fn the_map_has_the_whole_file_and_the_vectors() {
    let map = map::reply(&mut Bytes(images::firmware()));
    assert!(
        map.starts_with("R 0 147 - 0 rx\nE 0 RESET entry\nE 4 INT0\n"),
        "{map}"
    );
    assert!(map.contains("E 64 TIMER0_OVF\n"), "{map}");
    assert!(map.ends_with("E 100 SPM_READY\n"), "{map}");
    assert_eq!(map.lines().count(), 27);
    // A short file has the vectors that start in it.
    assert_eq!(
        map::reply(&mut Bytes(images::acceptance())),
        "R 0 7 - 0 rx\nE 0 RESET entry\nE 4 INT0\n"
    );
    assert_eq!(
        map::reply(&mut Bytes(images::truncated())),
        "R 0 1 - 0 rx\nE 0 RESET entry\n"
    );
    assert_eq!(map::reply(&mut Bytes(vec![0x0c])), "R 0 0 - 0 rx\n");
    for other in [&b""[..], b"\x7fELF\x01\x01\x01", b":100000000C9434"] {
        assert_eq!(map::reply(&mut Bytes(other.to_vec())), "");
    }
    // A colon alone is not Intel HEX.
    assert!(!map::reply(&mut Bytes(b":not records".to_vec())).is_empty());
    let large = map::reply(&mut Bytes(vec![0; (1 << 23) + 2]));
    assert!(large.starts_with("R 0 8388607 - 0 rx\n"), "{large}");
}

fn screen(bytes: Vec<u8>, view: View) -> String {
    Panel::default().open(&mut Bytes(bytes), view)
}

#[test]
fn the_table_shows_the_vectors_of_the_atmega328p() {
    let text = screen(images::firmware(), VIEW);
    let title = "W table 64 24  No  Name          Word  Byte  Instruction \n\
                 B  Flash 148 of 32768 bytes, SRAM 100-8FF, EEPROM 1 KiB \n\
                 R 0 selected  0  RESET         0000  0000  jmp 0x68\n\
                 R 1 plain  1  INT0          0002  0004  jmp 0x8c\n";
    assert!(text.starts_with(title), "{text}");
    assert!(
        text.contains("R 16 plain 16  TIMER0_OVF    0020  0040  jmp 0x92\n"),
        "{text}"
    );
    // 80x25 has 20 rows.
    assert_eq!(text.lines().filter(|l| l.starts_with("R ")).count(), 20);
    assert!(text.ends_with(
        "K 4 Bytes|Go to the selected vector in Hex\n\
         K 5 Entry|Go to the reset vector in the current mode\n"
    ));
    let tall = screen(images::firmware(), View { rows: 35 });
    assert!(tall.starts_with("W table 64 30 "), "{tall}");
    assert!(
        tall.contains("R 25 plain 25  SPM_READY     0032  0064  jmp 0x8c\n"),
        "{tall}"
    );

    let text = screen(images::acceptance(), View { rows: 35 });
    assert!(text.contains("R 0 selected  0  RESET         0000  0000  rjmp 0x4\n"));
    assert!(text.contains("R 1 plain  1  INT0          0002  0004  ldi r16,0x2a\n"));
    assert!(text.contains("R 2 plain  2  INT1          0004  0008  not in the file\n"));
    let text = screen(images::truncated(), VIEW);
    assert!(text.contains("R 0 selected  0  RESET         0000  0000  ??\n"));
    let text = screen(vec![0xff; 4], VIEW);
    assert!(text.contains("R 0 selected  0  RESET         0000  0000  ??\n"));
    let text = screen(vec![0; 32770], VIEW);
    assert!(
        text.contains("B  32770 bytes, more than the 32768 of ATmega328P \n"),
        "{text}"
    );
}

#[test]
fn the_keys_of_the_table_go_to_a_vector() {
    let mut source = Bytes(images::firmware());
    let mut panel = Panel::default();
    panel.open(&mut source, VIEW);
    let mut press = |key| panel.press(&mut source, VIEW, key);
    let selected = |text: &str| {
        let row = text.lines().find(|line| line.contains(" selected "));
        row.unwrap().split(' ').nth(1).unwrap().to_owned()
    };
    let first = |text: &str| {
        let row = text.lines().find(|line| line.starts_with("R "));
        row.unwrap().split(' ').nth(1).unwrap().to_owned()
    };
    assert!(press(Key::Enter).ends_with("\nA offset 0 code\n"));
    assert_eq!(selected(&press(Key::Down)), "1");
    assert!(press(Key::Function(4)).ends_with("\nA offset 4 hex\n"));
    assert!(press(Key::Function(5)).ends_with("\nA offset 0 keep\n"));
    assert_eq!(selected(&press(Key::Up)), "0");
    assert_eq!(selected(&press(Key::Up)), "0");
    // The window keeps its top row until the selection leaves it.
    let text = press(Key::PageDown);
    assert_eq!((selected(&text), first(&text)), ("20".into(), "1".into()));
    let text = press(Key::End);
    assert_eq!((selected(&text), first(&text)), ("25".into(), "6".into()));
    let text = press(Key::Down);
    assert_eq!((selected(&text), first(&text)), ("25".into(), "6".into()));
    let text = press(Key::Up);
    assert_eq!((selected(&text), first(&text)), ("24".into(), "6".into()));
    let text = press(Key::PageUp);
    assert_eq!((selected(&text), first(&text)), ("4".into(), "4".into()));
    let text = press(Key::Home);
    assert_eq!((selected(&text), first(&text)), ("0".into(), "0".into()));
    let text = press(Key::Select(16));
    assert_eq!(selected(&text), "16");
    assert!(!text.contains("\nA "), "{text}");
    assert!(press(Key::Open(16)).ends_with("\nA offset 64 code\n"));
    assert!(press(Key::Redraw).contains("R 16 selected 16  TIMER0_OVF"));
    assert_eq!(press(Key::Escape), "A close\n");
    // F8 starts from the first vector again.
    assert_eq!(selected(&panel.open(&mut source, VIEW)), "0");
}

#[test]
fn a_vector_behind_the_end_of_the_file_is_not_followed() {
    let mut source = Bytes(images::acceptance());
    let mut panel = Panel::default();
    panel.open(&mut source, VIEW);
    let mut press = |key| panel.press(&mut source, VIEW, key);
    assert!(press(Key::Open(1)).ends_with("\nA offset 4 code\n"));
    for key in [Key::Open(2), Key::Function(4), Key::Enter] {
        assert!(press(key).ends_with("\nX The file ends before this vector\n"));
    }
    let empty = |key| Panel::default().press(&mut Bytes(Vec::new()), VIEW, key);
    for key in [Key::Enter, Key::Function(4), Key::Function(5)] {
        assert!(!empty(key).contains("\nA offset"), "{key:?}");
    }
}

#[test]
fn a_file_that_is_no_raw_image_has_a_notice_instead_of_a_table() {
    assert_eq!(
        screen(b"\x7fELF\x01\x01\x01".to_vec(), VIEW),
        "A close\nN The AVR view shows raw Flash images, not ELF\n"
    );
    assert_eq!(
        screen(b":100000000C9434".to_vec(), VIEW),
        "A close\nN This is Intel HEX. Convert it: avr-objcopy -I ihex -O binary\n"
    );
}

#[test]
fn a_small_screen_still_has_a_row() {
    for rows in 0..8 {
        let text = screen(images::firmware(), View { rows });
        assert!(text.starts_with("W table 64 "), "{text}");
        assert!(text.contains("\nR 0 selected "), "{text}");
    }
}
