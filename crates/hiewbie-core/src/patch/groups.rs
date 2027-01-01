//! Named groups of pending changes that can be switched on and off.
//!
//! A change of a group keeps the length of the file. It has the bytes of the base
//! and the new bytes, so what the document holds at its place says whether the
//! group is on. Undo, a save and other edits need no second record for that.

use std::ops::Range;

use serde::{Deserialize, Serialize};

use super::{MAX_PATCH_RANGES, PatchPlan, hex};
use crate::{ByteSource, Document, Error, FileOffset, MAX_EDIT_BYTES, MAX_READ_BYTES};

/// The longest groups file. It holds four characters for each changed byte.
pub const MAX_GROUP_FILE_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_GROUPS: usize = 256;
pub const MAX_GROUP_NAME_CHARS: usize = 60;
pub const MAX_GROUP_NOTE_CHARS: usize = 400;
/// New bytes in all groups of a file.
const MAX_GROUP_BYTES: usize = 8 * 1024 * 1024;
const FORMAT: &str = "hiewbie-patch-groups";
const VERSION: u64 = 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredGroups {
    format: String,
    version: u64,
    base_length: u64,
    base_sha256: String,
    groups: Vec<StoredGroup>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredGroup {
    name: String,
    note: String,
    enabled: bool,
    changes: Vec<StoredChange>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct StoredChange {
    offset: u64,
    base: String,
    new: String,
}

/// Bytes at one place. Both texts have the same length and differ.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct GroupChange {
    offset: u64,
    base: Vec<u8>,
    new: Vec<u8>,
}

impl GroupChange {
    fn range(&self) -> Range<u64> {
        self.offset..self.offset + self.base.len() as u64
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PatchGroup {
    name: String,
    note: String,
    /// Whether the user had the group on when the file was stored.
    pub enabled: bool,
    changes: Vec<GroupChange>,
}

/// What the document holds at the places of a group.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum GroupState {
    On,
    Off,
    /// A place has neither the base nor the new bytes, or some places have the
    /// one and some the other. The offset is the first such place.
    Mixed(FileOffset),
}

/// The file with every group off.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct GroupBase {
    pub length: u64,
    pub sha256: [u8; 32],
}

/// The groups of one file. Their places do not overlap.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct PatchGroups {
    groups: Vec<PatchGroup>,
}

impl PatchGroup {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn note(&self) -> &str {
        &self.note
    }

    #[must_use]
    pub fn changes(&self) -> usize {
        self.changes.len()
    }

    /// All new bytes.
    #[must_use]
    pub fn bytes(&self) -> usize {
        self.changes.iter().map(|change| change.new.len()).sum()
    }

    /// The first place, for a jump to it.
    #[must_use]
    pub fn first(&self) -> FileOffset {
        FileOffset::new(self.changes.first().map_or(0, |change| change.offset))
    }

    /// The place of the first change behind `offset`, or the first one.
    #[must_use]
    pub fn next(&self, offset: FileOffset) -> FileOffset {
        self.changes
            .iter()
            .find(|change| change.offset > offset.get())
            .map_or(self.first(), |change| FileOffset::new(change.offset))
    }

    /// Compare the document with both forms of every change.
    pub fn state<S: ByteSource>(&self, document: &mut Document<S>) -> Result<GroupState, Error> {
        let mut state = None;
        let mut found = Vec::new();
        for change in &self.changes {
            let place = FileOffset::new(change.offset);
            found.resize(change.base.len(), 0);
            let here = if read(document, change.offset, &mut found)? != found.len() {
                GroupState::Mixed(place)
            } else if found == change.new {
                GroupState::On
            } else if found == change.base {
                GroupState::Off
            } else {
                GroupState::Mixed(place)
            };
            match (state, here) {
                (_, GroupState::Mixed(_)) => return Ok(here),
                (Some(before), _) if before != here => return Ok(GroupState::Mixed(place)),
                _ => state = Some(here),
            }
        }
        Ok(state.unwrap_or(GroupState::Off))
    }
}

