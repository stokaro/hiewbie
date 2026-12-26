use super::*;
use crate::formats::VirtualAddress;

const ADDRESS: u64 = 0x1000_0000;

fn site(thumb: bool, revision: Option<ArmRevision>) -> ArmSite {
    ArmSite {
        thumb,
        endian: Endian::Little,
        place: VirtualAddress::new(ADDRESS).into(),
        revision,
        it: thumb.then(ThumbItState::default),
    }
}

/// The IT state after the halfword of an IT instruction.
fn after_it(halfword: u16) -> Option<ThumbItState> {
    let mut state = Some(ThumbItState::default());
    let row = decode_thumb_with_it(
        &halfword.to_le_bytes(),
        VirtualAddress::new(ADDRESS - 2),
        Endian::Little,
        None,
        None,
        &mut state,
    );
    assert_eq!(row.status, DecodeStatus::Decoded, "{}", row.text);
    state
}

fn decoded(bytes: &[u8], site: ArmSite) -> Option<String> {
    let row = if site.thumb {
        let mut state = site.it;
        decode_thumb_with_it(
            bytes,
            site.place,
            site.endian,
            site.revision,
            None,
            &mut state,
        )
    } else {
        decode_in_profile(
            bytes,
            site.place,
            InstructionProfile {
                mode: DecodeMode::Arm,
                hiew_x86: false,
                cpu: None,
                arm_revision: site.revision,
            },
            site.endian,
        )?
    };
    (row.status == DecodeStatus::Decoded && row.bytes().len() == bytes.len()).then_some(row.text)
}

fn assembled(source: &str, site: ArmSite) -> Result<Vec<String>, AssemblyError> {
    encode(source, site, |name: &str| {
        (name == "target").then_some(VirtualAddress::new(ADDRESS + 0x100))
    })
    .map(|encodings| encodings.iter().map(|bytes| hex(bytes)).collect())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks(2)
        .map(|digits| u8::from_str_radix(str::from_utf8(digits).unwrap(), 16).unwrap())
        .collect()
}

/// Assemble what Decode shows and expect encodings with the same meaning.
/// Returns `None` if Decode does not know the word, and otherwise
/// whether the word is the same.
fn round_trip(word: &[u8], site: ArmSite) -> Option<bool> {
    let text = decoded(word, site)?;
    let encodings = encode(&source_text(&text, site.mode()), site, |_: &str| None)
        .unwrap_or_else(|error| panic!("{} {text}: {error}", hex(word)));
    for encoding in &encodings {
        let again = decoded(encoding, site).unwrap();
        assert_eq!(plain(&again), plain(&text), "{text}: {again}");
    }
    if word[0].is_multiple_of(16) {
        other_registers(&text, site);
    }
    Some(encodings.iter().any(|encoding| encoding == word))
}

/// Put another register in the place of each core register of the text. The
/// encoding, if there is one, still has the meaning of the source.
fn other_registers(text: &str, site: ArmSite) {
    let words: Vec<_> = text
        .match_indices(|first: char| first.is_ascii_alphanumeric())
        .map(|(start, _)| start)
        .filter(|start| {
            *start > 0
                && !text.as_bytes()[start - 1].is_ascii_alphanumeric()
                && text.as_bytes()[start - 1] != b'_'
                && text.as_bytes()[start - 1] != b'.'
        })
        .collect();
    for start in words {
        let rest = &text[start..];
        let end = rest
            .find(|next: char| !next.is_ascii_alphanumeric())
            .unwrap_or(rest.len());
        let name = &rest[..end];
        let core = matches!(name, "sp" | "lr" | "pc" | "sb" | "fp" | "ip" | "sl")
            || name
                .strip_prefix('r')
                .is_some_and(|number| number.parse::<u8>().is_ok());
        if !core {
            continue;
        }
        for register in ["pc", "sp", "lr", "r1"] {
            let source = format!("{}{register}{}", &text[..start], &rest[end..]);
            let Ok(encodings) = encode(&source_text(&source, site.mode()), site, |_: &str| None)
            else {
                continue;
            };
            for encoding in encodings {
                let again = decoded(&encoding, site).unwrap();
                assert_eq!(plain(&again), plain(&source), "{source}: {again}");
            }
        }
    }
}

