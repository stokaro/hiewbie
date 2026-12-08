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
shared Help alias. Rows marked as Help shortcuts list the modified actions
exposed by Help while the footer shows its ordinary layer. In Files, the root
shortcut uses Root on Unix and Drive on Windows. Non-function controls and
custom footer text are covered in
the [command guide](../commands.md). For Text, Hex, and Decode outside a dialog,
see the [document function keys](native-document-functions.md).

| Context | Reference | Bindings |
| --- | --- | --- |
| Mode chooser | H01 | `F1` Text<br>`F2` Hex<br>`F3` Decode<br>`F4` Next |
| Goto address | H16 | `F1` / `Ctrl+G` Help |
| Display Base list | H17 | `F5` This |
| Display Base value | H17 | Empty binding table |
| Hex Search before the first hit | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F10` Files |
| Search assembler | H19 | `F1` / `Ctrl+G` Help<br>`F2` OpSize<br>`F4` Select<br>`F6` ByCmd |
| Hex Search with hit and marked block | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F4` Area<br>`F5` GoLast<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F10` Files |
| Search history | H10 | No shared binding table |
| Text Search | H06–H10 | `F1` / `Ctrl+G` Help<br>`F2` Direct<br>`F3` Case<br>`F4` Area<br>`F5` GoLast **Unavailable** (No match recorded for the current document bytes)<br>`F6` Even **Unavailable** (Select a UTF-16 Text encoding to change alignment)<br>`F7` Asm<br>`F10` Files |
| Search Files | H08 | `F1` / `Ctrl+G` Help<br>`F2` Source<br>`F3` Encode<br>`F4` Hidden<br>`F5` Recur<br>`F6` Direct<br>`F7` Case<br>`F9` **Unlabeled** **Unavailable** (Choose Instructions as the query representation first)<br>`F10` **Unlabeled** **Unavailable** (Choose Instructions as the query representation first) |
| Search Files with Shift held | H08 | Empty binding table |
| Replace Files input | H08 | `F1` / `Ctrl+G` Help<br>`F3` Encode |
| Read block | H13 | `F1` / `Ctrl+G` Help |
| Write block | H13 | `F1` / `Ctrl+G` Help<br>`F9` Files **Unavailable** (Type the output file path directly) |
| Fill block before input | H14 | Empty binding table |
| Fill block with a pattern | H14 | `F1` / `Ctrl+G` Help<br>`F7` Asm |
| Integer edit chooser | H10 | `F1` / `Ctrl+G` Help |
| Integer bits | H10 | `F1` / `Ctrl+G` Help<br>`F2` Not<br>`F3` Undo<br>`F9` Update |
| Integer value | H10 | `F1` / `Ctrl+G` Help<br>`F9` Update |
| Save Copy As | H05, H10 | `F1` / `Ctrl+G` Help |
| Edit instruction | H20 | `F1` / `Ctrl+G` Help<br>`F4` Select |
| LineFeed chooser | H25 | `F1` CR/LF<br>`F2` CR<br>`F3` LF<br>`F4` NULL<br>`F6` Next |
| Text encoding chooser | H25 | `F1` / `Ctrl+G` Help<br>`F2` Native<br>`F4` CodePg **Unavailable** (Code page is available for Unicode OEM and user XLT)<br>`F6` Odd **Unavailable** (Alignment is available for UTF-16)<br>`F8` Next<br>`F9` Table |
| Byte chart | H25 | `F1` / `Ctrl+G` Help |
| CodePg value | H10, H25 | `F1` / `Ctrl+G` Help |
| CodePg empty history | H10, H25 | Empty binding table |
| Calculator expression | H23 | `F1` / `Ctrl+G` Help |
| Calculator history | H23 | Empty binding table |
| Strings list | H22 | `F1` / `Ctrl+G` Help<br>`F2` Offset<br>`F4` ReRead<br>`F6` Type<br>`F9` Filter<br>`F10` Store |
| Strings filter | H10, H22 | `F1` / `Ctrl+G` Help |
| Strings store path | H22 | `F1` / `Ctrl+G` Help |
| Save screen | H24 | `F1` / `Ctrl+G` Help<br>`F2` Format |
| Crypt program | H14 | `F1` / `Ctrl+G` Help<br>`F2` Size<br>`F3` Direct<br>`F4` Clear<br>`F5` ClrReg<br>`F6` GoErr **Unavailable** (No instruction error for the current draft)<br>`F7` Prevw<br>`F9` Store<br>`F10` Load |
| Crypt preview | H14 | `F1` / `Ctrl+G` Help<br>`F9` Export |
| Crypt export path | H14 | `F1` / `Ctrl+G` Help |
| Files at startup | H15 | `F1` / `Ctrl+G` Help<br>`F2` Hidden<br>`F3` byName<br>`F4` byExt<br>`F5` byTime<br>`F6` Size<br>`F7` Unsort<br>`F8` Revers<br>`F9` FilHis **Unavailable** (Open a file before using History)<br>`F10` Filter<br>`F12` **Unlabeled** |
| Files Help shortcuts with empty path slots | H15 | `Alt+F4` ReRead<br>`Alt+F1` Root / Drive<br>`Alt+F2` Root / Drive<br>`Alt+F3` Device<br>`Ctrl+F1` Store1<br>`Ctrl+F2` Path1 **Unavailable** (This path slot is empty)<br>`Ctrl+F3` Store2<br>`Ctrl+F4` Path2 **Unavailable** (This path slot is empty)<br>`Ctrl+F5` Store3<br>`Ctrl+F6` Path3 **Unavailable** (This path slot is empty)<br>`Ctrl+F7` Store4<br>`Ctrl+F8` Path4 **Unavailable** (This path slot is empty) |
| Files Help shortcuts with a stored path | H15 | `Alt+F4` ReRead<br>`Alt+F1` Root / Drive<br>`Alt+F2` Root / Drive<br>`Alt+F3` Device<br>`Ctrl+F1` Store1<br>`Ctrl+F2` Path1 **Unavailable** (This path slot is empty)<br>`Ctrl+F3` Store2<br>`Ctrl+F4` Path2<br>`Ctrl+F5` Store3<br>`Ctrl+F6` Path3 **Unavailable** (This path slot is empty)<br>`Ctrl+F7` Store4<br>`Ctrl+F8` Path4 **Unavailable** (This path slot is empty) |
| Files from an open document | H15 | `F1` / `Ctrl+G` Help<br>`F2` Hidden<br>`F3` byName<br>`F4` byExt<br>`F5` byTime<br>`F6` Size<br>`F7` Unsort<br>`F8` Revers<br>`F9` FilHis<br>`F10` Filter<br>`F12` **Unlabeled** |
| Filename mask | H10, H15 | `F1` / `Ctrl+G` Help |
| Filename mask history | H10, H15 | Empty binding table |
| File History Help shortcuts with one visit | H15 | `Ctrl+F5` MrkAll<br>`Alt+F5` UnMark<br>`Ctrl+F8` Clear **Unavailable** (History has no other files) |
| File History on the current file | H15 | `F1` / `Ctrl+G` Help<br>`F2` Path<br>`F4` AltPth<br>`F5` Mark<br>`F8` Delete **Unavailable** (The current file stays in History)<br>`F9` Files |
| File History Help shortcuts with two visits | H15 | `Ctrl+F5` MrkAll<br>`Alt+F5` UnMark<br>`Ctrl+F8` Clear |
| File History on another file | H15 | `F1` / `Ctrl+G` Help<br>`F2` Path<br>`F4` AltPth<br>`F5` Mark<br>`F8` Delete<br>`F9` Files |
| Open alternate path | H10, H15 | `F1` / `Ctrl+G` Help |
| Argument file list | H15 | No shared binding table |
| PE header without TLS callback | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (PE header flag editing is unavailable)<br>`F3` Edit **Unavailable** (General PE header editing is unavailable)<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import<br>`F8` OldHdr **Unavailable** (The old header view is unavailable)<br>`F9` Export<br>`F10` Dir<br>`F11` Tls **Unavailable** (No stored TLS callback is available)<br>`F12` Resour |
| PE header Help shortcuts | H21 | `Alt+F6` StrRes<br>`Alt+F9` UTC |
| PE section list | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (Section flag editing is unavailable)<br>`F3` Edit **Unavailable** (Section editing is unavailable)<br>`F4` Add **Unavailable** (Adding sections is unavailable)<br>`F5` RVA **Unavailable** (Changing the section RVA is unavailable)<br>`F6` Offset **Unavailable** (Changing the section file offset is unavailable)<br>`F7` Clear **Unavailable** (Clearing sections is unavailable)<br>`F8` Delete **Unavailable** (Deleting sections is unavailable)<br>`F9` Update **Unavailable** (Saving section edits is unavailable) |
| PE data directory list | H21 | `F1` / `Ctrl+G` Help<br>`F5` RVA |
| PE import list | H21 | `F1` / `Ctrl+G` Help<br>`F3` byOrd<br>`F4` byName<br>`F5` byDll<br>`F6` All **Unavailable** (No DLL descriptor is selected)<br>`F7` DLLs<br>`F8` Delay<br>`F9` FlName<br>`F10` FlDll<br>`F11` Refer<br>`F12` RefAny **Unavailable** (Apply a name mask matching multiple x86 imports) |
| PE import DLL chooser | H21 | Empty binding table |
| PE imports filtered by DLL descriptor | H21 | `F1` / `Ctrl+G` Help<br>`F3` byOrd<br>`F4` byName<br>`F5` byDll<br>`F6` All<br>`F7` DLLs<br>`F8` Delay<br>`F9` FlName<br>`F10` FlDll<br>`F11` Refer<br>`F12` RefAny **Unavailable** (Apply a name mask matching multiple x86 imports) |
| PE import name mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE import DLL mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE export list | H21 | `F1` / `Ctrl+G` Help<br>`F2` byOrd<br>`F3` byOffs<br>`F4` byName<br>`F9` Filter |
| PE export name mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE header with TLS callback | H21 | `F1` / `Ctrl+G` Help<br>`F2` Flags **Unavailable** (PE header flag editing is unavailable)<br>`F3` Edit **Unavailable** (General PE header editing is unavailable)<br>`F4` GoHdr<br>`F5` Entry<br>`F6` ObjTbl<br>`F7` Import<br>`F8` OldHdr **Unavailable** (The old header view is unavailable)<br>`F9` Export<br>`F10` Dir<br>`F11` Tls<br>`F12` Resour |
| PE resource records | H21 | `F1` / `Ctrl+G` Help<br>`F2` byType<br>`F3` byOffs<br>`F4` bySize<br>`F9` Store |
| PE resource strings on entry | H21 | Empty binding table |
| PE resource string mask | H10, H21 | `F1` / `Ctrl+G` Help |
| PE resource strings with a mask | H21 | `F9` Filter |
