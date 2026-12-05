//! Bound the dynamic symbol table using the loader's own hash inventory.

use super::{ByteSource, FormatError, Loader, MAX_SYMBOLS, Reader, u32_at};

const MAX_HASH_WORDS: usize = 4 * MAX_SYMBOLS;

pub(super) fn sysv<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    address: u64,
) -> Result<usize, FormatError> {
    let header = loader.read::<8, S>(reader, address)?;
    let endian = loader.image.endian;
    let bucket_count = u32_at(&header, 0, endian) as usize;
    let chain_count = u32_at(&header, 4, endian) as usize;
    if bucket_count == 0 || chain_count == 0 {
        return Err(reader.invalid("empty ELF System V hash dimensions", 0));
    }
    if bucket_count > MAX_HASH_WORDS || chain_count > MAX_SYMBOLS {
        return Err(limit());
    }
    let length = (8 + 4 * (bucket_count + chain_count)) as u64;
    let at = loader.table_at(reader, address, length)?;
    let words = reader.bytes(at + 8, length as usize - 8)?;
    let (words, _) = words.as_chunks::<4>();
    let indices: Vec<_> = words
        .iter()
        .map(|word| u32_at(word, 0, endian) as usize)
        .collect();
    let (buckets, chains) = indices.split_at(bucket_count);
    if chains[0] != 0 || indices.iter().any(|&value| value >= chain_count) {
        return Err(reader.invalid("ELF System V hash index is out of range", at));
    }
    // Check each chain at most twice, including unreachable entries. A
    // malicious table must not turn every bucket into another full walk.
    let mut visited = vec![0; chain_count];
    for start in 1..chain_count {
        let mut index = start;
        while index != 0 && visited[index] == 0 {
            visited[index] = 1;
            index = chains[index];
        }
        if index != 0 && visited[index] == 1 {
            return Err(reader.invalid("cyclic ELF System V hash chain", at));
        }
        let mut index = start;
        while index != 0 && visited[index] == 1 {
            visited[index] = 2;
            index = chains[index];
        }
    }
    if buckets.iter().filter(|&&value| value != 0).count() > chain_count - 1 {
        return Err(reader.invalid("too many nonempty ELF System V hash buckets", at));
    }
    Ok(chain_count)
}

pub(super) struct GnuExtent {
    pub(super) count: usize,
    first: usize,
    bucket_count: u32,
    chain: Vec<(u32, u32)>,
}

impl GnuExtent {
    pub(super) fn populated(&self) -> bool {
        !self.chain.is_empty()
    }

    pub(super) fn matches(&self, index: usize, name: &[u8]) -> bool {
        let Some(&(bucket, expected)) = index
            .checked_sub(self.first)
            .and_then(|i| self.chain.get(i))
        else {
            return true;
        };
        let hash = name.iter().fold(5381_u32, |hash, &byte| {
            hash.wrapping_mul(33).wrapping_add(u32::from(byte))
        });
        hash % self.bucket_count == bucket && (hash & !1) == (expected & !1)
    }
}

pub(super) fn gnu<S: ByteSource>(
    loader: &Loader<'_>,
    reader: &mut Reader<'_, S>,
    address: u64,
) -> Result<GnuExtent, FormatError> {
    let header = loader.read::<16, S>(reader, address)?;
    let endian = loader.image.endian;
    let bucket_count = u32_at(&header, 0, endian) as usize;
    let first = u32_at(&header, 4, endian) as usize;
    let bloom_count = u32_at(&header, 8, endian) as usize;
    let shift = u32_at(&header, 12, endian);
    if bucket_count == 0 || !bloom_count.is_power_of_two() || shift >= 32 || first == 0 {
        return Err(reader.invalid("invalid ELF GNU hash header", 0));
    }
    if bucket_count > MAX_HASH_WORDS || bloom_count > MAX_HASH_WORDS || first > MAX_SYMBOLS {
        return Err(limit());
    }
    let width = usize::from(loader.image.bitness / 8);
    let buckets_at = 16 + width * bloom_count;
    let chains_at = buckets_at + 4 * bucket_count;
    let at = loader.table_at(reader, address, chains_at as u64)?;
    let buckets = reader.bytes(at + buckets_at as u64, 4 * bucket_count)?;
    let mut starts = Vec::new();
    let (buckets, _) = buckets.as_chunks::<4>();
    for (index, bucket) in buckets.iter().enumerate() {
        let start = u32_at(bucket, 0, endian) as usize;
        if start != 0 {
            if !(first..MAX_SYMBOLS).contains(&start) {
                return Err(reader.invalid("ELF GNU hash bucket points outside symbol limits", at));
            }
            starts.push((start, index as u32));
        }
    }
    starts.sort_unstable();
    let mut count = first;
    let mut chain = Vec::new();
    for (start, bucket) in starts {
        if start != count {
            return Err(reader.invalid("ELF GNU hash chains overlap or leave a gap", at));
        }
        loop {
            if count == MAX_SYMBOLS {
                return Err(FormatError::Limit {
                    resource: "ELF GNU hash chain entries",
                    limit: MAX_SYMBOLS,
                });
            }
            let delta = (chains_at + 4 * (count - first)) as u64;
            let end = loader.table_at(reader, address, delta + 4)?;
            let word = u32_at(&reader.read::<4>(end + delta)?, 0, endian);
            chain.push((bucket, word));
            count += 1;
            if word & 1 != 0 {
                break;
            }
        }
    }
    Ok(GnuExtent {
        count,
        first,
        bucket_count: bucket_count as u32,
        chain,
    })
}

fn limit() -> FormatError {
    FormatError::Limit {
        resource: "ELF dynamic hash dimensions or chain entries",
        limit: MAX_HASH_WORDS,
    }
}