/// Fill `out` from the document, or as much as there is.
fn read<S: ByteSource>(
    document: &mut Document<S>,
    offset: u64,
    out: &mut [u8],
) -> Result<usize, Error> {
    let mut done = 0;
    for part in out.chunks_mut(MAX_READ_BYTES) {
        let at = offset + done as u64;
        if at >= document.len() {
            break;
        }
        let count = document.read_at(FileOffset::new(at), part)?;
        done += count;
        if count < part.len() {
            break;
        }
    }
    Ok(done)
}

fn invalid(reason: impl Into<String>) -> Error {
    Error::Analysis(format!("Patch groups: {}", reason.into()))
}

fn valid_text(text: &str, limit: usize) -> bool {
    text.chars().count() <= limit && !text.chars().any(char::is_control)
}

fn bytes_of(text: &str) -> Option<Vec<u8>> {
    let digit = |digit: u8| match digit {
        b'0'..=b'9' => Some(digit - b'0'),
        b'a'..=b'f' => Some(digit - b'a' + 10),
        _ => None,
    };
    text.len()
        .is_multiple_of(2)
        .then(|| {
            text.as_bytes()
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?))
                .collect()
        })
        .flatten()
}

impl PatchGroups {
    /// Read a complete groups file. It is untrusted input.
    pub fn decode(input: &[u8]) -> Result<(Self, GroupBase), Error> {
        if input.len() > MAX_GROUP_FILE_BYTES {
            return Err(invalid("the file is too large"));
        }
        let stored: StoredGroups =
            serde_json::from_slice(input).map_err(|error| invalid(error.to_string()))?;
        if stored.format != FORMAT || stored.version != VERSION {
            return Err(invalid("this is no groups file of version 1"));
        }
        let sha256 = bytes_of(&stored.base_sha256)
            .and_then(|hash| hash.try_into().ok())
            .ok_or_else(|| invalid("the hash of the base is damaged"))?;
        let base = GroupBase {
            length: stored.base_length,
            sha256,
        };
        let mut groups = Self::default();
        for stored in stored.groups {
            let changes = stored
                .changes
                .into_iter()
                .map(|change| {
                    let (old, new) = bytes_of(&change.base).zip(bytes_of(&change.new))?;
                    let end = change.offset.checked_add(old.len() as u64)?;
                    let valid = !old.is_empty()
                        && old.len() == new.len()
                        && old != new
                        && end <= base.length;
                    valid.then_some(GroupChange {
                        offset: change.offset,
                        base: old,
                        new,
                    })
                })
                .collect::<Option<Vec<_>>>()
                .ok_or_else(|| invalid("a change is damaged"))?;
            let index = groups.add(&stored.name, changes)?;
            groups.set_note(index, &stored.note)?;
            groups.groups[index].enabled = stored.enabled;
        }
        Ok((groups, base))
    }

    pub fn encode(&self, base: GroupBase) -> Result<Vec<u8>, Error> {
        let stored = StoredGroups {
            format: FORMAT.into(),
            version: VERSION,
            base_length: base.length,
            base_sha256: hex(&base.sha256),
            groups: self
                .groups
                .iter()
                .map(|group| StoredGroup {
                    name: group.name.clone(),
                    note: group.note.clone(),
                    enabled: group.enabled,
                    changes: group
                        .changes
                        .iter()
                        .map(|change| StoredChange {
                            offset: change.offset,
                            base: hex(&change.base),
                            new: hex(&change.new),
                        })
                        .collect(),
                })
                .collect(),
        };
        let mut output =
            serde_json::to_vec_pretty(&stored).map_err(|error| invalid(error.to_string()))?;
        output.push(b'\n');
        if output.len() > MAX_GROUP_FILE_BYTES {
            return Err(invalid("the file would be too large"));
        }
        Ok(output)
    }

    #[must_use]
    pub fn groups(&self) -> &[PatchGroup] {
        &self.groups
    }

    pub fn set_enabled(&mut self, index: usize, enabled: bool) {
        if let Some(group) = self.groups.get_mut(index) {
            group.enabled = enabled;
        }
    }

