use std::cell::RefCell;
use std::hint::black_box;

use hiewbie_core::codepage::{cp437, cp866};
use hiewbie_core::encoding::{self, Decoder, EncodingId};

use super::{BASELINE_BYTES, CHECKSUM, LIVE_BYTES, RETAINED_BYTES, SEEKS, SOURCE_BYTES};
use std::sync::atomic::Ordering::Relaxed;

const CHUNK_BYTES: usize = 4096;
const CASES: u32 = 12;

thread_local! {
    static INPUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

fn profile(case: u32) -> EncodingId {
    encoding::resolve(if case.is_multiple_of(2) {
        "cp437"
    } else {
        "cp866"
    })
    .unwrap()
}

fn input_size(case: u32) -> usize {
    assert!(case < CASES);
    if case < 6 { 64 * 1024 } else { 512 * 1024 }
}

#[unsafe(no_mangle)]
pub extern "C" fn prepare_lookup(case: u32) {
    let id = profile(case);
    let size = input_size(case);
    let bytes = (0x20..=0x7e).chain(0x80..=0x9f);
    let legacy = if case.is_multiple_of(2) { cp437 } else { cp866 };
    for byte in bytes.clone() {
        assert_eq!(encoding::decode_byte(id, byte), Some(legacy(byte)));
    }
    INPUT.with_borrow_mut(|input| {
        input.clear();
        input.extend(bytes.cycle().take(size));
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn measure_lookup(case: u32) {
    INPUT.with_borrow(|input| {
        assert_eq!(input.len(), input_size(case));
        let id = profile(case);
        let bytes = black_box(input.as_slice());
        super::begin_measurement();
        let checksum = match (case / 2) % 3 {
            0 if case.is_multiple_of(2) => scalar_checksum(bytes, cp437),
            0 => scalar_checksum(bytes, cp866),
            1 => scalar_checksum(bytes, |byte| encoding::decode_byte(id, byte).unwrap()),
            _ => stream_checksum(id, bytes),
        };
        CHECKSUM.store(checksum as usize, Relaxed);
        SOURCE_BYTES.store(bytes.len(), Relaxed);
        SEEKS.store(bytes.len(), Relaxed);
        RETAINED_BYTES.store(
            LIVE_BYTES
                .load(Relaxed)
                .saturating_sub(BASELINE_BYTES.load(Relaxed)),
            Relaxed,
        );
    });
}

fn scalar_checksum(bytes: &[u8], decode: impl Fn(u8) -> char) -> u32 {
    bytes
        .iter()
        .fold(0u32, |sum, &byte| sum.wrapping_add(u32::from(decode(byte))))
}

fn stream_checksum(id: EncodingId, bytes: &[u8]) -> u32 {
    let mut decoder = Decoder::new(id, 0);
    let mut checksum = 0u32;
    let mut offset = 0u64;
    for (index, chunk) in bytes.chunks(CHUNK_BYTES).enumerate() {
        let end = (index + 1) * CHUNK_BYTES == bytes.len();
        let progress = decoder
            .feed_with(chunk, end, CHUNK_BYTES, |unit| {
                assert!(unit.is_valid());
                assert_eq!(unit.source, offset..offset + 1);
                offset += 1;
                for character in unit.text.chars() {
                    checksum = checksum.wrapping_add(u32::from(character));
                }
            })
            .unwrap();
        assert_eq!(progress.consumed, chunk.len());
        assert_eq!(progress.finished, end);
    }
    assert_eq!(offset, bytes.len() as u64);
    checksum
}