/// The text without its spelling variants: the width, a repeated first
/// operand, the default mode of LDM and STM, the order of a register list,
/// and the names of ADR, PUSH, POP and of the registers.
fn plain(text: &str) -> String {
    let mut text = text.replace(".w", "").replace("stmia", "stm");
    for (name, plain) in [
        ("r9", "sb"),
        ("r10", "sl"),
        ("r11", "fp"),
        ("r12", "ip"),
        ("apsr_nzcv", "pc"),
    ] {
        text = text.replace(name, plain);
    }
    let Some((name, operands)) = text.split_once(' ') else {
        return text;
    };
    if let Some((before, list)) = operands.split_once('{') {
        let (list, after) = list.split_once('}').unwrap_or((list, ""));
        let mut list: Vec<_> = list.split(", ").collect();
        list.sort_unstable();
        let (name, before) = if before == "sp!, " {
            let name = name.replace("ldm", "pop").replace("stmdb", "push");
            (name, "")
        } else {
            (name.to_owned(), before)
        };
        return format!("{name} {before}{{{}}}{after}", list.join(", "));
    }
    let relative = ["add", "sub", "adr"]
        .iter()
        .any(|base| name.starts_with(base));
    if relative && (operands.contains(", pc, ") || name.starts_with("adr")) {
        return format!("adr {}", operands.split(',').next().unwrap_or_default());
    }
    if operands.matches(", ").count() == 1 {
        let first = operands.split(',').next().unwrap_or_default();
        return format!("{name} {first}, {operands}");
    }
    text
}

/// A generated A32 or 32-bit Thumb word. Many classes have a field of ones.
fn generated(state: &mut u32, thumb: bool) -> Vec<u8> {
    let mut next = || {
        *state ^= *state << 13;
        *state ^= *state >> 17;
        *state ^= *state << 5;
        *state
    };
    let (mut word, shape) = (next(), next());
    if thumb {
        word = word & 0x07ff_ffff | [0xe800_0000, 0xf000_0000, 0xf800_0000][shape as usize % 3];
        word |= [0, 0xf000, 0x00f0, 0xf000_f000 & 0x0000_ffff][(shape >> 8) as usize % 4];
        let mut bytes = ((word >> 16) as u16).to_le_bytes().to_vec();
        bytes.extend((word as u16).to_le_bytes());
        return bytes;
    }
    word = word & 0x0fff_ffff
        | [0xe000_0000, 0xe000_0000, 0x1000_0000, 0xf000_0000][shape as usize % 4];
    match (shape >> 8) % 5 {
        0 => word &= !0xf00,
        1 => word &= !0xf000,
        2 => word |= 0xf0000,
        3 => word |= 0xf000,
        _ => {}
    }
    word.to_le_bytes().to_vec()
}

#[test]
fn generated_words_survive_a_round_trip_in_every_version() {
    let mut state = 0x2545_f491;
    let versions = [None].into_iter().chain(ArmRevision::ALL.map(Some));
    for version in versions {
        for thumb in [false, true] {
            let count = if version.is_none() { 1600 } else { 200 };
            let results: Vec<_> = (0..count)
                .filter_map(|_| round_trip(&generated(&mut state, thumb), site(thumb, version)))
                .collect();
            let same = results.iter().filter(|same| **same).count();
            let early = version.is_some_and(|version| !version.includes(ArmRevision::V6T2));
            assert!(results.len() > count / 8 || thumb && early, "{version:?}");
            // The rest has fields that the version ignores.
            assert!(same * 4 >= results.len() * 3, "{version:?} {same}");
        }
        for halfword in (0..0xe800_u16).step_by(if version.is_none() { 23 } else { 211 }) {
            round_trip(&halfword.to_le_bytes(), site(true, version));
        }
    }
}

