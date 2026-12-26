//! HIEW wildcard matching for lists, file names, and decoded instructions.
//! The caller decides which characters count as one position in the mask.

/// Match a simple pattern without sets or exclusions. The case of ASCII letters
/// does not count.
pub fn matches(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    match_whole(
        name.chars(),
        pattern.len(),
        |index| pattern.get(index) == Some(&'*'),
        |index, character| match pattern.get(index) {
            Some('?') => true,
            Some(expected) => expected.eq_ignore_ascii_case(&character),
            None => false,
        },
    )
}

/// The PE resource list matches UTF-16 code units and accepts the legacy
/// character-set syntax as well as ordinary wildcards.
#[derive(Default)]
pub struct ResourceMask {
    source: String,
    pattern: CompiledMask,
}

/// Match one character at a time, with case folding limited to ASCII.
#[derive(Clone, Debug)]
pub struct CharacterMask(CompiledMask);

#[derive(Clone, Debug, Default)]
struct CompiledMask {
    atoms: Option<Vec<Atom>>,
    negate: bool,
}

#[derive(Clone, Debug)]
enum Atom {
    AnySequence,
    AnyUnit,
    Literal(u16),
    Set {
        ranges: Vec<(u16, u16)>,
        negate: bool,
    },
}

const STAR: u16 = b'*' as u16;
const QUESTION: u16 = b'?' as u16;
const OPEN_SET: u16 = b'{' as u16;
const CLOSE_SET: u16 = b'}' as u16;
const NEGATE: u16 = b'!' as u16;
const DASH: u16 = b'-' as u16;

impl ResourceMask {
    pub fn new(source: String) -> Self {
        let pattern = CompiledMask::new(&source, fold_unit);
        Self { source, pattern }
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn matches(&self, value: &str) -> bool {
        self.source.is_empty()
            || self
                .pattern
                .matches(value.encode_utf16().map(fold_unit).map(u32::from))
                .unwrap_or(false)
    }
}

impl CharacterMask {
    pub fn new(source: &str) -> Self {
        Self(CompiledMask::new(source, fold_ascii_unit))
    }

    pub fn matches(&self, name: &str) -> bool {
        self.0
            .matches(name.chars().map(|ch| u32::from(ch.to_ascii_uppercase())))
            // Files treats an invalid inner pattern as a miss, then applies
            // the leading exclusion of the complete mask.
            .unwrap_or(self.0.negate)
    }
}

impl CompiledMask {
    fn new(source: &str, fold: fn(u16) -> u16) -> Self {
        let (mask, negate) = source
            .strip_prefix('!')
            .map_or((source, false), |mask| (mask, true));
        Self {
            atoms: Self::parse(&mask.encode_utf16().collect::<Vec<_>>(), fold),
            negate,
        }
    }

    fn matches(&self, text: impl Iterator<Item = u32> + Clone) -> Option<bool> {
        let atoms = self.atoms.as_deref()?;
        let matched = match_whole(
            text,
            atoms.len(),
            |index| matches!(atoms.get(index), Some(Atom::AnySequence)),
            |index, unit| match atoms.get(index) {
                Some(Atom::AnyUnit) => true,
                Some(Atom::Literal(expected)) => unit == u32::from(*expected),
                Some(Atom::Set { ranges, negate }) => {
                    ranges
                        .iter()
                        .any(|&(first, last)| (u32::from(first)..=u32::from(last)).contains(&unit))
                        ^ negate
                }
                _ => false,
            },
        );
        Some(matched ^ self.negate)
    }

    fn parse(mut units: &[u16], fold: fn(u16) -> u16) -> Option<Vec<Atom>> {
        let mut pattern = Vec::new();
        while let Some((&unit, rest)) = units.split_first() {
            units = rest;
            let atom = match unit {
                STAR => Atom::AnySequence,
                QUESTION => Atom::AnyUnit,
                OPEN_SET => {
                    let close = units.iter().position(|&unit| unit == CLOSE_SET)?;
                    let (set, remaining) = units.split_at(close);
                    units = &remaining[1..];
                    parse_set(set, fold)?
                }
                _ => Atom::Literal(fold(unit)),
            };
            pattern.push(atom);
        }
        Some(pattern)
    }
}

fn parse_set(mut units: &[u16], fold: fn(u16) -> u16) -> Option<Atom> {
    let negate = units.first() == Some(&NEGATE);
    if negate {
        units = &units[1..];
    }
    if units.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    while let Some((&first, remaining)) = units.split_first() {
        let first = fold(first);
        if let [DASH, last, rest @ ..] = remaining {
            let last = fold(*last);
            if first > last {
                return None;
            }
            ranges.push((first, last));
            units = rest;
        } else {
            ranges.push((first, first));
            units = remaining;
        }
    }
    Some(Atom::Set { ranges, negate })
}

fn fold_ascii_unit(unit: u16) -> u16 {
    u8::try_from(unit).map_or(unit, |byte| u16::from(byte.to_ascii_uppercase()))
}

fn fold_unit(unit: u16) -> u16 {
    // A one-unit fold preserves wildcard widths and leaves surrogate pairs
    // and expanding uppercase mappings intact.
    let Some(character) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut upper = character.to_uppercase();
    match (upper.next(), upper.next()) {
        (Some(c), None) => u16::try_from(u32::from(c)).unwrap_or(unit),
        _ => unit,
    }
}

fn match_whole<I: Iterator + Clone>(
    mut text: I,
    pattern_len: usize,
    is_star: impl Fn(usize) -> bool,
    accepts: impl Fn(usize, I::Item) -> bool,
) -> bool {
    let mut index = 0;
    let mut star = None;
    while let Some(unit) = text.next() {
        while is_star(index) {
            index += 1;
            // Retry this unit from immediately after the last star if needed.
            star = Some((index, text.clone()));
        }
        if accepts(index, unit) {
            index += 1;
        } else if let Some((retry_index, retry)) = &mut star {
            index = *retry_index;
            text = retry.clone();
            retry.next();
        } else {
            return false;
        }
    }
    (index..pattern_len).all(is_star)
}
