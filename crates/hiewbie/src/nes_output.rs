//! Bounded headless cartridge workflow using the same core model as the TUI.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use hiewbie_core::formats::nes::{
    AssetKind, AssetProfile, AssetView, BankContext, Cartridge, MapperProfile, Mapping, Tile,
};
use hiewbie_core::{ByteSource, Editor};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Options {
    pub json: bool,
    pub extract_tile: Option<u64>,
    pub decoded: bool,
    pub prg_bank: Option<u64>,
    pub chr_bank: Option<u64>,
    pub cpu: Option<u16>,
    pub disasm: Option<u16>,
    pub ppu: Option<u16>,
    pub tile: Option<u64>,
    pub profile: Option<PathBuf>,
    pub extract: Option<String>,
}

pub(crate) fn load_profile(path: &std::path::Path) -> io::Result<AssetProfile> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    AssetProfile::from_json(&bytes).map_err(io::Error::other)
}

fn number(n: Option<impl ToString>) -> String {
    n.map_or_else(|| "-".to_owned(), |value| value.to_string())
}

fn mapping(output: &mut impl Write, label: &str, value: Mapping) -> io::Result<()> {
    match value.file {
        Some(file) => writeln!(
            output,
            "{label}: bank {} -> FO {:X} ({:?})",
            number(value.bank),
            file.get(),
            value.status
        ),
        None => writeln!(
            output,
            "{label}: bank {} -> unavailable ({:?})",
            number(value.bank),
            value.status
        ),
    }
}

fn write_header(
    output: &mut impl Write,
    cartridge: &Cartridge,
    context: BankContext,
) -> io::Result<()> {
    writeln!(output, "NES cartridge: {}", cartridge.version.label())?;
    writeln!(
        output,
        "Mapper: {}  Submapper: {}  Profile: {}",
        number(cartridge.mapper),
        number(cartridge.submapper),
        cartridge.profile.label()
    )?;
    writeln!(
        output,
        "Mirroring: {}; battery: {}; console: {}; timing: {}",
        cartridge.mirroring.label(),
        cartridge.battery,
        cartridge.console_label(),
        cartridge.timing_label()
    )?;
    writeln!(
        output,
        "PRG-ROM: FO {:X}, declared {}, available {}, 16 KiB banks {}",
        cartridge.prg.start,
        cartridge.prg.declared,
        cartridge.prg.available,
        cartridge.prg_bank_count()
    )?;
    writeln!(
        output,
        "CHR-ROM: FO {:X}, declared {}, available {}, 8 KiB banks {}",
        cartridge.chr.start,
        cartridge.chr.declared,
        cartridge.chr.available,
        cartridge.chr_bank_count()
    )?;
    if let Some(trainer) = cartridge.trainer {
        writeln!(
            output,
            "Trainer: FO {:X}, declared {}, available {}",
            trainer.start, trainer.declared, trainer.available
        )?;
    }
    if let Some(trailing) = cartridge.trailing {
        writeln!(
            output,
            "Trailing: FO {:X}, available {} (opaque)",
            trailing.start, trailing.available
        )?;
    }
    writeln!(
        output,
        "RAM: PRG {}, PRG NVRAM {}, CHR {}, CHR NVRAM {} bytes (- means undeclared)",
        number(cartridge.prg_ram),
        number(cartridge.prg_nvram),
        number(cartridge.chr_ram),
        number(cartridge.chr_nvram)
    )?;
    writeln!(
        output,
        "Analyst bank selection: PRG {}, CHR {} (- means no selection)",
        number(context.prg),
        number(context.chr)
    )?;
    if cartridge.legacy_padding {
        writeln!(
            output,
            "Legacy nonzero padding: upper mapper bits are uncertain"
        )?;
    }
    Ok(())
}

impl Options {
    pub fn context_only(&self) -> bool {
        !self.json
            && !self.decoded
            && self.extract_tile.is_none()
            && self.cpu.is_none()
            && self.disasm.is_none()
            && self.ppu.is_none()
            && self.tile.is_none()
            && self.extract.is_none()
    }
}

