//! The key records that still wait as win32-input-mode sequences when the
//! editor gives the console back.
//!
//! While VT input is on, the console writes each key record that arrives as
//! characters, and under win32-input-mode these characters spell the whole
//! record, a release included. Pressing and releasing the exit key at once
//! leaves the release in the queue that way, and the shell would read
//! `[121;68;0;0;32;1_` as text after F10. The console keeps a record that
//! arrives after the input mode is restored as a record, so the queue at that
//! moment holds everything that was encoded.

use std::{io, os::windows::io::AsRawHandle};

use windows_sys::Win32::System::Console::{
    INPUT_RECORD, PeekConsoleInputW, ReadConsoleInputW, WriteConsoleInputW,
};

use crate::{ConsoleInput, EncodedKey, state::status, vt_packet};

/// The most waiting records that are examined. A longer queue keeps the order
/// of these records among themselves, and the rest comes before them.
const MAX_WAITING: usize = 4096;
/// The longest sequence that is taken for a key record, as in the editor.
const MAX_SEQUENCE: usize = 64;

impl ConsoleInput {
    /// Gives the next reader of the console the key records that wait as
    /// win32-input-mode sequences as the records they encode. A release goes
    /// with them only after its press, so the release of a key whose press
    /// the editor read stays behind, and so does the rest of `started`, a
    /// sequence that the editor began to read. Other records keep their order.
    ///
    /// Call this after restoring the inherited input mode at exit or
    /// switching to classic input for a HEM module. The console then
    /// encodes the written records only as that mode asks, if at all.
    /// It does not wait for input.
    pub fn hand_back_encoded_keys(&self, started: &[u8]) -> io::Result<()> {
        let count = usize::try_from(self.waiting_records()?)
            .unwrap_or(usize::MAX)
            .min(MAX_WAITING);
        if count == 0 {
            return Ok(());
        }
        let handle = self.0.as_raw_handle();
        let mut waiting = vec![INPUT_RECORD::default(); count];
        let mut peeked = 0;
        // SAFETY: the buffer holds `count` records, which fits in u32; the
        // owned file keeps the handle live.
        status(unsafe {
            PeekConsoleInputW(handle, waiting.as_mut_ptr(), count as u32, &mut peeked)
        })?;
        waiting.truncate((peeked as usize).min(count));
        let Some(queue) = handed_back(started, &waiting) else {
            return Ok(());
        };
        let mut left = waiting.len();
        while left > 0 && self.waiting_records()? > 0 {
            let mut read = 0;
            // SAFETY: the buffer holds at least `left` records, and records
            // wait, so the call does not block.
            status(unsafe {
                ReadConsoleInputW(handle, waiting.as_mut_ptr(), left as u32, &mut read)
            })?;
            if read == 0 {
                break;
            }
            left = left.saturating_sub(read as usize);
        }
        if queue.is_empty() {
            return Ok(());
        }
        let mut written = 0;
        // SAFETY: the records are initialized, and there are at most
        // MAX_WAITING of them.
        status(unsafe {
            WriteConsoleInputW(handle, queue.as_ptr(), queue.len() as u32, &mut written)
        })
    }
}

/// What the next reader should find instead of `waiting`, or `None` when that
/// stays as it is. `started` holds the bytes of a sequence that the editor
/// began to read.
fn handed_back(started: &[u8], waiting: &[INPUT_RECORD]) -> Option<Vec<INPUT_RECORD>> {
    let mut queue = Vec::with_capacity(waiting.len());
    let mut changed = false;
    // The keys whose press goes to the next reader, by virtual key.
    let mut down = [false; 256];
    // A sequence that can still become a key record, and its first waiting
    // record, which is `None` while it is the one that the editor began.
    let mut sequence = Vec::with_capacity(MAX_SEQUENCE);
    let mut first = None;
    if is_started_record(started) {
        sequence.extend_from_slice(started);
    }
    for (index, record) in waiting.iter().enumerate() {
        let unit = vt_packet(*record);
        if !sequence.is_empty() {
            if let Some(byte) = unit.and_then(|unit| next_byte(&sequence, unit)) {
                sequence.push(byte);
                if byte == b'_' {
                    changed = true;
                    if let Some(key) = EncodedKey::parse(&sequence)
                        && let Some(record) = hand_back(key, &mut down)
                    {
                        queue.push(record);
                    }
                    sequence.clear();
                    first = None;
                }
                continue;
            }
            // These characters are no key record. What the editor did not
            // read of its own sequence is useless to anyone.
            match first.take() {
                Some(start) => queue.extend_from_slice(&waiting[start..index]),
                None => changed |= index > 0,
            }
            sequence.clear();
        }
        if unit == Some(0x1b) {
            sequence.push(0x1b);
            first = Some(index);
        } else {
            queue.push(*record);
        }
    }
    match first {
        Some(start) => queue.extend_from_slice(&waiting[start..]),
        None => changed |= !sequence.is_empty() && !waiting.is_empty(),
    }
    changed.then_some(queue)
}

/// The record for the next reader, if it gets this key: every press, and a
/// release after its press.
fn hand_back(key: EncodedKey, down: &mut [bool; 256]) -> Option<INPUT_RECORD> {
    let slot = down.get_mut(usize::from(key.virtual_key()));
    if key.pressed() {
        if let Some(slot) = slot {
            *slot = true;
        }
    } else if !slot.is_some_and(std::mem::take) {
        return None;
    }
    Some(key.record())
}

/// The byte by which `unit` continues a possible key record, `CSI Vk ; Sc ;
/// Uc ; Kd ; Cs ; Rc _`.
fn next_byte(sequence: &[u8], unit: u16) -> Option<u8> {
    let byte = u8::try_from(unit).ok()?;
    let continues = match sequence.len() {
        0 => byte == 0x1b,
        1 => byte == b'[',
        length if length < MAX_SEQUENCE => byte.is_ascii_digit() || matches!(byte, b';' | b'_'),
        _ => false,
    };
    continues.then_some(byte)
}

/// Whether the editor stopped inside a sequence that can be a key record.
fn is_started_record(started: &[u8]) -> bool {
    !started.is_empty()
        && !started.ends_with(b"_")
        && started
            .iter()
            .enumerate()
            .all(|(length, &byte)| next_byte(&started[..length], u16::from(byte)) == Some(byte))
}

#[cfg(test)]
mod tests;
