use super::*;
use codec::Codec;
use records::Kind;

const PLAIN: &[u8] = include_bytes!("../../../tests/fixtures/gpu/nv-none.fatbin");
const SIZE: &[u8] = include_bytes!("../../../tests/fixtures/gpu/nv-size.fatbin");
const SPEED: &[u8] = include_bytes!("../../../tests/fixtures/gpu/nv-speed.fatbin");
const OLD: &[u8] = include_bytes!("../../../tests/fixtures/gpu/cuda12.fatbin");
const LTO: &[u8] = include_bytes!("../../../tests/fixtures/gpu/nv-lto.fatbin");
const HOST: &[u8] = include_bytes!("../../../tests/fixtures/gpu/cuda-host.elf");
const SECTIONS: &str =
    "format ELF64\nsection 64 24 0 24 .nvFatBinSegment\nsection 88 5448 0 5448 .nv_fatbin\n";

struct File<'a>(&'a [u8]);
impl Source for File<'_> {
    fn document(&self) -> Span {
        Span {
            offset: 0,
            len: self.0.len() as u64,
        }
    }
    fn read(&self, at: u64, out: &mut [u8]) -> bool {
        assert!(out.len() <= 65536);
        out.copy_from_slice(&self.0[at as usize..][..out.len()]);
        true
    }
}

fn entries(bytes: &[u8]) -> Vec<Entry> {
    index(&File(bytes), "")
        .entries
        .into_iter()
        .map(|(_, e)| e)
        .collect()
}

#[test]
fn same_output_as_the_uncompressed_cuda_images() {
    // These are the three file ranges compared to cuobjdump -xptx / -xelf.
    let copies = [
        &PLAIN[96..96 + 694],
        &PLAIN[0x358..0x358 + 5392],
        &PLAIN[0x18a8..],
    ];
    for (bytes, ranges) in [
        (
            PLAIN,
            [
                (0x10, 0x60, 696),
                (0x318, 0x358, 5392),
                (0x1868, 0x18a8, 4712),
            ],
        ),
        (
            SIZE,
            [
                (0x10, 0x60, 336),
                (0x1b0, 0x1f0, 1114),
                (0x650, 0x690, 1034),
            ],
        ),
        (
            SPEED,
            [
                (0x10, 0x60, 434),
                (0x218, 0x258, 5392),
                (0x1768, 0x17a8, 4712),
            ],
        ),
    ] {
        let list = entries(bytes);
        assert_eq!(list.len(), 3);
        for (i, (id, offset, len)) in ranges.into_iter().enumerate() {
            assert_eq!(list[i].id, id);
            assert_eq!(list[i].storage, Span { offset, len });
            assert_eq!(list[i].target, Some([90, 90, 80][i]));
            assert_eq!(Codec::extract(&File(bytes), list[i]).unwrap(), copies[i]);
        }
    }
    let old = entries(OLD);
    assert_eq!(old.len(), 2);
    assert_eq!(old[0].codec, Ok(Codec::Lz4(5432)));
    let cubin = Codec::extract(&File(OLD), old[0]).unwrap();
    assert_eq!(cubin.len(), 5432);
    assert_eq!(&cubin[48..52], &0x005a055a_u32.to_le_bytes());
    assert_eq!(
        Codec::extract(&File(OLD), old[1]).unwrap(),
        std::str::from_utf8(copies[0])
            .unwrap()
            .replace("sm_80", "sm_90")
            .as_bytes()
    );
    let ir = entries(LTO);
    assert_eq!(ir[0].kind, Kind::Nvvm);
    assert_eq!(Codec::extract(&File(LTO), ir[0]).unwrap(), &LTO[136..]);
}

