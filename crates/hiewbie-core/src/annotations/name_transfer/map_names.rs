//! The names of a COFF, GNU ld or LLD map before they meet the image.
//!
//! An ordinary build has symbols that share an address (`/OPT:ICF`, aliases)
//! and decorated names longer than an annotation. Neither says that the map
//! belongs to another image, so they are listed and the other names count.

use std::collections::{BTreeMap, BTreeSet};

use super::{
    Address, CONFLICT, ImportedNames, MAX_ANNOTATION_TEXT, MapImage, MapSection, Records,
    SkippedMapName, TransferError, add_record, failure,
};

/// Decorated names reach 4096 characters, and LLD writes them undecorated.
const MAX_MAP_LINE_BYTES: usize = 8192;
const SHARED: &str = "Multiple symbols share this address";
const TOO_LONG: &str = "Name is longer than 160 bytes";

/// The names that share one address, without repeated rows.
struct Shared<'a> {
    section: Option<MapSection>,
    names: BTreeSet<&'a str>,
}

#[derive(Default)]
pub(super) struct MapNames<'a> {
    records: Records,
    shared: BTreeMap<Address, Shared<'a>>,
    skipped: Vec<SkippedMapName>,
}

/// The checks of a map line that apply before it is read as a record.
pub(super) fn check_line(line: &str, number: usize) -> Result<(), TransferError> {
    if line.len() > MAX_MAP_LINE_BYTES {
        return Err(failure(number, "Map row exceeds 8192 bytes"));
    }
    if line
        .bytes()
        .any(|byte| byte.is_ascii_control() && byte != b'\t')
    {
        return Err(failure(number, "Unexpected control character"));
    }
    Ok(())
}

impl<'a> MapNames<'a> {
    pub(super) fn add(
        &mut self,
        line: usize,
        address: Address,
        name: &'a str,
        section: Option<MapSection>,
    ) -> Result<(), TransferError> {
        if name.len() > MAX_ANNOTATION_TEXT {
            self.skipped.push(SkippedMapName {
                line,
                // The input is ASCII, so every index is a boundary.
                name: format!("{}...", &name[..MAX_ANNOTATION_TEXT]),
                reason: TOO_LONG,
                alias_address: None,
                comment: false,
                origin: None,
            });
            return Ok(());
        }
        if let Some(shared) = self.shared.get_mut(&address) {
            if shared.section != section {
                return Err(failure(line, CONFLICT));
            }
            if shared.names.insert(name) {
                self.skipped.push(alias(line, name, address, section));
            }
            return Ok(());
        }
        let key = (address, false);
        let Some(first) = self.records.get(&key) else {
            return add_record(&mut self.records, line, address, name, false, section);
        };
        if first.section != section {
            return Err(failure(line, CONFLICT));
        }
        if first.value.text() == Some(name) {
            return Ok(());
        }
        let first = self.records.remove(&key).expect("the record just read");
        let first_name = first.value.text().unwrap_or_default();
        self.skipped
            .push(alias(first.line, first_name, address, section.clone()));
        self.skipped
            .push(alias(line, name, address, section.clone()));
        self.shared.insert(
            address,
            Shared {
                section,
                names: BTreeSet::from([name]),
            },
        );
        Ok(())
    }

    pub(super) fn finish(
        mut self,
        image: Option<MapImage>,
        omitted_map_rows: usize,
        map_timestamp: Option<u32>,
    ) -> Result<ImportedNames, TransferError> {
        if self.records.is_empty() && self.shared.is_empty() {
            return Err(failure(0, "No supported name or comment records"));
        }
        self.skipped.sort_by_key(|name| name.line);
        Ok(ImportedNames {
            entries: self.records.into_values().collect(),
            map_image: image,
            omitted_map_rows,
            skipped_map_names: self.skipped,
            map_timestamp,
            ..ImportedNames::default()
        })
    }
}

fn alias(line: usize, name: &str, address: Address, section: Option<MapSection>) -> SkippedMapName {
    SkippedMapName {
        line,
        name: name.to_owned(),
        reason: SHARED,
        // The preview fills in the address after it checks it.
        alias_address: None,
        comment: false,
        origin: Some((address, section)),
    }
}