#[test]
fn an_it_block_changes_the_flags_and_the_condition() {
    let mut state = 0x9e37_79b9;
    for halfword in [0xbf18, 0xbfb4] {
        let site = ArmSite {
            it: after_it(halfword),
            ..site(true, None)
        };
        for halfword in (0..0xe800_u16).step_by(37) {
            round_trip(&halfword.to_le_bytes(), site);
        }
        for _ in 0..400 {
            round_trip(&generated(&mut state, true), site);
        }
    }

    let not_equal = ArmSite {
        it: after_it(0xbf18),
        ..site(true, None)
    };
    let open = site(true, None);
    for (source, inside, outside) in [
        ("movne r0, 1", "0120", None),
        ("addne r1, r2, r3", "d118", None),
        ("addsne r1, r2, r3", "12eb0301", None),
        ("bkpt 34", "34be", Some("34be")),
        ("vaddne.f32 s0, s1, s2", "30ee810a", None),
        ("bne target", "7ee0", Some("7ed1")),
    ] {
        let first = |site| assembled(source, site).map(|encodings| encodings[0].clone());
        assert_eq!(first(not_equal).as_deref(), Ok(inside), "{source}");
        match outside {
            Some(outside) => assert_eq!(first(open).as_deref(), Ok(outside), "{source}"),
            None => assert_eq!(
                first(open),
                Err(AssemblyError::UnsupportedForm(
                    "A Thumb condition needs an IT instruction"
                )),
                "{source}"
            ),
        }
    }
    assert_eq!(
        assembled("moveq r0, 1", not_equal),
        Err(AssemblyError::UnsupportedForm(
            "The condition differs from the IT block"
        ))
    );
    assert_eq!(
        assembled("cbz r0, target", not_equal),
        Err(AssemblyError::UnsupportedForm(
            "Not permitted in an IT block"
        ))
    );
    for (source, encoding) in [
        ("it eq", "08bf"),
        ("ite ne", "14bf"),
        ("ittee lo", "39bf"),
        ("itttt cs", "21bf"),
        ("it al", "e8bf"),
    ] {
        assert_eq!(
            assembled(source, open).as_deref(),
            Ok(&[encoding.to_owned()][..])
        );
    }
}

/// The texts of these fixtures come from LLVM MC.
#[test]
fn llvm_texts_give_the_llvm_words() {
    let mut checked = 0;
    for fixture in [
        include_str!("../../../../../tests/fixtures/arm-neon-immediates.tsv"),
        include_str!("../../../../../tests/fixtures/arm-neon-misc.tsv"),
        include_str!("../../../../../tests/fixtures/arm-neon-mixed-and-permute.tsv"),
        include_str!("../../../../../tests/fixtures/arm-neon-register-transfers.tsv"),
        include_str!("../../../../../tests/fixtures/arm-neon-structures.tsv"),
        include_str!("../../../../../tests/fixtures/arm-neon-three-same.tsv"),
        include_str!("../../../../../tests/fixtures/arm-vfp-and-system.tsv"),
    ] {
        for line in fixture.lines().filter(|line| !line.starts_with('#')) {
            let mut columns = line.split('\t');
            let (Some(a32), Some(t32), Some(text)) =
                (columns.next(), columns.next(), columns.next())
            else {
                panic!("{line}");
            };
            for (word, thumb) in [(a32, false), (t32, true)] {
                if word.len() == 8 && round_trip(&bytes(word), site(thumb, None)).is_some() {
                    assert!(!matches!(text, "" | "-" | "invalid"), "{line}");
                    checked += 1;
                }
            }
        }
    }
    assert!(checked > 6000, "{checked}");
}

