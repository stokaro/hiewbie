# Revision-bound annotations

Names, comments, color marks, and optional bookmark snapshots belong to the
inspected revision. They live in a UTF-8 JSON sidecar beside the native file
with the suffix `.hiewbie-meta.json`. Annotations are available when the
binary is open read-only. The commands never write its bytes or modification
time. The directory must allow sidecar publication.

## Commands

| Key in view mode | Action |
| --- | --- |
| F12 in Hex or Decode | Open Names to browse names, comments, and color ranges. |
| Shift+F12 in Hex or Decode | Add or edit a name at the current byte. Alt+F12 shows `AddNam` unavailable, as in HIEW 8.63. |
| `;` in Hex or Decode | Add or edit a comment at the current byte. |
| Alt+M in Hex | Open the color palette for the completed block or current byte. |
| Alt+N in Hex | Follow the next resolved color range in file order, wrapping at EOF. |
| Ctrl+F10 | Save staged annotations, opted-in bookmark slots, and session positions. It first asks for a state file name and proposes the configured one ([settings](settings.md)). |

Names is HIEW's list: the top frame shows `+;` with every entry, `-;` with
names only and `;;` with comments only, and each row shows the address and
the text, with a semicolon before a comment. Names opens on the entry at the
cursor. Enter follows the selected entry, closes Names and records the origin
for Backspace. Typed letters select the first entry whose text starts with
them, or else the first name with such an export or symbol name at its address.
They are shown under the list. Delete removes the entry. A color mark shows a
two-cell swatch in its palette attribute before its color and length.

