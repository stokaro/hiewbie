use super::nes::{
    AddressDomain, AssetProfile, BankContext, CpuInstructionStatus, HeaderEdit, HeaderEditField,
    MapperProfile, MappingStatus, Tile, TileEdit, Version,
};
use super::{BinaryFormat, StructureKind, StructureStatus, inspect};
use crate::nes_images::{self, CHR_BANK, HEADER, PRG_BANK};
use crate::{Command, Document, Editor, FileOffset, MemorySource};

fn cartridge(bytes: Vec<u8>) -> super::Executable {
    let mut document = Document::new(MemorySource::new(bytes));
    inspect(&mut document, None).unwrap().unwrap()
}

#[test]
fn nes2_homebrew_has_exact_spans_fields_and_fixed_vectors() {
    let image = cartridge(nes_images::homebrew());
    assert_eq!(image.format, BinaryFormat::Nes);
    let nes = image.nes.as_ref().unwrap();
    assert_eq!(nes.version, Version::Nes2);
    assert_eq!(nes.mapper, Some(0));
    assert_eq!(nes.profile, MapperProfile::Nrom);
    assert_eq!(nes.prg.start, HEADER as u64);
    assert_eq!(nes.prg.declared, (2 * PRG_BANK) as u64);
    assert_eq!(nes.prg.available, nes.prg.declared);
    assert_eq!(nes.chr.start, (HEADER + 2 * PRG_BANK) as u64);
    assert_eq!(nes.chr.declared, CHR_BANK as u64);
    assert_eq!(nes.prg_ram, Some(8192));
    assert_eq!(nes.chr_ram, None);
    assert_eq!(
        nes.cpu(BankContext::default(), 0x8000).file,
        Some(FileOffset::new(16))
    );
    assert_eq!(
        nes.cpu(BankContext::default(), 0xC000).file,
        Some(FileOffset::new((HEADER + PRG_BANK) as u64))
    );
    assert_eq!(
        nes.ppu(BankContext::default(), 0x0000).file,
        Some(FileOffset::new((HEADER + 2 * PRG_BANK) as u64))
    );
    assert_eq!(
        nes.ppu(BankContext::default(), 0x2000).status,
        MappingStatus::Ram
    );
    let vectors: Vec<_> = image
        .records
        .iter()
        .filter(|record| record.kind == StructureKind::CartridgeVector)
        .collect();
    assert_eq!(vectors.len(), 3);
    assert_eq!(
        vectors[0].record.offset,
        FileOffset::new((HEADER + 2 * PRG_BANK - 6) as u64)
    );
    assert_eq!(
        vectors[0].target.unwrap().offset,
        FileOffset::new((HEADER + PRG_BANK + 0x200) as u64)
    );
    assert_eq!(
        vectors[1].target.unwrap().offset,
        FileOffset::new((HEADER + PRG_BANK + 0x100) as u64)
    );
    assert_eq!(
        vectors[2].target.unwrap().offset,
        FileOffset::new((HEADER + PRG_BANK + 0x300) as u64)
    );
}

#[test]
fn nes_disassembly_uses_cpu_addresses_and_checked_physical_banks() {
    let mut document = Document::new(MemorySource::new(nes_images::homebrew()));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let cart = image.nes.unwrap();
    let rows = cart
        .cpu_rows(&mut document, BankContext::default(), 0xC100, 3)
        .unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[0].instruction.text, "SEI");
    assert_eq!(rows[1].instruction.text, "CLD");
    assert_eq!(rows[2].instruction.text, "JMP $C100");
    assert_eq!(rows[2].instruction.branch, Some(0xC100));
    assert_eq!(rows[2].target.unwrap().file, Some(rows[0].source));
    assert_eq!(rows[0].source.get(), (HEADER + PRG_BANK + 0x100) as u64);

    let mut ux_doc = Document::new(MemorySource::new(nes_images::uxrom(3)));
    let ux = inspect(&mut ux_doc, None).unwrap().unwrap().nes.unwrap();
    assert!(
        ux.cpu_instruction(&mut ux_doc, BankContext::default(), 0x8000)
            .unwrap()
            .is_none()
    );
    let mut context = BankContext::default();
    ux.select_prg(&mut context, 1).unwrap();
    assert_eq!(
        ux.cpu_instruction(&mut ux_doc, context, 0x8000)
            .unwrap()
            .unwrap()
            .source
            .get(),
        (HEADER + PRG_BANK) as u64
    );
}

