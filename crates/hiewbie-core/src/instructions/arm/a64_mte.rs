//! Arm memory-tagging forms absent from the bundled AArch64 decoder.

use super::{a64_extensions::scalar, a64_pair::pair_address, a64_sve_memory::scalar_base};

pub(super) fn decode(word: u32, render: bool) -> Option<String> {
    let mnemonic = match word & 0xffc0_c000 {
        0x9180_0000 => "addg",
        0xd180_0000 => "subg",
        _ => return store_pair(word, render),
    };
    Some(if render {
        let destination = word & 31;
        let destination = if destination == 31 {
            "sp".into()
        } else {
            scalar('x', destination)
        };
        let source = scalar_base(word);
        let offset = ((word >> 16) & 63) * 16;
        let tag = (word >> 10) & 15;
        format!("{mnemonic} {destination}, {source}, #{offset}, #{tag}")
    } else {
        String::new()
    })
}

fn store_pair(word: u32, render: bool) -> Option<String> {
    let mode = word & 0xffc0_0000;
    if !matches!(mode, 0x6880_0000 | 0x6900_0000 | 0x6980_0000) {
        return None;
    }
    if !render {
        return Some(String::new());
    }
    let first = scalar('x', word & 31);
    let second = scalar('x', (word >> 10) & 31);
    let address = pair_address(word, 16);
    Some(format!("stgp {first}, {second}, {address}"))
}
