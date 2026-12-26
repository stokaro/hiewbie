//! The decoders of the instruction set plugins, compiled for the host. The
//! plugin host contains a panic of a guest, but the user would lose Code.

use hiewbie_decoder_guest::{Call, Code, Instruction, MAX_OUTPUT, MAX_TEXT, Status, reply};

use crate::word;

#[path = "../../../plugins/alpha/src/decode.rs"]
mod alpha;
#[path = "../../../plugins/avr/src/decode.rs"]
mod avr;
#[path = "../../../plugins/chip8/src/decode.rs"]
mod chip8;
#[path = "../../../plugins/cosmac/src/decode.rs"]
mod cosmac;
#[path = "../../../plugins/ebc/src/decode.rs"]
mod ebc;
#[path = "../../../plugins/ebpf/src/decode.rs"]
mod ebpf;
#[path = "../../../plugins/gameboy/src/decode.rs"]
mod gameboy;
#[path = "../../../plugins/gba/src/decode.rs"]
mod gba;
#[path = "../../../plugins/huc6280/src/decode.rs"]
mod huc6280;
#[path = "../../../plugins/ia64/src/decode.rs"]
mod ia64;
#[path = "../../../plugins/loongarch/src/decode.rs"]
mod loongarch;
#[path = "../../../plugins/m6809/src/decode.rs"]
mod m6809;
#[path = "../../../plugins/m68k/src/decode.rs"]
mod m68k;
#[path = "../../../plugins/mcs51/src/decode.rs"]
mod mcs51;
#[path = "../../../plugins/mips/src/decode.rs"]
mod mips;
#[path = "../../../plugins/mos6502/src/decode.rs"]
mod mos6502;
#[path = "../../../plugins/msp430/src/decode.rs"]
mod msp430;
#[path = "../../../plugins/pdp11/src/decode.rs"]
mod pdp11;
#[path = "../../../plugins/pic/src/decode.rs"]
mod pic;
#[path = "../../../plugins/ppc/src/decode.rs"]
mod ppc;
#[path = "../../../plugins/riscv/src/decode.rs"]
mod riscv;
#[path = "../../../plugins/s390/src/decode.rs"]
mod s390;
#[path = "../../../plugins/sparc/src/decode.rs"]
mod sparc;
#[path = "../../../plugins/superh/src/decode.rs"]
mod superh;
#[path = "../../../plugins/tms9900/src/decode.rs"]
mod tms9900;
#[path = "../../../plugins/w65816/src/decode.rs"]
mod w65816;
#[path = "../../../plugins/xtensa/src/decode.rs"]
mod xtensa;
#[path = "../../../plugins/z80/src/decode.rs"]
mod z80;