pub(crate) fn apply_context<S: ByteSource>(
    editor: &mut Editor<S>,
    options: &Options,
) -> io::Result<Option<Vec<AssetView>>> {
    if let Some(bank) = options.prg_bank {
        editor.select_nes_prg_bank(bank).map_err(io::Error::other)?;
    }
    if let Some(bank) = options.chr_bank {
        editor.select_nes_chr_bank(bank).map_err(io::Error::other)?;
    }
    options
        .profile
        .as_deref()
        .map(|path| {
            editor
                .set_nes_profile(load_profile(path)?)
                .map_err(io::Error::other)
        })
        .transpose()
}

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    options: &Options,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let views = apply_context(editor, options)?;
    let profile = editor.nes_profile().cloned();
    let cartridge = editor
        .executable()
        .and_then(|image| image.nes.clone())
        .ok_or_else(|| {
            io::Error::other(
                editor
                    .analysis_problem()
                    .unwrap_or("current document is not a valid NES cartridge")
                    .to_owned(),
            )
        })?;
    let context = editor.nes_bank_context();
    let tile_preview = options
        .tile
        .or(options.extract_tile)
        .map(|tile_index| {
            if cartridge.profile == MapperProfile::Cnrom
                && cartridge.chr_bank_count() > 1
                && context.chr.is_none()
            {
                return Err(io::Error::other(
                    "select a CNROM CHR bank before viewing a tile",
                ));
            }
            let bank = context.chr.unwrap_or(0);
            let (offset, tile) = Tile::read(editor.document_mut(), &cartridge, bank, tile_index)
                .map_err(io::Error::other)?;
            Ok((tile_index, bank, offset, tile))
        })
        .transpose()?;
    if options.extract_tile.is_some()
        && let Some((_, _, _, tile)) = tile_preview
    {
        return output.write_all(&tile.planes);
    }
    let vectors = cartridge.vector_entries(context);
    let disassembly = options
        .disasm
        .map(|start| {
            let rows = cartridge
                .cpu_rows(editor.document_mut(), context, start, 16)
                .map_err(io::Error::other)?;
            if rows.is_empty() {
                return Err(io::Error::other(
                    "NES disassembly start has no qualified PRG backing",
                ));
            }
            Ok(rows)
        })
        .transpose()?;
    if let Some(name) = &options.extract {
        let view = views
            .as_ref()
            .and_then(|views| views.iter().find(|view| view.name() == name))
            .ok_or_else(|| io::Error::other("NES profile has no resource with that name"))?;
        let bytes = if options.decoded {
            view.decoded(editor.document_mut())
        } else {
            view.read(editor.document_mut())
        };
        return output.write_all(&bytes.map_err(io::Error::other)?);
    }
    if options.json {
        let snapshot = editor.nes_snapshot().map_err(io::Error::other)?;
        let mut data = serde_json::to_value(snapshot).map_err(io::Error::other)?;
        if let Some(cpu) = options.cpu {
            data["cpu"] = serde_json::json!(cartridge.cpu(context, cpu));
        }
        if let Some(ppu) = options.ppu {
            data["ppu"] = serde_json::json!(cartridge.ppu(context, ppu));
        }
        if let Some(rows) = disassembly {
            data["disassembly"] = serde_json::json!(rows);
        }
        if let Some((index, bank, offset, tile)) = tile_preview {
            data["tile"] = serde_json::json!({"id": format!("nes.chr.bank.{bank}.tile.{index}"),
                "bank": bank, "index": index, "logical": offset, "planes": tile.planes});
        }
        serde_json::to_writer(&mut *output, &data).map_err(io::Error::other)?;
        return writeln!(output);
    }
    write_header(output, &cartridge, context)?;
    if let Some(image) = editor.executable() {
        for note in &image.notes {
            writeln!(output, "Note: {note}")?;
        }
    }
    if vectors.iter().any(Option::is_some) {
        for vector in vectors.into_iter().flatten() {
            mapping(
                output,
                &format!(
                    "{} vector FO {:X} -> CPU ${:04X}",
                    vector.name,
                    vector.source.get(),
                    vector.address
                ),
                vector.target,
            )?;
        }
    } else {
        writeln!(
            output,
            "Vectors: source bytes unavailable or mapper unqualified"
        )?;
    }
    if let Some(address) = options.cpu {
        mapping(
            output,
            &format!("CPU ${address:04X}"),
            cartridge.cpu(context, address),
        )?;
    }
    if let Some(rows) = disassembly {
        writeln!(output, "2A03 linear disassembly (data is not inferred):")?;
        for row in rows {
            let bytes = row
                .instruction
                .bytes()
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ");
            let target = row.target.map_or_else(String::new, |target| {
                target.file.map_or_else(
                    || format!(" -> {:?}", target.status),
                    |file| format!(" -> FO {:X} ({:?})", file.get(), target.status),
                )
            });
            writeln!(
                output,
                "  CPU ${:04X} FO {:X} {:<8} {}{}",
                row.instruction.address,
                row.source.get(),
                bytes,
                row.instruction.text,
                target
            )?;
        }
    }
    if let Some(address) = options.ppu {
        mapping(
            output,
            &format!("PPU ${address:04X}"),
            cartridge.ppu(context, address),
        )?;
    }
    if let Some((tile_index, bank, offset, tile)) = tile_preview {
        writeln!(
            output,
            "CHR tile {tile_index} in physical bank {bank}: FO {:X}+10",
            offset.get()
        )?;
        writeln!(output, "Color indices (0..3; no palette inferred):")?;
        for y in 0..8 {
            for x in 0..8 {
                write!(output, "{}", tile.pixel(x, y).unwrap_or(0))?;
            }
            writeln!(output)?;
        }
        writeln!(
            output,
            "Bitplanes: {}",
            tile.planes
                .iter()
                .map(|byte| format!("{byte:02X}"))
                .collect::<Vec<_>>()
                .join(" ")
        )?;
    }
    match (profile, views) {
        (Some(profile), Some(views)) => {
            writeln!(
                output,
                "Explicit asset profile: {} ({} resources)",
                crate::terminal::escaped_text(&profile.name),
                views.len()
            )?;
            if let Some(colors) = profile.preview_palette {
                writeln!(
                    output,
                    "Analyst preview palette: {}",
                    colors
                        .iter()
                        .map(|rgb| format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2]))
                        .collect::<Vec<_>>()
                        .join(" ")
                )?;
            }
            for view in views {
                writeln!(
                    output,
                    "  {} | {} | PRG bank {} | FO {:X}+{:X}",
                    crate::terminal::escaped_text(view.name()),
                    view.kind().label(),
                    view.bank(),
                    view.source().offset.get(),
                    view.source().len
                )?;
                match view.kind() {
                    AssetKind::Nametable => {
                        let cell = view
                            .nametable_cell(editor.document_mut(), 0, 0)
                            .map_err(io::Error::other)?;
                        writeln!(
                            output,
                            "    Cell (0,0): tile {}, palette selector {}",
                            cell.tile, cell.palette
                        )?;
                    }
                    AssetKind::Palette => {
                        let bytes = view.read(editor.document_mut()).map_err(io::Error::other)?;
                        writeln!(
                            output,
                            "    Raw palette indices: {}",
                            bytes
                                .iter()
                                .map(|byte| format!("{byte:02X}"))
                                .collect::<Vec<_>>()
                                .join(" ")
                        )?;
                    }
                    AssetKind::PointerTable { .. } => {
                        let targets = view
                            .pointer_targets(editor.document_mut(), &cartridge, context)
                            .map_err(io::Error::other)?;
                        for (index, target) in targets.into_iter().enumerate() {
                            mapping(
                                output,
                                &format!("    Pointer {index}: CPU ${:04X}", target.address),
                                target,
                            )?;
                        }
                    }
                    AssetKind::RlePairs { .. } => {
                        let decoded = view
                            .decoded(editor.document_mut())
                            .map_err(io::Error::other)?;
                        writeln!(
                            output,
                            "    Decoded {} bytes: {:02X?}",
                            decoded.len(),
                            &decoded[..decoded.len().min(32)]
                        )?;
                    }
                    AssetKind::Text { .. } => {
                        let bytes = view.read(editor.document_mut()).map_err(io::Error::other)?;
                        writeln!(
                            output,
                            "    Raw text: {}",
                            crate::terminal::escaped_text(&String::from_utf8_lossy(&bytes))
                        )?;
                    }
                }
            }
        }
        _ => writeln!(
            output,
            "Assets: no profile selected; no game-specific resources inferred"
        )?,
    }
    Ok(())
}
