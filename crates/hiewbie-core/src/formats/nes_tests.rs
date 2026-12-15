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
    AssetProfile::from_json(br#"{
      "name":"Independent homebrew fixture",
      "version":1,
      "identity":{"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
        "marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
      "resources":[
        {"name":"nametable","prg_bank":1,"bank_offset":2048,"kind":{"type":"nametable"}},
        {"name":"palette","prg_bank":1,"bank_offset":3072,"kind":{"type":"palette"}},
        {"name":"pointers","prg_bank":1,"bank_offset":3104,"kind":{"type":"pointer_table","entries":3}},
        {"name":"message","prg_bank":1,"bank_offset":1280,"kind":{"type":"text","length":6}}
      ]
    }"#).unwrap()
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
    assert_eq!(preview.after.pixel(0, 0), Some(3));
    assert_eq!(preview.after.planes[8], 0x8F);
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
    assert_eq!(views.len(), 4);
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
    assert_eq!(views[3].read(editor.document_mut()).unwrap(), b"HELLO\0");
    let preview = views[3]
        .preview_byte(editor.document_mut(), 1, b'A')
        .unwrap();
    assert_eq!(preview.before, b'E');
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
    assert_eq!(edit.offset, FileOffset::new(6));
    assert_eq!(edit.before, 1);
    assert_eq!(edit.after, 0);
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
    assert!(HeaderEdit::preview(editor.document_mut(), &cart, HeaderEditField::Timing, 4).is_err());
    let mut four_screen = original;
    four_screen[6] |= 8;
    let image = cartridge(four_screen.clone());
    let mut document = Document::new(MemorySource::new(four_screen));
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
