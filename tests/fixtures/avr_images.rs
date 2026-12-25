//! Independently authored AVR programs for format, decoder and assembler tests.
//!
//! The bytes are those of GNU binutils for AVR (avr-as, avr-ld and
//! avr-objcopy 2.26.20160125) for the sources in the comments, and not the
//! output of the plugin. `scripts/generate_avr_vectors.py` checks them.
//! Nothing comes from a commercial or third-party firmware.

#![allow(dead_code, reason = "shared fixtures")]

/// Where the code of [`elf`] is in its file. Its address is 0.
pub const ELF_OFFSET: u64 = 0x100;

/// `rjmp 0x4`, `nop`, `ldi r16,0x2a` and `ret`: the example of the AVR issue.
pub fn acceptance() -> Vec<u8> {
    vec![0x01, 0xc0, 0x00, 0x00, 0x0a, 0xe2, 0x08, 0x95]
}

/// The first word of a `jmp`, without the second.
pub fn truncated() -> Vec<u8> {
    vec![0x0c, 0x94]
}

/// A firmware image of 148 bytes for the ATmega328P: the 26 vectors, each a
/// `jmp`, and a short program.
///
/// Vector 0 (RESET) leads to `main` at 68h, vector 16 (TIMER0_OVF) to `ovf` at
/// 92h and the others to `bad` at 8Ch. `main` has `ldi r16,0x2a` at 74h,
/// `rcall 0x90` at 76h, `call 0x90` at 78h, `breq 0x8a` at 86h and `rjmp 0x68`
/// at 8Ah. `sub1` at 90h is a `ret`.
///
/// ```text
/// .text
/// .global _start
/// _start:
///  jmp main
///  .rept 15
///  jmp bad
///  .endr
///  jmp ovf
///  .rept 9
///  jmp bad
///  .endr
/// main:
///  eor r1,r1
///  out 0x3f,r1
///  ldi r28,0xff
///  ldi r29,0x08
///  out 0x3e,r29
///  out 0x3d,r28
///  ldi r16,0x2a
///  rcall sub1
///  call sub1
///  sbi 0x04,5
///  lds r24,0x0100
///  sts 0x0100,r24
///  breq 1f
///  ldd r25,Y+2
/// 1: rjmp main
/// bad:
///  jmp _start
/// sub1:
///  ret
/// ovf:
///  reti
/// ```
#[rustfmt::skip]
pub fn firmware() -> Vec<u8> {
    vec![
        // 00: the vectors.
        0x0c, 0x94, 0x34, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x49, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        0x0c, 0x94, 0x46, 0x00, 0x0c, 0x94, 0x46, 0x00,
        // 68: main.
        0x11, 0x24, 0x1f, 0xbe, 0xcf, 0xef, 0xd8, 0xe0, 0xde, 0xbf, 0xcd, 0xbf, 0x0a, 0xe2, 0x0c, 0xd0,
        0x0e, 0x94, 0x48, 0x00, 0x25, 0x9a, 0x80, 0x91, 0x00, 0x01, 0x80, 0x93, 0x00, 0x01, 0x09, 0xf0,
        0x9a, 0x81, 0xee, 0xcf,
        // 8c: bad, sub1 and ovf.
        0x0c, 0x94, 0x00, 0x00, 0x08, 0x95, 0x18, 0x95,
    ]
}

/// An ELF32 file with [`acceptance`] in one executable segment at address 0,
/// for EM_AVR (83) and marked for avr5, like a file of avr-gcc for the
/// ATmega328P. Its entry point is 0, which ELF reads as no entry.
pub fn elf() -> Vec<u8> {
    let code = acceptance();
    let mut image = b"\x7fELF\x01\x01\x01".to_vec();
    image.resize(16, 0);
    let half = |image: &mut Vec<u8>, value: u16| image.extend(value.to_le_bytes());
    let word = |image: &mut Vec<u8>, value: u32| image.extend(value.to_le_bytes());
    // e_type and e_machine.
    half(&mut image, 2);
    half(&mut image, 83);
    // e_version, e_entry, e_phoff, e_shoff and e_flags.
    for value in [1, 0, 52, 0, 5] {
        word(&mut image, value);
    }
    // The sizes and counts of the header: one program header, no sections.
    for value in [52, 32, 1, 40, 0, 0] {
        half(&mut image, value);
    }
    // PT_LOAD: offset, addresses, sizes, read and execute, alignment.
    let (offset, size) = (ELF_OFFSET as u32, code.len() as u32);
    for value in [1, offset, 0, 0, size, size, 5, 2] {
        word(&mut image, value);
    }
    image.resize(ELF_OFFSET as usize, 0);
    image.extend(code);
    image
}