#[test]
fn nes_disassembly_stitches_a_bank_edge_and_rejects_stale_views() {
    let mut bytes = nes_images::homebrew();
    let edge = HEADER + PRG_BANK - 1;
    bytes[edge..edge + 3].copy_from_slice(&[0x20, 0x00, 0xC1]);
    bytes[HEADER + 2 * PRG_BANK - 1] = 0x20;
    let mut document = Document::new(MemorySource::new(bytes));
    let cart = inspect(&mut document, None).unwrap().unwrap().nes.unwrap();
    let edge_row = cart
        .cpu_instruction(&mut document, BankContext::default(), 0xBFFF)
        .unwrap()
        .unwrap();
    assert_eq!(edge_row.instruction.text, "JSR $C100");
    assert_eq!(edge_row.source.get(), edge as u64);
    let tail = cart
        .cpu_instruction(&mut document, BankContext::default(), 0xFFFF)
        .unwrap()
        .unwrap();
    assert_eq!(tail.instruction.status, CpuInstructionStatus::Truncated);
    assert_eq!(tail.instruction.bytes(), &[0x20]);
    document
        .replace_literal(FileOffset::new(8), 1, &[1])
        .unwrap();
    assert!(
        cart.cpu_instruction(&mut document, BankContext::default(), 0xC100)
            .is_err()
    );
}

#[test]
fn ines_trainer_trailing_and_truncation_keep_declared_and_backed_sizes_distinct() {
    let mut bytes = nes_images::homebrew();
    bytes[6] |= 4;
    bytes[7] = 0;
    bytes.splice(HEADER..HEADER, vec![0xA5; 512]);
    bytes.extend_from_slice(&[0xFE, 0xED, 0x42]);
    let image = cartridge(bytes.clone());
    let nes = image.nes.unwrap();
    assert_eq!(nes.version, Version::INes);
    assert_eq!(nes.trainer.unwrap().start, 16);
    assert_eq!(nes.trainer.unwrap().available, 512);
    assert_eq!(nes.prg.start, 528);
    assert_eq!(nes.chr.start, (528 + 2 * PRG_BANK) as u64);
    assert_eq!(
        nes.trailing.unwrap().start,
        (528 + 2 * PRG_BANK + CHR_BANK) as u64
    );
    assert_eq!(nes.trailing.unwrap().available, 3);
    assert!(
        image
            .records
            .iter()
            .any(|record| record.name == "Unexplained trailing bytes")
    );

    bytes.truncate(HEADER + 512 + PRG_BANK + 7);
    let image = cartridge(bytes);
    let nes = image.nes.unwrap();
    assert_eq!(nes.prg.declared, (2 * PRG_BANK) as u64);
    assert_eq!(nes.prg.available, (PRG_BANK + 7) as u64);
    assert_eq!(nes.chr.available, 0);
    assert!(image.notes.iter().any(|note| note.contains("truncated")));
    assert!(image.records.iter().any(|record| {
        record.name == "PRG-ROM" && record.status == StructureStatus::Unsupported
    }));
}