#[test]
fn sources_choose_the_documented_encodings() {
    for (source, thumb, expected) in [
        // Numbers are hexadecimal, and `t` marks a decimal one.
        ("mov r0, #10", false, &["1000a0e3"][..]),
        ("mov r0, 10t", false, &["0a00a0e3"]),
        ("MOVW R1, FFFF", false, &["ff1f0fe3"]),
        ("add r0, r1, r2, lsl #10t", false, &["020581e0"]),
        ("add r0, r2", false, &["020080e0"]),
        ("addseq r0, r1, 1", false, &["01009102"]),
        // The operation changes if only the opposite constant fits.
        ("add r0, r1, -1", false, &["010041e2"]),
        ("cmp r0, -1", false, &["010070e3"]),
        ("mov r0, -1", false, &["0000e0e3"]),
        ("and r0, r1, FFFFFF00", false, &["ff00c1e3"]),
        ("adc r0, r1, -1", false, &["0000c1e2"]),
        // Both signs of an offset and of a missing one.
        ("ldr r0, [r1]", false, &["000091e5"]),
        ("ldr r0, [r1, -0]", false, &["000011e5"]),
        ("ldr r0, [r1, -4]!", false, &["040031e5"]),
        ("ldr r0, [r1], -r2, lsl 2", false, &["020111e6"]),
        ("ldr r0, target", false, &["f8009fe5"]),
        ("ldrd r0, r1, [r2]", false, &["d000c2e1"]),
        ("adr r0, target", false, &["f8008fe2"]),
        ("b target", false, &["3e0000ea"]),
        ("blx target+2", false, &["3e0000fb"]),
        ("ldmia sp!, {r0-r3, pc}", false, &["0f80bde8"]),
        ("push {r4}", false, &["04402de5"]),
        ("vmov.f32 s0, #1.5", false, &["080ab7ee"]),
        ("vmov.i32 d0, #ff00", false, &["1f0287f3"]),
        ("vpush {d8-d15}", false, &["108b2ded"]),
        ("vld1.32 {d0[1]}, [r0:32]!", false, &["bd08a0f4"]),
        ("vld2.8 {q0}, [r1]", false, &["0f0821f4"]),
        ("mrc p15, 0, r0, c1, c0", false, &["100f11ee"]),
        // Thumb lists the 16-bit encoding first. A suffix selects one.
        ("movs r0, 1", true, &["0120", "5ff00100"]),
        ("movs.w r0, 1", true, &["5ff00100"]),
        ("movs.n r0, 1", true, &["0120"]),
        ("mov r0, 1", true, &["4ff00100"]),
        ("mov r0, 1234", true, &["41f23420"]),
        ("mov r8, r9", true, &["c846", "4fea0908"]),
        ("b target", true, &["7ee0", "00f07eb8"]),
        ("bl target", true, &["00f07ef8"]),
        ("blx target", true, &["00f07ee8"]),
        ("cbnz r1, 10000040", true, &["f1b9"]),
        ("ldr r0, target", true, &["3f48", "dff8fc00"]),
        ("ldr r0, [r1, -4]", true, &["51f8040c"]),
        ("tbh [pc, r0, lsl 1]", true, &["dfe810f0"]),
        ("subs pc, lr, 4", true, &["def3048f"]),
        ("ldm r0, {r0, r1}", true, &["03c8", "90e80300"]),
    ] {
        let found = assembled(source, site(thumb, None));
        assert_eq!(
            found.as_deref(),
            Ok(&expected
                .iter()
                .map(|text| (*text).to_owned())
                .collect::<Vec<_>>()[..]),
            "{source}"
        );
    }

    let big = |thumb| ArmSite {
        endian: Endian::Big,
        ..site(thumb, None)
    };
    assert_eq!(
        assembled("mov r0, r1", big(false)).as_deref(),
        Ok(&["e1a00001".to_owned()][..])
    );
    assert_eq!(
        assembled("bl target", big(true)).as_deref(),
        Ok(&["f000f87e".to_owned()][..])
    );
}

