# Crossterm source

Source is the published Crossterm 0.29.0 archive at
[revision 36d95b26](https://github.com/crossterm-rs/crossterm/tree/36d95b26a26e64b0f8c12edfe11f410a6d56a812).
The registry archive SHA-256 is
`d8b9f2e4c67f833b660cdb0a3523065869fb35570177239812ed4c905aeff87b`.
The source retains the published [MIT license](LICENSE). Native packages carry
that license and this statement under `notices/crossterm-0.29.0/`, and
`THIRD_PARTY_NOTICES.md` repeats the license text.

The vendored package keeps the library sources, readme, and runtime manifest.
Upstream examples and development-only dependencies are omitted. Text line
endings use LF, and trailing whitespace in the readme was removed.

The local extension in `src/event/key_wire.rs` attaches bounded shortcut bytes
to the decoded event from the existing Unix reader. Both upstream readers call
the same hook. The normal event API continues to return the same events. Only
the synchronous key report enables capture. The capture and displayed report
share a filter that omits ordinary typing and non-ASCII characters, including
characters reported with Option or Alt. Paste data stays outside key capture.
The native editor and the Ratatui backend share this single package through the
workspace patch.

During synchronous reporting the Unix parser queues a payload-free marker
for a rejected CSI or SS3 key sequence. Only the diagnostic poll and read
filter accepts that marker. Windows uses the same recognition rule after VT
framing. The local reader returns no key and no wire bytes for this case.

The Unix descriptor helper also removes redundant parentheses from an
otherwise identical closure to keep path-dependency builds warning-free.

The default Unix Mio reader propagates terminal read errors and EOF. It
continues to retry `Interrupted` and return to the poll loop on `WouldBlock`.

Unix keyboard capability detection uses one two-second budget for the
Kitty flags and terminal attributes replies. A flags-only reply enables
the protocol even when the attributes reply is missing.

The Unix session probe shares that deadline for keyboard detection,
DECRQSS cursor style, and DEC private-mode reports for cursor visibility,
alternate buffers, mouse tracking and encoding, focus, bracketed paste, and
synchronized output (mode 2026). The frontend sends the synchronized update
sequences only to a terminal that reports this mode.
The existing reader keeps these replies out of the application key stream.
Its bounded, ambiguous DCS prefix handling retains ordinary Alt+P and
following input. The terminal queries follow the
[xterm control sequence reference](https://invisible-island.net/xterm/ctlseqs/ctlseqs.html).
Terminal.app prints the final characters of the queries that it does not know. The
exchange saves the cursor position first. If no private mode is reported, it goes
back there and erases the rest of the line.

At the end of a session the frontend sends one more terminal attributes query and
discards the input before its answer, for at most 500 milliseconds. The release of the
last key or mouse button can arrive after the application turned these reports off, for
example over SSH. Without raw mode the shell would print it.

The Mio and device-file readers share the Unix key parser. The parser
uses a 35-millisecond window to distinguish bare Escape from a split
legacy Alt chord or VT prefix and preserves adjacent Escape events. An active
cursor-position query keeps the overlapping row-one reply available to the
cursor API. Outside that query, the Unix decoder recognizes xterm's modified
F3 sequence, including Ctrl+F3. Explicit enhanced key-event types remain
unambiguous during cursor queries.

The numbered function keys follow the VT220 codes: 28 and 29 are F15 and F16, and 31
to 34 are F17 to F20. Version 0.29.0 reads them as F13 to F17, so that F15 looks like
F13. A numbered key can also have alternate key codes, which iTerm2 sends when the
application asks for them, as in `CSI 18:0;2~` for Shift+F7. The parser reads the first
code and ignores the others.

On Windows, the frontend can pass a buffered Windows VT packet to the same
parser for keyboard and mouse escape decoding. The frontend owns bracketed
paste framing and limits. The Windows VT entry point recognizes the modified
F3 sequence, while the Win32 reader handles the remaining native records. Another
entry point decodes a key record that a console sent as a win32-input-mode sequence.
Native mouse acquisition preserves the VT input bit.

The Windows adapter uses the same shortcut eligibility filter for the opt-in
key report. It reconstructs the bytes from console UTF-16 packets.
