use super::{
    ByteSource, Criteria, Document, Endian, Error, LegacyCodePage, PAGE_HITS, Run, StringEncoding,
    StringHit, StringProgress, cp437, read_strings,
};

/// The five collection masks in the order used by the Strings Type command.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum HiewStringType {
    #[default]
    AsciiAndUnicode,
    Ascii,
    Utf16Even,
    Utf16Odd,
    Utf16Both,
}

impl HiewStringType {
    pub const ALL: [Self; 5] = [
        Self::AsciiAndUnicode,
        Self::Ascii,
        Self::Utf16Even,
        Self::Utf16Odd,
        Self::Utf16Both,
    ];

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::AsciiAndUnicode => "A01",
            Self::Ascii => "A--",
            Self::Utf16Even => "-0-",
            Self::Utf16Odd => "--1",
            Self::Utf16Both => "-01",
        }
    }

    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::AsciiAndUnicode => Self::Ascii,
            Self::Ascii => Self::Utf16Even,
            Self::Utf16Even => Self::Utf16Odd,
            Self::Utf16Odd => Self::Utf16Both,
            Self::Utf16Both => Self::AsciiAndUnicode,
        }
    }

    fn lanes(self) -> &'static [LaneKind] {
        use LaneKind::{Ascii, Utf16Even, Utf16Odd};
        match self {
            Self::AsciiAndUnicode => &[Ascii, Utf16Even, Utf16Odd],
            Self::Ascii => &[Ascii],
            Self::Utf16Even => &[Utf16Even],
            Self::Utf16Odd => &[Utf16Odd],
            Self::Utf16Both => &[Utf16Even, Utf16Odd],
        }
    }
}

#[derive(Clone, Copy, Debug)]
enum LaneKind {
    Ascii,
    Utf16Even,
    Utf16Odd,
}

#[derive(Clone, Debug)]
pub(super) struct HiewScan {
    lanes: Vec<Lane>,
}

impl HiewScan {
    pub(super) fn new(kind: HiewStringType, first: u64, end: u64) -> Result<Self, Error> {
        let oem = LegacyCodePage::from_number(437)
            .ok_or(Error::InvalidPattern("the OEM 437 mapping is unavailable"))?;
        let lanes = kind
            .lanes()
            .iter()
            .map(|&kind| Lane::new(kind, first, end, oem))
            .collect();
        Ok(Self { lanes })
    }

    pub(super) fn scanned(&self, first: u64) -> u64 {
        // An alignment can pause long before another lane finds its delimiter.
        // Average the independent positions without overflowing a file offset.
        let consumed = self
            .lanes
            .iter()
            .map(|lane| u128::from(lane.next - first))
            .sum::<u128>();
        (consumed / self.lanes.len() as u128) as u64
    }

    pub(super) fn step<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        budget: usize,
        end: u64,
        criteria: Criteria<'_>,
        cache: &mut [ReadAhead; 3],
        hits: &mut Vec<StringHit>,
    ) -> Result<StringProgress, Error> {
        let mut read_left = budget;
        let mut work_left = budget;
        loop {
            // Complete the earliest possible hit first. Other lanes need at
            // most one ready hit even when this lane has a very long run.
            let lane_index = self
                .lanes
                .iter()
                .enumerate()
                .filter_map(|(index, lane)| lane.lower_bound().map(|offset| (offset, index)))
                .min()
                .map(|(_, index)| index);
            let Some(index) = lane_index else {
                return Ok(StringProgress::Complete);
            };
            let lane = &mut self.lanes[index];
            if lane.ready.is_some() {
                if hits.len() == PAGE_HITS {
                    return Ok(StringProgress::More);
                }
                hits.extend(lane.ready.take());
            } else if lane.next == end {
                lane.done = true;
                lane.finish(false, criteria);
            } else {
                if work_left == 0 {
                    return Ok(StringProgress::Scanning);
                }
                let Some(byte) = cache[index].byte(document, lane.next, end, &mut read_left)?
                else {
                    return Ok(StringProgress::Scanning);
                };
                lane.consume(byte, criteria);
                work_left -= 1;
            }
        }
    }
}