#[test]
fn a_version_refuses_what_it_does_not_have() {
    use ArmRevision::{V4T, V5T, V5TE, V6, V6K, V6T2, V7, V8};
    for (source, thumb, version, expected) in [
        ("blx r0", false, V4T, Err(AssemblyError::RequiresArm(V5T))),
        (
            "ldrd r0, r1, [r2]",
            false,
            V5T,
            Err(AssemblyError::RequiresArm(V5TE)),
        ),
        (
            "rev r0, r1",
            false,
            V5TE,
            Err(AssemblyError::RequiresArm(V6)),
        ),
        ("nop", false, V6, Err(AssemblyError::RequiresArm(V6K))),
        ("nop", false, V6K, Ok("00f020e3")),
        (
            "movw r0, 1",
            false,
            V6K,
            Err(AssemblyError::RequiresArm(V6T2)),
        ),
        ("dmb", false, V6T2, Err(AssemblyError::RequiresArm(V7))),
        ("sevl", false, V7, Err(AssemblyError::RequiresArm(V8))),
        ("sevl", false, V4T, Err(AssemblyError::RequiresArm(V8))),
        ("hint 5", false, V7, Ok("05f020e3")),
        (
            "swp r0, r1, [r2]",
            false,
            V8,
            Err(AssemblyError::RemovedFromArm(V8)),
        ),
        ("mov r0, r1", true, V5T, Err(AssemblyError::RequiresArm(V6))),
        (
            "add.w r0, r1, r2",
            true,
            V6,
            Err(AssemblyError::RequiresArm(V6T2)),
        ),
        ("nop", true, V6K, Err(AssemblyError::RequiresArm(V6T2))),
        ("mov r8, r8", true, V4T, Ok("c046")),
        ("msr cpsr, 0", false, V5TE, Ok("00f020e3")),
    ] {
        let found = assembled(source, site(thumb, Some(version))).map(|found| found[0].clone());
        assert_eq!(
            found.as_deref(),
            expected.as_ref().map(|text| *text),
            "{source} {version}"
        );
    }
    assert_eq!(
        AssemblyError::RequiresArm(V6T2).to_string(),
        "Requires ARMv6T2"
    );
    assert_eq!(
        AssemblyError::RemovedFromArm(V8).to_string(),
        "Not in ARMv8"
    );
}

#[test]
fn errors_describe_the_closest_encoding() {
    for (source, thumb, expected) in [
        ("", false, "Expected an instruction mnemonic"),
        ("frob r0", false, "Illegal instruction: frob"),
        ("add r0, r1", true, ""),
        ("mov r0", false, "An operand is missing"),
        ("add r0, r1, r2, r3", false, "Too many operands"),
        ("add r0, r1, 101", false, "The value does not fit its field"),
        (
            "b 10000002",
            false,
            "The value is not a multiple of its unit",
        ),
        ("ldr r0, [r1", false, "Invalid ARM operand list"),
        ("push {r1, r1}", false, "A register is listed twice"),
        ("push {r3-r1}", false, "A register range is reversed"),
        (
            "ldrd r0, r2, [r3]",
            false,
            "The second register must follow the first",
        ),
        (
            "ldrd r1, r2, [r3]",
            false,
            "The architecture does not define these operands",
        ),
        ("dmbeq", false, "This instruction has no condition"),
        (
            "vld2.8 {d0, d3}, [r0]",
            false,
            "The registers of a list must be in a row",
        ),
        (
            "vld1.8 {d0}, [r0:128]",
            false,
            "The instruction does not have this alignment",
        ),
        ("movs.n r8, 1", true, "No encoding has the requested width"),
        (
            "adds.n r0, r1, 100",
            true,
            "No encoding has the requested width",
        ),
        (
            "b missing",
            false,
            "Unresolved or ambiguous symbol: missing",
        ),
        (
            "b 100000000",
            false,
            "The target is outside the 32-bit address space",
        ),
    ] {
        match assembled(source, site(thumb, None)) {
            Ok(found) => assert_eq!(expected, "", "{source}: {found:?}"),
            Err(error) => assert_eq!(error.to_string(), expected, "{source}"),
        }
    }
    let site = ArmSite {
        place: VirtualAddress::new(1 << 32).into(),
        ..site(true, None)
    };
    let error = encode("nop", site, |_: &str| None).unwrap_err();
    assert_eq!(error.to_string(), "ARM instruction addresses have 32 bits");
}

