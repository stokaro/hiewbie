//! Read-only instruction search through the shared, bounded editor scanner.

use std::io::{self, Write};
use std::ops::Range;

use hiewbie_core::{
    ByteSource, Command, Editor, FileOffset, InstructionSearchPart, InstructionSearchStep,
    MAX_READ_BYTES, SearchDirection, SearchProgress, SearchRepeat, parse_virtual_address,
};

pub(super) const MAX_MATCHES: usize = 64;

#[derive(Debug, Default, Eq, PartialEq)]
pub(super) struct Options {
    pub(super) by_byte: bool,
    pub(super) backward: bool,
    pub(super) range: Option<Range<FileOffset>>,
    pub(super) limit: Option<usize>,
}

#[derive(Debug, Eq, PartialEq)]
pub(super) struct Query {
    pub(super) pattern: String,
    pub(super) options: Options,
}

/// Parse the half-open file range an option takes.
pub(super) fn parse_range(flag: &str, input: &str) -> Result<Range<FileOffset>, String> {
    let invalid = || format!("{flag} requires increasing file offsets START:END");
    let (start, end) = input.split_once(':').ok_or_else(invalid)?;
    let offset = |source: &str| {
        if source.trim_start().starts_with('.') {
            return Err(invalid());
        }
        parse_virtual_address(source)
            .map(|address| FileOffset::new(address.get()))
            .map_err(|_| invalid())
    };
    let (start, end) = (offset(start)?, offset(end)?);
    if start >= end {
        return Err(invalid());
    }
    Ok(start..end)
}

pub(super) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    query: Query,
    default_position: bool,
    output: &mut impl Write,
) -> io::Result<()> {
    let Query { pattern, options } = query;
    let parts = InstructionSearchPart::parse_sequence(&pattern).map_err(io::Error::other)?;
    let len = editor.document().len();
    let start = options.range.as_ref().map_or(0, |range| range.start.get());
    let end = options.range.as_ref().map_or(len, |range| range.end.get());
    if end > len {
        return Err(io::Error::other("Search range extends beyond EOF"));
    }
    if default_position {
        let origin = if options.backward {
            end.saturating_sub(1)
        } else {
            start
        };
        editor
            .dispatch(Command::Goto(FileOffset::new(origin)))
            .map_err(io::Error::other)?;
    }
    editor.refresh_analysis();
    let mode = editor
        .decode_context()
        .mode
        .ok_or_else(|| io::Error::other("Select an x86 or AArch64 decode profile with --arch"))?;
    let step = if options.by_byte {
        InstructionSearchStep::Byte
    } else {
        InstructionSearchStep::Command
    };
    let mut request = editor
        .instruction_search_request(&parts, mode, step)
        .map_err(io::Error::other)?;
    if options.backward {
        request.direction = SearchDirection::Backward;
    }
    request.scope = options.range;
    editor.start_search(request);

    let limit = options.limit.unwrap_or(1);
    for index in 0..limit {
        loop {
            match editor
                .step_search(MAX_READ_BYTES)
                .map_err(io::Error::other)?
            {
                Some(SearchProgress::Pending { .. }) => {}
                Some(SearchProgress::Found(_)) => {
                    let range = editor.last_search_match().ok_or_else(|| {
                        io::Error::other("Instruction search did not retain the match range")
                    })?;
                    writeln!(output, "Match FO {:016X}+{}", range.offset.get(), range.len)?;
                    break;
                }
                Some(SearchProgress::NotFound) => {
                    if index == 0 {
                        writeln!(output, "No match")?;
                    }
                    return Ok(());
                }
                _ => {
                    return Err(io::Error::other(
                        "Instruction search ended without a result",
                    ));
                }
            }
        }
        if index + 1 == limit || editor.repeat_search() != SearchRepeat::Started {
            break;
        }
    }
    Ok(())
}
