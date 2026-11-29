use super::*;

fn encoded(entries: &[(&str, i64)]) -> Vec<u8> {
    let mut buffer = Vec::new();
    for (index, (name, size)) in entries.iter().enumerate() {
        let name: Vec<u16> = name.encode_utf16().collect();
        let length = HEADER_BYTES + 2 * name.len();
        let padded = length.next_multiple_of(8);
        let next = if index + 1 == entries.len() {
            0
        } else {
            padded as u32
        };
        buffer.extend_from_slice(&next.to_le_bytes());
        buffer.extend_from_slice(&(2 * name.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&size.to_le_bytes());
        buffer.extend_from_slice(&[0; 8]); // allocation size
        for unit in name {
            buffer.extend_from_slice(&unit.to_le_bytes());
        }
        buffer.extend(std::iter::repeat_n(0, padded - length));
    }
    buffer
}

#[test]
fn retains_exact_named_streams_in_stable_order() {
    let input = encoded(&[("::$DATA", 32), (":β:$DATA", 3), (":empty:$DATA", 0)]);
    assert_eq!(
        parse(&input).unwrap(),
        [
            StreamInfo {
                suffix: ":empty:$DATA".encode_utf16().collect(),
                len: 0
            },
            StreamInfo {
                suffix: ":β:$DATA".encode_utf16().collect(),
                len: 3
            },
        ]
    );
}

#[test]
fn rejects_an_invalid_suffix_or_length_before_opening_any_path() {
    for invalid in [
        ":bad\\name:$DATA",
        ":bad/name:$DATA",
        ":x:y:$DATA",
        ":x\0:$DATA",
        ":x:$INDEX_ALLOCATION",
    ] {
        assert!(parse(&encoded(&[(invalid, 3)])).is_err());
    }
    assert!(parse(&encoded(&[(":x:$DATA", -1)])).is_err());
    assert!(parse(&encoded(&[(":x:$DATA", 2), (":x:$DATA", 3)])).is_err());
}

#[test]
fn rejects_a_truncated_or_overlapping_record() {
    let mut buffer = encoded(&[("::$DATA", 2), (":x:$DATA", 3)]);
    assert!(parse(&buffer[..HEADER_BYTES + 1]).is_err());
    buffer[..4].copy_from_slice(&8_u32.to_le_bytes());
    assert!(parse(&buffer).is_err());
}