| Key in Names | Action |
| --- | --- |
| F2 Coment | Show every entry, names only, or comments only. |
| F3 Local, F4 Global, F5 Names | Sort by local address, by file offset or by text. F3 applies when the list shows local addresses, F4 when it shows file offsets. Text sorts without regard to letter case. |
| F6 Shift | Move names and comments from the selected position by a signed distance, counted in the addresses of the list. Use hexadecimal or append `t` for decimal. Local addresses can enter zero-fill. An overflow, underflow, invalid file offset, gap or ambiguous address cancels the entire shift ([H22-14](ux-deviations.md#h22-14)). |
| F8 Clear | Remove every name and comment. With unsaved changes Names asks whether to store them first; Y opens the F11 prompt, where Enter stores and Escape does not. Every answer clears the list. Color marks stay. |
| F9 Filter | Show the entries whose whole text matches a pattern with `*` and `?`. A name also matches by an export or symbol name at its address. The bottom frame shows the pattern. |
| F10 Load, F11 Store | Replace the names and comments with a [HIEW binary Names file](#hiew-863-binary-names), or write one. F11 needs 100 columns to appear on the bar. |
| F12 Import, Shift+F12 Export | Add the records of a [NAMET file](#hiew-names-text-transfer) at a distance, or write one. A linker map path opens hiewbie's map review. |
| Ctrl+F2 Colors | Show every entry, names and comments only, or color marks only ([H22-15](ux-deviations.md#h22-15)). The top frame adds ` Names ` or ` Colors ` after the marker. |
| Ctrl+F3 Bkmark | Save the screen bookmarks with the names, or stop saving them. |
| Ctrl+F4 Recon | Keep the entries of a sidecar that describes another revision. |
| Ctrl+F5 Attach | Move the selected entry to the editor cursor or completed block. |
| Ctrl+F6 Info | Show the text, the source, the address and the file offset of the selected entry, and for a name also the names that the file has there. |

To change a file-backed name or comment, follow it with Enter and press Shift+F12 or `;`.
Ctrl+F10 saves the sidecar. An unsaved metadata change prompts for Save,
Discard, or Stay before leaving the visit. The annotation editor is available
from view mode. Enter commits the field to memory, and Escape cancels it.
Clearing an existing native name or comment and pressing Enter removes
that entry alone. An empty new field cannot delete a saved entry.
Press F1 in Names or the linker map review to open
its Help. Arrow keys select an action and Space runs it. Enter or Escape
returns to the same selection or review. In a name, comment, or
path field, use terminal paste or the Windows clipboard shortcuts.
Pasting never submits a field or applies a transfer.

A new name or comment uses a file offset, and an existing one keeps its
address domain. The entry form has HIEW's title: the address of the cursor, as
the title of the view shows it. A name is an alias: when the file has exports,
imports or symbols at the address, the form lists them above the field. After the
alias is removed, Decode shows the export name of a PE, NE, LE or LX file again.
Mapped entries require an unambiguous backed byte. Colors are physical
ranges. A successful color choice releases the completed block so that
the range is visible immediately. Canceling a choice preserves
the selection. Select the same range and choose another color to change it.

The Alt+M palette is HIEW's: sixteen rows of characters and the chosen
console attribute, `Color: 70` at first, in the bottom frame. Up and Down
change the background digit, Left and Right the foreground digit. Enter or
Page Up applies it and Escape cancels. The next palette starts at the last
applied attribute. All 256 attributes apply, as in HIEW. Four of them keep
the color names that every sidecar version stores: 1E yellow, 30 cyan,
1A green and 1D magenta. Any other attribute is saved as the attribute itself,
which needs [sidecar version 4](#sidecar-contract).

In Hex, the name and comment of the byte under the cursor appear over the
byte rows, black on gray, from the column after the address: the name four
rows below the cursor and the comment below it, or four rows above the
cursor near the bottom. They stay there in edit. When the byte has no name of
its own, Hex shows the name of the PE export at the byte. Decode shows
[names and comments on the rows](commands.md#show-names-and-comments-in-decode),
and Text shows them on the status line. The label of a temporary extension
mark and, in Decode, the name from an extension stay on the status line.
In native Hex, Text and Decode, saved cyan marks use black text on cyan.
Yellow, green and magenta keep their existing foregrounds. Any other
attribute sets both the foreground and the background, as the palette shows
it. Temporary extension marks keep their underline. Browser views distinguish
the four named colors from ordinary bytes and draw an attribute in the same
16-color palette. The
latest added overlapping range takes precedence. Navigation excludes stale
entries. Names shows each entry at the address of its byte, as the title
does: a dot marks a local address. Stale entries are gray, including mapped
entries outside their recorded slice while another member is active.

Names marks a name or comment in BSS or a zero-filled section tail with
`[virtual]`. The row still participates in local sorting, filtering, and
F6 Shift. Enter reports `Virtual-only name has no file offset` and leaves
the cursor where it was. With symbolic operands enabled, Decode marks a
reference to such a name with the same label. The label adds no jump key.
Shift it back to a backed address or use Ctrl+F5 to attach it to the cursor.

An [extension](commands.md#analysis-extensions) can add names and comments when you press
F4 in its results. The list shows its ID before the text. The sidecar stores that ID in
the optional `owner` field of the entry, which only a name or a comment may have. Editing
or reattaching the entry clears the field. Exports to other formats contain the
text without the ID. An extension can also [read the names and
comments](commands.md#names-for-a-module), but it cannot change them.

Info names the source of an entry: `User`, `Extension` with its ID, `HEM module` with
its short name, `Names file` or `Map file`. An imported name keeps its source through
F6 Shift and in the sidecar. It becomes the user's when the user edits or reattaches it.
An import does not change the source of an entry that was already there with the same
text. The names of the file in the same window have the labels `Export`, `Symbol` and
`Import`.

The default keeps all eight slots per view in memory. Tab and History restore
those slots for an unchanged visit. Opening an argument starts with empty
transient slots. Ctrl+F3 in Names opts the current file into snapshots. Save
explicitly with Ctrl+F10. A matching reopen restores the
numbered slots, active slot, cursor, viewport, and saved Decode bitness.
A bookmark saved for a selected container member also selects that member
on recall. The snapshot can retain historical and native Text encoding settings. The
ordinary History state file remains independently configurable.

## Sidecar contract

- The envelope identifies `hiewbie-annotations`, a version, a source revision,
  and metadata. The revision is the native volume/device and file ID, byte
  length, and full SHA-256. It excludes path and timestamps. A restart can
  give a volume another device number, so a file on its sidecar's volume is
  compared by file ID on that volume. A file on another volume, such as one
  opened through a link, must match the recorded volume and file ID exactly
  ([ADR 0016](adr/0016-annotation-sidecar-identity.md)). The next save records
  the current number. Rename the sidecar alongside its binary to carry
  annotations across a rename that preserves file identity. A copied,
  replaced, or byte-modified file requires explicit reconciliation. Digest
  verification reads the checked source in bounded chunks and can be canceled
  with Escape.
- Version 1 accepts annotations only. Version 2 adds optional bookmark
  snapshots and a Text profile. A successful save upgrades version 1
  to version 2. A profile stores the historical built-in mode index, code page,
  and odd alignment. Native selections additionally store the optional
  `native_encoding` canonical ID, such as `windows-1251` or `utf-32le`.
  Known aliases are accepted on input; unknown native IDs are rejected.
  Old profiles without this field retain their previous interpretation.
  Registry positions and loaded XLT-table positions are never persisted as
  native encoding identity. Annotations always use UTF-8. Unknown versions, invalid JSON,
  conflicting paths, and sidecars over 8 MiB are reported while raw file
  access remains available. Invalid sidecar content is retained.
- Version 3 is version 2 without the native file ID, for browser exports.
- Version 4 adds console attributes to color marks. In every version the
  value of a color entry is `{"kind": "color", "value": "cyan"}` with one of
  the names `yellow`, `cyan`, `green` and `magenta`. From version 4 the value
  may instead be an integer from 0 to 255, the attribute that Alt+M chose
  (background in the high four bits, foreground in the low four), for example
  `{"kind": "color", "value": 79}` for 4F. Version 4 keeps the native file ID
  when the source has one and omits it in browser exports. An attribute that
  a name draws (1E, 30, 1A or 1D) is read and written as that name.
- Version 5 allows a virtual name or comment to store `"offset": null`
  and length 1. Its virtual address and selected member identify a point
  inside one zero-fill range. A missing offset field, a null file or slice
  offset, or a color mark without file bytes is invalid. If the mapping
  changes, the point stays inactive until its address is valid again or
  the user reattaches it.
- Version 6 adds the optional `names_file`, the binary `.names` file that
  F10 Load or F11 Store used last. `{"relative": "names/app.names"}` is a
  file in the folder of the document or below, with `/` between the parts,
  so the folder can move with its files. `{"absolute": "/srv/app.names"}` is
  any other file. `<file>.names` is not stored, because both keys propose it
  anyway. The path must end in `.names`, have no control characters and no
  more than 4096 bytes, and a relative path has no `.` or `..` part. A
  sidecar with another path is invalid. A path that is not UTF-8 or has
  another extension is not stored.
- Version 7 adds the optional `imported` to a name or a comment: `"map"` when it came
  from a linker map or a DeDe map, `"names"` when it came from a `.names` or NAMET
  file. An entry with an `owner` and a color mark have none.
- The stored path only fills the field of F10 and F11 on the next visit.
  Nothing is read from the file until Enter, and the names come from the
  sidecar. F10 reports a missing or renamed file. A path of another system,
  such as a drive letter on Unix, is kept but not proposed. A new path alone
  does not ask to be saved on exit; Ctrl+F10 saves it.
- A save writes the oldest version that holds the data. An imported name requires
  version 7. Otherwise a `names_file` requires version 6. Otherwise a virtual-only
  point requires version 5. Otherwise an attribute without a color name
  requires version 4. With neither, a native save uses version 2 and a
  browser export uses version 3. Older builds refuse an unknown version
  and leave the file untouched.
- The reader checks `format` and `version` before the other fields. A version
  newer than 7 is refused with `annotation sidecar version N is newer than
  this hiewbie reads (up to 7)`, even when it carries fields this version does
  not know. An attribute in a version 1, 2 or 3 file is refused as invalid.
- Annotations have positive numeric IDs, a typed anchor with an optional
  physical offset and a length, and text or a color. Virtual and slice addresses retain
  their distinct coordinate and selected member. The editor limits the
  sidecar to 16,384 annotations, 1,024 of them color marks, and 160 UTF-8 bytes
  per name or comment.
- A revision mismatch quarantines entries and withholds saved bookmarks
  and the Names file path.
  Ctrl+F4 and Y authorize saving the reviewed data for the current revision.
  Entries stay stale until individually reattached with Ctrl+F5 or removed.
  Choosing Ctrl+F4 never changes the binary or guesses a replacement address.
- F9 on a staged byte transaction adopts the new verified binary first.
  Physical anchors follow the retained source-byte provenance. Deleted,
  split, and partially removed ranges become stale. Mapped points retain their
  original domain and resolve only when that coordinate still identifies the
  surviving byte. Undo and discard precede rebasing and preserve the original
  coordinates. Opted-in bookmark slots follow surviving cursor positions,
  retain their numbering, and clear positions whose source byte was deleted.
  Save the rebased metadata separately. If the editor exits before that
  publication, the previous sidecar is reported stale on reopen.
- Cooperating editors hold an exclusive advisory lock on a sibling
  `.hiewbie-meta.json.lock` file and compare the sidecar digest read during
  open or the last save. A competing update is reported and stays on disk.
  The editor syncs a sibling temporary file and publishes it using native
  atomic replacement or no-clobber creation. Unix additionally syncs the
  containing directory and reports post-publication sync errors. The lock
  file is kept to preserve lock identity. These guarantees assume an
  ordinary local filesystem and cooperating writers.

## Browser sidecar transfer

Open **Navigate → Names and annotations** or **F12 Names** in Hex or Decode.
The dialog lists names, comments, and color ranges with their checked address
domain. It can edit text, move to a resolved entry, reattach an entry to the
cursor or completed block, and delete an entry. Use the existing Bookmarks
dialog to manage the eight slots for the current view. **Include view
bookmarks in sidecar** opts those snapshots into export.

**Import and replace** selects a local sidecar. **Export sidecar** prepares a
separate `.hiewbie-meta.json` download. An operation verifies the source length
and hashes the entire selected File in bounded reads. Escape cancels the
verification. A malformed sidecar, read failure, or mismatched digest leaves
the session's annotations and binary unchanged. Transfer is available in view
mode. Discard or download and close the byte transaction before transferring
annotations. Imported metadata applies to the selected source File. Downloads
of pending binary edits keep their separate filename and edit history.

The browser imports versions 1 to 6. It uses exact length and SHA-256 for
a file the user explicitly selects. The File interface supplies neither an
inode nor a native volume ID. Browser exports use versions 3 through 6
and omit the native ID. A virtual-only row is labeled as such and its
Follow button is disabled. **Mark color**
offers the four names and all 256 console attributes. Native hiewbie accepts a version 3 sidecar with an exact content
match when placed next to the file. The next native sidecar save binds the
metadata to the native identity and emits version 2. Versions 1 and 2 retain
both the native file ID and digest checks in the native editor. A native Text
profile and a Names file path carried by an imported sidecar survive browser
re-export. The browser
uses its own display settings.

The native terminal owns sidecar publication and the bookmark opt-in UI.

## HIEW Names text transfer

Inside Names, F10, F11, F12 and Shift+F12 open HIEW's path prompt. It holds
the full document path with `.names` for F10 and F11 and `.namet` for F12
and Shift+F12, and shows the current directory in its lower border. The
first typed character replaces the path; after F9, which lists the
directory, typing extends it. A relative path starts in the current
directory. F10 and F11 offer the path entered last with either key, F12 and
Shift+F12 their own.

F10 replaces every name and comment with the records of a binary `.names`
file. F11 writes one and replaces an existing file without asking. Both
mark the names as saved, so F8 then clears without a question. A file that
cannot be read or written shows the typed path and the error, as HIEW does.

F12 reads NAMET text and asks for a distance, `+0` at first, that it adds
to every file offset and virtual address. It then lists the lines it
skipped: `Syntax` for a line it cannot read and `Collision` for a record at
the address of a name or comment of the same kind, which keeps the existing
entry. When the lines do not fit, the last row counts the lines below the
shown ones, the bottom frame shows the range, and Up, Down, Page Up, Page
Down, Home and End scroll them ([H22-16](ux-deviations.md#h22-16)). The
other records are added, and a message reports their number.
Shift+F12 writes NAMET text sorted by address and asks before it replaces
an existing file. Ctrl+F10 then writes the revision-bound sidecar.

Opening a file that has no sidecar but a `<file>.names` beside it, the name
that F11 offers, asks whether to import it ([H22-17](ux-deviations.md#h22-17)):
Y imports, N or Escape skips the file until the next visit. An import
replaces the names and comments as F10 does and saves them in the sidecar at
once; the `.names` file is not changed. A device opened from the device list and the browser never ask.
The profile key `autoload_names` can import without asking, as HIEW 8.63
does, or never ask.

### Linker map beside a PE file

HIEW 8.63 reads no map when it opens a file. Hiewix 1.00 announced
automatic loading of a `.map` for PE without further details. Hiewbie asks
`Import names from <file>.map` ([H22-20](ux-deviations.md#h22-20)). The
profile key `autoload_map` controls it: `ask` is the default, `always`
imports without asking, and `never`, the value of the `hiew-8.63` profile,
leaves the map alone.

- The file is `<file>.map`: `app.map` for `app.exe`, as Microsoft LINK and LLD
  name it. Any dialect that F12 reads is accepted by its content.
- Only a file with a PE signature is considered. A sidecar comes first, then
  `<file>.names`. The map follows when no `.names` file exists or when the
  profile sets `autoload_names` to `never`.
- A Microsoft or LLD COFF map states the link time. When it differs from the
  time stamp in the PE header, the map is from another build and is refused.
  The `Repro mode` time of LLD says nothing and is not compared. The other
  dialects state no time; their base and sections must agree with the image.
- At a shared address the first name of the map is used. F12 Import shows
  the others for a choice. The message counts the rows left out.
- The size, line and record limits of F12 apply. A refused or damaged map is
  reported and changes nothing.
- The import changes annotations only and saves the sidecar. Neither the map
  nor the document is written. After a rebuild the sidecar is stale, and the
  map is not read again until the sidecar is reconciled or removed.

A path that ends in `.map` or `.lldmap`, including `.gnu.map`,
`.borland.map` and `.dede.map`, opens hiewbie's map review in place of the
distance: every record at its checked file and address coordinates, F2 to
merge them into the current visit and F3 to replace all names and comments.
Color marks and bookmarks remain available in either case. Escape cancels
the review. The [Windows replay](evidence/hiew-8.63-windows-names-help.json)
checks import through Names Help and clipboard handling in the path field.

| Input or output | Support and action |
| --- | --- |
| HIEW CP437 `.namet` | Import and export in native Names. Raw hexadecimal addresses retain file offsets. A leading dot marks a virtual address. A backtick between two hex parts permits a 64-bit address. An asterisk before text marks a comment. Export uses CRLF. |
| Microsoft COFF `/MAP` for PE | Import and export the public-symbol table. The preferred base and the symbol's section, offset, and flat address must agree with the selected PE. Headers, absolute symbols, and other tables are counted in the review. |
| GNU ld `-Map` for PE | Import and export ASCII symbol rows for `pei-i386` and `pei-x86-64`. The output target and declared image base must match the selected PE. Named output sections and backed flat virtual addresses are checked. |
| LLD `/LLDMAP` for PE | Import and export ASCII symbol rows. Import accepts `.map` or `.lldmap`. The selected PE supplies the preferred base. Output section names, RVAs, and sizes must match the image. |
| HIEW 8.63 binary `.names` | Import and export CP437 names and comments at file offsets or unique virtual addresses, including zero-fill. Review the decoded records before applying them. |
| Other encodings for NAMET | Convert UTF-8, Windows encodings, and other OEM code pages to CP437 before import. Export reports unrepresentable annotations by ID. |
| Borland ILINK32 5.00 for x86 PE32 | Import the ASCII segment table and public-symbol lists. Export a public-symbol report as `.borland.map`. Review alternate names for the same address before applying. |
| DeDe 3.11 IDA MAP for x86 PE32 | Import and export the ASCII dialect documented by the archived exporter. The first PE code section and entry point must agree with the image. Use `.dede.map` for export. |

NAMET text uses CP437, including its ASCII subset. NAMET has no encoding
label. Convert text in another encoding before import and review the decoded
names and comments before applying them. A UTF-8 byte order mark is rejected
with a conversion diagnostic.

Import has an 8 MiB file limit, 16,384 records of up to 1,024 source bytes each,
and the sidecar's 160 UTF-8 byte limit per decoded name or comment. A row of
a COFF, GNU ld or LLD map can have 8,192 bytes, because decorated C++ names
are long.
Duplicate identical rows collapse. In NAMET input F12 reports other rows for
the same address and kind as collisions. In a linker map they become aliases:
`/OPT:ICF` and ordinary aliases put several symbols at one address. The review
lists them after the records, and Space selects one name for the address. A
name longer than 160 bytes is listed with that reason and left out. Merge replaces text at the same live anchor and kind. Replace
clears names and comments, including stale text. Reconcile a stale sidecar
before either action. Unsupported and stale entries are reported before
export writes any bytes. Neither key writes to the open document.

Mapped addresses use the selected image and its declared base. NAMET and
binary Names preserve a unique virtual point in BSS or a zero-filled tail.
Overflow, underflow, gaps and ambiguous mappings reject the entire operation.
A COFF, GNU ld or LLD symbol in the zero-filled part of the section that the
map names becomes a virtual point too. Other linker map records require a
unique file byte, and one that disagrees with the image rejects the map. A slice annotation exports through
its unique virtual address when that mapping exists. Flat virtual addresses
are used as written. Translate them before importing a map generated for a
different image base. LLD RVAs are interpreted at the selected PE base.

GNU ld and LLD link maps carry different address domains. GNU ld emits flat
virtual addresses. Its script assignments and input-section summaries are
counted as omitted rows. LLD `/LLDMAP` emits RVAs underneath output and input
sections. The importer checks those ranges before mapping any symbols.
The review counts linker metadata rows separately from names.

Borland ILINK32 lists flat virtual starts for its logical segments. Each
public-symbol address contains a logical segment number and an offset within
that segment. The two public lists must agree, and the logical ranges must
fit code or data in the selected x86 PE32 image. Detailed module rows can
retain object offsets and lengths outside the linked summary ranges. The
logical segment summary and public tables supply the imported coordinates.
Publics in BSS and TLS appear in the review with their reason for exclusion.
If multiple names share an address, scroll an alias to the first row and
press Space to select it.
Selecting another alias at the same address replaces the choice. Merge and
Replace use the selected names and the unambiguous records. An alias-only
import requires at least one choice before it can apply.

The output filename selects the format. Use `.namet` for NAMET, `.map` for
COFF, `.gnu.map` for GNU ld style, or `.lldmap` for LLD style. Exported linker
maps report selected-image addresses, sections, and annotation names. The LLD
report groups names under a synthetic input section labeled `hiewbie`.
GNU output uses flat addresses and ASCII names without spaces. LLD output uses
lowercase hexadecimal RVAs and sizes, matching `lld-link`. It allows spaces
inside an ASCII name. Use NAMET for comments and CP437 text. Formats report
unsupported names before creating the destination.

Use `.borland.map` for an ASCII ILINK32-style report containing initialized
sections and public names in both sort orders. Names may contain spaces.
The report includes neither comments nor linker module layout. Use NAMET to
export comments.

DeDe IDA MAP uses one CODE segment. Its start and entry-point footer are flat
virtual addresses, and symbol offsets are relative to the CODE start. The
archived 3.11 exporter marks handler names with `<-` and references with `*`
or `->`. The Names review presents handler names and reference comments as
separate kinds. At one address, choose a name and a reference independently
when more than one candidate shares the same kind. Reference comments keep
their prefixes and any `<+>` suffix. The `.dede.map` export writes names and
marked reference comments backed by the first code section. Use NAMET for
ordinary comments. Non-ASCII names require an explicitly qualified Windows
code page before they can be transferred through this dialect.

A plain `.map` export writes a COFF public-symbol table with CRLF line endings and the
image's preferred base. A file-offset name becomes a VA name for the same
byte when both coordinates resolve uniquely inside a backed PE section. The
export rejects comments, names with spaces, non-ASCII text, and addresses
outside backed sections before it creates a file. Use NAMET to preserve CP437
comments, names with spaces, and raw file offsets. The `.map` rows identify
hiewbie annotations as their source. Linker metadata such as object filenames
and group layout is outside this export.

The Windows HIEW 8.63 reference exported a generated file-offset name and
comment as separate records. It imported an independently generated text
fixture with two raw annotations at file offset `0x204` and two mapped
annotations at VA `0x1_4000_1000` after confirming zero shift. Hiewbie tests
resolve the mapped rows to `0x200` and verify byte-for-byte export against the
generated text fixture. A Windows reference replay also displayed the CP437
bytes for `é` and `Θ` in names and comments and re-exported each byte
unchanged to a fresh file. UTF-8 bytes rendered as separate CP437 characters.
HIEW reported a syntax error for the first row with a UTF-8 byte order mark.
Hiewbie rejects the whole import on that error. The portable and PTY
regressions check the decoded text and exact exported bytes. A separate Linux
PTY replay imported a generated LLD 22.1.8 COFF `/MAP`, resolved two public
symbols to their independently inspected section offsets, and exported exact NAMET.
The portable COFF export regression verifies exact public-table bytes, raw
and mapped names over the same file byte, and rejection of conflicting
symbol coordinates and unrepresentable annotations. A macOS PTY replay on
generated PE32 and PE32+ images imported real LLD 22.1.8 public symbols,
exported the tables, and reopened both at the same virtual and file offsets.
`llvm-readobj` independently verified the section offsets in both images.

The GNU and LLD map readers and writers were verified with PE32 and PE32+
artifacts built by GNU ld 2.42 and LLD 22.1.8. The tests verify linker name and
address records against the PE section mappings and reopen each format emitted
by hiewbie. HIEW 8.63 with NamesPeMap 1.30 also imported
the hiewbie and LLD COFF `/MAP` fixtures on both widths. NamesPeMap removed the
leading underscores from the two observed PE32 symbols. Registered HIEW 8.63
with LoadMapEx 1.00 imported both GNU PE32 names and their exact VAs. The module
does not register for PE32+.

GCC Map Analyzer read GNU exports for both PE widths and recovered two names
and flat addresses per image. The LLD COFF exports were compared with
independent `lld-link` output for the same PE32 and PE32+ images, and
`llvm-readobj` confirmed their section RVAs and backing offsets. The Chromium
Supersize ELF reader recognized the lowercase section rows in both LLD reports.
Its symbol reader expects nonzero symbol sizes and omits the zero-sized names
emitted by `lld-link` and hiewbie. Linker Map Viewer recovered the four
zero-sized symbol rows from the original reports and both hiewbie exports.
[Independent LLD COFF replay](https://github.com/stokaro/hiewbie/issues/337)

Borland C++ 5.5.1 and ILINK32 5.00 generated independent short and detailed
maps from an original C program. In both maps the logical BSS starts inside
PE `.data` and TLS begins at zero. The public lists contain alternate names
for some backed addresses. The Core regression covers the address rules,
explicit alias choices, section-bound export, and contradictory rows. An
independent reader recovered the selected names and VAs from both original
linker reports and both hiewbie exports. Windows Map2Dbg retained names with
spaces and exact coordinates in its binary debug output. LoadMapEx blocked after
confirming the basic ILINK32 report. On the detailed report it kept one alias,
dropped the other, replaced the authored entry name, and reported a recoverable
module exception.
[ILINK command-line options](https://docwiki.embarcadero.com/RADStudio/Sydney/en/Using_ILINK32_and_ILINK64_on_the_Command_Line) · [Independent Borland replays](https://github.com/stokaro/hiewbie/issues/338)

The DeDe tests use original labels and generated PE32 inputs following the
archived 3.11 exporter. They cover the exact CODE and entry-point fields,
duplicate references, explicit choices, and byte-exact re-export.

DeDe 3.50.02 Build 1619 first exported a 195-byte ASCII report from a Delphi 5
PE32 fixture on an interactive Windows Server 2022 desktop. Its CODE start,
virtual size, and entry VA matched the independently inspected PE header and
the archived 3.11 layout, while its public-symbol table was empty. A later
authorized Windows Server 2025 run exported 145 populated rows from a public
GPL-2.0 PE32 fixture: 14 handlers, 73 method references, and 58 controls at 144
addresses. Native Names recovered every backed VA, kept a same-address handler
and control as distinct kinds, and re-exported exact NAMET and byte-identical
DeDe MAP data without changing either input. Both original reports use
printable ASCII and CRLF with no observed version or code-page difference.
The standalone `ida-pro-loadmap` MAP parser also independently read four rows
from a native hiewbie export on Windows Server 2022.
[DeDe source archive](https://storage.googleapis.com/google-code-archive-source/v2/code.google.com/dedex/source-archive.zip?generation=1458693790160000) · [Populated original export](evidence/dede-335/README.md#original-dede-35002-populated-export) · [Original exporter run](https://github.com/stokaro/hiewbie/actions/runs/47831840348) · [Independent Windows reader](https://github.com/stokaro/hiewbie/actions/runs/47815848695/job/146617690529)

Microsoft LINK 14.44.35230 emitted independent COFF maps for PE32 and PE32+.
Native Names imported both, and the NAMET exports retained the expected entry
and data symbol addresses. On Windows Server 2022, registered HIEW 8.63 with
LoadMapEx 1.00 imported the authored Microsoft and LLD COFF PE32 names at their
exact VAs. Both routes reported a recoverable `C0000005` after applying the
names. An LLD `/LLDMAP` false positive reported parse success but exported a
zero-byte NAMET. A populated DeDe-style report retained three of four rows,
dropped a same-address reference, and changed some handler/reference kinds.
For the original populated DeDe 3.50.02 report, LoadMapEx retained all 14
handlers but only 38 of 73 method references and 15 of 58 controls. It dropped
the control that shared `0x0046F9F4` with a handler and reported a recoverable
`C0000005`.
These LoadMapEx limitations are not hiewbie compatibility targets.
[Microsoft LINK fixture generation](https://github.com/stokaro/hiewbie/actions/runs/47812710208) · [LoadMapEx registration](https://github.com/stokaro/hiewbie/actions/runs/47814485171) · [LoadMapEx observation matrix](evidence/loadmapex-336/hiew-8.63-observations.json)

[GNU ld map output](https://sourceware.org/binutils/docs/ld/Options.html) · [LLD 22.1.8 hierarchy and RVA fields](https://github.com/llvm/llvm-project/blob/llvmorg-22.1.8/lld/COFF/LLDMapFile.cpp)

[GCC Map Analyzer revision](https://github.com/gabor-budai/GCCMapAnalyzer/tree/8a9031b4dff13edcdf77b6c244f5bab3c6c0b1c2) · [Chromium Supersize parser revision](https://chromium.googlesource.com/chromium/src/+/9b98a25a5d7df1f1b2b1f40bf20294ede0f18dbd/tools/binary_size/libsupersize/linker_map_parser.py)

[HIEW Names commands](https://taviso.github.io/hiewdocs/index.htm),
[Microsoft COFF /MAP fields](https://learn.microsoft.com/en-us/cpp/build/reference/map-generate-mapfile),
[HIEW map extensions](https://www.hiew.ru/hem.html).

### HIEW 8.63 binary Names

The native Names dialog reads and writes the binary format observed in
HIEW 8.63. Binary records carry a checked little-endian 64-bit address and a
name/comment flag. The address and flag are followed by NUL-terminated CP437
text. The format preserves comments and the distinction between file offsets
and virtual addresses. Color marks and bookmarks remain in the native or
browser sidecar.

The binary adapter validates the Names header, the version-1 BriefLZ envelope,
exact packed and decoded lengths, and HIEW's decoded-data checksum before
offering a preview. The shared 16,384-record and 160-byte UTF-8 annotation
limits apply after decoding. The decoder also caps output at the maximum
record count and wire record width. Unknown record flags, truncated records,
and conflicting names at the same address fail the whole import. Export uses
valid BriefLZ literal tokens and the native no-clobber publication path.

The format was established using generated file-offset and PE32+ cases saved
and reopened in registered Windows HIEW 8.63. A pinned
[BriefLZ v1.3.0 decoder](https://github.com/jibsen/brieflz/tree/0ab07a51d838364064ff256b90b3cb7f48e5f15a)
decoded the observed payloads independently. The repository retains the 19
distinct binary exports from 22 HIEW runs and the exact NAMET exports from
three of those runs. Tests open those files directly, including the four
checksum tail lengths. Changing the stored checksum blocked HIEW from
reopening the names. The decoder also accepts the independently reproduced
BriefLZ terminal tag at a full tag-word boundary. HIEW's `Wire007` output
ended after the last data token in the observed run.

A separate literal-only writer produced a mixed PE32+ Names file that Windows
HIEW reopened and exported as exact NAMET, including CP437 text and a
comment. The native PTY test requires the same source and binary export
bytes. Other binary Names versions remain unverified. [Reference fixtures
and reproduction](../tests/fixtures/hiew_names/README.md) · [Format evidence
and remaining work](https://github.com/stokaro/hiewbie/issues/305)

Run the portable transfer tests and the native dialog replay with:

```sh
cargo test --locked -p hiewbie-core annotations::name_transfer
cargo build --locked -p hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-name-transfer
```

## Verification

The sidecar implementation starts in [48afb0fa](https://github.com/stokaro/hiewbie/commit/48afb0fa).
[PR #286](https://github.com/stokaro/hiewbie/pull/286) records the qualification
of the integrated revision.

| Evidence | Coverage |
| --- | --- |
| `annotation_rebase_uses_surviving_provenance_after_save_only` | Generated byte edits, discard, saved physical anchors, split ranges, and bookmark rebasing. |
| `annotation_domains_distinguish_the_same_virtual_address_in_two_members` | Generated two-member Mach-O, raw/virtual/slice addresses, and member restoration. |
| `bookmark_snapshot_round_trips_slots_and_viewport_for_each_view` | Three sets of eight numbered slots, holes, cursor and viewport restore. |
| Core `annotations::sidecar::tests` | Versions 1 to 3 with each named color read unchanged and write back as version 2 or 3; version 4 attribute round trips with and without the file ID; named attributes back to the old version; attributes refused in old versions; a newer version refused by its number. Version 6 with Unicode, relative and absolute Names file paths, and refused paths. File IDs on the sidecar's volume, on another volume and with another index. |
| Native `file::annotations::tests` | V1 migration, rename, replacement, truncation, source checks, conflicts, malformed and oversized data, exact bytes and timestamp. V3 content matching and rebinding to native identity. V4 save and load of an attribute, and the return to V2. V1, V2 and V4 sidecars with a rewritten volume number load current and save the actual number; a same-path copy and, on Linux, a file linked from `/dev/shm` stay stale. |
| Browser `session::annotations::tests` | Bounded content hashing, exact metadata and bookmark round trip, cancellation, mismatched source, and rejection during a pending edit. Attribute classes and a V4 export and import. |
| Packaged Chromium `scripts/web_smoke.mjs` | Browser forms, the four named colors and attribute 4F, navigation, download/import, revision mismatch, and exact source preservation. |
| Core `linker_maps_keep_the_other_names_when_a_row_needs_a_choice_or_does_not_fit` and `a_coff_map_tells_whether_it_belongs_to_another_build` | Shared addresses, zero-fill symbols and long names in COFF, GNU ld and LLD maps; maps that disagree with the image; the link time of a COFF map. |
| `names_association` in the Unix PTY suite | A Names file path with Unicode in the sidecar, a moved folder, a missing file, a replaced document, and the linker map beside a PE file: left alone, imported, and refused for another build. |
| `revision_bound_annotations` in the Unix PTY suite | Generated binary, keyboard routes, names, comments, named and attribute color marks, a version 4 save, opt-in bookmark restore, explicit stale reconciliation, F9 rebase, and malformed-metadata raw opening. |

Run the workspace gate with `cargo xtask check`. The PTY scenario verifies
the hiewbie terminal workflow. See the [paired observations and interchange
matrix](evidence/annotation-interchange.md) for the measured 8.63 behavior
and the scope of independent format checks.

```sh
cargo build --locked -p hiewbie
python3 scripts/pty_smoke.py --binary target/debug/hiewbie --only-annotations
```
