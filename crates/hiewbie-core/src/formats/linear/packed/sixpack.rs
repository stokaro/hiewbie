//! OS/4 LX page type 8. The bitstream uses little-endian 32-bit words.

const END: usize = 256;
const FIRST_MATCH: usize = END + 1;
const MATCH_LENGTHS: usize = 64;
const MATCH_BASES: [usize; 7] = [0, 16, 80, 320, 1024, 4096, 16384];
const MATCH_BITS: [u8; 7] = [4, 6, 8, 10, 12, 14, 14];
const SYMBOLS: usize = FIRST_MATCH + MATCH_LENGTHS * MATCH_BASES.len();
const ROOT: usize = 1;
const NODE_COUNT: usize = 2 * SYMBOLS;
const WEIGHT_LIMIT: u32 = 2000;
const WINDOW: usize = 32768;

pub(super) fn expand(input: &[u8], page_len: usize) -> Result<Vec<u8>, &'static str> {
    let mut bits = Bits::new(input);
    let mut tree = Tree::new(page_len);
    let mut output = Vec::with_capacity(page_len);
    loop {
        let leaf = tree.read_leaf(&mut bits)?;
        let symbol = leaf - SYMBOLS;
        if symbol == END {
            bits.finish()?;
            output.resize(page_len, 0);
            return Ok(output);
        }
        if symbol < END {
            if output.len() == page_len {
                return Err("LX SixPack data expands beyond the page size");
            }
            output.push(symbol as u8);
        } else {
            let code = symbol - FIRST_MATCH;
            let group = code / MATCH_LENGTHS;
            let length = code % MATCH_LENGTHS + 3;
            if length > page_len - output.len() {
                return Err("LX SixPack data expands beyond the page size");
            }
            let distance = MATCH_BASES[group] + bits.operand(MATCH_BITS[group])? + length;
            if distance > output.len() || distance > WINDOW {
                return Err("LX SixPack back-reference precedes its decoded page history");
            }
            let start = output.len() - distance;
            output.extend_from_within(start..start + length);
        }
        tree.observe(leaf)?;
    }
}

struct Bits<'a> {
    input: &'a [u8],
    word: u32,
    remaining: u8,
}

impl<'a> Bits<'a> {
    fn new(input: &'a [u8]) -> Self {
        Self {
            input,
            word: 0,
            remaining: 0,
        }
    }

    fn next(&mut self) -> Result<usize, &'static str> {
        if self.remaining == 0 {
            let (word, rest) = self
                .input
                .split_first_chunk::<4>()
                .ok_or("truncated LX SixPack bitstream")?;
            self.word = u32::from_le_bytes(*word);
            self.remaining = 32;
            self.input = rest;
        }
        let bit = (self.word >> 31) as usize;
        self.word <<= 1;
        self.remaining -= 1;
        Ok(bit)
    }

    fn operand(&mut self, width: u8) -> Result<usize, &'static str> {
        let mut value = 0;
        for shift in 0..width {
            value |= self.next()? << shift;
        }
        Ok(value)
    }

    fn finish(self) -> Result<(), &'static str> {
        if self.word != 0 || self.input.iter().any(|&byte| byte != 0) {
            return Err("nonzero data after LX SixPack terminator");
        }
        Ok(())
    }
}

#[derive(Clone, Copy)]
struct Node {
    parent: usize,
    children: [usize; 2],
    weight: u32,
}

struct Tree {
    nodes: Vec<Node>,
    remaining_work: usize,
}

impl Tree {
    fn new(page_len: usize) -> Self {
        let nodes = (0..NODE_COUNT)
            .map(|index| Node {
                parent: index / 2,
                children: if (ROOT..SYMBOLS).contains(&index) {
                    [index * 2, index * 2 + 1]
                } else {
                    [0, 0]
                },
                weight: 1,
            })
            .collect();
        Self {
            nodes,
            remaining_work: page_len * 128 + NODE_COUNT * 4,
        }
    }