#[test]
fn uxrom_and_cnrom_require_explicit_switch_bank_context() {
    let ux = cartridge(nes_images::uxrom(3));
    let ux = ux.nes.unwrap();
    assert_eq!(ux.profile, MapperProfile::Uxrom);
    let mut context = BankContext::default();
    assert_eq!(ux.cpu(context, 0x8000).status, MappingStatus::Unresolved);
    assert_eq!(ux.cpu(context, 0xC000).bank, Some(2));
    assert_eq!(
        ux.cpu(context, 0xFFFC).file,
        Some(FileOffset::new((HEADER + 3 * PRG_BANK - 4) as u64))
    );
    ux.select_prg(&mut context, 1).unwrap();
    assert_eq!(context.revision, 1);
    assert_eq!(ux.cpu(context, 0x8000).bank, Some(1));
    assert_eq!(ux.cpu(context, 0x8000).status, MappingStatus::Selected);
    assert_eq!(
        ux.cpu(context, 0x8000).file,
        Some(FileOffset::new((HEADER + PRG_BANK) as u64))
    );
    assert!(ux.select_prg(&mut context, 3).is_err());
    assert_eq!(context.prg, Some(1));

    let cn = cartridge(nes_images::cnrom(2));
    let cn = cn.nes.unwrap();
    assert_eq!(cn.profile, MapperProfile::Cnrom);
    let mut context = BankContext::default();
    assert_eq!(cn.ppu(context, 0).status, MappingStatus::Unresolved);
    cn.select_chr(&mut context, 1).unwrap();
    assert_eq!(
        cn.ppu(context, 0).file,
        Some(FileOffset::new((HEADER + 2 * PRG_BANK + CHR_BANK) as u64))
    );
    assert_eq!(cn.ppu(context, 0).status, MappingStatus::Selected);
    assert_eq!(cn.cpu(context, 0xC000).status, MappingStatus::Fixed);
    assert!(cn.bank_range(AddressDomain::ChrBank, 2).is_none());

    let mut document = Document::new(MemorySource::new(nes_images::uxrom(3)));
    let image = inspect(&mut document, None).unwrap().unwrap();
    let cart = image.nes.unwrap();
    let vectors = cart
        .vectors(&mut document, BankContext::default())
        .unwrap()
        .unwrap();
    assert_eq!(vectors[0].address, 0x8000);
    assert_eq!(vectors[0].target.status, MappingStatus::Unresolved);
    assert_eq!(vectors[1].address, 0xC000);
    assert_eq!(vectors[1].target.status, MappingStatus::Fixed);
    let mut selected = BankContext::default();
    cart.select_prg(&mut selected, 1).unwrap();
    let vectors = cart.vectors(&mut document, selected).unwrap().unwrap();
    assert_eq!(
        vectors[0].target.file,
        Some(FileOffset::new((HEADER + PRG_BANK) as u64))
    );
}

#[test]
fn nes2_sizes_chr_ram_and_unqualified_legacy_padding_are_honest() {
    let mut exponent = vec![0; HEADER + 3 * PRG_BANK];
    exponent[..4].copy_from_slice(b"NES\x1a");
    exponent[4] = (14 << 2) | 1; // 2^14 * 3 = 48 KiB
    exponent[7] = 8;
    exponent[9] = 0x0F;
    let image = cartridge(exponent);
    let nes = image.nes.unwrap();
    assert_eq!(nes.prg.declared, (3 * PRG_BANK) as u64);
    assert_eq!(nes.profile, MapperProfile::Unqualified);

    let mut extended = vec![0; HEADER];
    extended[..4].copy_from_slice(b"NES\x1a");
    extended[4] = 2;
    extended[7] = 8;
    extended[9] = 1;
    let image = cartridge(extended);
    let nes = image.nes.unwrap();
    assert_eq!(nes.prg.declared, 258 * PRG_BANK as u64);
    assert_eq!(nes.prg.available, 0);
    assert_eq!(nes.chr_ram, None);
    assert_eq!(
        nes.ppu(BankContext::default(), 0).status,
        MappingStatus::Missing
    );

    let mut chr_ram = vec![0; HEADER + PRG_BANK];
    chr_ram[..4].copy_from_slice(b"NES\x1a");
    chr_ram[4] = 1;
    chr_ram[7] = 8;
    chr_ram[11] = 7;
    let image = cartridge(chr_ram);
    let nes = image.nes.unwrap();
    assert_eq!(nes.chr_ram, Some(8192));
    assert_eq!(
        nes.ppu(BankContext::default(), 0).status,
        MappingStatus::Ram
    );

    let mut dirty = nes_images::homebrew();
    dirty[7] = 0;
    dirty[12] = b'D';
    let image = cartridge(dirty);
    let nes = image.nes.unwrap();
    assert!(nes.legacy_padding);
    assert_eq!(nes.mapper, None);
    assert_eq!(nes.profile, MapperProfile::Unqualified);
    assert_eq!(
        nes.cpu(BankContext::default(), 0xC000).status,
        MappingStatus::Unqualified
    );

    let mut vs_system = nes_images::homebrew();
    vs_system[7] |= 1;
    let image = cartridge(vs_system);
    let nes = image.nes.unwrap();
    assert_eq!(nes.console_label(), "Vs. System (variant not mapped)");
    assert_eq!(nes.profile, MapperProfile::Unqualified);
}

#[test]
fn malformed_magic_and_exponent_overflow_do_not_publish_a_mapping() {
    let mut bad = Document::new(MemorySource::new(b"NES".to_vec()));
    assert!(inspect(&mut bad, None).unwrap().is_none());
    let mut overflow = vec![0; HEADER];
    overflow[..4].copy_from_slice(b"NES\x1a");
    overflow[4] = (63 << 2) | 3;
    overflow[7] = 8;
    overflow[9] = 0x0F;
    let mut document = Document::new(MemorySource::new(overflow));
    assert!(inspect(&mut document, None).is_err());
    assert_eq!(document.generation(), 0);
    assert!(!document.is_dirty());
}

