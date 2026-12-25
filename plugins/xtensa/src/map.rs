//! The address map (ADR 0015, address-map point 2).

use std::fmt::Write;

use crate::Source;
use crate::image::{Image, Images, Place};

/// The slot whose banks are the images of the file.
pub const SLOT: usize = 0;

/// The records of the map. Empty for a file without an image or without a
/// segment that has an address, which the editor reports.
pub fn reply(source: &mut dyn Source, selected: Option<u64>) -> String {
    let Ok(images) = Images::read(source) else {
        return String::new();
    };
    let shown = images.shown(selected);
    let Some(image) = images.0.get(shown) else {
        return String::new();
    };
    // A file with one image has nothing to select.
    let slot = (images.0.len() > 1).then_some(SLOT);
    // Another file can start with the two bytes of the signature, such as a DOS
    // program with a jump. An image that the user can select keeps its map.
    if slot.is_none() && !image.has_possible_counts() {
        return String::new();
    }
    let mut out = String::new();
    ranges(&mut out, image, slot);
    if out.is_empty() {
        return out;
    }
    if let Some(slot) = slot {
        let _ = writeln!(out, "S {slot} Image {}", images.0.len());
        for (bank, image) in images.0.iter().enumerate() {
            let chip = image.chip.name().unwrap_or("Unknown chip");
            let _ = writeln!(
                out,
                "B {slot} {bank} {} {} {chip} at {:08X}h",
                image.start,
                image.end - image.start,
                image.start
            );
        }
    }
    let _ = writeln!(out, "C {}", image.chip.profile().unwrap_or("-"));
    let _ = writeln!(out, "E {} Entry entry", image.entry());
    notes(&mut out, image);
    out
}

/// The addresses of the segments, in order.
fn ranges(out: &mut String, image: &Image, slot: Option<usize>) {
    let mut segments: Vec<_> = image.mapped().collect();
    segments.sort_by_key(|segment| segment.address);
    let slot = slot.map_or_else(|| "-".into(), |slot| slot.to_string());
    for segment in segments {
        let access = image
            .chip
            .memory(segment.address)
            .map_or("-", |memory| memory.access);
        let first = u64::from(segment.address);
        let end = first + segment.present;
        if segment.present > 0 {
            let _ = writeln!(
                out,
                "R {first} {} {slot} {} {access}",
                end - 1,
                segment.start
            );
        }
        // The addresses of the bytes that a cut file lacks.
        if end <= segment.last() {
            let _ = writeln!(out, "R {end} {} - - {access}", segment.last());
        }
    }
}

/// The names of the bytes without an address.
fn notes(out: &mut String, image: &Image) {
    let mut note = |start: u64, end: u64, name: &str| {
        if start < end {
            let _ = writeln!(out, "N {start} {} {name}", end - start);
        }
    };
    note(
        image.start,
        image.start + image.header_length(),
        "Image header",
    );
    let mut end = image.start + image.header_length();
    for (index, segment) in image.segments.iter().enumerate() {
        note(
            segment.header,
            segment.start,
            &format!("Header of segment {index}"),
        );
        end = segment.start + segment.present;
        let name = match segment.place {
            Place::Mapped | Place::Empty => continue,
            Place::Padding => "Padding",
            Place::Taken => "Another segment has the addresses",
            Place::Outside => "The addresses need more than 32 bits",
        };
        note(segment.start, end, name);
    }
    if let Some(checksum) = image.checksum {
        note(end, checksum + 1, "Checksum");
        note(checksum + 1, image.end, "SHA-256 of the image");
    }
}
