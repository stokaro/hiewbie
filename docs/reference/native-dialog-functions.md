# Native dialog function keys

Generated from the binding tables used to render the native terminal footer.
Each row identifies a dialog state, the active modifier layer when applicable,
and the matching scenario in the [HIEW 8.63 reference inventory](hiew-8.63.md#differential-scenario-inventory).
Those scenarios link to runtime observations and acceptance owners. This table
records current hiewbie behavior at 100×30 on generated input.

Unlisted slots have no binding in the captured layer. **Unavailable** records
the reason from the binding. **Unlabeled** identifies a binding with an empty
footer label, and **outside footer** identifies bindings outside that style's
displayed slots. Ctrl+G is shown when the binding explicitly registers the
shared Help alias. In each of those states the generator opens Help with Ctrl+G
and requires every labeled footer function to have a Help row with the same
availability. Rows marked as Help shortcuts list the modified actions
exposed by Help while the footer shows its ordinary layer. In the top-level DOS
header, macOS displays C-n for F11 Prev. Non-function controls and custom
footer text are covered in
the [command guide](../commands.md). The [macro step list](../commands.md#semantic-macros)
shows its ordinary commands in the body. The inventory includes the executable
Help rows of the macro list and the step list with the current availability. For Text, Hex, and Decode outside a dialog,
see the [document function keys](native-document-functions.md). Escape and
Backspace in the same states are in the [ordinary key inventory](native-dialog-ordinary-keys.md).

In the H21 fixtures, NE SelfLd leaves the summary in place when the file
has no recognized self-loader table. In the loader panel only checked
procedure targets act. LE/LX EntDDB leaves the tested summary in place.
The labels remain visible in those measured states.

| Context | Reference | Bindings |
| --- | --- | --- |
| Mode chooser | H01 | `F1` Text<br>`F2` Hex<br>`F3` Decode<br>`F4` Next |
| Goto address | H16 | `F1` / `Ctrl+G` Help |
| Display Base list | H17 | `F1` / `Ctrl+G` Help<br>`F5` This |
| Display Base list with Ctrl held | H17 | `Ctrl+F5` This |
| Display Base value | H17 | `F1` / `Ctrl+G` Help |
| Display Base value with Ctrl held | H17 | `Ctrl+F5` This |
| Offset table | H18 | `F1` / `Ctrl+G` Help |
| Absolute offsets | H18 | `F1` / `Ctrl+G` Help |
| Relative displacements | H18 | `F1` / `Ctrl+G` Help |
| Hex Search before the first hit | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F8` GoStop **Unavailable** (No search of the current bytes was stopped with Esc)<br>`F9` Bytes<br>`F10` Files |
| Search assembler | H19 | `F1` / `Ctrl+G` Help<br>`F2` OpSize<br>`F4` Select<br>`F6` ByCmd |
| Hex Search with hit and marked block | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F8` GoStop **Unavailable** (No search of the current bytes was stopped with Esc)<br>`F9` Bytes<br>`F10` Files |
| Search history | H10 | No shared binding table |
| Replace search part | H08 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm |
| Replace replacement part | H08 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F9` Review |
| Replace assembler | H19 | `F1` / `Ctrl+G` Help<br>`F2` OpSize<br>`F4` Select<br>`F6` ByCmd |
| Replace question | H08 | No shared binding table |
| Text Search | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F3` Case<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F8` GoStop **Unavailable** (No search of the current bytes was stopped with Esc)<br>`F9` Bytes<br>`F10` Files |
| Search Files | H08 | `F1` / `Ctrl+G` Help<br>`F2` Source<br>`F3` Encode<br>`F4` Hidden<br>`F5` Recur<br>`F6` Direct<br>`F7` Case<br>`F9` **Unlabeled** **Unavailable** (Choose Instructions as the query representation first)<br>`F10` **Unlabeled** **Unavailable** (Choose Instructions as the query representation first) |
| Search Files with Shift held | H08 | Empty binding table |
| Replace Files input | H08 | `F1` / `Ctrl+G` Help<br>`F3` Encode |
| Search Files review | H08 | `F1` / `Ctrl+G` Help<br>`F8` Diag |
| Search Files results | H08 | `F1` / `Ctrl+G` Help<br>`F8` Diag<br>`F9` Replac |
| Review replacements | H08 | `F1` / `Ctrl+G` Help<br>`F4` File<br>`F9` Apply |
| Read block | H13 | `F1` / `Ctrl+G` Help<br>`F8` Xor |
| Insert byte count | H10 | Empty binding table |
| Delete marked block confirmation | H12 | Empty binding table |
| Write block | H13 | `F1` / `Ctrl+G` Help<br>`F8` Xor<br>`F9` Files |
| Print block | H13 | `F9` Files |
| Fill block before input | H14 | Empty binding table |
| Fill block with a pattern | H14 | `F1` / `Ctrl+G` Help<br>`F5` Random<br>`F7` Asm |
| Truncate file confirmation | H05 | Empty binding table |
| Integer edit chooser | H10 | `F1` / `Ctrl+G` Help |
| Integer bits | H10 | `F1` / `Ctrl+G` Help<br>`F2` Not<br>`F3` Undo<br>`F9` Update |
| Integer value | H10 | Empty binding table |
| Save Copy As | H05, H10 | `F1` / `Ctrl+G` Help |
| Edit instruction | H20 | `F1` / `Ctrl+G` Help<br>`F4` Select |
| Copy block overwrite confirmation | H13 | `F1` / `Ctrl+G` Help |
| Copy block insertion confirmation | H13 | `F1` / `Ctrl+G` Help |
| Move block overwrite confirmation | H13 | `F1` / `Ctrl+G` Help |
| Move block insertion confirmation | H13 | `F1` / `Ctrl+G` Help |
| PE checksum scan | H21 | Empty binding table |
| PE checksum review | H21 | `F1` / `Ctrl+G` Help |
| Executable logical section decoding | H21 | Empty binding table |
| Executable logical section ready | H21 | `F1` / `Ctrl+G` Help |
| LineFeed chooser | H25 | `F1` CR/LF<br>`F2` CR<br>`F3` LF<br>`F4` NULL<br>`F6` Next |
| Text encoding chooser | H25 | `F1` / `Ctrl+G` Help<br>`F2` Native<br>`F4` CodePg **Unavailable** (Code page is available for Unicode OEM)<br>`F6` Odd **Unavailable** (Alignment is available for UTF-16)<br>`F7` Detect<br>`F8` Next<br>`F9` Table |
| Byte chart | H25 | `F1` / `Ctrl+G` Help |
| CodePg value | H10, H25 | `F1` / `Ctrl+G` Help |
| CodePg empty history | H10, H25 | Empty binding table |
| Extended Text encodings | H25 | `F1` / `Ctrl+G` Help<br>`F2` Native<br>`F4` **Unlabeled** **Unavailable** (Code page is available for Unicode OEM)<br>`F6` **Unlabeled** **Unavailable** (Alignment is available for UTF-16)<br>`F7` Detect<br>`F8` Next<br>`F9` **Unlabeled** **Unavailable** (The byte chart requires a single-byte table) |
| Native encoding catalog | H25 | `F1` / `Ctrl+G` Help<br>`F2` Star **Unavailable** (Select a native encoding to star)<br>`F3` Stars<br>`F4` **Unlabeled** **Unavailable** (Code page is available for Unicode OEM)<br>`F5` Recent<br>`F6` **Unlabeled** **Unavailable** (Alignment is available for UTF-16)<br>`F7` Detect<br>`F8` Next<br>`F9` **Unlabeled** **Unavailable** (The byte chart requires a single-byte table) |
| Filtered native encodings | H25 | `F1` / `Ctrl+G` Help<br>`F2` Star<br>`F3` Stars<br>`F4` **Unlabeled** **Unavailable** (Code page is available for Unicode OEM)<br>`F5` Recent<br>`F6` **Unlabeled** **Unavailable** (Alignment is available for UTF-16)<br>`F7` Detect<br>`F8` Next<br>`F9` Table |
| Empty native encoding filter | H25 | `F1` / `Ctrl+G` Help<br>`F2` Star **Unavailable** (Select a native encoding to star)<br>`F3` Stars<br>`F4` **Unlabeled** **Unavailable** (Code page is available for Unicode OEM)<br>`F5` Recent<br>`F6` **Unlabeled** **Unavailable** (Alignment is available for UTF-16)<br>`F7` Detect<br>`F8` Next **Unavailable** (No matching encoding)<br>`F9` Table **Unavailable** (The byte chart requires a single-byte table) |
| Calculator expression | H23 | `F1` / `Ctrl+G` Help |
| Calculator history | H23 | Empty binding table |
| Strings list | H22 | `F1` / `Ctrl+G` Help<br>`F2` Offset<br>`F4` ReRead<br>`F5` Goto<br>`F6` Type<br>`F9` Filter<br>`F10` Store |
| Strings list Help shortcuts | H22 | `Shift+F6` Options |
| Strings Goto | H10, H22 | `F1` / `Ctrl+G` Help |
| Strings filter | H10, H22 | `F1` / `Ctrl+G` Help |
| Strings store path | H10, H22 | `F1` / `Ctrl+G` Help |
| Strings store prefilled path | H10, H22 | `F1` / `Ctrl+G` Help |
| Strings store history | H10, H22 | Empty binding table |
| Save screen | H24 | `F1` / `Ctrl+G` Help<br>`F2` Format |
| Crypt program | H14 | `F1` / `Ctrl+G` Help<br>`F2` Size<br>`F3` Direct<br>`F4` Clear<br>`F5` ClrReg<br>`F6` GoErr **Unavailable** (No instruction error for the current draft)<br>`F7` Exit<br>`F9` Store<br>`F10` Load<br>`F11` Trace |
| Crypt instruction | H14 | `F1` / `Ctrl+G` Help |
| Crypt preview | H14 | `F1` / `Ctrl+G` Help<br>`F9` Export |
| Crypt export path | H14 | `F1` / `Ctrl+G` Help |
| Files at startup | H15 | `F1` / `Ctrl+G` Help<br>`F2` Hidden<br>`F3` byName<br>`F4` byExt<br>`F5` byTime<br>`F6` Size<br>`F7` Unsort<br>`F8` Revers<br>`F9` FilHis **Unavailable** (Open a file before using History)<br>`F10` Filter<br>`F12` **Unlabeled** |
| Files Help shortcuts with empty path slots | H15 | `Alt+F1` Drive<br>`Alt+F2` Drive<br>`Alt+F3` Device<br>`Alt+F4` ReRead<br>`Alt+F5` Info<br>`Alt+F6` SizeKb<br>`Alt+F7` Archiv<br>`Alt+F8` Bytes<br>`Alt+F9` ArgOn **Unavailable** (The command line has no start options)<br>`Ctrl+F1` Store<br>`Ctrl+F2` recal0 **Unavailable** (This path slot is empty)<br>`Ctrl+F3` Store<br>`Ctrl+F4` recal1 **Unavailable** (This path slot is empty)<br>`Ctrl+F5` Store<br>`Ctrl+F6` recal2 **Unavailable** (This path slot is empty)<br>`Ctrl+F7` Store<br>`Ctrl+F8` recal3 **Unavailable** (This path slot is empty)<br>`Ctrl+F9` StaOn<br>`Ctrl+F10` Home |
| Files Help shortcuts with a stored path | H15 | `Alt+F1` Drive<br>`Alt+F2` Drive<br>`Alt+F3` Device<br>`Alt+F4` ReRead<br>`Alt+F5` Info<br>`Alt+F6` SizeKb<br>`Alt+F7` Archiv<br>`Alt+F8` Bytes<br>`Alt+F9` ArgOn **Unavailable** (The command line has no start options)<br>`Ctrl+F1` Store<br>`Ctrl+F2` recal0 **Unavailable** (This path slot is empty)<br>`Ctrl+F3` Store<br>`Ctrl+F4` recal1<br>`Ctrl+F5` Store<br>`Ctrl+F6` recal2 **Unavailable** (This path slot is empty)<br>`Ctrl+F7` Store<br>`Ctrl+F8` recal3 **Unavailable** (This path slot is empty)<br>`Ctrl+F9` StaOn<br>`Ctrl+F10` Home |
| Files from an open document | H15 | `F1` / `Ctrl+G` Help<br>`F2` Hidden<br>`F3` byName<br>`F4` byExt<br>`F5` byTime<br>`F6` Size<br>`F7` Unsort<br>`F8` Revers<br>`F9` FilHis<br>`F10` Filter<br>`F12` **Unlabeled** |
| File information | H15 | No shared binding table |
| Devices | H15 | `F3` Path |
| Device path entry | H10, H15 | `F1` / `Ctrl+G` Help<br>`F3` Write |
| Device path Help | H10, H15 | Empty binding table |
| Read-only device path entry | H10, H15 | `F1` / `Ctrl+G` Help<br>`F3` Write **Unavailable** (This session is read-only) |
| Filename mask | H10, H15 | `F1` / `Ctrl+G` Help |
| Filename mask history | H10, H15 | Empty binding table |
| File History Help shortcuts with one visit | H15 | `Ctrl+F5` MrkAll<br>`Alt+F5` UnMark<br>`Ctrl+F8` DelAll **Unavailable** (History has no other files) |
| File History on the current file | H15 | `F1` / `Ctrl+G` Help<br>`F2` Path<br>`F4` AltPth<br>`F5` Mark<br>`F8` Delete **Unavailable** (The current file stays in History)<br>`F9` Files |
| File History Help shortcuts with two visits | H15 | `Ctrl+F5` MrkAll<br>`Alt+F5` UnMark<br>`Ctrl+F8` DelAll |
| File History on another file | H15 | `F1` / `Ctrl+G` Help<br>`F2` Path<br>`F4` AltPth<br>`F5` Mark<br>`F8` Delete<br>`F9` Files |
| Open alternate path | H10, H15 | `F1` / `Ctrl+G` Help |
| Argument file list | H15 | No shared binding table |
| PE header without TLS callback | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import<br>`F8` OldHdr<br>`F9` Export<br>`F10` Dir<br>`F11` Tls **Unavailable** (No stored TLS callback is available)<br>`F12` Resour |
| PE header Help shortcuts | H21 | `Alt+F6` StrRes<br>`Alt+F9` UTC<br>`Alt+F5` ImBase<br>`Alt+F4` Except **Unavailable** (No readable exception entries; F10 Dir has the raw table) |
| PE header field list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| PE header bits editor | H21 | `F1` / `Ctrl+G` Help<br>`F2` Not<br>`F3` Undo<br>`F9` Update |
| PE section header fields | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| PE DOS stub header | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe<br>`F8` NewHdr<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| PE DOS header field list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| PE section list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` Add<br>`F5` RVA<br>`F6` Offset<br>`F7` Clear<br>`F8` Delete<br>`F9` Update **Unavailable** (The section table has not changed)<br>`F11` Up **Unavailable** (The header is already first)<br>`F12` Down **Unavailable** (The header is already last) |
| PE data directory list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` Edit<br>`F5` RVA<br>`F7` Clear |
| PE import list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` byOrd<br>`F4` byName<br>`F5` byDll<br>`F6` Raw<br>`F7` DLLs<br>`F8` Delay<br>`F9` FlName<br>`F10` FlDll<br>`F11` Refer<br>`F12` RefAny **Unavailable** (Apply a name mask matching multiple x86 imports) |
| PE raw import tables | H21 | `F1` / `Ctrl+G` Help<br>`F5` Name |
| PE import DLL chooser | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info |
| PE delay import list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` byOrd<br>`F4` byName<br>`F5` byDll<br>`F6` Raw<br>`F7` DLLs<br>`F8` Delay<br>`F9` FlName<br>`F10` FlDll<br>`F11` Refer<br>`F12` RefAny **Unavailable** (Apply a name mask matching multiple x86 imports) |
| PE delay DLL chooser | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info |
| PE imports filtered by DLL descriptor | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` byOrd<br>`F4` byName<br>`F5` byDll<br>`F6` Raw<br>`F7` DLLs<br>`F8` Delay<br>`F9` FlName<br>`F10` FlDll<br>`F11` Refer<br>`F12` RefAny **Unavailable** (Apply a name mask matching multiple x86 imports) |
| PE import name mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE import DLL mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE export list | H21 | `F1` / `Ctrl+G` Help<br>`F2` byOrd<br>`F3` byOffs<br>`F4` byName<br>`F5` Undec<br>`F6` Info<br>`F9` Filter |
| PE export name mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE exception table | H21 | `F1` / `Ctrl+G` Help<br>`F5` Handlr<br>`F6` Unwind |
| PE numeric header fields | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit |
| PE file ranges | H21 | `F1` / `Ctrl+G` Help<br>`F2` Block |
| PE structure records | H21 | `F1` / `Ctrl+G` Help<br>`F4` Fields<br>`F5` Entry<br>`F6` Region<br>`F7` Import<br>`F8` Header<br>`F9` Export |
| PE symbol list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F4` Fields<br>`F5` Entry<br>`F6` Region<br>`F7` Import<br>`F8` Header<br>`F9` Export |
| PE COFF auxiliary records | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info |
| PE header with TLS callback | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import **Unavailable** (No stored import entries are available)<br>`F8` OldHdr<br>`F9` Export **Unavailable** (No stored export entries are available)<br>`F10` Dir<br>`F11` Tls<br>`F12` Resour |
| PE resource records | H21 | `F1` / `Ctrl+G` Help<br>`F2` byType<br>`F3` byOffs<br>`F4` bySize<br>`F9` Store |
| PE resource strings on entry | H21 | `F1` / `Ctrl+G` Help<br>`F9` **Unlabeled** |
| PE resource string mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE resource strings with a mask | H21 | `F1` / `Ctrl+G` Help<br>`F9` Filter |
| PE resource string mask history | H10, H21 | Empty binding table |
| DOS header before overlays | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe **Unavailable** (No file-backed newer executable header)<br>`F8` NewHdr **Unavailable** (Nested DOS header browsing is unavailable)<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next |
| DOS header on the first overlay | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe **Unavailable** (No file-backed newer executable header)<br>`F8` NewHdr **Unavailable** (Nested DOS header browsing is unavailable)<br>`F10` GoHdr<br>`F11` Prev<br>`F12` Next |
| DOS header on the final overlay | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe **Unavailable** (No file-backed newer executable header)<br>`F8` NewHdr **Unavailable** (Nested DOS header browsing is unavailable)<br>`F10` GoHdr<br>`F11` Prev<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| DOS header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| DOS header list of the first overlay | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| DOS header field list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit |
| DOS header field input | H10, H21 | `F1` / `Ctrl+G` Help |
| DOS COM program | H21 | `F1` / `Ctrl+G` Help<br>`F5` Entry |
| NE header without a self-loader | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry<br>`F6` SegTbl<br>`F7` ModRef<br>`F8` OldHdr<br>`F9` Export<br>`F10` SelfLd |
| NE header flags | H21 | `F1` / `Ctrl+G` Help |
| NE segment list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (Structured segment editing is unavailable) |
| NE module references | H21 | `F1` / `Ctrl+G` Help |
| NE header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| NE DOS stub header | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe<br>`F8` NewHdr<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| NE DOS stub header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| NE header Help shortcuts | H21 | `Ctrl+F2` SegRaw |
| NE exports | H21 | `F1` / `Ctrl+G` Help<br>`F2` byOrd<br>`F3` byOffs<br>`F4` byName<br>`F9` Filter |
| NE self-loader with a checked startup target | H21 | `F1` / `Ctrl+G` Help<br>`F2` ReLoad **Unavailable** (No checked reload procedure)<br>`F3` Alloc **Unavailable** (No checked memory allocation procedure)<br>`F4` Entry **Unavailable** (No checked entry-number procedure)<br>`F5` Start<br>`F6` Exit **Unavailable** (No checked exit procedure)<br>`F7` Owner **Unavailable** (No checked set-owner procedure) |
| NE self-loader with three checked targets | H21 | `F1` / `Ctrl+G` Help<br>`F2` ReLoad<br>`F3` Alloc **Unavailable** (No checked memory allocation procedure)<br>`F4` Entry **Unavailable** (No checked entry-number procedure)<br>`F5` Start<br>`F6` Exit<br>`F7` Owner **Unavailable** (No checked set-owner procedure) |
| LE header | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import<br>`F8` OldHdr<br>`F9` Export<br>`F10` EntDDB |
| LE header flags | H21 | `F1` / `Ctrl+G` Help |
| LE object list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (Structured object editing is unavailable) |
| LE imported modules | H21 | `F1` / `Ctrl+G` Help |
| LE exports | H21 | `F1` / `Ctrl+G` Help<br>`F2` byOrd<br>`F3` byOffs<br>`F4` byName<br>`F9` Filter |
| LE header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| LE DOS stub header | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe<br>`F8` NewHdr<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| LE DOS stub header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| LX header | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import<br>`F8` OldHdr<br>`F9` Export<br>`F10` EntDDB |
| LX header flags | H21 | `F1` / `Ctrl+G` Help |
| LX object list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (Structured object editing is unavailable) |
| LX imported modules | H21 | `F1` / `Ctrl+G` Help |
| LX exports | H21 | `F1` / `Ctrl+G` Help<br>`F2` byOrd<br>`F3` byOffs<br>`F4` byName<br>`F9` Filter |
| LX header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| LX DOS stub header | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe<br>`F8` NewHdr<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| LX DOS stub header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| NetWare module header | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit<br>`F4` Unload<br>`F5` Entry<br>`F6` Exit<br>`F7` Librar |
| NetWare module flags | H21 | `F1` / `Ctrl+G` Help |
| NetWare autoload libraries | H21 | `F1` / `Ctrl+G` Help |
| NetWare header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| NetWare header field list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit |
| NetWare header Help shortcuts | H21 | `Ctrl+F2` Custom<br>`Ctrl+F9` Code<br>`Ctrl+F10` Data |
| ELF executable overview | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar<br>`F8` SymTbl<br>`F9` Export |
| ELF header Help shortcuts | H21 | `Alt+F4` Fields<br>`Alt+F6` Region<br>`Alt+F7` Import |
| ELF header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| ELF program headers | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit |
| ELF section headers | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F6` GoLink<br>`F7` GoInfo |
| ELF Need library | H21 | `F1` / `Ctrl+G` Help |
| ELF symbol table | H21 | `F1` / `Ctrl+G` Help<br>`F9` Filter |
| ELF exports | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` Edit<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar<br>`F8` SymTbl<br>`F9` Export |
| ELF header fields | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit |
| ELF regions | H21 | `F1` / `Ctrl+G` Help |
| ELF imports | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` Edit<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar<br>`F8` SymTbl<br>`F9` Export |
| ELF all symbols | H21 | `F1` / `Ctrl+G` Help<br>`F2` Info<br>`F3` Edit<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar<br>`F8` SymTbl<br>`F9` Export |
| ELF file ranges | H21 | `F1` / `Ctrl+G` Help<br>`F2` Block |
| ELF structure records | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar<br>`F8` SymTbl<br>`F9` Export |
| Mach-O object overview | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The Mach-O header sets no flags)<br>`F3` Edit<br>`F4` GoHdr<br>`F5` Entry **Unavailable** (This image declares no supported entry point)<br>`F6` SecTbl<br>`F7` SymTbl<br>`F8` Header<br>`F9` Export<br>`F10` LdCmd<br>`F11` SegTbl |
| Mach-O header Help shortcuts | H21 | `Alt+F4` Fields<br>`Alt+F6` Region<br>`Alt+F7` Import |
| Mach-O header list | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit<br>`F4` Undo<br>`F5` Gl/Loc<br>`F9` Update |
| Mach-O sections | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F11` SegTbl |
| Mach-O section flags | H21 | `F1` / `Ctrl+G` Help |
| Mach-O segments | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The selected segment sets no flags)<br>`F6` SecTbl |
| Mach-O symbol table | H21 | `F1` / `Ctrl+G` Help<br>`F9` Filter |
| Mach-O load commands | H21 | `F1` / `Ctrl+G` Help |
| Universal Mach-O members | H21 | `F1` / `Ctrl+G` Help |
| TE64 executable overview | H21 | `F1` / `Ctrl+G` Help<br>`F5` Entry<br>`F6` ObjTbl<br>`F9` Export |
| TE64 structure records | H21 | `F1` / `Ctrl+G` Help<br>`F4` Fields<br>`F5` Entry<br>`F6` Region<br>`F7` Import<br>`F8` Header<br>`F9` Export |
| TE header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F5` Entry **Unavailable** (The entry point is past the end of the file)<br>`F6` ObjTbl **Unavailable** (The section table is not stored)<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why) |
| TE ObjTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags |
| MZ header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr **Unavailable** (The words that locate the overlay are not stored or not valid)<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe **Unavailable** (No newer executable header is recognized)<br>`F8` NewHdr **Unavailable** (No newer executable header is recognized)<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| PE header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The header flags are not stored or not valid)<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` GoHdr<br>`F5` Entry **Unavailable** (The entry point is in no section that the file stores)<br>`F6` ObjTbl **Unavailable** (The section table is not stored)<br>`F7` Import **Unavailable** (The header failed its checks; the status row says why)<br>`F8` OldHdr<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why)<br>`F10` Dir **Unavailable** (The header failed its checks; the status row says why)<br>`F11` Tls **Unavailable** (The header failed its checks; the status row says why)<br>`F12` Resour **Unavailable** (The header failed its checks; the status row says why) |
| PE ObjTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags |
| PE header behind a valid DOS stub that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The header flags are not stored or not valid)<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` GoHdr<br>`F5` Entry **Unavailable** (The entry point is in no section that the file stores)<br>`F6` ObjTbl **Unavailable** (The section table is not stored)<br>`F7` Import **Unavailable** (The header failed its checks; the status row says why)<br>`F8` OldHdr<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why)<br>`F10` Dir **Unavailable** (The header failed its checks; the status row says why)<br>`F11` Tls **Unavailable** (The header failed its checks; the status row says why)<br>`F12` Resour **Unavailable** (The header failed its checks; the status row says why) |
| DOS stub behind a PE header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` GoOvr<br>`F3` Edit<br>`F4` Image<br>`F5` Entry<br>`F6` NewExe<br>`F8` NewHdr<br>`F10` GoHdr<br>`F11` Prev **Unavailable** (Previous overlay header is unavailable)<br>`F12` Next **Unavailable** (Next overlay header is unavailable) |
| NE header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` GoHdr<br>`F5` Entry<br>`F6` SegTbl<br>`F7` ModRef **Unavailable** (The header failed its checks; the status row says why)<br>`F8` OldHdr<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why)<br>`F10` SelfLd **Unavailable** (The header failed its checks; the status row says why) |
| NE SegTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (Structured segment editing is unavailable) |
| NE flags of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help |
| LE header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import **Unavailable** (The header failed its checks; the status row says why)<br>`F8` OldHdr<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why)<br>`F10` EntDDB |
| LE ObjTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (Structured object editing is unavailable) |
| LE flags of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help |
| NetWare header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` Unload<br>`F5` Entry<br>`F6` Exit<br>`F7` Librar **Unavailable** (The header failed its checks; the status row says why) |
| NetWare flags of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help |
| ELF header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` PrgTbl<br>`F5` Entry<br>`F6` SecTbl<br>`F7` Librar **Unavailable** (The header failed its checks; the status row says why)<br>`F8` SymTbl **Unavailable** (The header failed its checks; the status row says why)<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why) |
| ELF PrgTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why) |
| ELF SecTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F6` GoLink **Unavailable** (The header failed its checks; the status row says why)<br>`F7` GoInfo **Unavailable** (The header failed its checks; the status row says why) |
| Mach-O header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The Mach-O header sets no flags)<br>`F3` Edit **Unavailable** (The header failed its checks; the status row says why)<br>`F4` GoHdr<br>`F5` Entry **Unavailable** (The image declares no LC_MAIN entry)<br>`F6` SecTbl<br>`F7` SymTbl **Unavailable** (The header failed its checks; the status row says why)<br>`F8` Header<br>`F9` Export **Unavailable** (The header failed its checks; the status row says why)<br>`F10` LdCmd<br>`F11` SegTbl |
| Mach-O LdCmd of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help |
| Mach-O SecTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags<br>`F11` SegTbl |
| Mach-O SegTbl of a header that fails its checks | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (The selected segment sets no flags)<br>`F6` SecTbl |
| Mach-O members of a universal file that fails its checks | H21 | `F1` / `Ctrl+G` Help |
| Mach-O members of a universal file with no member to read | H21 | `F1` / `Ctrl+G` Help |
| Document Help | H01 | No shared binding table |
| Function-key menu on Plain | H01 | No shared binding table |
| Function-key menu on Shift | H01 | No shared binding table |
| Function-key menu on Ctrl | H01 | No shared binding table |
| Function-key menu on Alt | H01 | No shared binding table |
| License panel | H01 | No shared binding table |
| Command catalog filter | H10 | `F1` / `Ctrl+G` Help<br>`F2` Steps **Unavailable** (The selected command has no example) |
| Command catalog with no matches | H10 | `F1` / `Ctrl+G` Help<br>`F2` Steps **Unavailable** (The selected command has no example) |
| Command example steps | H10 | `F1` / `Ctrl+G` Help<br>`F2` Steps |
| Command argument input | H10 | `F1` / `Ctrl+G` Help<br>`F2` Steps **Unavailable** (The selected command has no example) |
| Command argument Help | H10 | No shared binding table |
| Command filter history | H10 | No shared binding table |
| Command argument history | H10 | No shared binding table |
| Decoder profile chooser | H21 | `F1` / `Ctrl+G` Help<br>`F2` Endian<br>`F3` Raw<br>`F4` Base<br>`F5` ArmRev<br>`F6` CPU |
| Raw base entry | H10, H17 | `F1` / `Ctrl+G` Help |
| Raw base history | H10, H17 | Empty binding table |
| Extensions catalog | H24 | `F1` / `Ctrl+G` Help<br>`F2` Path<br>`F3` Follow<br>`F4` Rescan<br>`F5` Hidden<br>`F6` Info<br>`F9` Unload **Unavailable** (Bundled extensions cannot be unloaded)<br>`F10` Load **Unavailable** (The selected entry is loaded)<br>`F11` Hem |
| Extension Info | H24 | `F1` / `Ctrl+G` Help |
| Extension file entry | H10, H24 | `F1` / `Ctrl+G` Help |
| Extension file history | H10, H24 | Empty binding table |
| Extension edit review | H24 | `F1` / `Ctrl+G` Help<br>`F5` Allow<br>`F8` Deny |
| Extension edit review with Alt held | H24 | `Alt+F5` Always<br>`Alt+F8` Never |
| Extension findings | H24 | `F1` / `Ctrl+G` Help<br>`F3` Mark<br>`F4` Keep |
| Info of a loaded extension | H24 | `F1` / `Ctrl+G` Help<br>`F8` Forget |
| Extension request | H24 | `F1` / `Ctrl+G` Help<br>`F5` Allow<br>`F8` Deny |
| Extension request with Alt held | H24 | `Alt+F5` Always<br>`Alt+F8` Never |
| Extension view | H24 | `F1` / `Ctrl+G` Help<br>`F3` Mark<br>`F4` Keep |
| Extension output | H24 | `F1` / `Ctrl+G` Help<br>`F2` Save |
| Extension output path | H10, H24 | `F1` / `Ctrl+G` Help<br>`F2` Append |
| Extension output history | H10, H24 | Empty binding table |
| Extension format view | H24 | `F1` / `Ctrl+G` Help<br>`F8` Header |
| Extension values | H10, H24 | `F1` / `Ctrl+G` Help |
| Empty extension rerun | H24 | `F1` / `Ctrl+G` Help<br>`F3` Clear<br>`F4` Remove |
| Empty rerun with kept entries | H24 | `F1` / `Ctrl+G` Help<br>`F4` Remove |
| Extension summary only | H24 | `F1` / `Ctrl+G` Help |
| Save Copy As path history | H05, H10 | Empty binding table |
| Metadata replacement confirmation | H05 | Empty binding table |
| Dense save confirmation | H05 | Empty binding table |
| Earlier edit question | H05 | `F1` / `Ctrl+G` Help |
| Damaged edit ranges | H05 | Empty binding table |
| Intact edit replacement | H05 | Empty binding table |
| Intact edit copy | H05 | Empty binding table |
| Device write confirmation | H05 | Empty binding table |
| Device write recovery | H05 | `F9` Retry<br>`F10` Quit |
| Save recovery checkpoint | H05 | Empty binding table |
| Save staging | H05 | Empty binding table |
| Save checkpoint sync | H05 | Empty binding table |
| Save replacement preparation | H05 | Empty binding table |
| Byte search in progress | H06–H08 | No shared binding table |
| Canceled byte search notice | H06–H08 | No shared binding table |
| Byte search with no match | H06–H08 | No shared binding table |
| Names with no entries | H22 | `F1` / `Ctrl+G` Help<br>`F2` Coment<br>`F3` Local **Unavailable** (Names is empty)<br>`F4` Global **Unavailable** (Names is empty)<br>`F5` Names **Unavailable** (Names is empty)<br>`F6` Shift **Unavailable** (No names or comments)<br>`F8` Clear **Unavailable** (No names or comments)<br>`F9` Filter<br>`F10` Load<br>`F11` Store **Unavailable** (No names or comments)<br>`F12` Import |
| New name | H22 | Empty binding table |
| Names with a selected name | H22 | `F1` / `Ctrl+G` Help<br>`F2` Coment<br>`F3` Local **Unavailable** (Names shows file offsets)<br>`F4` Global<br>`F5` Names<br>`F6` Shift<br>`F8` Clear<br>`F9` Filter<br>`F10` Load<br>`F11` Store<br>`F12` Import |
| Names with Shift held | H22 | `Shift+F12` Export |
| Names with Ctrl held | H22 | `Ctrl+F2` Colors<br>`Ctrl+F3` Bkmark<br>`Ctrl+F4` Recon **Unavailable** (The sidecar is current)<br>`Ctrl+F5` Attach<br>`Ctrl+F6` Info |
| Names filter | H22 | `F1` / `Ctrl+G` Help |
| Names shift | H22 | Empty binding table |
| Names import path | H10, H22 | `F9` Files |
| Linker map import review | H22 | `F1` / `Ctrl+G` Help<br>`F2` Merge<br>`F3` Replac |
| Names export path | H10, H22 | Empty binding table |
| Names clear question | H22 | Empty binding table |
| Names file beside the document | H22 | Empty binding table |
| Macro list with empty slots | H24 | `F1` / `Ctrl+G` Help<br>`F2` From 0 **Unavailable** (Slot 0 is the source)<br>`F3` Apply **Unavailable** (The slot is empty)<br>`F4` Delay<br>`F5` Rename<br>`F8` Unload **Unavailable** (The slot is empty)<br>`F9` Store **Unavailable** (The slot is empty)<br>`F10` Load<br>`F11` Up **Unavailable** (Slot 0 does not move)<br>`F12` Down **Unavailable** (Slot 0 and slot 8 do not move down) |
| Macro list Help with empty slots | H24 | `F1` Help<br>`F2` From 0 **Unavailable** (Slot 0 is the source)<br>`F3` Apply **Unavailable** (The slot is empty)<br>`F4` Delay<br>`F5` Rename<br>`F8` Unload **Unavailable** (The slot is empty)<br>`F9` Store **Unavailable** (The slot is empty)<br>`F10` Load<br>`F11` Up **Unavailable** (Slot 0 does not move)<br>`F12` Down **Unavailable** (Slot 0 and slot 8 do not move down)<br>`Alt-F1` Loop<br>`Alt-F2` FailSr |
| Macro load path | H10, H24 | No shared binding table |
| Macro delay | H24 | No shared binding table |
| Macro list with a recording | H24 | `F1` / `Ctrl+G` Help<br>`F2` From 0 **Unavailable** (Slot 0 is the source)<br>`F3` Apply<br>`F4` Delay<br>`F5` Rename<br>`F8` Unload<br>`F9` Store<br>`F10` Load<br>`F11` Up **Unavailable** (Slot 0 does not move)<br>`F12` Down **Unavailable** (Slot 0 and slot 8 do not move down) |
| Macro list Help with a recording | H24 | `F1` Help<br>`F2` From 0 **Unavailable** (Slot 0 is the source)<br>`F3` Apply<br>`F4` Delay<br>`F5` Rename<br>`F8` Unload<br>`F9` Store<br>`F10` Load<br>`F11` Up **Unavailable** (Slot 0 does not move)<br>`F12` Down **Unavailable** (Slot 0 and slot 8 do not move down)<br>`Alt-F1` Loop<br>`Alt-F2` FailSr |
| Macro step list | H24 | No shared binding table |
| Macro step Help at the first step | H24 | `U` Up **Unavailable** (This is the first step)<br>`D` Down<br>`X` Delete step |
| Macro step Help with one step left | H24 | `U` Up **Unavailable** (This is the first step)<br>`D` Down **Unavailable** (This is the last step)<br>`X` Delete step **Unavailable** (Keep at least one step) |
| Macro rename | H10, H24 | No shared binding table |
| Macro store path | H10, H24 | No shared binding table |
| Macro unload question | H24 | No shared binding table |
| Screen export in HIEW format | H24 | `F1` / `Ctrl+G` Help<br>`F2` Format |
| Screen export in UTF-8 | H24 | `F1` / `Ctrl+G` Help<br>`F2` Format |
| Screen export path history | H10, H24 | Empty binding table |
| Screen export replace confirmation | H24 | `F1` / `Ctrl+G` Help |
| Pending patch review | H03, H13 | `F1` / `Ctrl+G` Help<br>`F2` Export<br>`F3` Undo<br>`F4` Import |
| Pending patch review with Shift held | H03, H13 | `F1` / `Ctrl+G` Help<br>`F2` Export<br>`F3` Undo<br>`F4` Import |
| Patch export path | H10, H13 | `F1` / `Ctrl+G` Help |
| Patch export replace confirmation | H13 | `F1` / `Ctrl+G` Help |
| Reference list while scanning | H18 | `F1` / `Ctrl+G` Help |
| Reference list Help while scan is paused | H18 | No shared binding table |
| Reference list with a match | H18 | `F1` / `Ctrl+G` Help |
