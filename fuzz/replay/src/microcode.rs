//! The microcode plugin: any bytes as a profile, and a page of any bytes with a
//! profile that has a few changed characters.

use hiewbie_microcode_profile::listing::{PAGE, Source, page, refusal};
use hiewbie_microcode_profile::{Profile, Status};

use crate::word;

const PROFILES: [&str; 2] = [
    include_str!("../../../plugins/microcode/profiles/demo-transfer.ucode.json"),
    include_str!("../../../plugins/microcode/profiles/intel-8086.ucode.json"),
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
    parse(data);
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
                fields.next().unwrap()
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
