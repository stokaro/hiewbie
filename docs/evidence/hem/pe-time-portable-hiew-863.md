# PE_TIME file-time comparison

This qualification uses the exact public dosprog `PE_TIME.HEM` artifact pinned in
the [corpus](corpus.json). The generated PE32 input has `TimeDateStamp =
0x5F5E1000`, or 2020-09-13 12:26:40 UTC. No HIEW binary or original screen
capture is stored here.

The [licensed HIEW 8.63 replay](windows-hiew-comparison.json) and the
[native Windows helper replay](windows-helper-reference.json) both show the
three-dialog **FileTime as LinkTime** workflow on this input. HIEW and the
helper leave its bytes unchanged. The portable macOS arm64 run now shows the
same dialog titles, lines, answers, and results as the native helper, including
the 20 CP437 box-drawing characters in the menu separator. The portable child
decodes OEM menu text as CP437; interpreting those bytes as UTF-8 previously
displayed replacement characters.

The portable run leaves all input bytes unchanged and sets the granted file's
modification time to exactly `1600000000000000000` nanoseconds since the Unix
epoch. This is independently derived from the generated PE timestamp. The
HIEW comparison does not record file metadata, so this is not yet a paired
HIEW modification-time result. The first-menu Escape and a read-only run leave
both the seeded modification time and all bytes untouched. A fresh child then
completes the successful invocation. Both negative paths contribute to the
[reviewed reached-operation trace](portable-qualified-traces.json).

The run uses the hiewbie-owned retrowin32 fork at
`2c44a67218f58f7151f0b9501598d3806338f014`, merged through
[retrowin32 PR #16](https://github.com/stokaro/retrowin32/pull/16).
Its reusable read-only input wrapper copies an unaligned guest `FILETIME`
before the `SetFileTime` call. The previous borrowed-reference wrapper aborted
the child on that input. All fifteen previously qualified profiles replayed at
the new pin with no reached-operation drift. All sixteen profiles also passed
with x86_64 macOS editor and child-host binaries running under Rosetta 2 on
Apple silicon. This record qualifies one PE_TIME scenario on macOS arm64 and
under Rosetta 2; Intel Mac hardware, GNU/Linux, FreeBSD, and a paired HIEW
modification-time observation remain outstanding.
The portable dialog currently uses CP437 for OEM text; other Windows OEM code
pages and non-ASCII ANSI strings are outside this qualification.