fn homebrew_profile() -> AssetProfile {
    AssetProfile::from_json(include_bytes!("../../../../tests/fixtures/nes-assets.json")).unwrap()
}

#[test]
fn chr_tile_pixel_edit_is_exact_undoable_and_stale_after_revision() {
    let original = nes_images::homebrew();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let (offset, tile) = Tile::read(editor.document_mut(), &cartridge, 0, 0).unwrap();
    assert_eq!(offset, FileOffset::new((HEADER + 2 * PRG_BANK) as u64));
    assert_eq!(tile.pixel(0, 0), Some(1));
    assert_eq!(tile.pixel(7, 0), Some(2));
    assert_eq!(tile.pixel(8, 0), None);
    let preview = TileEdit::preview(editor.document_mut(), &cartridge, 0, 0, 0, 0, 3).unwrap();
    assert_eq!(preview.after().pixel(0, 0), Some(3));
    assert_eq!(preview.after().planes[8], 0x8F);
    assert!(editor.stage_nes_tile_edit(&preview).unwrap());
    assert!(editor.stage_nes_tile_edit(&preview).is_err());
    let mut current = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current[offset.get() as usize + 8], 0x8F);
    assert_eq!(
        &current[..offset.get() as usize],
        &original[..offset.get() as usize]
    );
    assert_eq!(
        &current[offset.get() as usize + 16..],
        &original[offset.get() as usize + 16..]
    );
    editor.dispatch(Command::Undo).unwrap();
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current, original);
    assert!(editor.stage_nes_tile_edit(&preview).is_err());

    let mut readonly = Editor::new(Document::new(MemorySource::new(original)), true);
    readonly.refresh_analysis();
    let cartridge = readonly.executable().unwrap().nes.clone().unwrap();
    let preview = TileEdit::preview(readonly.document_mut(), &cartridge, 0, 0, 0, 0, 3).unwrap();
    assert!(readonly.stage_nes_tile_edit(&preview).is_err());
    assert!(!readonly.document().is_dirty());
}

#[test]
fn explicit_asset_profile_decodes_quadrants_pointers_and_roundtrips_edit() {
    let original = nes_images::homebrew();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let views = homebrew_profile()
        .resolve(editor.document_mut(), &cartridge)
        .unwrap();
    assert_eq!(views.len(), 5);
    assert_eq!(
        views[0]
            .nametable_cell(editor.document_mut(), 0, 0)
            .unwrap()
            .palette,
        0
    );
    assert_eq!(
        views[0]
            .nametable_cell(editor.document_mut(), 2, 0)
            .unwrap()
            .palette,
        1
    );
    assert_eq!(
        views[0]
            .nametable_cell(editor.document_mut(), 0, 2)
            .unwrap()
            .palette,
        2
    );
    assert_eq!(
        views[0]
            .nametable_cell(editor.document_mut(), 2, 2)
            .unwrap()
            .palette,
        3
    );
    assert_eq!(
        views[0]
            .nametable_cell(editor.document_mut(), 0, 0)
            .unwrap()
            .tile,
        1
    );
    assert_eq!(
        &views[1].read(editor.document_mut()).unwrap()[..4],
        &[0x0F, 1, 0x11, 0x21]
    );
    let pointers = views[2]
        .pointer_targets(editor.document_mut(), &cartridge, BankContext::default())
        .unwrap();
    assert_eq!(
        pointers[0].file,
        Some(FileOffset::new((HEADER + PRG_BANK + 0x500) as u64))
    );
    let other_context = BankContext {
        revision: 1,
        ..BankContext::default()
    };
    assert!(
        views[2]
            .pointer_targets(editor.document_mut(), &cartridge, other_context)
            .is_err()
    );
    assert_eq!(views[3].read(editor.document_mut()).unwrap(), b"HELLO\0");
    let preview = views[3]
        .preview_byte(editor.document_mut(), 1, b'A')
        .unwrap();
    assert_eq!(preview.before(), b'E');
    assert!(editor.stage_nes_asset_edit(&preview).unwrap());
    assert!(views[3].read(editor.document_mut()).is_err());
    assert!(editor.stage_nes_asset_edit(&preview).is_err());
    editor.dispatch(Command::Undo).unwrap();
    let mut current = vec![0; original.len()];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current, original);

    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    assert!(
        homebrew_profile()
            .resolve(editor.document_mut(), &cartridge)
            .is_ok()
    );
    let mut missing = homebrew_profile();
    missing.resources[0].prg_bank = 3;
    assert!(missing.resolve(editor.document_mut(), &cartridge).is_err());
    let mut wrong_identity = homebrew_profile();
    wrong_identity.identity.marker_bytes[0] = b'X';
    assert!(
        wrong_identity
            .resolve(editor.document_mut(), &cartridge)
            .is_err()
    );
    let mut outside = homebrew_profile();
    outside.resources[0].bank_offset = 16380;
    assert!(outside.resolve(editor.document_mut(), &cartridge).is_err());
}

