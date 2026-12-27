# ADR 0018: File types from the rules of file(1)

- Status: Accepted with [#1198](https://github.com/stokaro/hiewbie/issues/1198),
  the first part of [#994](https://github.com/stokaro/hiewbie/issues/994).
- Related requirements: FMT-012, FMT-015 and the rules for untrusted input in
  [compatibility.md](../compatibility.md).

## Context

hiewbie reads about ten executable formats. For anything else it shows bytes and
says nothing about what they are. The `file` program has described files for
decades, and its database has about 3,900 entries: packers after an MZ header,
installers, archives, images, scripts, text encodings. People who inspect
unknown files know its wording.

HIEW 8.63 has no such command. This is an addition.

## Options

1. **Link libmagic.** The answers are exact. It is a C library that parses
   untrusted input, and it needs a C toolchain and its own port for every host
   target.
2. **Use the `pure-magic` and `magic-db` crates.** Versions 0.5.2 and 0.7.2 add
   93 packages to the lock file. In our run they gave the expected answer for
   55 of the 88 test files that ship with `file` 5.48.
3. **Bundle the database and interpret it in the core.** The rule language is
   documented in `magic(5)`, and the reference program is there to compare with.
4. **Write our own list of signatures.** It would stay small and drift away from
   the names people know.

## Decision

Option 3. `hiewbie_core::magic` parses the bundled rules and evaluates them on a
`Document`. The only new dependency is `regex-lite`, which has no dependencies of
its own. The order of the entries, the two passes (binary rules, then text rules)
and the built-in tests for tar, JSON, CSV and text encodings follow `file`.

The database is 900 KB of text inside the executable. It is parsed on the first
use, in a few milliseconds. The browser build has it too, which makes the
compressed download 0.4 MB larger, 5.4 MB instead of 5.0.

### Limits

The rules decide where to read next from bytes of the file, so a hostile file
can send them anywhere. One evaluation

- keeps the first 256 KiB and one block in memory and reads at most 64 MiB;
- evaluates at most about 4 million rules, nests `use` 150 deep and starts again
  at another offset (`indirect`) at most 50 times;
- gives a regular expression at most 8 KiB and prints at most 4 KiB.

At a limit or a read error the text found so far is the answer, together with
the reason. Every offset is checked arithmetic. Nothing is written.

### Differences from file

- The end of an ELF line, from "dynamically linked" to "stripped", is not in the
  rules. It comes from hiewbie's own ELF reader, in the words of `file`. Left out
  are the program that wrote a core file, the PaX and memory tagging notes, the
  additional NetBSD notes and the Solaris hardware capabilities. An ELF file with
  damaged tables gets no such end, while `file` prints what is wrong.
- "setuid", "setgid" and "sticky" are properties of the directory entry and not of
  the content. They are left out.
- OLE2 documents and SIMH tapes get the answer of the rules. `file` has built-in
  readers for both.
- A description is always one line. `file` starts the parts of a universal
  Mach-O file on lines of their own.
- Dates that `file` prints in local time are in UTC, so the answer does not
  depend on the host.
- An alternation in a regular expression takes the first match and not the
  longest one.
- A name in the output is not cut at 63 bytes, and rules can reach offsets beyond
  the first 7 MiB.

## Checking the answers

`file` 5.48, built from the same commit, is the reference. The
[core tests](../../crates/hiewbie-core/tests/identify.rs) hold its answers for 66
generated files. `HIEWBIE_WRITE_IDENTIFY_SAMPLES=DIR` writes these files out, so a
new release can describe them again.

On 2026-12-23 both programs described files from 130 Debian 13 packages and from
the container that held them, 103,526 files in total. `file` gave 1,114 kinds of
answers when numbers and quoted names are left out. We compared up to seven files
of each kind below 4 MiB, 2,943 files:

| Files | Result |
| --- | --- |
| 2,932 | The same text |
| 10 | ELF, the same text without "setuid" or "setgid" |
| 1 | The same text except for a line break that `file` prints as `\012` |

Both programs also read 813 generated system versions in FreeBSD, NetBSD and
DragonFly notes the same way.

Of the 88 test files of the `file` project, 84 give the expected answer. One of
the others is an OLE2 document, and three expect extra rules that ship next to
the test and are not part of the database. These files are not in the
repository, because their origin is mixed.

About 17,000 damaged copies of the same files, 200 random files and repeated
patterns of up to 8 MiB gave an answer without a panic. The
[`identify` fuzz target](../fuzzing.md#tested-boundaries) covers the interpreter
from now on.
