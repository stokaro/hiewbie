//! The microcode plugin: any bytes as a profile, and a page and the Decode rows
//! of any bytes with that profile or with one that has a few changed characters.

use hiewbie_decoder_guest::{
    Call, Instruction, MAX_BATCH, MAX_OUTPUT, Record, RecordCall, Status as RowStatus,
    decode_records,
};
use hiewbie_microcode_profile::listing::{PAGE, Source, page, refusal};
use hiewbie_microcode_profile::{Profile, Status};

use crate::word;

/// A machine whose records have addresses, with a branch inside a block of
/// four, and a jump and a call through tables.
const LINKED: &str = r#"{"schema": 1, "id": "linked", "revision": "1",
"record": {"bytes": 1, "bits": 8},
"fields": {"op": [7, 6], "to": [1, 0], "low": [3, 2, 1, 0], "data": [5, 4]},
"rules": [
  {"mask": "0xC0", "value": "0x00", "ops": [
    {"name": "BR", "args": [{"field": "to"}], "target": {"kind": "branch", "low": "to"}},
    {"name": "LOAD", "args": [{"field": "data"}]}]},
  {"mask": "0xC0", "value": "0x40", "ops": [
    {"name": "JP", "args": [{"field": "low"}],
     "target": {"kind": "jump", "field": "low", "table": "jumps"}}]},
  {"mask": "0xC0", "value": "0x80", "ops": [
    {"name": "BR", "target": {"kind": "branch", "low": "to"}},
    {"name": "CALL", "args": [{"field": "low"}],
     "target": {"kind": "call", "field": "low", "table": "calls"}}]}],
"addresses": {"bits": 12,
  "map": [{"record": 0, "count": 16, "address": "0x10"},
          {"record": 16, "count": 1000, "address": "0x100"}],
  "tables": {"jumps": {"0": "0x10", "1": "0x101", "2": "0x99", "3": "0x1f"},
             "calls": {"0": "0x100", "5": "0x12"}}}}"#;
const PROFILES: [&str; 3] = [
    include_str!("../../../plugins/microcode/profiles/demo-transfer.ucode.json"),
    include_str!("../../../plugins/microcode/profiles/intel-8086.ucode.json"),
    LINKED,
];
/// Bytes that change one character of a profile.
const CHANGE: usize = 3;
/// The longest row of a report.
const MAX_ROW: usize = 120;

struct Bytes<'a>(&'a [u8]);

impl Source for Bytes<'_> {
    fn len(&self) -> u64 {
        self.0.len() as u64
    }

    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String> {
        let start = usize::try_from(offset).unwrap();
        to.copy_from_slice(&self.0[start..start + to.len()]);
        Ok(())
    }
}

pub(crate) fn check(data: &[u8]) {
    if let Some(profile) = parse(data) {
        list(&profile, data);
        rows(&profile, data);
    }
    let Some((&choice, data)) = data.split_first() else {
        return;
    };
    let mut profile = PROFILES[usize::from(choice) % PROFILES.len()]
        .as_bytes()
        .to_vec();
    let changes = usize::from(choice >> 1) % 8 * CHANGE;
    let (changes, data) = data.split_at(changes.min(data.len()));
    for &[low, high, value] in changes.as_chunks::<CHANGE>().0 {
        let at = usize::from(u16::from_le_bytes([low, high])) % profile.len();
        profile[at] = value;
    }
    if let Some(profile) = parse(&profile) {
        list(&profile, data);
        rows(&profile, data);
    }
}

/// A refused profile has a reason that a report can carry.
fn parse(text: &[u8]) -> Option<Profile> {
    match Profile::parse(text) {
        Ok(profile) => {
            assert!((1..=8).contains(&profile.stride()));
            Some(profile)
        }
        Err(reason) => {
            let line = refusal(&reason);
            assert!(line.len() <= "X \n".len() + MAX_ROW);
            assert!(line.trim_end().bytes().all(|b| (0x20..0x7f).contains(&b)));
            None
        }
    }
}

