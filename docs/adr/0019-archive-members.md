# ADR 0019: Archive members through ArcForge

- Status: Accepted with [#995](https://github.com/stokaro/hiewbie/issues/995).
- Related requirements: the rules for untrusted input in
  [compatibility.md](../compatibility.md) and the target matrix in
  [build-and-release.md](../build-and-release.md).

## Context

To look at a program in a ZIP file, a user had to unpack it first. HIEW 8.63
reads no archives, so this is an addition.

[ArcForge](https://github.com/stokaro/arcforge) is an archive manager in Rust
under the MIT license, from the owner of this repository. Its library reads ZIP,
7z, RAR, TAR, single-file streams and many older formats, with progress,
cancellation and limits.

## Options

1. **Read ZIP and gzip in hiewbie.** The dependency graph stays small. 7z and RAR
   would need the same decoders that ArcForge already selects and tests.
2. **Run an installed archive program.** Nothing is added to the executable. The
   result depends on the host, and progress, passwords and damage need a parser
   per program.
3. **Link `arcforge-core`.** One reader for every format, with typed errors.

## Decision

Option 3. The crate `hiewbie-archive` is the only one that knows ArcForge's
types. It lists members, reads one into a writer, and opens an archive inside
another. `hiewbie::archive` turns a member into a `FileSource`, and the terminal
draws the lists. The portable core does not depend on any of them.

A member is a document of its own. Its bytes are decompressed once, when it
opens. Up to 64 MiB stay in memory, and a larger member goes into an unnamed
temporary file, which the system removes after a crash too. The document has no
path on the host: F9 refuses, there is no sidecar and no recovery journal, and a
copy is an ordinary new file. Nothing writes to an archive.

ArcForge runs on a worker thread. The window appears after 150 ms, and Esc stops
the work.

### Limits

| Limit | Value |
| --- | --- |
| Archives inside each other | 8 |
| Members of one archive | 500,000 |
| Names and other metadata | 512 MiB |
| Bytes of one member | 64 GiB |

### What counts as an archive

The start of the file decides, not its name. A format is in the list of
signatures only if ArcForge reads it. Disk images other than ISO 9660 are not,
because their bytes are of interest more often. hiewbie cannot know whether the user
wants the archive or a file from it, so it asks
([#1560](https://github.com/stokaro/hiewbie/issues/1560)). The question comes
before ArcForge reads the archive, so its size, damage or password does not
matter for the bytes. The setting `archives` can answer instead. With `list` a JAR
and an office document stay files, because people open them for their own content.
A program stays a file with `list` too. A key in Files lists the members of all of
them. ArcForge can also show the sections of a program as members. hiewbie has its
own views for that and asks for the archive after the program instead.

For a program the bytes behind its image decide
([#1563](https://github.com/stokaro/hiewbie/issues/1563)). The headers give the end
of the image, and the certificates of a signed PE file do not count. hiewbie reads
the headers, the first bytes behind the image and, for a ZIP, the last 64 KiB of the
file. It does not search for an archive elsewhere, and asks only for what ArcForge
0.2.0 opens behind a program. An installer with a format of its own, such as
NSIS or Inno Setup, therefore opens without a question.

### Passwords

hiewbie asks in its own window. The password stays in the memory of the open
archive, so one answer serves all its members. It is not written to settings,
history, macros or debug output. The window hides it, and F2 shows it until the
window closes. After an error the field keeps it for a correction.

## Consequences

- The lock file grows from 285 to 422 packages. The archive reader needs 138 of
  them on macOS and 182 on Linux, and some of these hiewbie already had. Several
  have a license other than MIT;
  [the inventory](../dependencies.md#archive-members) lists them.
- ArcForge enables the `zlib-rs` backend of `flate2`. Cargo builds `flate2` once
  per program, so the native editor also decodes compressed ELF sections with
  `zlib-rs`. The browser and a build of the core alone keep `miniz_oxide`.
  `cargo test --workspace` tests the first and `cargo test -p hiewbie-core` the
  second.
- ArcForge does not build for `wasm32-unknown-unknown`: `errno` has no
  implementation there. The browser opens the bytes of an archive.
- ArcForge 0.2.0 calls `renameat2`, which FreeBSD has only since 15.1. hiewbie
  supports 14.5, where a program with that call does not link. The FreeBSD build
  has no archive reader and opens the bytes, and `--capabilities` says so.
  [#1556](https://github.com/stokaro/hiewbie/issues/1556) tracks it.
- ArcForge pins many dependencies to an exact version. An update of a package that
  both use can need a release of ArcForge first.
