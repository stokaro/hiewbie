//! The command of the plugin: an index of the cartridge's records in the
//! editor, and answers to a query on the command line.

use std::fmt::Write;

use crate::Source;
use crate::cartridge::{
    Banks, Cartridge, Domain, Image, MapperProfile, Mapping, MappingStatus, Range, Span, Vector,
    Version,
};
use crate::chr::{TILE_BYTES, Tile};
use crate::cpu::{self, CpuInstructionStatus, CpuRow, Opcodes};
use crate::json;
use crate::map;
use crate::profile::{Asset, AssetKind, NametableCell, Profile, Resource};
use crate::text::{escaped, wrapped};

/// The longest row of a report.
const ROW_CHARS: usize = 120;
const INDEX_ROWS: usize = 1000;
/// Instructions of one `disasm=` query.
const DISASSEMBLY_ROWS: usize = 16;

const HEADER_FIELDS: [&str; 16] = [
    "NES.Signature0",
    "NES.Signature1",
    "NES.Signature2",
    "NES.Signature3",
    "NES.PRG-ROM LSB",
    "NES.CHR-ROM LSB",
    "NES.Flags6",
    "NES.Flags7",
    "NES.Mapper/RAM8",
    "NES.Size9",
    "NES.PRG-RAM10",
    "NES.CHR-RAM11",
    "NES.Timing12",
    "NES.Console13",
    "NES.Misc14",
    "NES.Expansion15",
];

/// The report and the data that it derives.
#[derive(Debug, Default)]
pub struct Reply {
    pub text: String,
    pub derived: Vec<u8>,
}

/// What the user asked for.
#[derive(Debug, Default, Eq, PartialEq)]
struct Query {
    /// The records as JSON.
    json: bool,
    /// The facts of the header as text.
    header: bool,
    cpu: Option<u16>,
    ppu: Option<u16>,
    disasm: Option<u16>,
    /// The opcodes that the disassembly knows.
    opcodes: Opcodes,
    tile: Option<u64>,
    /// The 16 bytes of a tile.
    tile_bytes: Option<u64>,
    /// The bytes of a resource, decoded or as stored.
    extract: Option<(String, bool)>,
}

impl Query {
    /// Words with a space between them. The name of a resource may have
    /// spaces of its own, so it takes the rest of the query.
    fn parse(text: &str) -> Result<Self, String> {
        let mut query = Self::default();
        let mut rest = text.trim();
        while !rest.is_empty() {
            for (name, decoded) in [("extract=", false), ("decoded=", true)] {
                if let Some(resource) = rest.strip_prefix(name) {
                    query.extract = Some((resource.to_owned(), decoded));
                    rest = "";
                }
            }
            let (word, after) = rest.split_once(' ').unwrap_or((rest, ""));
            rest = after.trim_start();
            let (name, value) = word.split_once('=').unwrap_or((word, ""));
            let address = || {
                u16::from_str_radix(value, 16)
                    .map_err(|_| format!("{name}= needs an address of up to four hex digits"))
            };
            let index = || {
                value
                    .parse::<u64>()
                    .map_err(|_| format!("{name}= needs a tile number"))
            };
            match name {
                "" => {}
                "json" if value.is_empty() => query.json = true,
                "header" if value.is_empty() => query.header = true,
                "cpu" => query.cpu = Some(address()?),
                "ppu" => query.ppu = Some(address()?),
                "disasm" => query.disasm = Some(address()?),
                "undocumented" if value.is_empty() => query.opcodes = Opcodes::Undocumented,
                "tile" => query.tile = Some(index()?),
                "tile-bytes" => query.tile_bytes = Some(index()?),
                _ => {
                    return Err(
                        "Ask for header, json, cpu=, ppu=, disasm=, undocumented, tile=, tile-bytes=, extract= or decoded="
                            .into(),
                    );
                }
            }
        }
        let outputs = [
            query.json,
            query.tile_bytes.is_some(),
            query.extract.is_some(),
        ];
        if query.opcodes == Opcodes::Undocumented && query.disasm.is_none() {
            return Err("undocumented needs disasm=".into());
        }
        if outputs.into_iter().filter(|asked| *asked).count() > 1 {
            return Err("Ask for json, tile-bytes= or one resource, not for several".into());
        }
        Ok(query)
    }
}

