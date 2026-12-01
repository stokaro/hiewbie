//! Shared decoding of PE and TE base relocation type values.

pub(super) fn relocation_type(raw_machine: u16, kind: u16) -> (&'static str, Option<u64>) {
    match kind {
        0 => ("ABSOLUTE padding", Some(0)),
        1 => ("HIGH", Some(2)),
        2 => ("LOW", Some(2)),
        3 => ("HIGHLOW", Some(4)),
        4 => ("HIGHADJ", Some(2)),
        5 if matches!(raw_machine, 0x1c0 | 0x1c2 | 0x1c4) => ("ARM_MOV32", Some(8)),
        7 if matches!(raw_machine, 0x1c2 | 0x1c4) => ("THUMB_MOV32", Some(8)),
        10 => ("DIR64", Some(8)),
        _ => ("unsupported relocation type for this machine", None),
    }
}

/// Only a full-width scalar can supply a preferred pointer value.
pub(super) fn pointer_relocation(
    image: &mut super::Executable,
    kind: u16,
    record: super::FileRange,
    source: Option<super::FileRange>,
) {
    if matches!((image.bitness, kind), (32, 3) | (64, 10))
        && let Some(source) = source
    {
        image.pointer_relocations.push(super::PointerRelocation {
            source,
            record,
            value: super::RelocatedValue::Stored,
        });
    }
}
