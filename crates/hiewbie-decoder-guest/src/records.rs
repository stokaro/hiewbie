//! The guest side of a decoder with a `config=` line: the user's file gives
//! the instruction set, and every instruction has the size of a record.
//!
//! `hiewbie_configure` checks the file and answers with [`configured`] or
//! [`refused`]. `hiewbie_decode` reads the [`state`] that the first answer
//! left and calls [`decode_records`].

use crate::{Call, Instruction, MAX_BATCH, MAX_INPUT, MAX_LENGTH, Writer};

/// The most bytes of the user's file, and of the state.
pub const MAX_STATE: usize = 60 * 1024;
/// The largest input of both calls.
pub const MAX_RECORD_INPUT: usize = MAX_STATE + MAX_INPUT;
/// The host accepts at most this many characters of a reason.
const MAX_REASON: usize = 200;

/// The arguments of `hiewbie_decode` with a `config=` line.
#[derive(Clone, Copy, Debug)]
pub struct RecordCall {
    pub call: Call,
    /// Bytes of the state at the start of the input.
    pub state: i32,
    /// The number of the first record.
    pub first: i64,
}

/// One complete record.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    pub bytes: &'a [u8],
    /// Its number, from 0 at the place that the user chose.
    pub number: u64,
    pub address: u64,
    pub big_endian: bool,
}

impl Record<'_> {
    /// The address of another record, for a target.
    pub const fn address_of(&self, number: u64) -> u64 {
        let records = number.wrapping_sub(self.number);
        self.address
            .wrapping_add(records.wrapping_mul(self.bytes.len() as u64))
    }
}

/// The state that [`configured`] returned for the user's file.
pub fn state(input: &[u8], call: RecordCall) -> Option<&[u8]> {
    input.get(..usize::try_from(call.state).ok()?)
}

/// Decode records of `size` bytes and write the reply. A shorter rest is a
/// truncated record. Returns the length of the reply, or -1 for arguments
/// that the host never gives.
pub fn decode_records(
    input: &[u8],
    call: RecordCall,
    size: usize,
    output: &mut [u8],
    decode: impl Fn(&Record<'_>, &mut Instruction),
) -> i32 {
    let RecordCall { call, state, first } = call;
    let (Ok(length), Ok(count), Ok(start)) = (
        usize::try_from(call.length),
        usize::try_from(call.count),
        usize::try_from(state.saturating_add(call.before)),
    ) else {
        return -1;
    };
    let window = input.get(start..length);
    let (Some(window), 1..=MAX_LENGTH) = (window, size) else {
        return -1;
    };
    let mut writer = Writer { output, len: 0 };
    let mut instruction = Instruction::new();
    let mut number = first as u64;
    let mut address = call.address as u64;
    for bytes in window.chunks(size).take(count.min(MAX_BATCH)) {
        instruction.clear();
        if bytes.len() == size {
            instruction.unknown(size);
            decode(
                &Record {
                    bytes,
                    number,
                    address,
                    big_endian: call.order == 1,
                },
                &mut instruction,
            );
            // Every row has the size of a record.
            instruction.length = size;
        } else {
            instruction.truncated(bytes.len());
        }
        let complete = writer.len;
        if !writer.instruction(&instruction) {
            writer.len = complete;
            break;
        }
        number = number.wrapping_add(1);
        address = address.wrapping_add(size as u64);
    }
    writer.len as i32
}

/// The reply to a file that the plugin takes: the size of a record, the name
/// of what the file describes, and the state for the decode calls.
pub fn configured(output: &mut [u8], record: usize, name: &str, state: &[u8]) -> i32 {
    let mut writer = Writer { output, len: 0 };
    let done = writer.put(b"C ")
        && writer.number(record as u64)
        && writer.put(b" ")
        && writer.put(name.as_bytes())
        && writer.put(b"\n")
        && writer.put(state);
    if done { writer.len as i32 } else { -1 }
}

/// The reply to a file that the plugin does not take.
pub fn refused(output: &mut [u8], reason: &str) -> i32 {
    let end = reason
        .char_indices()
        .nth(MAX_REASON)
        .map_or(reason.len(), |(end, _)| end);
    let mut writer = Writer { output, len: 0 };
    let done = writer.put(b"E ")
        && writer.put(reason.get(..end).unwrap_or_default().as_bytes())
        && writer.put(b"\n");
    if done { writer.len as i32 } else { -1 }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Kind;

    extern crate std;
    use std::{string::String, vec};

    const CALL: RecordCall = RecordCall {
        call: Call {
            length: 0,
            address: 0x1000,
            count: 64,
            profile: -1,
            before: 0,
            order: 0,
        },
        state: 2,
        first: 7,
    };

    fn run(input: &[u8], call: RecordCall, size: usize, room: usize) -> Option<String> {
        let mut output = vec![0; room];
        let length = decode_records(input, call, size, &mut output, |record, out| {
            if record.bytes[0] == 0 {
                return;
            }
            // A decoder cannot choose another length.
            out.start(1, "go");
            out.branch(Kind::Jump, record.address_of(u64::from(record.bytes[1])));
        });
        let length = usize::try_from(length).ok()?;
        Some(String::from_utf8(output[..length].to_vec()).unwrap())
    }

    #[test]
    fn records_have_one_size_and_know_their_number() {
        let input = [9, 9, 1, 6, 0, 0, 1, 8, 5];
        let call = RecordCall {
            call: Call {
                length: 9,
                ..CALL.call
            },
            ..CALL
        };
        assert_eq!(state(&input, call), Some(&input[..2]));
        // Record 7 is at 1000h, so record 6 is at FFEh.
        assert_eq!(
            run(&input, call, 2, 1024).unwrap(),
            "I 2 ok go 0xffe\nO 0 2 mnemonic\nO 3 8 address\nT jump 4094\n\
             I 2 unknown\n\
             I 2 ok go 0x1002\nO 0 2 mnemonic\nO 3 9 address\nT jump 4098\n\
             I 1 truncated\n"
        );
        // A small output ends after a complete record.
        assert_eq!(run(&input, call, 2, 70).unwrap().matches("I ").count(), 2);
        for size in [0, MAX_LENGTH + 1] {
            assert_eq!(run(&input, call, size, 1024), None);
        }
        let wrong = RecordCall { state: 10, ..call };
        assert_eq!(run(&input, wrong, 2, 1024), None);
        assert_eq!(state(&input, RecordCall { state: -1, ..call }), None);
    }

    #[test]
    fn the_answer_to_a_file_has_a_name_and_a_state() {
        let mut output = [0; 32];
        let length = configured(&mut output, 3, "Toy", b"abc");
        assert_eq!(&output[..length as usize], b"C 3 Toy\nabc");
        assert_eq!(configured(&mut output, 3, "Toy", &[0; 32]), -1);
        let length = refused(&mut output, "no name");
        assert_eq!(&output[..length as usize], b"E no name\n");
        let mut output = [0; 512];
        let long = "ü".repeat(300);
        assert_eq!(refused(&mut output, &long), 2 + 400 + 1);
    }
}