enum Kind<'a> {
    Header,
    Field(&'static str, u8),
    Section(Span),
    Bank(Domain, u64, Span),
    Vector(Vector),
    Resource(&'a Resource),
    Pointer(&'a str, usize, Mapping),
    Attributes(&'a str),
}

struct Record<'a> {
    id: String,
    /// Only bytes of the document. Declared but missing ones form no source.
    source: Option<Range>,
    kind: Kind<'a>,
}

/// A checked cartridge with everything that a query can name.
struct Cart<'a> {
    source: &'a mut dyn Source,
    image: Image,
    banks: Banks,
    profile: Option<&'a Profile>,
    assets: Vec<Asset>,
}

/// Whether the profile describes this cartridge.
pub fn fits(source: &mut dyn Source, profile: &Profile) -> bool {
    Image::read(source).is_ok_and(|image| profile.resolve(source, &image.cartridge).is_ok())
}

pub fn reply(
    source: &mut dyn Source,
    selected: Option<u64>,
    revision: u64,
    query: &str,
    profile: Option<&Profile>,
) -> Reply {
    build(source, selected, revision, query, profile).unwrap_or_else(|error| Reply {
        text: format!("X {error}\n"),
        ..Reply::default()
    })
}

fn build(
    source: &mut dyn Source,
    selected: Option<u64>,
    revision: u64,
    query: &str,
    profile: Option<&Profile>,
) -> Result<Reply, String> {
    let query = Query::parse(query)?;
    let image = Image::read(source)?;
    let assets = match profile {
        Some(profile) => profile.resolve(source, &image.cartridge)?,
        None => Vec::new(),
    };
    let mut cart = Cart {
        banks: map::banks(&image.cartridge, selected),
        source,
        image,
        profile,
        assets,
    };
    if query == Query::default() {
        return Ok(Reply {
            text: cart.index(revision)?,
            ..Reply::default()
        });
    }
    if let Some(index) = query.tile_bytes {
        let (_, _, tile) = cart.tile(index)?;
        return Ok(derived(tile.planes.to_vec()));
    }
    if let Some((name, decoded)) = &query.extract {
        let asset = cart
            .assets
            .iter()
            .find(|asset| asset.name == *name)
            .ok_or("NES profile has no resource with that name")?;
        let bytes = if *decoded {
            asset.decoded(&mut *cart.source)?
        } else {
            asset.read(&mut *cart.source)?
        };
        return Ok(derived(bytes));
    }
    if query.json {
        if revision != 0 {
            return Err("Save the document first: the records name bytes of the file".into());
        }
        let mut bytes = cart.snapshot(revision, &query)?.into_bytes();
        bytes.push(b'\n');
        return Ok(derived(bytes));
    }
    Ok(Reply {
        text: cart.facts(&query)?,
        ..Reply::default()
    })
}

fn derived(bytes: Vec<u8>) -> Reply {
    Reply {
        text: format!("M {} bytes for --extension-output\n", bytes.len()),
        derived: bytes,
    }
}

fn number(value: Option<impl ToString>) -> String {
    value.map_or_else(|| "-".into(), |value| value.to_string())
}

/// A row of plain text. What does not fit goes to further rows, which keep
/// the indentation.
fn line(out: &mut String, text: &str) {
    if text.chars().count() <= ROW_CHARS {
        let _ = writeln!(out, "V {text}");
        return;
    }
    let bare = text.trim_start();
    let indent = text.len() - bare.len();
    let mut rows = wrapped(bare, ROW_CHARS - indent - 2).into_iter();
    let first = rows.next().unwrap_or_default();
    let _ = writeln!(out, "V {:indent$}{first}", "");
    for row in rows {
        let _ = writeln!(out, "V {:1$}{row}", "", indent + 2);
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02X}"))
        .collect::<Vec<_>>()
        .join(" ")
}

fn mapped(label: &str, mapping: Mapping) -> String {
    let bank = number(mapping.bank);
    let status = mapping.status;
    match mapping.file {
        Some(file) => format!("{label}: bank {bank} -> FO {file:X} ({status:?})"),
        None => format!("{label}: bank {bank} -> unavailable ({status:?})"),
    }
}

fn mapping_json(mapping: Mapping) -> String {
    let bus = match mapping.domain {
        Domain::Prg => "cpu",
        Domain::Chr => "ppu",
    };
    json::object([
        ("domain", json::quoted(bus)),
        ("address", mapping.address.to_string()),
        ("bank", json::optional(mapping.bank)),
        ("file", json::optional(mapping.file)),
        ("status", json::quoted(mapping.status.id())),
    ])
}

fn span_json(span: Span) -> String {
    json::object([
        ("start", span.start.to_string()),
        ("declared", span.declared.to_string()),
        ("available", span.available.to_string()),
    ])
}

fn bytes_json(bytes: &[u8]) -> String {
    json::list(bytes.iter().map(ToString::to_string))
}

impl<'a> Cart<'a> {
    fn cartridge(&self) -> &Cartridge {
        &self.image.cartridge
    }

    fn windows(&self) -> [Mapping; 3] {
        let cartridge = self.cartridge();
        [
            cartridge.cpu(self.banks, 0x8000),
            cartridge.cpu(self.banks, 0xC000),
            cartridge.ppu(self.banks, 0),
        ]
    }

    /// The physical bank, the offset and the bytes of a tile in the bank that
    /// the PPU shows.
    fn tile(&mut self, index: u64) -> Result<(u64, u64, Tile), String> {
        let bank = if self.cartridge().switchable() == Some(Domain::Chr) {
            self.banks
                .chr
                .ok_or("select a CNROM CHR bank before viewing a tile")?
        } else {
            0
        };
        let (offset, tile) = Tile::read(&mut *self.source, &self.image.cartridge, bank, index)?;
        Ok((bank, offset, tile))
    }

    fn disassembly(&mut self, start: u16, opcodes: Opcodes) -> Result<Vec<CpuRow>, String> {
        let rows = cpu::rows(
            &mut *self.source,
            &self.image.cartridge,
            self.banks,
            start,
            DISASSEMBLY_ROWS,
            opcodes,
        )?;
        if rows.is_empty() {
            return Err("NES disassembly start has no qualified PRG backing".into());
        }
        Ok(rows)
    }

    fn records(&mut self) -> Result<Vec<Record<'a>>, String> {
        let cartridge = &self.image.cartridge;
        let range = |offset, len| Some(Range { offset, len });
        let mut records = vec![Record {
            id: "nes.header".into(),
            source: range(0, 16),
            kind: Kind::Header,
        }];
        let mut add = |id: String, source, kind| records.push(Record { id, source, kind });
        for (index, (name, value)) in HEADER_FIELDS.into_iter().zip(cartridge.header).enumerate() {
            add(
                format!("nes.header.{index}"),
                range(index as u64, 1),
                Kind::Field(name, value),
            );
        }
        for (id, span) in [
            ("trainer", cartridge.trainer),
            ("prg", Some(cartridge.prg)),
            ("chr", Some(cartridge.chr)),
            ("trailing", cartridge.trailing),
        ] {
            if let Some(span) = span {
                add(format!("nes.{id}"), span.range(), Kind::Section(span));
            }
        }
        for (id, domain) in [("prg", Domain::Prg), ("chr", Domain::Chr)] {
            let section = cartridge.section(domain);
            let unit = domain.unit();
            // The structure list has the same bound.
            for bank in 0..section.declared.div_ceil(unit).min(256) {
                if let Some(span) = section.part(bank, unit) {
                    add(
                        format!("nes.{id}.bank.{bank}"),
                        span.range(),
                        Kind::Bank(domain, bank, span),
                    );
                }
            }
        }
        let vectors = cartridge.vectors(self.banks);
        for (id, vector) in ["nmi", "reset", "irq"].into_iter().zip(vectors) {
            if let Some(vector) = vector {
                add(
                    format!("nes.vector.{id}"),
                    range(vector.source, 2),
                    Kind::Vector(vector),
                );
            }
        }
        let resources = self.profile.map_or(&[][..], |profile| &profile.resources);
        for (resource, asset) in resources.iter().zip(&self.assets) {
            let name = resource.name.as_str();
            add(
                format!("nes.resource.{name}"),
                Some(asset.source),
                Kind::Resource(resource),
            );
            let pointers = asset.pointers(&mut *self.source, cartridge, self.banks)?;
            for (index, target) in pointers.into_iter().enumerate() {
                add(
                    format!("nes.pointer.{name}.{index}"),
                    range(asset.source.offset + index as u64 * 2, 2),
                    Kind::Pointer(name, index, target),
                );
            }
            if asset.kind == AssetKind::Nametable {
                add(
                    format!("nes.attributes.{name}"),
                    range(asset.byte_offset(960)?, 64),
                    Kind::Attributes(name),
                );
            }
        }
        Ok(records)
    }

    /// The records as rows that lead to their bytes.
    fn index(&mut self, revision: u64) -> Result<String, String> {
        let mut out = String::new();
        let cartridge = self.cartridge();
        let _ = writeln!(
            out,
            "V Mapper {}  {}\nV Document {revision}",
            number(cartridge.mapper),
            cartridge.profile.label()
        );
        for window in self.windows() {
            destination(&mut out, window, "");
        }
        out.push_str("V  Bytes  Source\n");
        let mut rows = 6;
        for record in self.records()? {
            let (category, name) = match &record.kind {
                // F8 shows the fields of the header.
                Kind::Field(..) => continue,
                Kind::Header => ("Header", String::new()),
                Kind::Section(_) => (
                    match record.id.as_str() {
                        "nes.prg" => "PRG-ROM",
                        "nes.chr" => "CHR-ROM",
                        "nes.trainer" => "Trainer",
                        _ => "Trailing data",
                    },
                    String::new(),
                ),
                Kind::Bank(Domain::Prg, bank, _) => ("PRG bank", bank.to_string()),
                Kind::Bank(Domain::Chr, bank, _) => ("CHR bank", bank.to_string()),
                Kind::Vector(vector) => (
                    "Vector",
                    match vector.name {
                        "NMI" => "nmi",
                        "Reset" => "reset",
                        _ => "irq",
                    }
                    .into(),
                ),
                Kind::Resource(resource) => ("Asset", resource.name.clone()),
                Kind::Pointer(table, index, _) => ("Pointer", format!("{table}.{index}")),
                Kind::Attributes(nametable) => ("Attributes", (*nametable).to_owned()),
            };
            if rows >= INDEX_ROWS - 2 {
                out.push_str(
                    "V Index shortened. Ask for json on the command line for all records\n",
                );
                break;
            }
            let title = format!("{category} {name:.46}");
            match record.source {
                Some(Range { offset, len }) => {
                    let block = matches!(
                        record.kind,
                        Kind::Bank(..) | Kind::Resource(_) | Kind::Attributes(_)
                    );
                    let command = if block {
                        "block.select-file-range"
                    } else {
                        "view.set-mode=hex"
                    };
                    let _ = writeln!(out, "C {offset} {len} {command} {len:>6}  {title}");
                }
                None => {
                    let _ = writeln!(out, "V {title}   missing");
                }
            }
            rows += 1;
            if let Kind::Vector(Vector { target, .. }) | Kind::Pointer(_, _, target) = record.kind {
                destination(&mut out, target, &title);
                rows += 1;
            }
        }
        Ok(out)
    }

    /// The facts of the header, the vectors and the resources, and what the
    /// query names.
    fn facts(&mut self, query: &Query) -> Result<String, String> {
        let mut out = String::new();
        let out = &mut out;
        let tile = match query.tile {
            Some(index) => Some((index, self.tile(index)?)),
            None => None,
        };
        let disassembly = match query.disasm {
            Some(start) => self.disassembly(start, query.opcodes)?,
            None => Vec::new(),
        };
        self.header(out);
        for note in &self.image.notes {
            line(out, &format!("Note: {note}"));
        }
        let vectors = self.cartridge().vectors(self.banks);
        if vectors.iter().all(Option::is_none) {
            line(
                out,
                "Vectors: source bytes unavailable or mapper unqualified",
            );
        }
        for vector in vectors.into_iter().flatten() {
            let label = format!(
                "{} vector FO {:X} -> CPU ${:04X}",
                vector.name, vector.source, vector.address
            );
            line(out, &mapped(&label, vector.target));
        }
        if let Some(address) = query.cpu {
            let mapping = self.cartridge().cpu(self.banks, address);
            line(out, &mapped(&format!("CPU ${address:04X}"), mapping));
        }
        if !disassembly.is_empty() {
            line(out, "2A03 linear disassembly (data is not inferred):");
        }
        for row in disassembly {
            let instruction = &row.instruction;
            let target = row.target.map_or_else(String::new, |target| {
                target.file.map_or_else(
                    || format!(" -> {:?}", target.status),
                    |file| format!(" -> FO {file:X} ({:?})", target.status),
                )
            });
            line(
                out,
                &format!(
                    "  CPU ${:04X} FO {:X} {:<8} {}{target}",
                    instruction.address,
                    row.source,
                    hex(instruction.bytes()),
                    instruction.text
                ),
            );
        }
        if let Some(address) = query.ppu {
            let mapping = self.cartridge().ppu(self.banks, address);
            line(out, &mapped(&format!("PPU ${address:04X}"), mapping));
        }
        if let Some((index, (bank, offset, tile))) = tile {
            line(
                out,
                &format!("CHR tile {index} in physical bank {bank}: FO {offset:X}+{TILE_BYTES:X}"),
            );
            line(out, "Color indices (0..3; no palette inferred):");
            for y in 0..8 {
                let row: String = (0..8)
                    .map(|x| char::from(b'0' + tile.pixel(x, y).unwrap_or(0)))
                    .collect();
                line(out, &row);
            }
            line(out, &format!("Bitplanes: {}", hex(&tile.planes)));
        }
        self.resources(out)?;
        Ok(std::mem::take(out))
    }

    fn header(&self, out: &mut String) {
        let cartridge = self.cartridge();
        let section = |name: &str, span: Span, unit: &str, domain| {
            format!(
                "{name}: FO {:X}, declared {}, available {}, {unit} banks {}",
                span.start,
                span.declared,
                span.available,
                cartridge.bank_count(domain)
            )
        };
        line(
            out,
            &format!("NES cartridge: {}", cartridge.version.label()),
        );
        line(
            out,
            &format!(
                "Mapper: {}  Submapper: {}  Profile: {}",
                number(cartridge.mapper),
                number(cartridge.submapper),
                cartridge.profile.label()
            ),
        );
        line(
            out,
            &format!(
                "Mirroring: {}; battery: {}; console: {}; timing: {}",
                cartridge.mirroring.label(),
                cartridge.battery,
                cartridge.console_label(),
                cartridge.timing_label()
            ),
        );
        line(
            out,
            &section("PRG-ROM", cartridge.prg, "16 KiB", Domain::Prg),
        );
        line(
            out,
            &section("CHR-ROM", cartridge.chr, "8 KiB", Domain::Chr),
        );
        if let Some(trainer) = cartridge.trainer {
            line(
                out,
                &format!(
                    "Trainer: FO {:X}, declared {}, available {}",
                    trainer.start, trainer.declared, trainer.available
                ),
            );
        }
        if let Some(trailing) = cartridge.trailing {
            line(
                out,
                &format!(
                    "Trailing: FO {:X}, available {} (opaque)",
                    trailing.start, trailing.available
                ),
            );
        }
        line(
            out,
            &format!(
                "RAM: PRG {}, PRG NVRAM {}, CHR {}, CHR NVRAM {} bytes (- means undeclared)",
                number(cartridge.prg_ram),
                number(cartridge.prg_nvram),
                number(cartridge.chr_ram),
                number(cartridge.chr_nvram)
            ),
        );
        line(
            out,
            &format!(
                "Analyst bank selection: PRG {}, CHR {} (- means no selection)",
                number(self.banks.prg),
                number(self.banks.chr)
            ),
        );
        if cartridge.legacy_padding {
            line(
                out,
                "Legacy nonzero padding: upper mapper bits are uncertain",
            );
        }
    }

    fn resources(&mut self, out: &mut String) -> Result<(), String> {
        let Some(profile) = self.profile else {
            line(
                out,
                "Assets: no profile selected; no game-specific resources inferred",
            );
            return Ok(());
        };
        line(
            out,
            &format!(
                "Explicit asset profile: {} ({} resources)",
                escaped(&profile.name),
                self.assets.len()
            ),
        );
        if let Some(colors) = profile.preview_palette {
            let colors = colors
                .map(|[red, green, blue]| format!("#{red:02X}{green:02X}{blue:02X}"))
                .join(" ");
            line(out, &format!("Analyst preview palette: {colors}"));
        }
        for asset in &self.assets {
            line(
                out,
                &format!(
                    "  {} | {} | PRG bank {} | FO {:X}+{:X}",
                    escaped(&asset.name),
                    asset.kind.label(),
                    asset.bank,
                    asset.source.offset,
                    asset.source.len
                ),
            );
            let bytes = asset.shown(&mut *self.source)?;
            match &asset.kind {
                AssetKind::Nametable => {
                    if let Some(cell) = NametableCell::read(&bytes, 0, 0) {
                        line(
                            out,
                            &format!(
                                "    Cell (0,0): tile {}, palette selector {}",
                                cell.tile, cell.palette
                            ),
                        );
                    }
                }
                AssetKind::Palette => {
                    line(out, &format!("    Raw palette indices: {}", hex(&bytes)));
                }
                AssetKind::PointerTable { .. } => {
                    let targets =
                        asset.pointers(&mut *self.source, &self.image.cartridge, self.banks)?;
                    for (index, target) in targets.into_iter().enumerate() {
                        let label = format!("    Pointer {index}: CPU ${:04X}", target.address);
                        line(out, &mapped(&label, target));
                    }
                }
                AssetKind::RlePairs { .. } => line(
                    out,
                    &format!(
                        "    Decoded {} bytes: {:02X?}",
                        bytes.len(),
                        &bytes[..bytes.len().min(32)]
                    ),
                ),
                AssetKind::Text { .. } => line(
                    out,
                    &format!(
                        "    Raw text: {}",
                        escaped(&String::from_utf8_lossy(&bytes))
                    ),
                ),
            }
        }
        Ok(())
    }

    /// Schema 1 of the structured records.
    fn snapshot(&mut self, revision: u64, query: &Query) -> Result<String, String> {
        let windows = self.windows();
        let mut fields = vec![
            ("schema", "1".to_owned()),
            ("cartridge", self.cartridge_json(revision)),
            (
                "context",
                json::object([
                    (
                        "revision",
                        [
                            self.banks.prg.is_some(),
                            self.banks.chr.is_some(),
                            self.profile.is_some(),
                        ]
                        .into_iter()
                        .filter(|selected| *selected)
                        .count()
                        .to_string(),
                    ),
                    ("prg", json::optional(self.banks.prg)),
                    ("chr", json::optional(self.banks.chr)),
                ]),
            ),
            ("windows", json::list(windows.map(mapping_json))),
            ("profile", json::optional(self.profile.map(Profile::json))),
            (
                "notes",
                json::list(self.image.notes.iter().map(|note| json::quoted(note))),
            ),
        ];
        let records = self.records()?;
        fields.push((
            "records",
            json::list(records.iter().map(|record| record.json(&windows))),
        ));
        if let Some(address) = query.cpu {
            let mapping = self.cartridge().cpu(self.banks, address);
            fields.push(("cpu", mapping_json(mapping)));
        }
        if let Some(address) = query.ppu {
            let mapping = self.cartridge().ppu(self.banks, address);
            fields.push(("ppu", mapping_json(mapping)));
        }
        if let Some(start) = query.disasm {
            let rows = self.disassembly(start, query.opcodes)?;
            fields.push(("disassembly", json::list(rows.iter().map(instruction_json))));
        }
        if let Some(index) = query.tile {
            let (bank, offset, tile) = self.tile(index)?;
            fields.push((
                "tile",
                json::object([
                    (
                        "id",
                        json::quoted(&format!("nes.chr.bank.{bank}.tile.{index}")),
                    ),
                    ("bank", bank.to_string()),
                    ("index", index.to_string()),
                    ("logical", offset.to_string()),
                    ("planes", bytes_json(&tile.planes)),
                ]),
            ));
        }
        Ok(json::object(fields))
    }

    fn cartridge_json(&self, revision: u64) -> String {
        let cartridge = self.cartridge();
        let version = match cartridge.version {
            Version::INes => "ines",
            Version::Nes2 => "nes2",
        };
        let board = match cartridge.profile {
            MapperProfile::Nrom => "nrom",
            MapperProfile::Uxrom => "uxrom",
            MapperProfile::Cnrom => "cnrom",
            MapperProfile::Unqualified => "unqualified",
        };
        let mirroring = cartridge.mirroring.label().replace('-', "_");
        json::object([
            ("header", bytes_json(&cartridge.header)),
            ("generation", revision.to_string()),
            ("version", json::quoted(version)),
            ("mapper", json::optional(cartridge.mapper)),
            ("submapper", json::optional(cartridge.submapper)),
            ("profile", json::quoted(board)),
            ("mirroring", json::quoted(&mirroring)),
            ("battery", cartridge.battery.to_string()),
            ("console", cartridge.console.to_string()),
            ("timing", json::optional(cartridge.timing)),
            ("prg_ram", json::optional(cartridge.prg_ram)),
            ("prg_nvram", json::optional(cartridge.prg_nvram)),
            ("chr_ram", json::optional(cartridge.chr_ram)),
            ("chr_nvram", json::optional(cartridge.chr_nvram)),
            ("trainer", json::optional(cartridge.trainer.map(span_json))),
            ("prg", span_json(cartridge.prg)),
            ("chr", span_json(cartridge.chr)),
            (
                "trailing",
                json::optional(cartridge.trailing.map(span_json)),
            ),
            (
                "miscellaneous_roms",
                json::optional(cartridge.miscellaneous_roms),
            ),
            ("legacy_padding", cartridge.legacy_padding.to_string()),
        ])
    }
}

