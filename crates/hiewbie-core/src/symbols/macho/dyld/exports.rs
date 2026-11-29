use super::{Cursor, Data, library, preferred_base, row};
use crate::ByteSource;
use crate::formats::{Executable, FormatError, VirtualAddress};
use crate::symbols::macho::Metadata;
use crate::symbols::{
    MAX_SYMBOL_NAME_BYTES, MAX_SYMBOLS, Reader, SymbolKind, SymbolTable, SymbolTarget,
};
use std::collections::BTreeMap;

struct Frame<'a> {
    node: usize,
    prefix: usize,
    children: u8,
    edges: Cursor<'a>,
}

pub(super) fn parse<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    data: Data<'_>,
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    let mut name = Vec::new();
    let mut spans = BTreeMap::new();
    let mut stack = Vec::new();
    let mut next = Some(0);
    let mut visits = 0;
    let mut walked = 0;
    while let Some(node) = next.take() {
        if stack.iter().any(|frame: &Frame<'_>| frame.node == node) {
            return Err(reader.invalid("Mach-O export trie cycle", data.at(node)));
        }
        visits += 1;
        if visits > MAX_SYMBOLS {
            return Err(FormatError::Limit {
                resource: "Mach-O export trie visits",
                limit: MAX_SYMBOLS,
            });
        }

        let mut cursor = data.cursor(node);
        let terminal_size = usize::try_from(cursor.uleb(reader)?)
            .map_err(|_| reader.invalid("oversized Mach-O export terminal", data.at(node)))?;
        let terminal_start = cursor.at();
        let terminal = cursor.take(terminal_size, reader)?;
        let children = cursor.byte(reader)?;
        let edges = data.cursor(cursor.pos);
        for _ in 0..children {
            edge(reader, &mut cursor)?;
        }
        walked += cursor.pos - node;
        if walked > crate::symbols::MAX_SYMBOL_READ_BYTES {
            return Err(FormatError::Limit {
                resource: "Mach-O export trie walk bytes",
                limit: crate::symbols::MAX_SYMBOL_READ_BYTES,
            });
        }
        if let Some((&other, &end)) = spans.range(..=node).next_back()
            && ((other != node && end > node) || (other == node && end != cursor.pos))
        {
            return Err(reader.invalid("overlapping Mach-O export trie nodes", data.at(node)));
        }
        if spans.range((node + 1)..cursor.pos).next().is_some() {
            return Err(reader.invalid("overlapping Mach-O export trie nodes", data.at(node)));
        }
        spans.insert(node, cursor.pos);
        if !terminal.is_empty() {
            let terminal = Data {
                bytes: terminal,
                offset: terminal_start,
                label: data.label,
            };
            export(reader, image, metadata, terminal, &name, output)?;
        }
        stack.push(Frame {
            node,
            prefix: name.len(),
            children,
            edges,
        });
        while let Some(frame) = stack.last_mut() {
            name.truncate(frame.prefix);
            if frame.children == 0 {
                stack.pop();
                continue;
            }
            frame.children -= 1;
            let (part, child) = edge(reader, &mut frame.edges)?;
            if part.len() > MAX_SYMBOL_NAME_BYTES - name.len() {
                return Err(FormatError::Limit {
                    resource: "Mach-O export name bytes",
                    limit: MAX_SYMBOL_NAME_BYTES,
                });
            }
            name.extend_from_slice(part);
            next = Some(child);
            break;
        }
    }
    Ok(())
}

fn edge<'a>(
    reader: &Reader<'_, impl ByteSource>,
    cursor: &mut Cursor<'a>,
) -> Result<(&'a [u8], usize), FormatError> {
    let at = cursor.at();
    let part = cursor.name(reader)?;
    let child = cursor.uleb(reader)?;
    if part.is_empty() || child >= cursor.data.bytes.len() as u64 {
        return Err(reader.invalid("invalid Mach-O export trie edge", at));
    }
    Ok((part, child as usize))
}

fn export<S: ByteSource>(
    reader: &mut Reader<'_, S>,
    image: &Executable,
    metadata: &Metadata,
    terminal: Data<'_>,
    name: &[u8],
    output: &mut SymbolTable,
) -> Result<(), FormatError> {
    if name.is_empty() {
        return Err(reader.invalid("empty Mach-O export name", terminal.offset));
    }
    let mut cursor = terminal.cursor(0);
    let flags = cursor.uleb(reader)?;
    let name = String::from_utf8_lossy(name).into_owned();
    let mut entry = row(
        reader,
        SymbolKind::Export,
        name,
        terminal.offset,
        terminal.bytes.len() as u64,
        terminal.label.to_owned(),
    )?;
    if flags & !0x3f != 0 || flags & 3 == 3 {
        entry.detail.push_str(&format!(
            "; unsupported flags 0x{flags:X}, no interpreted target"
        ));
        return reader.push(output, entry);
    }
    if flags & 4 != 0 {
        entry.detail.push_str("; weak definition");
    }
    if flags & 8 != 0 {
        let at = cursor.at();
        let ordinal = cursor.uleb(reader)?;
        if ordinal == 0 || ordinal > metadata.libraries.len() as u64 || flags & 0x33 != 0 {
            return Err(reader.invalid("invalid Mach-O reexport ordinal or flags", at));
        }
        let (library, ordinal) = library(reader, metadata, ordinal as i64, at)?;
        let imported_name = cursor.name(reader)?;
        let destination = if imported_name.is_empty() {
            std::borrow::Cow::Borrowed(entry.name.as_str())
        } else {
            String::from_utf8_lossy(imported_name)
        };
        entry.library = Some(library.to_owned());
        entry.ordinal = ordinal;
        entry.detail.push_str(&format!(
            "; reexport of {destination}; target requires another image"
        ));
    } else {
        let value = cursor.uleb(reader)?;
        let kind = flags & 3;
        if flags & 0x10 != 0 {
            if kind != 0 {
                return Err(reader.invalid("invalid Mach-O resolver export kind", terminal.offset));
            }
            let resolver = cursor.uleb(reader)?;
            entry.detail.push_str(&format!("; stub offset 0x{value:X}; resolver offset 0x{resolver:X}; runtime result unavailable"));
        }
        if flags & 0x20 != 0 {
            entry.detail.push_str("; static resolver");
        }
        match kind {
            1 => entry.detail.push_str(&format!(
                "; thread-local offset 0x{value:X}; runtime storage unavailable"
            )),
            2 => entry
                .detail
                .push_str(&format!("; absolute value 0x{value:X}; no file address")),
            _ => {
                let address = preferred_base(reader, metadata, terminal.offset)?
                    .checked_add(value)
                    .ok_or_else(|| {
                        reader.invalid("Mach-O export address overflows", terminal.offset)
                    })?;
                let address = VirtualAddress::new(address);
                if reader.va(image, address, 1).is_ok() {
                    entry.target = SymbolTarget::Virtual(address);
                } else {
                    entry
                        .detail
                        .push_str("; no uniquely file-backed definition");
                }
            }
        }
    }
    if cursor.pos != terminal.bytes.len() {
        return Err(reader.invalid("trailing bytes in Mach-O export terminal", cursor.at()));
    }
    reader.push(output, entry)
}