    fn spend(&mut self, steps: usize) -> Result<(), &'static str> {
        self.remaining_work = self
            .remaining_work
            .checked_sub(steps)
            .ok_or("LX SixPack decoding exceeds the page work limit")?;
        Ok(())
    }

    fn read_leaf(&mut self, bits: &mut Bits<'_>) -> Result<usize, &'static str> {
        let mut index = ROOT;
        while index < SYMBOLS {
            self.spend(1)?;
            index = self.nodes[index].children[bits.next()?];
        }
        Ok(index)
    }

    fn refresh(&mut self, mut index: usize) -> Result<(), &'static str> {
        loop {
            self.spend(1)?;
            let [left, right] = self.nodes[index].children;
            self.nodes[index].weight = self.nodes[left].weight + self.nodes[right].weight;
            if index == ROOT {
                break;
            }
            index = self.nodes[index].parent;
        }
        if self.nodes[ROOT].weight == WEIGHT_LIMIT {
            self.spend(NODE_COUNT)?;
            for node in &mut self.nodes[ROOT..] {
                node.weight /= 2;
            }
        }
        Ok(())
    }

    fn observe(&mut self, leaf: usize) -> Result<(), &'static str> {
        self.spend(1)?;
        self.nodes[leaf].weight += 1;
        let parent = self.nodes[leaf].parent;
        // A root child increments its own weight without updating the model.
        if parent == ROOT {
            return Ok(());
        }
        self.refresh(parent)?;
        let mut index = leaf;
        loop {
            self.spend(1)?;
            let parent = self.nodes[index].parent;
            if parent == ROOT {
                return Ok(());
            }
            let grandparent = self.nodes[parent].parent;
            let peer_side = usize::from(self.nodes[grandparent].children[0] == parent);
            let peer = self.nodes[grandparent].children[peer_side];
            // Promote the subtree when it outweighs its parent's sibling.
            if self.nodes[index].weight > self.nodes[peer].weight {
                let side = usize::from(self.nodes[parent].children[1] == index);
                self.nodes[parent].children[side] = peer;
                self.nodes[grandparent].children[peer_side] = index;
                self.nodes[peer].parent = parent;
                self.nodes[index].parent = grandparent;
                self.refresh(parent)?;
            }
            index = parent;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::expand;

    // Generated with the Gage test encoder and OS/4 distance classes.
    const PERIODIC: [u8; 76] = [
        0x11, 0xfe, 0x78, 0x88, 0xcc, 0x90, 0x3d, 0x3c, 0xaa, 0xd2, 0x74, 0x0e, 0x85, 0x8c, 0x6c,
        0x89, 0x87, 0x3f, 0xe0, 0x49, 0xbd, 0x80, 0x0c, 0x3e, 0xe1, 0xe1, 0xb9, 0xf7, 0xe1, 0xe1,
        0xe1, 0xe1, 0xaf, 0xd7, 0xeb, 0xe1, 0xf5, 0x7a, 0xbd, 0x5e, 0x5f, 0xaf, 0xd7, 0xeb, 0x7d,
        0xdf, 0xf7, 0x7d, 0xf7, 0x7d, 0xdf, 0xf7, 0xdf, 0xf7, 0x7d, 0xdf, 0x7d, 0xdf, 0xf7, 0x7d,
        0xf7, 0x7d, 0xdf, 0xf7, 0xdf, 0xf7, 0x7d, 0xdf, 0x73, 0xdf, 0xf7, 0x7d, 0x80, 0xca, 0xf1,
        0xff,
    ];

    #[test]
    fn sixpack_expands_literals_and_distance_codes() {
        let literals = [0xba, 0xfe, 0x78, 0x88, 0, 0, 0, 0x08];
        assert_eq!(expand(&literals, 8).unwrap(), b"OS4\0\0\0\0\0");
        assert_eq!(
            expand(&PERIODIC, 4096).unwrap(),
            b"OS/4 SX fixture\0".repeat(256)
        );
    }

    #[test]
    fn sixpack_rejects_bad_history_truncation_padding_and_output_extent() {
        // The initial path 111000010 selects the first match, before any literal.
        let match_before_history = (0b111000010u32 << 23).to_le_bytes();
        assert_eq!(
            expand(&match_before_history, 4096),
            Err("LX SixPack back-reference precedes its decoded page history")
        );
        assert_eq!(
            expand(&PERIODIC[..72], 4096),
            Err("truncated LX SixPack bitstream")
        );
        let mut bad_padding = PERIODIC;
        bad_padding[72] |= 1;
        assert_eq!(
            expand(&bad_padding, 4096),
            Err("nonzero data after LX SixPack terminator")
        );
        assert_eq!(
            expand(&PERIODIC, 4095),
            Err("LX SixPack data expands beyond the page size")
        );
    }
}