#[test]
fn host_ranges_and_duplicate_targets_have_independent_identities() {
    let list = index(&File(HOST), SECTIONS);
    assert_eq!(list.entries.len(), 6);
    assert!(list.view.rows[0].1.contains("registration"));
    assert_eq!(list.entries[1].1.id, 0x208);
    assert_eq!(list.entries[4].1.id, 0xcb0);
    for (_, entry) in &list.entries {
        if entry.kind == Kind::Cubin && entry.target == Some(90) {
            assert_eq!(
                Codec::extract(&File(HOST), *entry).unwrap(),
                &PLAIN[0x358..0x358 + 5392]
            );
        }
    }
    for facts in [
        SECTIONS.replace(".nv_fatbin", ".nv_fatbin.extra"),
        SECTIONS.replace("88 5448", "89 5448"),
        SECTIONS.replace("88 5448", "88 0"),
        SECTIONS.replace("88 5448", "18446744073709551608 5448"),
        SECTIONS.replace("64 24 0 24", "64 32 0 32"),
        SECTIONS.replace("88 5448 0 5448", "0 64 0 64"),
        SECTIONS.replace("ELF64", "PE32"),
    ] {
        assert!(index(&File(HOST), &facts).entries.is_empty(), "{facts}");
    }
}

#[test]
fn known_boundaries_survive_bad_or_unknown_members() {
    for (at, value) in [(16, 0xff), (18, 7), (0x20, 0xff), (0x38, 0x81), (0x60, 0)] {
        let mut bytes = SIZE.to_vec();
        bytes[at] = value;
        let list = entries(&bytes);
        assert_eq!(list.len(), 3);
        assert!(Codec::extract(&File(&bytes), list[0]).is_err());
        assert_eq!(list[1].id, 0x1b0);
        assert_eq!(Codec::extract(&File(&bytes), list[1]).unwrap().len(), 5392);
    }
    let mut bytes = HOST.to_vec();
    bytes[88 + 4] = 2;
    let list = index(&File(&bytes), SECTIONS);
    assert!(list.view.rows[1].1.contains("Unknown fatbin version"));
    assert_eq!(list.entries.len(), 3);
    assert_eq!(list.entries[0].1.id, 0xb10);
    // No bytes in the first member. Its header still proves where the next begins.
    let mut bytes = SIZE.to_vec();
    bytes.drain(0x60..0x1b0);
    bytes[24..32].fill(0);
    let len = bytes.len() as u64 - 16;
    bytes[8..16].copy_from_slice(&len.to_le_bytes());
    let list = entries(&bytes);
    assert_eq!(list.len(), 3);
    assert_eq!(list[1].id, 0x60);
    assert!(list[0].codec.is_err());
}

#[test]
fn invalid_sizes_and_over_budget_streams_cannot_escape_their_container() {
    for end in 0..SIZE.len() {
        assert!(entries(&SIZE[..end]).is_empty());
    }
    for (at, change) in [(6, 0), (8, 1), (20, 0), (24, 1)] {
        let mut bad = SIZE.to_vec();
        bad[at] = change;
        assert!(entries(&bad).is_empty());
    }
    for at in [8, 24] {
        let mut bad = SIZE.to_vec();
        bad[at..at + 8].copy_from_slice(&(u64::MAX - 7).to_le_bytes());
        assert!(entries(&bad).is_empty());
    }
    for bytes in [SIZE, SPEED] {
        for len in [0_u64, 1, 694, 696, 1024 * 1024 + 1, u64::MAX] {
            let mut bad = bytes.to_vec();
            bad[72..80].copy_from_slice(&len.to_le_bytes());
            assert!(Codec::extract(&File(&bad), entries(&bad)[0]).is_err());
        }
    }
    let mut junk = SIZE.to_vec();
    junk[0x1b0 + 16..0x1b0 + 20].copy_from_slice(&1115_u32.to_le_bytes());
    assert!(Codec::extract(&File(&junk), entries(&junk)[1]).is_err());
}

#[test]
fn count_limit_and_high_host_addresses() {
    let mut area = Vec::from(&SIZE[..16]);
    for _ in 0..=MAX_RECORDS {
        area.extend_from_slice(&SIZE[16..0x1b0]);
    }
    let size = area.len() as u64 - 16;
    area[8..16].copy_from_slice(&size.to_le_bytes());
    let list = index(&File(&area), "");
    assert_eq!(list.entries.len(), MAX_RECORDS);
    assert!(list.view.rows.last().unwrap().1.contains("limit"));
    let start = 1u64 << 33;
    let parent = Span {
        offset: start,
        len: SIZE.len() as u64,
    };
    let (entry, advance) = Entry::parse(parent, 0x10, &SIZE[16..80]).unwrap();
    assert_eq!(entry.storage.offset, start + 0x60);
    assert_eq!(entry.id, start + 0x10);
    assert_eq!(advance, 0x1a0);
}
