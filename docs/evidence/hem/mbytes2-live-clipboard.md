# MBYTES2 live clipboard comparison

The public `MBYTES2.HEM` in the [dosprog corpus](corpus.json) is identified by
its module digest in the [sanitized oracle](mbytes2-live-hiew-863.json). The
same exact artifact ran in licensed HIEW 8.63 on Windows 10 and in the
portable HEM backend on macOS arm64 and x86-64 under Rosetta 2. All runs
opened a generated `00..FF` file, marked offsets `0x00..0x3F`, selected Byte
and then C output, and left
the input unchanged.

The [earlier comparison](windows-hiew-comparison.json) read the Windows
clipboard after HIEW had exited. It did not recover MBYTES2 text and described
the result as a private-format limitation. A new probe read the clipboard
**while HIEW was still running**. It obtained 490 characters of C source text,
including `#define MB_BUF_SIZE 0x40`, the `marked_bytes` array, and CRLF line
endings. The portable backend returned the exact same UTF-8 bytes: both
strings have SHA-256
`b425bd78735d84f81002680df4c0fd4ae17ffe722eb3118d40f191bc9d020fd3`.
The full text and generated input digest are in the oracle. The managed
clipboard API listed text, Unicode text, locale, and OEM text formats; this
observation does not identify the underlying native format registrations.

`scripts/hem_hiew_reference.py kit` now marks the MBYTES2 scenario for a live
clipboard read. Its generated `drive.ps1` passes `-CaptureClipboard` to
`scripts/hiew_reference_probe.ps1`, which writes a private
`*.frames.json.clipboard-live.json` before it closes HIEW. The comparison
was repeated with these tracked scripts on Windows and returned the same
490-character text. The record retains only the sanitized result. The licensed
executable, module bytes, INI, raw console frames, and clipboard transport logs
are not committed.

This establishes the Byte-to-C operation for the generated 64-byte block.
Word, Dword, Asm, Raw, and other inputs need separate comparisons. The
[qualification replay](../../../scripts/replay_hem_qualification.py) now
checks the exact text rather than only checking that some clipboard text
exists. Existing corpus checks still verify the 64 copied byte values.