#[test]
fn reviewed_header_edits_preserve_geometry_and_reject_cross_field_changes() {
    let original = nes_images::homebrew();
    let mut editor = Editor::new(Document::new(MemorySource::new(original.clone())), false);
    editor.refresh_analysis();
    let cart = editor.executable().unwrap().nes.clone().unwrap();
    let edit =
        HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Mirroring, 0).unwrap();
    assert_eq!(edit.offset(), FileOffset::new(6));
    assert_eq!(edit.before(), 1);
    assert_eq!(edit.after(), 0);
    assert!(editor.stage_nes_header_edit(&edit).unwrap());
    editor.refresh_analysis();
    assert_eq!(
        editor.executable().unwrap().nes.as_ref().unwrap().prg.start,
        16
    );
    assert_eq!(
        editor.executable().unwrap().nes.as_ref().unwrap().mapper,
        Some(0)
    );
    assert!(editor.stage_nes_header_edit(&edit).is_err());
    editor.dispatch(Command::Undo).unwrap();
    let mut header = [0; 16];
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut header)
        .unwrap();
    assert_eq!(&header, &original[..16]);
    editor.refresh_analysis();
    let cart = editor.executable().unwrap().nes.clone().unwrap();
    assert!(HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Timing, 3).is_ok());
    assert!(HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Timing, 4).is_err());
    assert!(
        HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Battery, 1).is_err()
    );
    let mut four_screen = original;
    four_screen[6] |= 8;
    let mut document = Document::new(MemorySource::new(four_screen));
    let image = inspect(&mut document, None).unwrap().unwrap();
    assert!(
        HeaderEdit::preview(
            &mut document,
            image.nes.as_ref().unwrap(),
            HeaderEditField::Mirroring,
            0
        )
        .is_err()
    );
}

#[test]
fn nes_equal_generation_replacement_and_bank_round_trip_retire_previews() {
    let image = nes_images::cnrom(2);
    let mut editor = Editor::new(Document::new(MemorySource::new(image.clone())), false);
    editor.select_nes_chr_bank(0).unwrap();
    let snap = editor.nes_snapshot().unwrap();
    let cart = snap.cartridge.clone();
    let edit = TileEdit::preview(editor.document_mut(), &cart, 0, 0, 1, 2, 1).unwrap();
    editor.select_nes_chr_bank(0).unwrap();
    assert!(snap.is_current(&editor));
    editor.select_nes_chr_bank(1).unwrap();
    editor.select_nes_chr_bank(0).unwrap();
    assert!(!snap.is_current(&editor));
    assert!(editor.stage_nes_tile_edit(&edit).is_err());
    assert!(!editor.is_editing());
    assert!(!editor.document_mut().undo().unwrap());
    *editor.document_mut() = Document::new(MemorySource::new(image));
    assert_eq!(cart.generation, editor.document().generation());
    assert!(
        cart.vectors(editor.document_mut(), BankContext::default())
            .is_err()
    );
    assert!(
        cart.cpu_instruction(editor.document_mut(), BankContext::default(), 0xc000)
            .is_err()
    );
    assert!(Tile::read(editor.document_mut(), &cart, 0, 0).is_err());
    assert!(
        HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Mirroring, 1).is_err()
    );
    editor.refresh_analysis();
    assert_eq!(editor.nes_bank_context(), BankContext::default());
    assert!(!editor.document().is_dirty());
}