    /// A name that no other group has.
    pub fn rename(&mut self, index: usize, name: &str) -> Result<(), Error> {
        let name = name.trim();
        if name.is_empty() || !valid_text(name, MAX_GROUP_NAME_CHARS) {
            return Err(invalid(format!(
                "a name has 1 to {MAX_GROUP_NAME_CHARS} characters"
            )));
        }
        let taken = self
            .groups
            .iter()
            .enumerate()
            .any(|(other, group)| other != index && group.name == name);
        if taken {
            return Err(invalid(format!("there is a group {name} already")));
        }
        if let Some(group) = self.groups.get_mut(index) {
            group.name = name.into();
        }
        Ok(())
    }

    pub fn set_note(&mut self, index: usize, note: &str) -> Result<(), Error> {
        let note = note.trim();
        if !valid_text(note, MAX_GROUP_NOTE_CHARS) {
            return Err(invalid(format!(
                "a description has up to {MAX_GROUP_NOTE_CHARS} characters"
            )));
        }
        if let Some(group) = self.groups.get_mut(index) {
            group.note = note.into();
        }
        Ok(())
    }

    /// Forget a group. The document keeps its bytes.
    pub fn remove(&mut self, index: usize) -> Option<PatchGroup> {
        (index < self.groups.len()).then(|| self.groups.remove(index))
    }

    /// Add a group that is on. Its changes must not touch another group.
    pub fn add(&mut self, name: &str, mut changes: Vec<GroupChange>) -> Result<usize, Error> {
        if changes.is_empty() {
            return Err(invalid("there are no changes for a group"));
        }
        if self.groups.len() == MAX_GROUPS {
            return Err(invalid(format!("a file has at most {MAX_GROUPS} groups")));
        }
        let all = self.groups.iter().flat_map(|group| &group.changes);
        let (count, bytes) = all.chain(&changes).fold((0, 0), |(count, bytes), change| {
            (count + 1, bytes + change.new.len())
        });
        if count > MAX_PATCH_RANGES || bytes > MAX_GROUP_BYTES {
            return Err(invalid("the groups have too many changes"));
        }
        changes.sort_by_key(|change| change.offset);
        if changes
            .windows(2)
            .any(|pair| pair[0].range().end > pair[1].offset)
        {
            return Err(invalid("two changes of a group overlap"));
        }
        for change in &changes {
            if let Some(other) = self.owner(change.range()) {
                return Err(invalid(format!(
                    "{name} and {} both change {:X}",
                    self.groups[other].name,
                    change.offset.max(self.first_overlap(other, change.range()))
                )));
            }
        }
        let index = self.groups.len();
        self.groups.push(PatchGroup {
            name: String::new(),
            note: String::new(),
            enabled: true,
            changes,
        });
        if let Err(error) = self.rename(index, name) {
            self.groups.pop();
            return Err(error);
        }
        Ok(index)
    }

    /// The group that changes a byte of `range`.
    fn owner(&self, range: Range<u64>) -> Option<usize> {
        self.groups.iter().position(|group| {
            group
                .changes
                .iter()
                .any(|change| overlaps(&change.range(), &range))
        })
    }

    fn first_overlap(&self, group: usize, range: Range<u64>) -> u64 {
        self.groups[group]
            .changes
            .iter()
            .find(|change| overlaps(&change.range(), &range))
            .map_or(range.start, |change| change.offset)
    }

    /// The pending changes that belong to no group, for a new one. The base bytes
    /// are those of the saved file.
    pub fn ungrouped<S: ByteSource>(
        &self,
        document: &mut Document<S>,
    ) -> Result<Vec<GroupChange>, Error> {
        let plan = PatchPlan::new(document)?;
        require_places(&plan)?;
        let mut taken: Vec<Range<u64>> = self
            .groups
            .iter()
            .flat_map(|group| &group.changes)
            .map(GroupChange::range)
            .collect();
        taken.sort_by_key(|range| range.start);
        let mut changes = Vec::new();
        for range in plan.ranges() {
            let (mut at, end) = (
                range.original.offset.get(),
                range.original.offset.get() + range.original.len,
            );
            let first = taken.partition_point(|taken| taken.end <= at);
            for taken in taken[first..].iter().chain([&(end..end)]) {
                let free = at..taken.start.min(end);
                push_changes(document, free, &mut changes)?;
                at = taken.end.max(at);
                if at >= end || taken.start >= end {
                    break;
                }
            }
        }
        Ok(changes)
    }