impl Record<'_> {
    fn json(&self, windows: &[Mapping]) -> String {
        // The command line reads a file as it is on disk, so its offsets are
        // those of the document and no byte is edited.
        let source = self.source.map(|range| {
            json::object([
                ("logical", range.offset.to_string()),
                ("len", range.len.to_string()),
                ("raw", range.offset.to_string()),
                ("modified", "false".into()),
            ])
        });
        let mut fields = vec![
            ("id", json::quoted(&self.id)),
            ("source", json::optional(source)),
        ];
        let kind = match &self.kind {
            Kind::Header => "header",
            Kind::Field(name, value) => {
                fields.extend([("name", json::quoted(name)), ("value", value.to_string())]);
                "field"
            }
            Kind::Section(span) => {
                fields.push(("span", span_json(*span)));
                "section"
            }
            Kind::Bank(domain, bank, span) => {
                let shown = windows
                    .iter()
                    .filter(|window| window.domain == *domain && window.bank == Some(*bank));
                let name = match domain {
                    Domain::Prg => "prg_bank",
                    Domain::Chr => "chr_bank",
                };
                fields.extend([
                    ("domain", json::quoted(name)),
                    ("bank", bank.to_string()),
                    ("span", span_json(*span)),
                    ("windows", json::list(shown.copied().map(mapping_json))),
                ]);
                "bank"
            }
            Kind::Vector(vector) => {
                fields.extend([
                    ("name", json::quoted(vector.name)),
                    ("target", mapping_json(vector.target)),
                ]);
                "vector"
            }
            Kind::Resource(resource) => {
                fields.push(("resource", resource.json()));
                "resource"
            }
            Kind::Pointer(table, index, target) => {
                fields.extend([
                    ("table", json::quoted(table)),
                    ("index", index.to_string()),
                    ("target", mapping_json(*target)),
                ]);
                "pointer"
            }
            Kind::Attributes(nametable) => {
                fields.push(("nametable", json::quoted(nametable)));
                "attributes"
            }
        };
        fields.push(("type", json::quoted(kind)));
        json::object(fields)
    }
}