#[test]
fn nes_snapshot_tracks_logical_bytes_and_profile_navigation() {
    let original = nes_images::homebrew();
    let mut editor = Editor::new(Document::new(MemorySource::new(original)), false);
    let initial = editor.nes_snapshot().unwrap();
    assert!(
        initial
            .resolve(&editor, "nes.resource.message", false)
            .is_err()
    );
    let views = editor.set_nes_profile(homebrew_profile()).unwrap();
    assert!(!initial.is_current(&editor));
    let before = editor.nes_snapshot().unwrap();
    let lines = editor.image_lines(FileOffset::new(0));
    assert!(
        lines.contains("nes-source 19504 2 19504 0 nes.pointer.pointers.0"),
        "{lines}"
    );
    assert!(
        lines.contains("nes-target cpu 50432 1 17680 fixed nes.pointer.pointers.0"),
        "{lines}"
    );
    let pointer = "nes.pointer.pointers.0";
    assert_eq!(
        before
            .resolve(&editor, pointer, false)
            .unwrap()
            .offset
            .get(),
        0x4c30
    );
    assert_eq!(
        before.resolve(&editor, pointer, true).unwrap().offset.get(),
        0x4510
    );
    assert_eq!(
        before
            .resolve(&editor, "nes.attributes.nametable", false)
            .unwrap()
            .offset
            .get(),
        0x4bd0
    );
    let edit = views[3]
        .preview_byte(editor.document_mut(), 1, b'A')
        .unwrap();
    assert!(editor.stage_nes_asset_edit(&edit).unwrap());
    let staged = editor.nes_snapshot().unwrap();
    let source = staged
        .records
        .iter()
        .find(|r| r.id == "nes.resource.message")
        .unwrap()
        .source
        .unwrap();
    assert_eq!(source.raw, Some(FileOffset::new(0x4510)));
    assert!(source.modified);
    let lines = editor.image_lines(FileOffset::new(0));
    assert!(
        lines.contains("nes-source 17680 6 17680 1 nes.resource.message"),
        "{lines}"
    );
    assert!(before.resolve(&editor, pointer, true).is_err());
    editor.dispatch(Command::Undo).unwrap();
    assert!(!before.is_current(&editor));
    assert!(staged.resolve(&editor, pointer, false).is_err());
    assert!(editor.stage_nes_asset_edit(&edit).is_err());
    editor.dispatch(Command::Redo).unwrap();
    assert!(editor.document().is_dirty());
    editor
        .document_mut()
        .insert(FileOffset::new(0x100), &[0])
        .unwrap();
    let moved = editor.nes_snapshot().unwrap();
    let source = |id: &str| {
        moved
            .records
            .iter()
            .find(|r| r.id == id)
            .unwrap()
            .source
            .unwrap()
    };
    assert_eq!(source("nes.prg.bank.0").raw, None);
    assert!(source("nes.prg.bank.0").modified);
    assert_eq!(source("nes.chr.bank.0").raw.unwrap().get(), 0x800f);
    assert_eq!(source("nes.chr.bank.0").logical.get(), 0x8010);
    assert!(moved.profile.is_none());
}

#[test]
fn nes_rle_transform_keeps_source_and_never_guesses_an_inverse() {
    let mut editor = Editor::new(
        Document::new(MemorySource::new(nes_images::homebrew())),
        false,
    );
    let views = editor.set_nes_profile(homebrew_profile()).unwrap();
    let runs = &views[4];
    assert_eq!(
        runs.read(editor.document_mut()).unwrap(),
        [3, 65, 2, 66, 1, 67]
    );
    assert_eq!(runs.decoded(editor.document_mut()).unwrap(), b"AAABBC");
    assert!(runs.preview_byte(editor.document_mut(), 0, 4).is_err());
    for (encoded_length, decoded_length) in [(6, 1025), (5, 6), (6, 5), (6, 7)] {
        let mut bad = homebrew_profile();
        bad.resources[4].kind = super::nes::AssetKind::RlePairs {
            encoded_length,
            decoded_length,
        };
        assert!(editor.set_nes_profile(bad).is_err());
        assert_eq!(editor.nes_profile(), Some(&homebrew_profile()));
    }
    assert!(editor.header_field_target(4).is_err());
    assert!(!editor.document_mut().undo().unwrap());
    assert!(!editor.is_editing());
    let mut invalid = nes_images::homebrew();
    invalid[0x4610] = 0;
    *editor.document_mut() = Document::new(MemorySource::new(invalid));
    assert!(editor.set_nes_profile(homebrew_profile()).is_err());
    assert!(editor.nes_profile().is_none());
}

