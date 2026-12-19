use super::{HIEW_ARM_WINDOW, hiew_arm_code};

const MOV: u32 = 0xE1A0_0000; // mov r0,r0
const NOPS: u32 = 0x9090_9090; // four x86 NOPs; condition LS in A32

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
    ]
}

/// Probes where the approximation still differs from HIEW 8.63. Each is a
/// file of one AL word that HIEW rejects; RAW-01 keeps them as an open gap.
const KNOWN_MISMATCHES: &[&str] = &[
    "stmia with x86 bytes x64",
    "bl . x64",
    "bx lr x64",
    "pop {r4,lr} x64",
    "push {r4,lr} x64",
    "b . x64",
    "mrc p15 x64",
    "bx with clear SBO bits x64",
    "bx r0 x64",
    "mov register-shifted x64",
    "mov pc,pc x64",
    "pop {r4,pc} x64",
];

#[test]
fn hiew_arm_detection_matches_the_measured_probes_except_the_listed_gaps() {
    let probes = hiew_probes();
    let mut mismatches = Vec::new();
    for (name, bytes, hiew_a32) in &probes {
        let window = &bytes[..bytes.len().min(HIEW_ARM_WINDOW)];
        let detected = hiew_arm_code(window, bytes.len() as u64);
        if detected != *hiew_a32 {
            assert!(
                KNOWN_MISMATCHES.contains(name),
                "{name}: HIEW chose A32 {hiew_a32}, the rule {detected}"
            );
            mismatches.push(*name);
        }
    }
    assert_eq!(
        mismatches, KNOWN_MISMATCHES,
        "a listed gap now matches HIEW"
    );
    assert_eq!(probes.len(), 61);
}

#[test]
fn hiew_arm_detection_needs_the_whole_window() {
    let bytes = repeated(MOV);
    assert!(hiew_arm_code(&bytes[..HIEW_ARM_WINDOW], 256));
    assert!(!hiew_arm_code(&bytes[..HIEW_ARM_WINDOW - 1], 256));
    assert!(!hiew_arm_code(&[], 0));
}