/// A decoder with its longest instruction and the number of its profiles.
struct Decoder {
    decode: fn(&Code<'_>, &mut Instruction),
    profile: fn(i32, i32, u32, i32) -> i32,
    longest: usize,
    profiles: usize,
}

const DECODERS: [Decoder; 35] = [
    Decoder {
        decode: riscv::decode,
        profile: riscv::profile,
        longest: 22,
        profiles: 4,
    },
    Decoder {
        decode: mips::mips,
        profile: mips::mips_profile,
        longest: 4,
        profiles: 15,
    },
    Decoder {
        decode: mips::mips16,
        profile: mips::mips16_profile,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: mips::micromips,
        profile: mips::micromips_profile,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: ppc::ppc,
        profile: ppc::ppc_profile,
        longest: 8,
        profiles: 6,
    },
    Decoder {
        decode: loongarch::decode,
        profile: loongarch::profile,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: sparc::decode,
        profile: sparc::profile,
        longest: 4,
        profiles: 3,
    },
    Decoder {
        decode: s390::decode,
        profile: s390::profile,
        longest: 6,
        profiles: 12,
    },
    Decoder {
        decode: ebpf::decode,
        profile: ebpf::profile,
        longest: 16,
        profiles: 4,
    },
    Decoder {
        decode: alpha::decode,
        profile: alpha::profile,
        longest: 4,
        profiles: 5,
    },
    Decoder {
        decode: superh::decode,
        profile: superh::profile,
        longest: 4,
        profiles: 10,
    },
    Decoder {
        decode: ebc::decode,
        profile: ebc::profile,
        longest: 18,
        profiles: 1,
    },
    Decoder {
        decode: ia64::decode,
        profile: ia64::profile,
        longest: 16,
        profiles: 1,
    },
    Decoder {
        decode: mos6502::decode,
        // No header names a processor of this family.
        profile: |_, _, _, _| -1,
        longest: hiewbie_mos6502_decoder::LONGEST,
        profiles: 5,
    },
    Decoder {
        decode: gameboy::decode,
        // The Game Boy and the Game Boy Color have the same instructions.
        profile: |_, _, _, _| -1,
        longest: 3,
        profiles: 0,
    },
    Decoder {
        decode: z80::z80,
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: z80::i8080,
        profile: |_, _, _, _| -1,
        longest: 3,
        profiles: 4,
    },
    Decoder {
        decode: chip8::decode,
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 3,
    },
    Decoder {
        decode: cosmac::decode,
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: tms9900::decode,
        profile: |_, _, _, _| -1,
        longest: 6,
        profiles: 2,
    },
    Decoder {
        decode: m6809::decode,
        profile: |_, _, _, _| -1,
        longest: 5,
        profiles: 2,
    },
    Decoder {
        decode: mcs51::decode,
        // The plugin reads no header.
        profile: |_, _, _, _| -1,
        longest: 3,
        profiles: 2,
    },
    Decoder {
        decode: gba::arm,
        // The ARM7TDMI has one version, and its files name no machine.
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 0,
    },
    Decoder {
        decode: gba::thumb,
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 0,
    },
    Decoder {
        decode: pic::pic16,
        profile: |_, _, _, _| -1,
        longest: 2,
        profiles: 3,
    },
    Decoder {
        decode: pic::pic18,
        profile: |_, _, _, _| -1,
        longest: 6,
        profiles: 2,
    },
    Decoder {
        decode: huc6280::decode,
        profile: |_, _, _, _| -1,
        longest: 7,
        profiles: 2,
    },
    Decoder {
        decode: w65816::w65816,
        profile: |_, _, _, _| -1,
        longest: 4,
        profiles: 4,
    },
    Decoder {
        decode: w65816::spc700,
        profile: |_, _, _, _| -1,
        longest: 3,
        profiles: 0,
    },
    Decoder {
        decode: msp430::decode,
        profile: msp430::profile,
        longest: 8,
        profiles: 2,
    },
    Decoder {
        decode: m68k::decode,
        profile: m68k::profile,
        longest: 22,
        profiles: 14,
    },
    Decoder {
        decode: pdp11::octal,
        profile: |_, _, _, _| -1,
        longest: 6,
        profiles: 8,
    },
    Decoder {
        decode: pdp11::hex,
        profile: |_, _, _, _| -1,
        longest: 6,
        profiles: 8,
    },
    Decoder {
        decode: avr::decode,
        profile: avr::profile,
        longest: 4,
        profiles: 2,
    },
    Decoder {
        decode: xtensa::decode,
        profile: xtensa::profile,
        longest: 4,
        profiles: 4,
    },
];

pub(crate) fn check(data: &[u8]) {
    let selector = usize::from(data.first().copied().unwrap_or(0));
    let decoder = &DECODERS[selector % DECODERS.len()];
    let settings = data.get(1).copied().unwrap_or(0);
    let address = word(data, 2);
    let window = data.get(10..).unwrap_or_default();
    // One past the last profile stands for none.
    let profile = usize::from(settings >> 1) % (decoder.profiles + 1);
    let big_endian = settings & 1 != 0;

    let mut out = Instruction::new();
    let mut previous = None;
    let mut at = 0;
    while at < window.len() {
        let code = Code {
            bytes: &window[at..],
            before: &window[..at],
            previous,
            address: address.wrapping_add(at as u64),
            profile: Some(profile).filter(|profile| *profile < decoder.profiles),
            big_endian,
        };
        (decoder.decode)(&code, &mut out);
        assert!((1..=decoder.longest).contains(&out.length()));
        assert!(out.length() <= code.bytes.len());
        assert!(out.text().len() < MAX_TEXT, "the text is cut");
        // Another status can have a text, the reason.
        assert!(!out.text().is_empty() || out.status() != Status::Ok);
        assert!(out.text().bytes().all(|byte| (0x20..0x7f).contains(&byte)));
        assert_eq!(out.text().trim(), out.text());
        at += out.length();
        previous = Some(out.length());
    }

    // The whole call, as the export of the plugin makes it.
    let window = &window[..window.len().min(64 * decoder.longest)];
    let before = usize::from(settings >> 4);
    let mut output = vec![0; MAX_OUTPUT];
    let call = Call {
        length: window.len() as i32,
        address: address as i64,
        count: 64,
        profile: profile as i32 - 1,
        before: before as i32,
        order: i32::from(big_endian),
    };
    let length = reply(window, call, &mut output, decoder.decode);
    let reply = &output[..usize::try_from(length).expect("the arguments are in range")];
    assert_eq!(reply.is_empty(), window.len() <= before);
    assert!(reply.is_empty() || reply.ends_with(b"\n"));

    let chosen = (decoder.profile)(
        1 + i32::from(settings) % 3,
        (address >> 32) as i32,
        address as u32,
        i32::from(settings & 3),
    );
    // -2 says that the file has no code of the decoder.
    assert!((-2..decoder.profiles as i32).contains(&chosen));
}