#[derive(Clone, Debug)]
struct Lane {
    encoding: StringEncoding,
    next: u64,
    low_byte: Option<u8>,
    run: Run,
    ready: Option<StringHit>,
    done: bool,
}

impl Lane {
    fn new(kind: LaneKind, first: u64, end: u64, oem: LegacyCodePage) -> Self {
        let mut next = first;
        let encoding = match kind {
            LaneKind::Ascii => StringEncoding::Ascii,
            LaneKind::Utf16Even | LaneKind::Utf16Odd => {
                let odd = matches!(kind, LaneKind::Utf16Odd);
                if (first & 1 == 1) != odd && first < end {
                    next += 1;
                }
                StringEncoding::AlignedUtf16 {
                    endian: Endian::Little,
                    odd,
                    output_page: Some(oem),
                }
            }
        };
        Self {
            encoding,
            next,
            low_byte: None,
            run: Run::default(),
            ready: None,
            done: false,
        }
    }

    fn lower_bound(&self) -> Option<u64> {
        if let Some(hit) = &self.ready {
            return Some(hit.range.offset.get());
        }
        if self.done {
            return None;
        }
        Some(if self.run.chars > 0 {
            self.run.start
        } else {
            self.next - u64::from(self.low_byte.is_some())
        })
    }

    fn consume(&mut self, byte: u8, criteria: Criteria<'_>) {
        let at = self.next;
        self.next += 1;
        let (start, code_unit, glyph) = if let StringEncoding::AlignedUtf16 {
            output_page: Some(oem),
            ..
        } = self.encoding
        {
            let Some(low) = self.low_byte.take() else {
                self.low_byte = Some(byte);
                return;
            };
            let word = u16::from_le_bytes([low, byte]);
            (at - 1, word, oem_glyph(oem, word))
        } else {
            let glyph = ascii_range(byte).then(|| char::from(byte));
            (at, u16::from(byte), glyph)
        };
        if let Some(glyph) = glyph.filter(|&glyph| criteria.policy.accepts(glyph)) {
            self.run.push(start, self.next, glyph, criteria);
        } else {
            self.finish(code_unit == 0, criteria);
        }
    }

    fn finish(&mut self, zero_terminated: bool, criteria: Criteria<'_>) {
        let minimum = criteria.minimum - u64::from(zero_terminated);
        self.ready = self
            .run
            .finish(criteria, &self.encoding, zero_terminated, minimum);
    }
}

const fn ascii_range(byte: u8) -> bool {
    matches!(byte, 0x20..=0x5d | 0x5f | 0x61..=0x7d)
}

fn oem_glyph(oem: LegacyCodePage, word: u16) -> Option<char> {
    let character = char::from_u32(u32::from(word))?;
    let byte = oem.encode_single_byte(character)?;
    // The UTF-16 lane treats the OEM substitute cell as a delimiter, even
    // when the input is a literal question mark. The ASCII lane accepts it.
    (byte != b'?' && (ascii_range(byte) || matches!(byte, 0x80..=0xaf | 0xe0..=0xf1)))
        .then(|| cp437(byte))
}

#[derive(Debug, Default)]
pub(super) struct ReadAhead {
    start: u64,
    bytes: Vec<u8>,
}

impl ReadAhead {
    fn byte<S: ByteSource>(
        &mut self,
        document: &mut Document<S>,
        at: u64,
        end: u64,
        read_left: &mut usize,
    ) -> Result<Option<u8>, Error> {
        if let Some(byte) = at
            .checked_sub(self.start)
            .and_then(|offset| usize::try_from(offset).ok())
            .and_then(|index| self.bytes.get(index))
        {
            return Ok(Some(*byte));
        }
        if *read_left == 0 {
            return Ok(None);
        }
        let length = (end - at).min(*read_left as u64) as usize;
        self.bytes.resize(length, 0);
        if let Err(error) = read_strings(document, at, &mut self.bytes) {
            self.bytes.clear();
            return Err(error);
        }
        self.start = at;
        *read_left -= length;
        Ok(self.bytes.first().copied())
    }
}
