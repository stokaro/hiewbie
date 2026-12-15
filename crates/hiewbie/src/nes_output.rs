//! Bounded headless cartridge workflow using the same core model as the TUI.

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::PathBuf;

use hiewbie_core::formats::nes::{
    AssetKind, AssetProfile, BankContext, Cartridge, MapperProfile, Mapping, Tile,
};
use hiewbie_core::{ByteSource, Editor};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct Options {
    pub prg_bank: Option<u64>,
    pub chr_bank: Option<u64>,
    pub cpu: Option<u16>,
    pub disasm: Option<u16>,
    pub ppu: Option<u16>,
    pub tile: Option<u64>,
    pub profile: Option<PathBuf>,
    pub extract: Option<String>,
}

fn load_profile(path: &PathBuf) -> io::Result<AssetProfile> {
    let mut file = File::open(path)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(64 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    AssetProfile::from_json(&bytes).map_err(io::Error::other)
}

fn mapping(output: &mut impl Write, label: &str, value: Mapping) -> io::Result<()> {
    match value.file {
        Some(file) => writeln!(
            output,
            "{label}: {:?} bank {:?} -> FO {:X} ({:?})",
            value.domain,
            value.bank,
            file.get(),
            value.status
        ),
        None => writeln!(
            output,
            "{label}: {:?} bank {:?} -> unavailable ({:?})",
            value.domain, value.bank, value.status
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
        "Mapper: {:?}; submapper: {:?}; qualified profile: {}",
        cartridge.mapper,
        cartridge.submapper,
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
        "RAM: PRG {:?}, PRG NVRAM {:?}, CHR {:?}, CHR NVRAM {:?} bytes",
        cartridge.prg_ram, cartridge.prg_nvram, cartridge.chr_ram, cartridge.chr_nvram
    )?;
    writeln!(
        output,
        "Analyst bank context: PRG {:?}, CHR {:?}; runtime register values are unknown",
        context.prg, context.chr
    )?;
    if cartridge.legacy_padding {
        writeln!(
            output,
            "Legacy nonzero padding: upper mapper bits are uncertain"
        )?;
    }
    Ok(())
}

pub(crate) fn write<S: ByteSource>(
    editor: &mut Editor<S>,
    options: &Options,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let cartridge = editor
        .executable()
        .and_then(|image| image.nes.clone())
        .ok_or_else(|| io::Error::other("current document is not a valid NES cartridge"))?;
    let mut context = BankContext::default();
    if let Some(bank) = options.prg_bank {
        cartridge
            .select_prg(&mut context, bank)
            .map_err(io::Error::other)?;
    }
    if let Some(bank) = options.chr_bank {
        cartridge
            .select_chr(&mut context, bank)
            .map_err(io::Error::other)?;
    }
    let profile = options.profile.as_ref().map(load_profile).transpose()?;
    let views = profile
        .as_ref()
        .map(|profile| {
            profile
                .resolve(editor.document_mut(), &cartridge)
                .map_err(io::Error::other)
        })
        .transpose()?;
    let tile_preview = options
        .tile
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
    let vectors = cartridge
        .vectors(editor.document_mut(), context)
        .map_err(io::Error::other)?;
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
            .and_then(|views| views.iter().find(|view| &view.name == name))
            .ok_or_else(|| io::Error::other("NES profile has no resource with that name"))?;
        return output.write_all(&view.read(editor.document_mut()).map_err(io::Error::other)?);
    }
    write_header(output, &cartridge, context)?;
    if let Some(vectors) = vectors {
        for vector in vectors {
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
                    crate::terminal::escaped_text(&view.name),
                    view.kind.label(),
                    view.bank,
                    view.offset.get(),
                    view.len
                )?;
                match view.kind {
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