fn list(profile: &Profile, data: &[u8]) {
    let origin = word(data, 0) % (data.len() as u64 + 2);
    let first = word(data, 8);
    let report = page(profile, &mut Bytes(data), origin, first).unwrap();
    let records = (data.len() as u64)
        .saturating_sub(origin)
        .div_ceil(profile.stride() as u64);
    let mut next = None;
    let mut rows = 0;
    // The end of the linked parts of a row, and the end of the row.
    let mut linked = (0, 0);
    for line in report.lines() {
        let (kind, rest) = line.split_once(' ').unwrap();
        let text = match kind {
            "G" => {
                let mut fields = rest.splitn(3, ' ');
                let mut number = || fields.next().unwrap().parse::<u64>().unwrap();
                let (offset, length) = (number(), number());
                assert!(next.is_none_or(|next| next == offset));
                assert!(offset >= origin && offset + length <= data.len() as u64);
                next = Some(offset + length);
                rows += 1;
                let text = fields.next().unwrap();
                linked = (0, text.len());
                text
            }
            "L" => {
                let part: Vec<u64> = rest.split(' ').map(|word| word.parse().unwrap()).collect();
                let &[start, length, offset, bytes] = &part[..] else {
                    panic!("{line}");
                };
                // The parts cover the row in order, and each one leads to a
                // record of the stream.
                assert!(start == linked.0 as u64 && length > 0, "{line}");
                linked.0 = usize::try_from(start + length).unwrap();
                assert!(linked.0 <= linked.1, "{line}");
                assert!(
                    offset >= origin && offset + bytes <= data.len() as u64,
                    "{line}"
                );
                assert!(
                    (offset - origin).is_multiple_of(profile.stride() as u64),
                    "{line}"
                );
                rest
            }
            _ => rest,
        };
        assert!(text.len() <= MAX_ROW);
        assert!(text.bytes().all(|byte| (0x20..0x7f).contains(&byte)));
    }
    assert!(rows <= PAGE && rows <= records);
    assert_eq!(rows == 0, records == 0);

    for (number, bytes) in (0..).zip(data.chunks(profile.stride())) {
        let record = profile.decode(number, bytes).unwrap();
        assert_eq!(record.length, bytes.len());
        assert_eq!(
            record.status == Status::Truncated,
            bytes.len() < profile.stride()
        );
        let (text, parts) = record.text();
        let mut end = 0;
        for part in parts {
            assert!(end <= part.range.start && part.range.start < part.range.end);
            end = part.range.end;
        }
        assert!(end <= text.len());
    }
}

/// The rows of Decode, with the profile that the editor keeps between two calls.
fn rows(profile: &Profile, data: &[u8]) {
    let state = profile.state();
    let kept = Profile::from_state(&state).unwrap();
    assert_eq!(kept.state(), state);
    let stride = profile.stride();
    let first = word(data, 16);
    let address = word(data, 24);
    for (index, bytes) in (0..).zip(data.chunks_exact(stride)) {
        let record = Record {
            bytes,
            number: first.wrapping_add(index),
            address: address.wrapping_add(index.wrapping_mul(stride as u64)),
            big_endian: false,
        };
        let mut out = Instruction::new();
        out.unknown(stride);
        kept.instruction(&record, &mut out);
        assert_eq!(out.length(), stride);
        assert!(!out.text().is_empty() || out.status() != RowStatus::Ok);
        assert!(out.text().bytes().all(|byte| (0x20..0x7f).contains(&byte)));
    }
    // The whole call, as the export of the plugin makes it.
    let window = &data[..data.len().min(MAX_BATCH * stride)];
    let call = RecordCall {
        call: Call {
            length: window.len() as i32,
            address: address as i64,
            count: MAX_BATCH as i32,
            profile: -1,
            before: 0,
            order: 0,
        },
        state: 0,
        first: first as i64,
    };
    let mut output = vec![0; MAX_OUTPUT];
    let length = decode_records(window, call, stride, &mut output, |record, out| {
        kept.instruction(record, out);
    });
    let reply = &output[..usize::try_from(length).expect("the arguments are in range")];
    assert_eq!(reply.is_empty(), window.is_empty());
    assert!(reply.is_empty() || reply.ends_with(b"\n"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_linked_profile_leads_to_records_by_each_way() {
        let profile = parse(LINKED.as_bytes()).unwrap();
        let targets = |number, word| -> Vec<_> {
            let record = profile.decode(number, &[word]).unwrap();
            let targets = record.operations.iter().filter_map(|found| found.target);
            targets.map(|target| target.record).collect()
        };
        // The low bits of the address, the table of jumps and that of calls.
        assert_eq!(targets(5, 0x03), [7]);
        assert_eq!(targets(0, 0x41), [17]);
        assert_eq!(targets(0, 0x85), [1, 2]);
        // An address without a record, and a record without an address.
        assert!(targets(0, 0x42).is_empty());
        assert!(targets(2000, 0x03).is_empty());
        let words: Vec<_> = (0..=255).cycle().take(1100).collect();
        list(&profile, &words);
        rows(&profile, &words);
    }

    #[test]
    fn a_profile_in_the_input_lists_the_input() {
        // The input is the profile and the document.
        check(LINKED.as_bytes());
    }
}