fn instruction_json(row: &CpuRow) -> String {
    let instruction = &row.instruction;
    let mut bytes = [0; 3];
    bytes[..instruction.bytes().len()].copy_from_slice(instruction.bytes());
    let status = match instruction.status {
        CpuInstructionStatus::Decoded => "decoded",
        CpuInstructionStatus::Unknown => "unknown",
        CpuInstructionStatus::Truncated => "truncated",
    };
    json::object([
        ("source", row.source.to_string()),
        (
            "instruction",
            json::object([
                ("address", instruction.address.to_string()),
                ("len", instruction.len.to_string()),
                ("bytes", bytes_json(&bytes)),
                ("text", json::quoted(&instruction.text)),
                ("status", json::quoted(status)),
                ("branch", json::optional(instruction.branch)),
            ]),
        ),
        ("target", json::optional(row.target.map(mapping_json))),
    ])
}

/// Where a window, a vector or a pointer leads.
fn destination(out: &mut String, mapping: Mapping, title: &str) {
    let (bus, bank) = match mapping.domain {
        Domain::Prg => ("CPU", number(mapping.bank)),
        Domain::Chr => ("PPU", number(mapping.bank)),
    };
    // The command of a row is a word, and its text starts after a space.
    let start = mapping.file.map_or_else(
        || "V".into(),
        |file| format!("C {file} 1 view.set-mode=hex"),
    );
    let status: MappingStatus = mapping.status;
    let _ = writeln!(
        out,
        "{start} {bus} ${:04X}   {} {bank:>3}   {}  {title}",
        mapping.address,
        mapping.domain.label(),
        status.id()
    );
}

#[cfg(test)]
mod tests;
