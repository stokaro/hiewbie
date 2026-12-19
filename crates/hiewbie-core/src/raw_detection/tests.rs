use super::{HIEW_ARM_PREFIX, hiew_arm_code};

const MOV: u32 = 0xE1A0_0000; // mov r0,r0
const NOPS: u32 = 0x9090_9090; // four x86 NOPs; condition LS in A32
const POP: u32 = 0xE8BD_4010; // pop {r4,lr}: AL, and no byte below 8

fn runs(runs: &[(u32, usize)]) -> Vec<u8> {
    runs.iter()
        .flat_map(|&(word, count)| word.to_le_bytes().repeat(count))
        .collect()
}

fn cycle(pattern: &[u32], words: usize) -> Vec<u8> {
    pattern
        .iter()
        .cycle()
        .take(words)
        .flat_map(|word| word.to_le_bytes())
        .collect()
}

fn repeated(word: u32) -> Vec<u8> {
    runs(&[(word, 64)])
}

/// The file start of a generated raw sample, padded to its measured length.
fn sample(words: &[u32], len: usize) -> Vec<u8> {
    let mut bytes: Vec<u8> = words.iter().flat_map(|word| word.to_le_bytes()).collect();
    bytes.resize(len, 0);
    bytes
}

/// Every raw file measured in HIEW 8.63 with `ArmCodeDetection` On (its
/// default), at 80×25, and whether HIEW opened it in A32 Decode.
fn hiew_probes() -> Vec<(&'static str, Vec<u8>, bool)> {
    let mut misaligned = vec![0x90, 0x90];
    misaligned.extend(MOV.to_le_bytes().repeat(63));
    misaligned.extend([0x90, 0x90]);
    vec![
        ("mov r0,r0 x64", repeated(MOV), true),
        ("mov and nops alternating", cycle(&[MOV, NOPS], 64), true),
        (
            "one mov in four",
            cycle(&[MOV, NOPS, NOPS, NOPS], 64),
            false,
        ),
        (
            "three movs in four",
            cycle(&[MOV, MOV, MOV, NOPS], 64),
            true,
        ),
        ("mov r0,#0 x64", repeated(0xE3A0_0000), true),
        ("pop {pc} x64", repeated(0xE8BD_8000), true),
        ("ldr r0,[pc] x64", repeated(0xE59F_0000), true),
        ("128 bytes of mov", runs(&[(MOV, 32)]), true),
        (
            "1 KiB, mov then nops",
            runs(&[(MOV, 128), (NOPS, 128)]),
            true,
        ),
        ("16 movs then nops", runs(&[(MOV, 16), (NOPS, 48)]), true),
        ("32 movs then nops", runs(&[(MOV, 32), (NOPS, 32)]), true),
        ("moveq x64", repeated(0x01A0_0000), false),
        ("condition NV x64", repeated(0xFFFF_FFFF), false),
        ("16 bytes of mov", runs(&[(MOV, 4)]), false),
        ("4 bytes of mov", runs(&[(MOV, 1)]), false),
        ("movs two bytes off", misaligned, false),
        ("stmia with x86 bytes x64", repeated(0xE890_9090), false),
        ("bl . x64", repeated(0xEBFF_FFFE), false),
        ("nops then movs", runs(&[(NOPS, 32), (MOV, 32)]), false),
        ("32 bytes of mov", runs(&[(MOV, 8)]), false),
        ("64 bytes of mov", runs(&[(MOV, 16)]), false),
        ("96 bytes of mov", runs(&[(MOV, 24)]), true),
        ("124 bytes of mov", runs(&[(MOV, 31)]), true),
        ("127 bytes of mov", runs(&[(MOV, 33)])[..127].to_vec(), true),
        ("129 bytes of mov", runs(&[(MOV, 33)])[..129].to_vec(), true),
        ("15 movs then nops", runs(&[(MOV, 15), (NOPS, 49)]), true),
        ("8 movs then nops", runs(&[(MOV, 8), (NOPS, 56)]), true),
        (
            "16 nops, 16 movs, nops",
            runs(&[(NOPS, 16), (MOV, 16), (NOPS, 32)]),
            false,
        ),
        (
            "8 nops, 24 movs, nops",
            runs(&[(NOPS, 8), (MOV, 24), (NOPS, 32)]),
            true,
        ),
        (
            "A32 data-processing sample",
            sample(
                &[
                    0xE201_20FF,
                    0xE221_20FF,
                    0xE241_20FF,
                    0xE261_20FF,
                    0xE281_20FF,
                    0xE2A1_20FF,
                    0xE2C1_20FF,
                    0xE2E1_20FF,
                    0xE301_20FF,
                    0xE321_20FF,
                    0xE341_20FF,
                    0xE361_20FF,
                    0xE381_20FF,
                    0xE3A1_20FF,
                    0xE3C1_20FF,
                    0xE3E1_20FF,
                ],
                440,
            ),
            true,
        ),
        (
            "Thumb sample",
            sample(
                &[
                    0x0888_0088,
                    0x1888_1088,
                    0x1E88_1C88,
                    0x2012_1A88,
                    0x3212_2912,
                    0x4011_3B12,
                    0x4091_4051,
                    0x4111_40D1,
                    0x4191_4151,
                    0x4211_41D1,
                    0x4291_4251,
                    0x4311_42D1,
                    0x4391_4351,
                    0x4488_43D1,
                    0x4688_45C8,
                    0x4798_4770,
                ],
                166,
            ),
            false,
        ),
        ("add x64", repeated(0xE080_0000), true),
        ("bx lr x64", repeated(0xE12F_FF1E), false),
        ("ldr post-indexed x64", repeated(0xE490_0004), true),
        ("media space x64", repeated(0xE610_0010), true),
        ("ldr register x64", repeated(0xE790_0001), true),
        ("pop {r4,lr} x64", repeated(0xE8BD_4010), false),
        ("push {r4,lr} x64", repeated(0xE92D_4010), false),
        ("ldmib x64", repeated(0xE990_0003), true),
        ("b . x64", repeated(0xEAFF_FFFE), false),
        ("ldc x64", repeated(0xED90_0A00), true),
        ("mrc p15 x64", repeated(0xEE10_0F10), false),
        ("swi x64", repeated(0xEF00_0000), true),
        ("adds register x64", repeated(0xE091_2003), true),
        ("bx with clear SBO bits x64", repeated(0xE12F_0F1E), false),
        ("undefined bx form x64", repeated(0xE12F_FF00), true),
        ("bx r0 x64", repeated(0xE12F_FF10), false),
        ("mov register-shifted x64", repeated(0xE1A0_4010), false),
        ("mov pc,pc x64", repeated(0xE1A0_F00F), false),
        ("and immediate x64", repeated(0xE201_20FF), true),
        ("pop {} x64", repeated(0xE8BD_0000), true),
        ("pop {r4} x64", repeated(0xE8BD_0010), true),
        ("pop {lr} x64", repeated(0xE8BD_4000), true),
        ("pop {r4,pc} x64", repeated(0xE8BD_8010), false),
        ("b next x64", repeated(0xEA00_0000), true),
        ("b forward x64", repeated(0xEA00_FFFE), true),
        ("bl next x64", repeated(0xEB00_0000), true),
        ("cdp x64", repeated(0xEE00_0000), true),
        ("mrc p0 x64", repeated(0xEE10_0010), true),
        (
            "mov, then pop {r4,lr} x3",
            cycle(&[MOV, 0xE8BD_4010, 0xE8BD_4010, 0xE8BD_4010], 64),
            true,
        ),
        (
            "mov and pop {r4,lr} alternating",
            cycle(&[MOV, 0xE8BD_4010], 64),
            true,
        ),
        // Seven or eight AL words among the first sixteen.
        ("7 movs, 9 nops", runs(&[(MOV, 7), (NOPS, 57)]), false),
        (
            "8 pops, 8 nops, movs",
            runs(&[(POP, 8), (NOPS, 8), (MOV, 48)]),
            true,
        ),
        (
            "7 pops, 9 nops, movs",
            runs(&[(POP, 7), (NOPS, 9), (MOV, 48)]),
            false,
        ),
        (
            "mov, 15 pops",
            runs(&[(MOV, 1), (POP, 15), (NOPS, 48)]),
            true,
        ),
        (
            "15 pops, mov",
            runs(&[(POP, 15), (MOV, 1), (NOPS, 48)]),
            true,
        ),
        ("16 pops, movs", runs(&[(POP, 16), (MOV, 48)]), true),
        (
            "mov, nop, 14 pops",
            runs(&[(MOV, 1), (NOPS, 1), (POP, 14), (NOPS, 48)]),
            true,
        ),
        (
            "mov, 2 nops, 13 pops",
            runs(&[(MOV, 1), (NOPS, 2), (POP, 13), (NOPS, 48)]),
            true,
        ),
        (
            "4 movs, 4 nops, 8 pops",
            runs(&[(MOV, 4), (NOPS, 4), (POP, 8), (NOPS, 48)]),
            true,
        ),
        (
            "4 movs, 5 nops, 7 pops",
            runs(&[(MOV, 4), (NOPS, 5), (POP, 7), (NOPS, 48)]),
            true,
        ),
        // The byte below 8 may come after the first sixteen words, in any
        // word, within the first 1024 bytes.
        ("24 pops, movs", runs(&[(POP, 24), (MOV, 40)]), true),
        ("32 pops, movs", runs(&[(POP, 32), (MOV, 32)]), true),
        ("48 pops, movs", runs(&[(POP, 48), (MOV, 16)]), true),
        ("63 pops, mov", runs(&[(POP, 63), (MOV, 1)]), true),
        ("64 pops, movs", runs(&[(POP, 64), (MOV, 64)]), true),
        ("127 pops, movs", runs(&[(POP, 127), (MOV, 129)]), true),
        ("255 pops, movs", runs(&[(POP, 255), (MOV, 257)]), true),
        (
            "16 pops, moveq",
            runs(&[(POP, 16), (0x01A0_0000, 48)]),
            true,
        ),
        (
            "pops with 07h in a condition byte",
            runs(&[(POP, 40), (0x07BD_4010, 1), (POP, 23)]),
            true,
        ),
        ("1023 pops, movs", runs(&[(POP, 1023), (MOV, 64)]), false),
        ("1024 pops, movs", runs(&[(POP, 1024), (MOV, 64)]), false),
        ("2048 pops, movs", runs(&[(POP, 2048), (MOV, 64)]), false),
        ("4096 pops, movs", runs(&[(POP, 4096), (MOV, 64)]), false),
        ("16384 pops, movs", runs(&[(POP, 16384), (MOV, 64)]), false),
        ("pops only, 64 KiB", runs(&[(POP, 16448)]), false),
        ("65 bytes of mov", runs(&[(MOV, 17)])[..65].to_vec(), true),
        ("66 bytes of mov", runs(&[(MOV, 17)])[..66].to_vec(), true),
        ("67 bytes of mov", runs(&[(MOV, 17)])[..67].to_vec(), true),
        ("68 bytes of mov", runs(&[(MOV, 17)]), true),
        ("72 bytes of mov", runs(&[(MOV, 18)]), true),
        ("76 bytes of mov", runs(&[(MOV, 19)]), true),
        ("80 bytes of mov", runs(&[(MOV, 20)]), true),
        ("84 bytes of mov", runs(&[(MOV, 21)]), true),
        ("88 bytes of mov", runs(&[(MOV, 22)]), true),
        ("92 bytes of mov", runs(&[(MOV, 23)]), true),
    ]
}