    /// Put the base bytes of every group into a part of the saved file. The hash of
    /// the whole result is the same with every choice of groups.
    pub fn cover_with_base(&self, offset: u64, part: &mut [u8]) {
        let end = offset + part.len() as u64;
        for change in self.groups.iter().flat_map(|group| &group.changes) {
            let range = change.range();
            if !overlaps(&range, &(offset..end)) {
                continue;
            }
            let (start, stop) = (range.start.max(offset), range.end.min(end));
            part[(start - offset) as usize..(stop - offset) as usize].copy_from_slice(
                &change.base[(start - range.start) as usize..(stop - range.start) as usize],
            );
        }
    }
}

fn overlaps(left: &Range<u64>, right: &Range<u64>) -> bool {
    left.start < right.end && right.start < left.end
}

/// Groups know their places only while no edit moves bytes.
fn require_places(plan: &PatchPlan) -> Result<(), Error> {
    if plan
        .ranges()
        .iter()
        .all(|range| range.original == range.current)
    {
        Ok(())
    } else {
        Err(Error::Unavailable(
            "The edit inserts or deletes bytes. Groups need changes that keep the length",
        ))
    }
}

/// Split a changed range into parts that differ at both ends.
fn push_changes<S: ByteSource>(
    document: &mut Document<S>,
    range: Range<u64>,
    changes: &mut Vec<GroupChange>,
) -> Result<(), Error> {
    let mut at = range.start;
    while at < range.end {
        let length = (range.end - at).min(MAX_EDIT_BYTES as u64) as usize;
        let (mut base, mut new) = (vec![0; length], vec![0; length]);
        document.read_source(FileOffset::new(at), &mut base)?;
        if read(document, at, &mut new)? != length {
            return Err(Error::Unavailable("A changed range cannot be read"));
        }
        let differs = |index: &usize| base[*index] != new[*index];
        if let (Some(first), Some(last)) = ((0..length).find(differs), (0..length).rfind(differs)) {
            changes.push(GroupChange {
                offset: at + first as u64,
                base: base[first..=last].to_vec(),
                new: new[first..=last].to_vec(),
            });
        }
        at += length as u64;
    }
    Ok(())
}

impl<S: ByteSource> Document<S> {
    /// Switch a group on or off as one change. Nothing happens when a place has
    /// other bytes than the group knows.
    pub(crate) fn switch_group(&mut self, group: &PatchGroup, on: bool) -> Result<bool, Error> {
        require_places(&PatchPlan::new(self)?)?;
        match group.state(self)? {
            GroupState::Mixed(place) => {
                return Err(invalid(format!(
                    "{} has other bytes at {:X}",
                    group.name,
                    place.get()
                )));
            }
            state if (state == GroupState::On) == on => return Ok(false),
            _ => {}
        }
        let first = self.edit_count();
        let mut result = Ok(());
        let mut saved = Vec::new();
        for change in &group.changes {
            let place = FileOffset::new(change.offset);
            let bytes = if on { &change.new } else { &change.base };
            saved.resize(bytes.len(), 0);
            result = self.read_source(place, &mut saved).and_then(|()| {
                if saved == *bytes {
                    self.restore_source(place, bytes.len() as u64)
                } else {
                    self.overwrite(place, bytes)
                }
            });
            if result.is_err() {
                break;
            }
        }
        if let Err(error) = result {
            while self.edit_count() > first {
                self.undo()?;
            }
            self.forget_undone();
            return Err(error);
        }
        self.join_edits(first);
        Ok(true)
    }
}

impl<S: ByteSource> Document<S> {
    /// Switch every group as its `enabled` says, as one change or not at all.
    pub(crate) fn choose_groups(&mut self, groups: &[PatchGroup]) -> Result<bool, Error> {
        let first = self.edit_count();
        for group in groups {
            if let Err(error) = self.switch_group(group, group.enabled) {
                while self.edit_count() > first {
                    self.undo()?;
                }
                self.forget_undone();
                return Err(error);
            }
        }
        self.join_edits(first);
        Ok(self.edit_count() > first)
    }
}

#[cfg(test)]
#[path = "groups_tests.rs"]
mod tests;