/// Decode shows the address of a literal in brackets.
#[test]
fn a_literal_address_has_optional_brackets() {
    for thumb in [false, true] {
        let site = site(thumb, None);
        let at = |source: &str| assembled(source, site);
        for name in ["ldr r0,", "ldrsb r1,", "ldrd r2,r3,"] {
            let expected = at(&format!("{name} 10000020")).unwrap();
            for address in ["[010000020]", "[VA 010000020]", "[ 0x10000020 ]"] {
                let source = format!("{name}{address}");
                assert_eq!(at(&source).unwrap(), expected, "{source}");
            }
        }
        assert!(at("b [10000020]").is_err());
        assert!(at("ldr r0,[]").is_err());
    }
}

/// Decode shows the address of every operand with an offset from PC, so the
/// text of such a row works as input. In Thumb code a store cannot use PC.
#[test]
fn every_instruction_with_a_pc_offset_takes_its_address() {
    let encodings = |source: &str, thumb| assembled(source, site(thumb, None));
    // The PC of an ARM instruction is 8 bytes after it and of a Thumb
    // instruction 4.
    for (name, arm, thumb) in [
        ("str r0,", true, false),
        ("strb r0,", true, false),
        ("strh r0,", true, false),
        ("strd r2,r3,", true, false),
        ("ldr r0,", true, true),
        ("ldrb r0,", true, true),
        ("ldrh r0,", true, true),
        ("ldrsb r0,", true, true),
        ("ldrsh r0,", true, true),
        ("ldrd r2,r3,", true, true),
        ("vstr s0,", true, false),
        ("vstr d0,", true, false),
        ("vstr.16 s0,", true, false),
        ("vldr s0,", true, true),
        ("vldr d0,", true, true),
        ("pld", true, true),
        ("pli", true, true),
        ("ldc p5,c1,", true, true),
        ("ldcl p5,c1,", true, true),
        ("ldc2 p5,c1,", true, true),
        ("ldc2l p5,c1,", true, true),
        ("stc p5,c1,", true, false),
        ("stcl p5,c1,", true, false),
        ("stc2 p5,c1,", true, false),
        ("stc2l p5,c1,", true, false),
    ] {
        for (is_thumb, valid, pc) in [(false, arm, 8), (true, thumb, 4)] {
            let start = site(is_thumb, None).place.address.get();
            for (offset, sign) in [(0x14, ""), (-0x10, "-")] {
                let address = (start + pc).strict_add_signed(offset);
                let magnitude = offset.unsigned_abs();
                let relative = encodings(&format!("{name} [pc,{sign}{magnitude:X}]"), is_thumb);
                for source in [
                    format!("{name} [0{address:08X}]"),
                    format!("{name} 0{address:08X}"),
                ] {
                    let encoded = encodings(&source, is_thumb);
                    assert_eq!(encoded.is_ok(), valid, "{source} {is_thumb} {encoded:?}");
                    if valid {
                        assert_eq!(
                            encoded.unwrap()[0],
                            relative.as_ref().unwrap()[0],
                            "{source}"
                        );
                    }
                }
            }
        }
    }
    // PLDW has no form with PC.
    for thumb in [false, true] {
        assert!(encodings("pldw [10000020]", thumb).is_err());
    }
}