#[test]
fn nes_diagnostics_exclude_unknown_layouts_and_keep_partial_vector_words() {
    let mut legacy = nes_images::uxrom(3);
    legacy[7..16].copy_from_slice(b"DiskDude!");
    let image = cartridge(legacy);
    assert!(image.notes.iter().any(|note| note.contains("DiskDude")));
    let cart = image.nes.unwrap();
    assert_eq!(cart.mapper, None);
    assert_eq!(cart.prg_ram, None);
    assert_eq!(cart.timing, None);
    let mut invalid = nes_images::homebrew();
    invalid[10] |= 0x70;
    invalid[15] = 0x80;
    invalid.truncate(HEADER + 2 * PRG_BANK - 2);
    let image = cartridge(invalid);
    assert!(image.notes.iter().any(|note| note.contains("NVRAM")));
    assert!(image.notes.iter().any(|note| note.contains("Reserved")));
    let vectors = image.nes.unwrap().vector_entries(BankContext::default());
    assert_eq!(vectors[1].unwrap().address, 0xc100);
    assert!(vectors[2].is_none());
    assert_eq!(
        cartridge(nes_images::cnrom(5)).nes.unwrap().profile,
        MapperProfile::Unqualified
    );
}

#[test]
fn nes_pixel_source_uses_both_rows_and_the_exact_bit() {
    for y in 0..8 {
        for x in 0..8 {
            let at = Tile::pixel_source(FileOffset::new(0x8010), x, y).unwrap();
            assert_eq!(at.low.get(), 0x8010 + u64::from(y));
            assert_eq!(at.high.get(), 0x8018 + u64::from(y));
            assert_eq!(at.mask, 1 << (7 - x));
        }
    }
    assert!(Tile::pixel_source(FileOffset::new(u64::MAX - 7), 0, 0).is_none());
    assert!(Tile::pixel_source(FileOffset::new(0), 8, 0).is_none());
}

#[test]
fn nes_background_uses_the_declared_table_attribute_and_universal_color() {
    use super::nes::BackgroundSpec;
    let mut image = nes_images::homebrew();
    image[0x4c1c..0x4c20].copy_from_slice(&[0x0a, 0x41, 0x12, 0x33]);
    image[0x9020] = 0x80; // tile 1 in the second pattern table
    let mut editor = Editor::new(Document::new(MemorySource::new(image)), false);
    let mut profile = homebrew_profile();
    profile.preview_rgb = (0..64).map(|i| [i, 63 - i, 0]).collect();
    profile.backgrounds.push(BackgroundSpec {
        nametable: "nametable".into(),
        palette: "palette".into(),
        chr_bank: 0,
        pattern_table: 1,
    });
    let views = editor.set_nes_profile(profile.clone()).unwrap();
    let cart = editor.executable().unwrap().nes.clone().unwrap();
    let preview = profile
        .background(editor.document_mut(), &cart, "nametable")
        .unwrap()
        .unwrap();
    assert_eq!(preview.pattern_source.get(), 0x9010);
    assert_eq!(preview.palette_source.get(), 0x4c10);
    let cell = views[0]
        .nametable_cell(editor.document_mut(), 2, 2)
        .unwrap();
    assert_eq!(cell.palette, 3);
    assert_eq!(preview.tile(cell.tile).pixel(0, 0), Some(1));
    assert_eq!(preview.tile(cell.tile).pixel(1, 0), Some(0));
    assert_eq!(
        preview.swatches(cell),
        Some([[15, 48, 0], [1, 62, 0], [18, 45, 0], [51, 12, 0]])
    );
    assert!(
        profile
            .background(editor.document_mut(), &cart, "message")
            .unwrap()
            .is_none()
    );
    let current = editor.nes_snapshot().unwrap();
    for invalid in 0..5 {
        let mut bad = profile.clone();
        match invalid {
            0 => bad.preview_rgb.truncate(63),
            1 => bad.backgrounds[0].chr_bank = 1,
            2 => bad.backgrounds[0].pattern_table = 2,
            3 => bad.backgrounds[0].palette = "message".into(),
            _ => bad.backgrounds.push(bad.backgrounds[0].clone()),
        }
        assert!(editor.set_nes_profile(bad).is_err());
        assert!(current.is_current(&editor));
        assert_eq!(editor.nes_profile(), Some(&profile));
    }
}