fn detected(bytes: &[u8]) -> bool {
    hiew_arm_code(
        &bytes[..bytes.len().min(HIEW_ARM_PREFIX)],
        bytes.len() as u64,
    )
}

#[test]
fn hiew_arm_detection_matches_every_measured_probe() {
    let probes = hiew_probes();
    for (name, bytes, hiew_a32) in &probes {
        assert_eq!(detected(bytes), *hiew_a32, "{name}");
    }
    assert_eq!(probes.len(), 96);
}

/// 534 more HIEW 8.63 captures change one low byte of `pop {r4,lr}`
/// (`E8BD4010`), repeated through a 256-byte file. HIEW chose A32 exactly
/// when the changed byte was below 8.
#[test]
fn hiew_arm_detection_matches_the_single_byte_sweeps() {
    for byte in 0..=0xFF_u32 {
        let low = repeated(0xE8BD_4000 | byte);
        let middle = repeated(0xE8BD_0010 | byte << 8);
        assert_eq!(detected(&low), byte < 8, "E8BD40{byte:02X}");
        assert_eq!(detected(&middle), byte < 8, "E8BD{byte:02X}10");
    }
    for byte in (0..=0x10).chain([0x20, 0x40, 0x80, 0xBD, 0xFF]) {
        let high = repeated(0xE800_4010 | byte << 16);
        assert_eq!(detected(&high), byte < 8, "E8{byte:02X}4010");
    }
}

/// HIEW 8.63 at 80×25 and 100×35: a 4096-byte file of `pop {r4,lr}` with
/// one zero byte started in A32 only when that byte was in the first 1024.
#[test]
fn hiew_arm_detection_reads_the_first_1024_bytes() {
    let pops = runs(&[(POP, 1024)]);
    for at in [
        1023, 1024, 1279, 1280, 1535, 1536, 1839, 1840, 2047, 2048, 3071,
    ] {
        let mut bytes = pops.clone();
        bytes[at] = 0;
        assert_eq!(detected(&bytes), at < HIEW_ARM_PREFIX, "zero at {at}");
    }
}

#[test]
fn hiew_arm_detection_needs_sixteen_words() {
    let bytes = repeated(MOV);
    assert!(hiew_arm_code(&bytes[..64], 256));
    assert!(!hiew_arm_code(&bytes[..63], 256));
    assert!(!hiew_arm_code(&[], 0));
}
