//! The contribution points of ADR 0015 without a terminal:
//! `--run-extension FILE.hxe --contribution POINT[:ID]`. The module runs
//! through the same calls, checks and limits as in the editor, and the command
//! prints its checked records. The command line names the module, so its
//! point applies to any file, as a choice by name does in the editor. A
//! failure of the module ends the command with its reason before anything is
//! printed, and no byte changes.

use std::collections::BTreeSet;
use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hiewbie::file::FileSource;
use hiewbie_core::address_map::{
    AddressMap, AddressMaps, ContributedAddressSpace, MAX_MAP_BANKS, MAX_MAP_SLOTS, MapChoice,
};
use hiewbie_core::extensions::{
    AnalysisManifest, Artifact, ContributionPoint, Descriptor, ProposedEdit, ResidentViewKind,
};
use hiewbie_core::format_view::{FormatField, FormatPage, MAX_PAGE_DEPTH};
use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedName, CpuProfile, DELAY_SLOT,
    DecodeMode, DecodeRequest, Decoders, MAX_BATCH_INSTRUCTIONS, StaticTarget, valid_local_id,
};
use hiewbie_core::pixels::PixelGrid;
use hiewbie_core::{Command, Editor, FileOffset, MAX_READ_BYTES, ReferenceListProgress, ViewMode};
use hiewbie_plugin::{
    Given, Plugin, PluginAddressMaps, PluginDecoders, Report, ViewSize, abi2, monotonic,
};
use serde::Serialize;

use super::{
    Approval, EditRow, ExtensionRow, RangeRow, Request, allow_outside, argument_values,
    load_service, write_copy,
};
use crate::extension_run::{self, PendingRun, RunError};
use crate::settings::extension_data;
use crate::startup::FileStartup;
use crate::terminal::escaped_text;

const SCHEMA_VERSION: u32 = 2;
/// Instructions without `--count`, as many as `--nes-disasm` printed.
const DEFAULT_COUNT: usize = 16;
/// The most instructions of one command. Each batch of up to 64 has the
/// decoder's own fuel and time, so this bounds the whole run.
pub(crate) const MAX_COUNT: usize = 1024;
/// The most pages of one walk through a format view.
const MAX_WALK_PAGES: usize = 64;

/// What `--contribution` names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    /// `decoder[:ID]`: the decoder of a `decoder=` line.
    Decoder(Option<String>),
    /// `address-map[:ID]`: the space of the `address-space=` line.
    AddressMap(Option<String>),
    /// `format-view[:PAGE]`: that page, or page 0 and the pages below it.
    FormatView(Option<u16>),
    /// `pixels[:VIEW]`: a `view=` line of the kind `pixels`.
    Pixels(Option<String>),
}

impl Point {
    pub(crate) fn parse(text: &str) -> Result<Self, String> {
        let (point, id) = text
            .split_once(':')
            .map_or((text, None), |(point, id)| (point, Some(id)));
        let local = |id: Option<&str>| match id {
            None => Ok(None),
            Some(id) if valid_local_id(id) => Ok(Some(id.to_owned())),
            Some(id) => Err(format!(
                "--contribution {point}:{} needs an id of 1 to 15 lowercase letters, digits or hyphens",
                escaped_text(id)
            )),
        };
        match point {
            "decoder" => local(id).map(Self::Decoder),
            "address-map" => local(id).map(Self::AddressMap),
            "pixels" => local(id).map(Self::Pixels),
            "format-view" => match id {
                None => Ok(Self::FormatView(None)),
                Some(page) => {
                    let canonical = page == "0" || !page.starts_with('0');
                    page.parse::<u16>()
                        .ok()
                        .filter(|_| canonical && page.bytes().all(|byte| byte.is_ascii_digit()))
                        .map(|page| Self::FormatView(Some(page)))
                        .ok_or_else(|| {
                            "--contribution format-view:PAGE needs a decimal page from 0 to 65535"
                                .to_owned()
                        })
                }
            },
            _ => Err(format!(
                "--contribution needs decoder, address-map, format-view or pixels; {} is none of them",
                escaped_text(point)
            )),
        }
    }

    const fn kind(&self) -> ContributionPoint {
        match self {
            Self::Decoder(_) => ContributionPoint::Decoder,
            Self::AddressMap(_) => ContributionPoint::AddressMap,
            Self::FormatView(_) => ContributionPoint::FormatView,
            Self::Pixels(_) => ContributionPoint::Pixels,
        }
    }

    /// The options that the point takes besides `--json`.
    const fn options(&self) -> &'static [&'static str] {
        match self {
            Self::Decoder(_) => &[
                "--offset",
                "--entry",
                "--end",
                "--address",
                "--count",
                "--references",
                "--bank",
                "--raw",
                "--base",
                "--arch",
                "--cpu",
                "--endian",
            ],
            Self::AddressMap(_) => &["--offset", "--address", "--bank"],
            Self::FormatView(_) => &[
                "--offset",
                "--entry",
                "--end",
                "--extension-field",
                "--extension-copy",
                "--extension-service",
                "--extension-allow",
            ],
            Self::Pixels(_) => &[
                "--offset",
                "--entry",
                "--end",
                "--extension-argument",
                "--extension-service",
                "--extension-allow",
            ],
        }
    }

    /// Refuse the first of `given`, the options on the command line, that
    /// the point does not take.
    pub(crate) fn check_options(&self, given: &[(&str, bool)]) -> Result<(), String> {
        let options = self.options();
        if let Some((flag, _)) = given
            .iter()
            .find(|(flag, present)| *present && !options.contains(flag))
        {
            let (last, first) = options.split_last().unwrap_or((&"", &[]));
            return Err(format!(
                "--contribution {} does not take {flag}; it takes {}, {last} and --json",
                self.kind().name(),
                first.join(", ")
            ));
        }
        Ok(())
    }
}

/// `--contribution` and the options that only it takes.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Contribution {
    pub(crate) point: Point,
    /// `--address`: where the decoder starts, or what to look up in a map.
    pub(crate) address: Option<VirtualAddress>,
    /// A position option chose the file offset.
    pub(crate) positioned: bool,
    /// `--count`, 1 to [`MAX_COUNT`].
    pub(crate) count: Option<usize>,
    /// `--references`: list what refers to the address instead of decoding.
    pub(crate) references: bool,
    /// `--bank SLOT:BANK`, each slot once.
    pub(crate) banks: Vec<(usize, usize)>,
    /// `--extension-field FIELD=VALUE`.
    pub(crate) field: Option<(u16, String)>,
    /// `--arch PLUGIN.DECODER`.
    pub(crate) architecture: Option<ContributedName>,
    /// `--cpu PLUGIN.DECODER.PROFILE`.
    pub(crate) profile: Option<ContributedName>,
}

impl Contribution {
    pub(crate) const fn new(point: Point) -> Self {
        Self {
            point,
            address: None,
            positioned: false,
            count: None,
            references: false,
            banks: Vec::new(),
            field: None,
            architecture: None,
            profile: None,
        }
    }
}

/// `SLOT:BANK` in decimal.
pub(crate) fn parse_bank(text: &str) -> Result<(usize, usize), String> {
    let invalid = || {
        format!(
            "--bank needs SLOT:BANK in decimal, a slot below {MAX_MAP_SLOTS} and a bank below {MAX_MAP_BANKS}"
        )
    };
    let (slot, bank) = text.split_once(':').ok_or_else(invalid)?;
    let number = |text: &str, limit: usize| {
        (!text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit()))
            .then(|| text.parse::<usize>().ok())
            .flatten()
            .filter(|value| *value < limit)
    };
    number(slot, MAX_MAP_SLOTS)
        .zip(number(bank, MAX_MAP_BANKS))
        .ok_or_else(invalid)
}

/// `FIELD=VALUE`: a decimal field number and the value as F3 takes it.
pub(crate) fn parse_field(text: &str) -> Result<(u16, String), String> {
    let (field, value) = text
        .split_once('=')
        .ok_or("--extension-field needs FIELD=VALUE")?;
    let field = field
        .parse::<u16>()
        .ok()
        .filter(|_| field.bytes().all(|byte| byte.is_ascii_digit()))
        .ok_or("--extension-field needs a decimal field number from 0 to 65535")?;
    Ok((field, value.to_owned()))
}

/// Run the point that `contribution` names and print its records.
pub(crate) fn run(
    editor: &mut Editor<FileSource>,
    request: &Request,
    contribution: &Contribution,
    startup: &FileStartup,
    decisions: Option<&Path>,
    data: Option<&Path>,
    output: &mut impl Write,
) -> Result<(), String> {
    let bytes = extension_run::read_artifact(&request.manifest)?;
    let artifact = Artifact::parse(&bytes).map_err(|error| error.to_string())?;
    let Descriptor::Analysis(manifest) = artifact.descriptor else {
        return Err(
            "this .hxe contains data only; --contribution needs a plugin with a contributes= line"
                .into(),
        );
    };
    let point = contribution.point.kind();
    if !manifest.contributions.declares(point) {
        return Err(format!(
            "{} does not contribute {}: its manifest has no contributes={}@1 line",
            manifest.name,
            point.name(),
            point.name()
        ));
    }
    if request.copy.is_some() {
        Approval::of(&manifest, decisions)?.check(&manifest)?;
    }
    let plugin = Arc::new(extension_run::load_module(&bytes, &manifest)?);
    editor
        .dispatch(Command::SetMode(ViewMode::Hex))
        .map_err(|error| error.to_string())?;
    let module = Module {
        manifest: &manifest,
        plugin: &plugin,
        decisions,
        data,
    };
    let records = match &contribution.point {
        Point::Decoder(id) => Records::Decoder(decode(
            editor,
            &module,
            id.as_deref(),
            contribution,
            startup,
        )?),
        Point::AddressMap(id) => {
            Records::AddressMap(map(editor, &module, id.as_deref(), contribution, startup)?)
        }
        Point::FormatView(page) => Records::FormatView(pages(
            editor,
            &module,
            request,
            *page,
            contribution.field.as_ref(),
            startup,
        )?),
        Point::Pixels(id) => {
            Records::Pixels(pixels(editor, &module, request, id.as_deref(), startup)?)
        }
    };
    let result = Output {
        schema_version: SCHEMA_VERSION,
        extension: ExtensionRow::new(&manifest),
        records,
    };
    let written = if request.json {
        serde_json::to_writer_pretty(&mut *output, &result)
            .map_err(io::Error::from)
            .and_then(|()| writeln!(output))
    } else {
        result.write(output)
    };
    match written {
        Err(error) if error.kind() != io::ErrorKind::BrokenPipe => {
            Err(format!("cannot print the extension report: {error}"))
        }
        _ => Ok(()),
    }
}

/// The module of one run.
struct Module<'a> {
    manifest: &'a AnalysisManifest,
    plugin: &'a Arc<Plugin>,
    decisions: Option<&'a Path>,
    data: Option<&'a Path>,
}

impl Module<'_> {
    /// Give the editor the module's address map, as when the module is
    /// loaded, with `choice` and the banks of `--bank`. A map that fails
    /// ends the command.
    fn install_map(
        &self,
        editor: &mut Editor<FileSource>,
        choice: impl FnOnce(&ContributedAddressSpace) -> MapChoice,
        banks: &[(usize, usize)],
    ) -> Result<Option<ContributedAddressSpace>, String> {
        let Some(space) = self.plugin.address_space().cloned() else {
            if banks.is_empty() {
                return Ok(None);
            }
            return Err(format!(
                "--bank needs a module with an address map; {} has none",
                self.manifest.name
            ));
        };
        let maps = PluginAddressMaps::new([Arc::clone(self.plugin)], monotonic)
            .map(|maps| Arc::new(maps) as Arc<dyn AddressMaps>);
        editor.set_address_maps(maps);
        editor
            .dispatch(Command::SetAddressMap(choice(&space)))
            .map_err(|error| error.to_string())?;
        editor.refresh_analysis();
        map_problem(editor)?;
        for &(slot, bank) in banks {
            editor
                .dispatch(Command::SelectBank { slot, bank })
                .map_err(|error| format!("--bank {slot}:{bank}: {error}"))?;
            map_problem(editor)?;
        }
        Ok(Some(space))
    }

    /// Run a started call of the module to its report and keep the private
    /// data it changed, as the editor does.
    fn finish(
        &self,
        run: &mut PendingRun,
        editor: &mut Editor<FileSource>,
        what: &str,
    ) -> Result<Report, String> {
        let mut report = run
            .run(editor, &AtomicBool::new(false), &mut |_| {})
            .map_err(|error| match error {
                RunError::Plugin(rejection) => format!("{what} stopped: {rejection}"),
                other @ RunError::Io(_) => other.to_string(),
            })?
            .ok_or("the extension waits for a decision")?;
        if let Some(kept) = report.stored.take() {
            extension_data::write(self.data, self.manifest, &kept)?;
        }
        Ok(report)
    }

    /// The services that `--extension-service` names.
    fn services(&self, request: &Request) -> Result<Vec<Plugin>, String> {
        let services = request
            .services
            .iter()
            .map(|path| load_service(path))
            .collect::<Result<Vec<_>, _>>()?;
        hiewbie_plugin::services(self.manifest, services.iter())
            .map_err(|error| format!("{error}; give its .hxe file with --extension-service"))?;
        Ok(services)
    }
}

/// Why the address map that applies failed for the document.
fn map_problem(editor: &Editor<FileSource>) -> Result<(), String> {
    match editor.address_map_problem() {
        Some(problem) => Err(problem.to_owned()),
        None => Ok(()),
    }
}

/// Decimal text, as the offsets of schema version 1.
fn decimal(value: u64) -> String {
    value.to_string()
}

/// Hexadecimal digits for an address of `bits` bits.
fn address_digits(bits: u8) -> usize {
    usize::from(bits).div_ceil(4)
}

#[derive(Serialize)]
struct Output<'a> {
    schema_version: u32,
    extension: ExtensionRow<'a>,
    #[serde(flatten)]
    records: Records,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Records {
    Decoder(DecoderRecords),
    AddressMap(MapRecords),
    FormatView(PageRecords),
    Pixels(PixelRecords),
}

#[derive(Serialize)]
struct PointRow {
    point: &'static str,
    version: u16,
    name: String,
    title: String,
}

impl PointRow {
    fn new(point: ContributionPoint, name: String, title: &str) -> Self {
        Self {
            point: point.name(),
            version: 1,
            name,
            title: title.to_owned(),
        }
    }
}

// ---------------------------------------------------------------- decoder

#[derive(Serialize)]
struct DecoderRecords {
    contribution: PointRow,
    /// `<plugin>.<decoder>.<profile>`, or `None` for the decoder's default.
    profile: Option<String>,
    /// The file's header selected the profile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    profile_from_header: bool,
    address_bits: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    instructions: Option<Vec<InstructionRow>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    references: Option<ReferenceRows>,
    /// Why decoding ended: `count`, `file`, `address_space` or `map_range`.
    /// A search for references ends with `count`, `file` or `incomplete`.
    end: &'static str,
    #[serde(skip)]
    profile_title: Option<String>,
    #[serde(skip)]
    longest: u8,
}

#[derive(Serialize)]
struct ReferenceRows {
    /// The address that the rows refer to.
    target: String,
    rows: Vec<ReferenceRow>,
    /// Which parts of the file the search could not check.
    #[serde(skip_serializing_if = "Option::is_none")]
    incomplete_reason: Option<String>,
    #[serde(skip)]
    value: u64,
}

#[derive(Serialize)]
struct ReferenceRow {
    offset: String,
    address: String,
    kind: String,
    /// The bytes in hexadecimal.
    bytes: String,
    #[serde(skip)]
    values: (u64, u64),
}

#[derive(Serialize)]
struct InstructionRow {
    offset: String,
    address: String,
    length: usize,
    /// The bytes in hexadecimal.
    bytes: String,
    status: &'static str,
    text: String,
    /// The instruction runs before the branch in front of it takes effect.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    delay_slot: bool,
    operands: Vec<OperandRow>,
    targets: Vec<TargetRow>,
    #[serde(skip)]
    values: (u64, u64),
}

#[derive(Serialize)]
struct OperandRow {
    start: usize,
    end: usize,
    role: &'static str,
}

#[derive(Serialize)]
struct TargetRow {
    kind: &'static str,
    address: String,
    /// The decoder of the code there when the target switches it.
    #[serde(skip_serializing_if = "Option::is_none")]
    decoder: Option<String>,
    #[serde(skip)]
    value: u64,
}

/// Why decoding ended before the count.
#[derive(Clone, Copy)]
enum End {
    Count,
    File,
    AddressSpace,
    MapRange,
    Incomplete,
}

impl End {
    const fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::File => "file",
            Self::AddressSpace => "address_space",
            Self::MapRange => "map_range",
            Self::Incomplete => "incomplete",
        }
    }
}

/// The decoder that `decoder:ID` or `--arch` names, or `claimed`, the one
/// whose `machine=` line claims the file, or the only one.
fn architecture<'a>(
    plugin: &'a Plugin,
    manifest: &AnalysisManifest,
    id: Option<&str>,
    named: Option<ContributedName>,
    claimed: Option<ContributedName>,
) -> Result<&'a ContributedArchitecture, String> {
    let declared = plugin.architectures();
    let list = || {
        declared
            .iter()
            .map(|architecture| architecture.name.local().to_owned())
            .collect::<Vec<_>>()
            .join(", ")
    };
    if let Some(named) = named {
        if named.plugin() != manifest.id {
            return Err(format!(
                "--arch {named} names a decoder of {}, not of {}",
                named.plugin(),
                manifest.id
            ));
        }
        if id.is_some_and(|id| id != named.local()) {
            return Err(format!(
                "--contribution decoder:{} and --arch {named} name different decoders",
                id.unwrap_or_default()
            ));
        }
    }
    match id
        .or(named.as_ref().map(ContributedName::local))
        .or(claimed.as_ref().map(ContributedName::local))
    {
        Some(local) => declared
            .iter()
            .find(|architecture| architecture.name.local() == local)
            .ok_or_else(|| {
                format!(
                    "{} has no decoder {local}; its decoders are {}",
                    manifest.name,
                    list()
                )
            }),
        None => match declared {
            [only] => Ok(only),
            _ => Err(format!(
                "{} declares the decoders {}; name one with --contribution decoder:ID",
                manifest.name,
                list()
            )),
        },
    }
}

/// Decode from the position of the options, as one run of consecutive
/// addresses.
fn decode(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    id: Option<&str>,
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<DecoderRecords, String> {
    let manifest = module.manifest;
    // The header of the file selects the decoder and its profile as when the
    // module is loaded in the editor.
    let decoders = PluginDecoders::new([Arc::clone(module.plugin)], monotonic)
        .map(|decoders| Arc::new(decoders) as Arc<dyn Decoders>);
    editor.set_decoders(decoders);
    editor.refresh_analysis();
    let claimed = editor.machine_decoder().map(|claimed| claimed.name);
    let architecture = architecture(
        module.plugin,
        manifest,
        id,
        contribution.architecture,
        claimed,
    )?;
    if claimed == Some(architecture.name)
        && let Some(problem) = editor.contributed_problem(architecture.name)
    {
        return Err(format!("the decoder {}: {problem}", architecture.name));
    }
    let from_header = editor
        .header_profile(architecture.name)
        .and_then(|profile| architecture.profile_index(profile.name));
    let profile = match contribution.profile {
        None => from_header,
        Some(profile) => Some(architecture.profile_index(profile).ok_or_else(|| {
            let profiles = architecture
                .profiles
                .iter()
                .map(|profile| profile.name.to_string())
                .collect::<Vec<_>>();
            format!(
                "--cpu {profile} is not a profile of {}; {}",
                architecture.name,
                if profiles.is_empty() {
                    "it has none".to_owned()
                } else {
                    format!("its profiles are {}", profiles.join(", "))
                }
            )
        })?),
    };
    // The module's map applies as when the module is loaded in the editor,
    // and the addresses are those of Code.
    module.install_map(editor, |_| MapChoice::Auto, &contribution.banks)?;
    editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .map_err(|error| error.to_string())?;
    startup.apply(editor)?;
    if architecture.version == 1 && editor.endian_override().is_some() {
        return Err(format!(
            "--endian needs a decoder of decoder@2; {} does not receive the byte order",
            architecture.name
        ));
    }
    if let Some(address) = contribution.address.filter(|_| !contribution.positioned) {
        editor
            .goto_expression(&format!(".{:X}", address.get()))
            .map_err(|error| format!("--address {:X}: {error}", address.get()))?;
    }
    editor.refresh_analysis();
    let start = editor.cursor();
    let map = editor.address_map();
    let (address, mapped) = match contribution.address {
        Some(address) => (address.get(), !contribution.positioned),
        None => {
            let (address, mapped) = editor.view_address(start);
            if let Some((space, map)) = map
                && !mapped
            {
                return Err(format!(
                    "file offset {:X} has no address in the map of {}: {}; give --address",
                    start.get(),
                    space.label(),
                    map.unmapped_reason(space, start)
                ));
            }
            (address, mapped)
        }
    };
    if !architecture.contains(address) {
        return Err(format!(
            "address {address:X} does not fit the {}-bit addresses of {}",
            architecture.address_bits, architecture.title
        ));
    }
    // An address from the map runs to the end of its range or mirror.
    let map_end = map
        .filter(|_| mapped)
        .and_then(|(_, map)| map.room(address))
        .and_then(|room| address.checked_add(room));
    // The bytes in front of the first instruction, as Code gives them. A
    // position with an address of its own has no mapping, so the bytes of the
    // file count.
    let map_start = map
        .filter(|_| mapped)
        .and_then(|(_, map)| map.window_start(address));
    let precedes = |back: u64| {
        let (Some(file), Some(expected)) =
            (start.get().checked_sub(back), address.checked_sub(back))
        else {
            return false;
        };
        match map_start {
            Some(first) => expected >= first,
            None if mapped || contribution.address.is_none() => {
                editor.view_address(FileOffset::new(file)) == (expected, mapped)
            }
            None => true,
        }
    };
    let context = (1..=architecture.context_bytes())
        .take_while(|back| precedes(*back as u64))
        .count();
    let count = contribution.count.unwrap_or(DEFAULT_COUNT);
    let (instructions, references, end) = if contribution.references {
        if !mapped {
            return Err("--references needs an address that the file or its map has".into());
        }
        let chosen = contribution.profile.map(CpuProfile::Contributed);
        let (rows, end) = references(editor, (architecture.name, chosen), address, count)?;
        (None, Some(rows), end)
    } else {
        let (rows, end) = decode_run(
            editor,
            module.plugin,
            (architecture, profile),
            (start.get(), address, map_end),
            context,
            count,
        )?;
        (Some(rows), None, end)
    };
    let profile = profile.map(|index| &architecture.profiles[index]);
    Ok(DecoderRecords {
        contribution: PointRow {
            version: architecture.version,
            ..PointRow::new(
                ContributionPoint::Decoder,
                architecture.name.to_string(),
                &architecture.title,
            )
        },
        profile_from_header: contribution.profile.is_none() && from_header.is_some(),
        profile: profile.map(|profile| profile.name.to_string()),
        address_bits: architecture.address_bits,
        instructions,
        references,
        end: end.name(),
        profile_title: profile.map(|profile| profile.title.clone()),
        longest: architecture.longest,
    })
}

/// Search the file as the reference list of the editor does, for up to
/// `count` places that refer to the cursor, which is at `address`.
fn references(
    editor: &mut Editor<FileSource>,
    (architecture, profile): (ContributedName, Option<CpuProfile>),
    address: u64,
    count: usize,
) -> Result<(ReferenceRows, End), String> {
    for command in [
        Command::SetDecodeMode(Some(DecodeMode::Contributed(architecture))),
        Command::SetCpuProfile(profile),
        Command::OpenReferenceList {
            scope: None,
            raw_pointers: None,
        },
    ] {
        editor
            .dispatch(command)
            .map_err(|error| error.to_string())?;
    }
    let mut found = ReferenceRows {
        target: decimal(address),
        rows: Vec::new(),
        incomplete_reason: None,
        value: address,
    };
    let end = loop {
        let progress = editor
            .step_reference_list(MAX_READ_BYTES)
            .map_err(|error| error.to_string())?;
        if progress == ReferenceListProgress::Scanning {
            continue;
        }
        if let Some(problem) = editor.contributed_problem(architecture) {
            return Err(format!("the decoder {architecture}: {problem}"));
        }
        let list = editor
            .reference_list()
            .ok_or("the file changed while it was searched")?;
        for hit in list.hits() {
            let offset = hit.source.offset;
            let address = editor.view_address(offset).0;
            found.rows.push(ReferenceRow {
                offset: decimal(offset.get()),
                address: decimal(address),
                kind: hit.kind.to_string(),
                bytes: hit
                    .bytes()
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect(),
                values: (offset.get(), address),
            });
        }
        if found.rows.len() > count {
            found.rows.truncate(count);
            break End::Count;
        }
        match progress {
            ReferenceListProgress::Incomplete => {
                found.incomplete_reason = list.incomplete_reason().map(str::to_owned);
                break End::Incomplete;
            }
            ReferenceListProgress::More => {
                editor
                    .dispatch(Command::ChangeReferencePage(false))
                    .map_err(|error| error.to_string())?;
            }
            _ => break End::File,
        }
    };
    Ok((found, end))
}

/// Call the decoder batch after batch. A batch has the window that Code
/// would give it: up to 64 of the longest instructions, cut at the end of
/// the file, of the address space and of the map's range. An instruction
/// that may continue past a window that was not cut there is decoded again
/// at the start of the next batch. `context` bytes precede the first
/// address, for a decoder that looks back.
fn decode_run(
    editor: &mut Editor<FileSource>,
    plugin: &Plugin,
    (architecture, profile): (&ContributedArchitecture, Option<usize>),
    (mut offset, mut address, map_end): (u64, u64, Option<u64>),
    context: usize,
    count: usize,
) -> Result<(Vec<InstructionRow>, End), String> {
    let longest = usize::from(architecture.longest);
    let file_end = editor.document().len();
    let endian = editor.decode_context().endian;
    let first = offset - context as u64;
    let mut rows = Vec::new();
    let end = loop {
        if rows.len() == count {
            break End::Count;
        }
        let space_room = match architecture.address_end() {
            Some(end) => Some(end.saturating_sub(address)),
            None => (u64::MAX - address).checked_add(1),
        };
        let rooms = [
            (Some(file_end.saturating_sub(offset)), End::File),
            (space_room, End::AddressSpace),
            (
                map_end.map(|end| end.saturating_sub(address)),
                End::MapRange,
            ),
        ];
        if let Some((_, end)) = rooms.iter().find(|(room, _)| *room == Some(0)) {
            break *end;
        }
        let mut len = MAX_BATCH_INSTRUCTIONS * longest;
        let mut boundary = false;
        for (room, _) in rooms {
            if let Some(room) = room
                && room <= len as u64
            {
                // The room is below the batch window, which fits a usize.
                len = room as usize;
                boundary = true;
            }
        }
        // At most one longest instruction in front of this batch.
        let before = (offset - first).min(architecture.context_bytes() as u64) as usize;
        let mut window = vec![0; before + len];
        let read = editor
            .document_mut()
            .read_at(FileOffset::new(offset - before as u64), &mut window)
            .map_err(|error| error.to_string())?;
        if read != window.len() {
            return Err("the file changed while it was decoded".into());
        }
        let (before, bytes) = window.split_at(before);
        let request = DecodeRequest {
            architecture,
            profile,
            address: VirtualAddress::new(address),
            before,
            bytes,
            endian,
            count: (count - rows.len()).min(MAX_BATCH_INSTRUCTIONS),
        };
        let batch = plugin.decode(&request, monotonic).map_err(|rejection| {
            format!("the decoder {} stopped: {rejection}", architecture.name)
        })?;
        let mut at = 0;
        for instruction in batch {
            // The decoder saw every byte that this instruction can have.
            if !boundary && at + longest > len {
                break;
            }
            let next = at + instruction.length;
            let exchange = |target: &StaticTarget| {
                let decoder = editor.exchange_decoder(architecture.name, target)?;
                Some(decoder.to_string())
            };
            rows.push(InstructionRow::new(
                (offset + at as u64, address + at as u64),
                &bytes[at..next],
                instruction,
                exchange,
            ));
            at = next;
        }
        // The window ends inside the file and the address space, and the
        // first instruction of a batch is always complete.
        offset += at as u64;
        match address.checked_add(at as u64) {
            Some(next) => address = next,
            None => break End::AddressSpace,
        }
    };
    Ok((rows, end))
}

impl InstructionRow {
    fn new(
        (offset, address): (u64, u64),
        bytes: &[u8],
        instruction: ContributedInstruction,
        exchange: impl Fn(&StaticTarget) -> Option<String>,
    ) -> Self {
        Self {
            offset: decimal(offset),
            address: decimal(address),
            length: instruction.length,
            bytes: bytes.iter().map(|byte| format!("{byte:02X}")).collect(),
            status: instruction.status.name(),
            text: instruction.text,
            delay_slot: instruction.delay_slot,
            operands: instruction
                .operands
                .iter()
                .map(|span| OperandRow {
                    start: span.start,
                    end: span.end,
                    role: span.role.name(),
                })
                .collect(),
            targets: instruction
                .targets
                .iter()
                .map(|target| TargetRow {
                    kind: target.kind.name(),
                    address: decimal(target.address.get()),
                    decoder: exchange(target),
                    value: target.address.get(),
                })
                .collect(),
            values: (offset, address),
        }
    }
}

impl DecoderRecords {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        let digits = address_digits(self.address_bits);
        writeln!(
            output,
            "Decoder: {} ({}), {}-bit addresses",
            escaped_text(&self.contribution.title),
            self.contribution.name,
            self.address_bits
        )?;
        match (&self.profile, &self.profile_title) {
            (Some(name), Some(title)) => {
                let source = if self.profile_from_header {
                    ", from the file's header"
                } else {
                    ""
                };
                writeln!(output, "Profile: {} ({name}){source}", escaped_text(title))?;
            }
            _ => writeln!(output, "Profile: the decoder's default")?,
        }
        if let Some(found) = &self.references {
            writeln!(output, "References to {:0digits$X}:", found.value)?;
            let width = found.rows.iter().map(|row| row.bytes.len()).max();
            for row in &found.rows {
                writeln!(
                    output,
                    "FO {:016X} {:0digits$X}  {:<width$}  {}",
                    row.values.0,
                    row.values.1,
                    row.bytes,
                    row.kind,
                    width = width.unwrap_or(0)
                )?;
            }
        }
        for row in self.instructions.iter().flatten() {
            write!(
                output,
                "FO {:016X} {:0digits$X}  {:<width$}  ",
                row.values.0,
                row.values.1,
                row.bytes,
                width = usize::from(self.longest) * 2
            )?;
            if row.text.is_empty() {
                write!(output, "{}", row.status)?;
            } else if row.status == "ok" {
                write!(output, "{}", escaped_text(&row.text))?;
            } else {
                write!(output, "{} ; {}", escaped_text(&row.text), row.status)?;
            }
            if row.delay_slot {
                write!(output, " ; {DELAY_SLOT}")?;
            }
            for (index, target) in row.targets.iter().enumerate() {
                let lead = if index == 0 { "  ->" } else { "," };
                write!(output, "{lead} {} {:0digits$X}", target.kind, target.value)?;
                if let Some(decoder) = &target.decoder {
                    write!(output, " ({decoder})")?;
                }
            }
            writeln!(output)?;
        }
        writeln!(
            output,
            "End: {}",
            match self.end {
                "count" if self.references.is_some() => "the count of references",
                "count" => "the count of instructions",
                "file" => "the end of the file",
                "address_space" => "the end of the address space",
                "incomplete" => self
                    .references
                    .as_ref()
                    .and_then(|found| found.incomplete_reason.as_deref())
                    .unwrap_or("incomplete"),
                _ => "the end of the map's range",
            }
        )
    }
}

// ------------------------------------------------------------ address map

#[derive(Serialize)]
struct MapRecords {
    contribution: PointRow,
    address_bits: u8,
    address_map: MapRow,
}

#[derive(Serialize)]
struct MapRow {
    ranges: Vec<MapRangeRow>,
    mirrors: Vec<MirrorRow>,
    slots: Vec<SlotRow>,
    banks: Vec<BankRow>,
    vectors: Vec<VectorRow>,
    /// Where `--address` leads.
    #[serde(skip_serializing_if = "Option::is_none")]
    address: Option<LookupRow>,
    /// The address of the file offset of the position options.
    #[serde(skip_serializing_if = "Option::is_none")]
    offset: Option<LookupRow>,
}

#[derive(Serialize)]
struct MapRangeRow {
    start: String,
    end: String,
    slot: Option<usize>,
    /// The file offset of `start`, or `None` without file bytes.
    offset: Option<String>,
    access: String,
    #[serde(skip)]
    values: (u64, u64, Option<u64>),
}

#[derive(Serialize)]
struct MirrorRow {
    start: String,
    end: String,
    of: String,
    #[serde(skip)]
    values: (u64, u64, u64),
}

#[derive(Serialize)]
struct SlotRow {
    slot: usize,
    name: String,
    banks: usize,
    /// The bank that `--bank` selected, or `None` for the module's choice.
    selected: Option<usize>,
    /// The bank whose bytes the slot shows.
    shown: Option<usize>,
}

#[derive(Serialize)]
struct BankRow {
    slot: usize,
    bank: usize,
    #[serde(flatten)]
    range: RangeRow,
    name: String,
}

#[derive(Serialize)]
struct VectorRow {
    address: String,
    name: String,
    entry: bool,
    #[serde(skip)]
    value: u64,
}

/// An address and a file offset, or why one of them has no other.
#[derive(Serialize)]
struct LookupRow {
    address: Option<String>,
    offset: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    reason: Option<String>,
    #[serde(skip)]
    values: (Option<u64>, Option<u64>),
}

impl LookupRow {
    fn new(address: Option<u64>, offset: Option<u64>, reason: Option<String>) -> Self {
        Self {
            address: address.map(decimal),
            offset: offset.map(decimal),
            reason,
            values: (address, offset),
        }
    }
}

/// The whole map, and where `--address` and `--offset` lead.
fn map(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    id: Option<&str>,
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<MapRecords, String> {
    let space = module
        .install_map(
            editor,
            |space| MapChoice::Selected(space.name),
            &contribution.banks,
        )?
        .ok_or("the module declares contributes=address-map@1 without an address space")?;
    if let Some(id) = id.filter(|id| *id != space.name.local()) {
        return Err(format!(
            "{} has no address space {id}; its space is {}",
            module.manifest.name,
            space.name.local()
        ));
    }
    startup.apply(editor)?;
    editor.refresh_analysis();
    map_problem(editor)?;
    let map: AddressMap = match editor.address_map() {
        Some((_, map)) => map.clone(),
        None => return Err(format!("the map of {} does not apply", space.label())),
    };
    let offset = contribution.positioned.then(|| {
        let offset = editor.cursor();
        match map.address_of(offset, None) {
            Some(address) => LookupRow::new(Some(address), Some(offset.get()), None),
            None => LookupRow::new(
                None,
                Some(offset.get()),
                Some(map.unmapped_reason(&space, offset)),
            ),
        }
    });
    let address = contribution.address.map(|address| {
        match editor.goto_expression(&format!(".{:X}", address.get())) {
            Ok(_) => LookupRow::new(Some(address.get()), Some(editor.cursor().get()), None),
            Err(error) => LookupRow::new(Some(address.get()), None, Some(error.to_string())),
        }
    });
    let slots = map
        .slots
        .iter()
        .map(|slot| SlotRow {
            slot: slot.slot,
            name: slot.name.clone(),
            banks: slot.banks,
            selected: editor.selected_bank(slot.slot),
            shown: map.current_bank(slot.slot),
        })
        .collect();
    let mut banks: Vec<_> = map.banks.iter().collect();
    banks.sort_by_key(|bank| (bank.slot, bank.bank));
    Ok(MapRecords {
        contribution: PointRow::new(
            ContributionPoint::AddressMap,
            space.name.to_string(),
            &space.title,
        ),
        address_bits: space.address_bits,
        address_map: MapRow {
            ranges: map
                .ranges
                .iter()
                .map(|range| MapRangeRow {
                    start: decimal(range.start),
                    end: decimal(range.end),
                    slot: range.slot,
                    offset: range.file.map(|file| decimal(file.get())),
                    access: range.access.to_string(),
                    values: (range.start, range.end, range.file.map(FileOffset::get)),
                })
                .collect(),
            mirrors: map
                .mirrors
                .iter()
                .map(|mirror| MirrorRow {
                    start: decimal(mirror.start),
                    end: decimal(mirror.end),
                    of: decimal(mirror.of),
                    values: (mirror.start, mirror.end, mirror.of),
                })
                .collect(),
            slots,
            banks: banks
                .into_iter()
                .map(|bank| BankRow {
                    slot: bank.slot,
                    bank: bank.bank,
                    range: RangeRow::new(bank.file.get(), bank.length),
                    name: bank.name.clone(),
                })
                .collect(),
            vectors: map
                .vectors
                .iter()
                .map(|vector| VectorRow {
                    address: decimal(vector.address),
                    name: vector.name.clone(),
                    entry: vector.entry,
                    value: vector.address,
                })
                .collect(),
            address,
            offset,
        },
    })
}

impl MapRecords {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        let digits = address_digits(self.address_bits);
        let map = &self.address_map;
        writeln!(
            output,
            "Address space: {} ({}), {}-bit addresses",
            escaped_text(&self.contribution.title),
            self.contribution.name,
            self.address_bits
        )?;
        writeln!(output, "Ranges ({}):", map.ranges.len())?;
        for range in &map.ranges {
            let (start, end, file) = range.values;
            write!(output, "  {start:0digits$X}-{end:0digits$X}  ")?;
            match file {
                Some(file) => write!(output, "FO {file:016X}")?,
                None => write!(output, "no file bytes")?,
            }
            if let Some(slot) = range.slot {
                write!(output, "  slot {slot}")?;
            }
            writeln!(output, "  {}", range.access)?;
        }
        if !map.mirrors.is_empty() {
            writeln!(output, "Mirrors ({}):", map.mirrors.len())?;
            for mirror in &map.mirrors {
                let (start, end, of) = mirror.values;
                let last = of + (end - start);
                writeln!(
                    output,
                    "  {start:0digits$X}-{end:0digits$X}  shows {of:0digits$X}-{last:0digits$X}"
                )?;
            }
        }
        if !map.slots.is_empty() {
            writeln!(output, "Slots ({}):", map.slots.len())?;
            for slot in &map.slots {
                write!(
                    output,
                    "  {} {}: {} banks",
                    slot.slot,
                    escaped_text(&slot.name),
                    slot.banks
                )?;
                if let Some(shown) = slot.shown {
                    write!(output, ", shows bank {shown}")?;
                }
                writeln!(
                    output,
                    "{}",
                    if slot.selected.is_some() {
                        " (--bank)"
                    } else {
                        ""
                    }
                )?;
            }
            writeln!(output, "Banks ({}):", map.banks.len())?;
            for bank in &map.banks {
                writeln!(
                    output,
                    "  {}:{} {} {}",
                    bank.slot,
                    bank.bank,
                    bank.range,
                    escaped_text(&bank.name)
                )?;
            }
        }
        writeln!(output, "Vectors ({}):", map.vectors.len())?;
        for vector in &map.vectors {
            writeln!(
                output,
                "  {:0digits$X} {}{}",
                vector.value,
                escaped_text(&vector.name),
                if vector.entry { " entry" } else { "" }
            )?;
        }
        if let Some(lookup) = &map.address {
            let address = lookup.values.0.unwrap_or_default();
            match (lookup.values.1, &lookup.reason) {
                (Some(offset), _) => {
                    writeln!(output, "Address {address:0digits$X}: FO {offset:016X}")?;
                }
                (None, reason) => writeln!(
                    output,
                    "Address {address:0digits$X}: {}",
                    escaped_text(reason.as_deref().unwrap_or_default())
                )?,
            }
        }
        if let Some(lookup) = &map.offset {
            let offset = lookup.values.1.unwrap_or_default();
            match (lookup.values.0, &lookup.reason) {
                (Some(address), _) => {
                    writeln!(output, "FO {offset:016X}: address {address:0digits$X}")?;
                }
                (None, reason) => writeln!(
                    output,
                    "FO {offset:016X}: {}",
                    escaped_text(reason.as_deref().unwrap_or_default())
                )?,
            }
        }
        Ok(())
    }
}

// ------------------------------------------------------------ format view

#[derive(Serialize)]
struct PageRecords {
    contribution: PointRow,
    pages: Vec<PageRow>,
    /// Pages that rows open and that the walk did not show.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pages_not_shown: Vec<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    field_edit: Option<FieldEditRow>,
}

#[derive(Serialize)]
struct PageRow {
    page: u16,
    /// The page whose row opened it.
    parent: Option<u16>,
    message: Option<String>,
    rows: Vec<PageLineRow>,
}

#[derive(Serialize)]
struct PageLineRow {
    text: String,
    target: Option<RangeRow>,
    /// The child page that the row opens.
    page: Option<u16>,
    field: Option<FieldRow>,
}

#[derive(Serialize)]
struct FieldRow {
    field: u16,
    #[serde(flatten)]
    range: RangeRow,
    kind: &'static str,
    name: String,
    /// The value as F3 shows it first.
    value: String,
    options: Vec<OptionRow>,
}

#[derive(Serialize)]
struct OptionRow {
    value: String,
    label: String,
}

#[derive(Serialize)]
struct FieldEditRow {
    field: u16,
    value: String,
    message: Option<String>,
    proposed_edit: Option<EditRow>,
}

impl FieldRow {
    fn new(field: &FormatField, current: &[u8]) -> Self {
        Self {
            field: field.id,
            range: RangeRow::new(field.offset.get(), u64::from(field.len)),
            kind: field.kind.name(),
            name: field.name.clone(),
            value: field.shown(current),
            options: field
                .options
                .iter()
                .map(|option| OptionRow {
                    value: decimal(option.value),
                    label: option.label.clone(),
                })
                .collect(),
        }
    }
}

/// One page of a format view as the module answered it.
struct Answered {
    row: PageRow,
    page: FormatPage,
}

fn answered(
    editor: &mut Editor<FileSource>,
    run: &PendingRun,
    (number, parent): (u16, Option<u16>),
    report: Report,
) -> Result<Answered, String> {
    let base = run.source.as_ref().map_or(0, |source| source.base.get());
    let page = report.page.unwrap_or_default();
    let mut rows = Vec::with_capacity(report.view.len());
    for (index, row) in report.view.into_iter().enumerate() {
        let field = match page.field(index) {
            Some(field) => {
                let mut current = vec![0; usize::from(field.len)];
                editor
                    .read_for_extension(&run.revision, field.offset, &mut current)
                    .map_err(|error| error.to_string())?;
                Some(FieldRow::new(field, &current))
            }
            None => None,
        };
        rows.push(PageLineRow {
            text: row.text,
            target: row
                .link
                .map(|(offset, len)| RangeRow::new(base + offset, len)),
            page: page.link(index),
            field,
        });
    }
    Ok(Answered {
        row: PageRow {
            page: number,
            parent,
            message: report.message,
            rows,
        },
        page,
    })
}

/// The pages of the format view, and the proposal for a field.
fn pages(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    request: &Request,
    page: Option<u16>,
    field: Option<&(u16, String)>,
    startup: &FileStartup,
) -> Result<PageRecords, String> {
    let manifest = module.manifest;
    let view = module
        .plugin
        .format_view()
        .ok_or("the module declares contributes=format-view@1 without a view")?
        .clone();
    if field.is_some() && !module.plugin.edits_fields() {
        return Err(format!(
            "{} has no editable fields: its manifest has no capability=edit",
            manifest.name
        ));
    }
    let services = module.services(request)?;
    startup.apply(editor)?;
    let first = page.unwrap_or(0);
    let given = Given {
        view: ViewSize::default(),
        page: Some(first),
        ..Given::default()
    };
    let mut run = PendingRun::prepare(
        editor,
        manifest,
        module.plugin,
        services.iter(),
        given,
        module.data,
        None,
    )?;
    allow_outside(
        &mut run.outside,
        manifest,
        &request.allowed,
        module.decisions,
    )?;
    let what = format!("the format view of {}", view.plugin);
    let report = module.finish(&mut run, editor, &what)?;
    let shown = answered(editor, &run, (first, None), report)?;
    let mut records = PageRecords {
        contribution: PointRow::new(
            ContributionPoint::FormatView,
            view.plugin.to_string(),
            &view.title,
        ),
        pages: Vec::new(),
        pages_not_shown: Vec::new(),
        field_edit: None,
    };
    if let Some((id, value)) = field {
        records.field_edit = Some(edit_field(
            editor,
            module,
            request,
            (&mut run, &what),
            (first, &shown.page),
            (*id, value),
        )?);
        records.pages.push(shown.row);
        return Ok(records);
    }
    if page.is_some() {
        records.pages.push(shown.row);
        return Ok(records);
    }
    // Page 0 and each page below it once, in the order of their rows, as
    // Enter would open them.
    let mut seen = BTreeSet::from([first]);
    let mut waiting = Vec::new();
    push_links(&mut waiting, &shown.page, first, 1);
    records.pages.push(shown.row);
    while let Some((number, parent, depth)) = waiting.pop() {
        if !seen.insert(number) {
            continue;
        }
        if records.pages.len() == MAX_WALK_PAGES {
            records.pages_not_shown.push(number);
            continue;
        }
        if !run.analysis.page(number) {
            return Err(format!("{what} cannot open page {number}"));
        }
        let report = module.finish(&mut run, editor, &what)?;
        let shown = answered(editor, &run, (number, Some(parent)), report)?;
        push_links(&mut waiting, &shown.page, number, depth + 1);
        records.pages.push(shown.row);
    }
    records.pages_not_shown.sort_unstable();
    Ok(records)
}

/// Wait to show the pages that the rows of `page` open, the first row on
/// top, unless they would open deeper than the editor opens pages. Page 0
/// has depth 0.
fn push_links(waiting: &mut Vec<(u16, u16, usize)>, page: &FormatPage, parent: u16, depth: usize) {
    if depth < MAX_PAGE_DEPTH {
        waiting.extend(
            page.links
                .iter()
                .rev()
                .map(|link| (link.page, parent, depth)),
        );
    }
}

/// Pass a value to a field of the page the module showed, as F3 does, and
/// write the proposal to a copy when a saved decision allows it.
fn edit_field(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    request: &Request,
    (run, what): (&mut PendingRun, &str),
    (number, page): (u16, &FormatPage),
    (id, value): (u16, &str),
) -> Result<FieldEditRow, String> {
    let manifest = module.manifest;
    let field = page
        .fields
        .iter()
        .map(|row| &row.field)
        .find(|field| field.id == id)
        .ok_or_else(|| format!("page {number} of {} has no field {id}", manifest.name))?;
    let bytes = field
        .encode(value)
        .map_err(|error| format!("--extension-field {id}: {error}"))?;
    if !run.analysis.edit_field(id, bytes) {
        return Err(format!("{what} cannot take a value for field {id}"));
    }
    let report = module.finish(run, editor, what)?;
    let proposal = match report.edited {
        Some(edited) => ProposedEdit::new(
            editor.document_mut(),
            FileOffset::new(0),
            run.revision.clone(),
            Vec::new(),
            edited,
        )
        .map_err(|error| error.to_string())?,
        None => None,
    };
    let proposed_edit = match (&proposal, &request.copy) {
        (None, None) => None,
        (None, Some(_)) => {
            return Err(format!(
                "{}; no copy written",
                report
                    .message
                    .as_deref()
                    .map_or_else(|| "the extension proposed no change".into(), escaped_text)
            ));
        }
        (Some(proposal), copy) => {
            // The decision can change while the module runs.
            let approval = Approval::of(manifest, module.decisions)?;
            if let Some(path) = copy {
                approval.check(manifest)?;
                editor
                    .apply_extension_field_edit(proposal)
                    .map_err(|error| error.to_string())?;
                write_copy(editor.document_mut(), path)
                    .map_err(|error| format!("cannot write the copy: {error}"))?;
            }
            Some(EditRow::new(proposal, approval, copy.is_some()))
        }
    };
    Ok(FieldEditRow {
        field: id,
        value: value.to_owned(),
        message: report.message,
        proposed_edit,
    })
}

impl PageRecords {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        writeln!(
            output,
            "Format view: {} ({})",
            escaped_text(&self.contribution.title),
            self.contribution.name
        )?;
        for page in &self.pages {
            match page.parent {
                Some(parent) => writeln!(output, "Page {} (from page {parent}):", page.page)?,
                None => writeln!(output, "Page {}:", page.page)?,
            }
            if let Some(message) = &page.message {
                writeln!(output, "  Message: {}", escaped_text(message))?;
            }
            for row in &page.rows {
                writeln!(output, "  {}", escaped_text(&row.text))?;
                if let Some(field) = &row.field {
                    writeln!(
                        output,
                        "    Field {}: {} {}, {} {}",
                        field.field,
                        field.kind,
                        escaped_text(&field.name),
                        field.range,
                        escaped_text(&field.value)
                    )?;
                    if !field.options.is_empty() {
                        let options: Vec<String> = field
                            .options
                            .iter()
                            .map(|option| {
                                format!("{}={}", option.value, escaped_text(&option.label))
                            })
                            .collect();
                        writeln!(output, "    Options: {}", options.join(", "))?;
                    }
                } else if let Some(target) = &row.target {
                    writeln!(output, "    Target: {target}")?;
                }
                if let Some(child) = row.page {
                    writeln!(output, "    Opens page {child}")?;
                }
            }
        }
        if !self.pages_not_shown.is_empty() {
            let pages: Vec<String> = self
                .pages_not_shown
                .iter()
                .map(ToString::to_string)
                .collect();
            writeln!(
                output,
                "Pages not shown: {}; name one with --contribution format-view:PAGE",
                pages.join(", ")
            )?;
        }
        if let Some(edit) = &self.field_edit {
            write!(
                output,
                "Field {} = {}",
                edit.field,
                escaped_text(&edit.value)
            )?;
            match &edit.message {
                Some(message) => writeln!(output, ": {}", escaped_text(message))?,
                None => writeln!(output)?,
            }
            match &edit.proposed_edit {
                Some(edit) => edit.write(output)?,
                None => writeln!(output, "No change proposed")?,
            }
        }
        Ok(())
    }
}

// ----------------------------------------------------------------- pixels

#[derive(Serialize)]
struct PixelRecords {
    contribution: PointRow,
    pixels: PixelRow,
}

#[derive(Serialize)]
struct PixelRow {
    width: u16,
    height: u16,
    palette: Vec<PaletteRow>,
    /// One hexadecimal digit, the palette index, for each cell.
    rows: Vec<String>,
    cells: Vec<CellRow>,
    message: Option<String>,
}

#[derive(Serialize)]
struct PaletteRow {
    index: u8,
    color: String,
}

#[derive(Serialize)]
struct CellRow {
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    #[serde(flatten)]
    range: RangeRow,
}

impl PixelRow {
    fn new(grid: &PixelGrid, message: Option<String>) -> Self {
        Self {
            width: grid.width(),
            height: grid.height(),
            palette: grid
                .palette()
                .map(|(index, [red, green, blue])| PaletteRow {
                    index,
                    color: format!("{red:02x}{green:02x}{blue:02x}"),
                })
                .collect(),
            rows: (0..grid.height())
                .map(|y| {
                    grid.row(y)
                        .iter()
                        .map(|index| format!("{index:X}"))
                        .collect()
                })
                .collect(),
            cells: grid
                .ranges()
                .iter()
                .map(|range| CellRow {
                    x: range.x,
                    y: range.y,
                    width: range.width,
                    height: range.height,
                    range: RangeRow::new(range.offset.get(), range.len),
                })
                .collect(),
            message,
        }
    }
}

/// The grid of a pixels view, as the view opens it.
fn pixels(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    request: &Request,
    id: Option<&str>,
    startup: &FileStartup,
) -> Result<PixelRecords, String> {
    let manifest = module.manifest;
    let views: Vec<_> = manifest
        .integration
        .iter()
        .flat_map(|integration| &integration.views)
        .filter(|view| view.kind == ResidentViewKind::Pixels)
        .collect();
    let list = || {
        views
            .iter()
            .map(|view| view.id.as_str())
            .collect::<Vec<_>>()
            .join(", ")
    };
    let view = match id {
        Some(id) => views.iter().find(|view| view.id == id).ok_or_else(|| {
            format!(
                "{} has no pixel view {id}; its pixel views are {}",
                manifest.name,
                list()
            )
        })?,
        None => match views.as_slice() {
            [only] => only,
            _ => {
                return Err(format!(
                    "{} has the pixel views {}; name one with --contribution pixels:VIEW",
                    manifest.name,
                    list()
                ));
            }
        },
    };
    let view = (*view).clone();
    let name = ContributedName::architecture(&manifest.id, &view.id)
        .ok_or("the pixel view has no valid name")?;
    let arguments = argument_values(manifest, &request.arguments)?;
    let services = module.services(request)?;
    startup.apply(editor)?;
    let given = Given {
        arguments,
        view: ViewSize::default(),
        invocation: view.full_id(&manifest.id),
        ..Given::default()
    };
    let context =
        hiewbie_plugin::context(editor, 1, abi2::FOCUS_RESIDENT_VIEW, ViewSize::default());
    let mut run = PendingRun::prepare(
        editor,
        manifest,
        module.plugin,
        services.iter(),
        given,
        module.data,
        Some((view.clone(), context)),
    )?;
    allow_outside(
        &mut run.outside,
        manifest,
        &request.allowed,
        module.decisions,
    )?;
    let report = module.finish(&mut run, editor, &format!("the pixel view {name}"))?;
    let grid = report
        .pixels
        .ok_or_else(|| format!("the pixel view {name} answered without a grid"))?;
    Ok(PixelRecords {
        contribution: PointRow::new(ContributionPoint::Pixels, name.to_string(), &view.name),
        pixels: PixelRow::new(&grid, report.message),
    })
}

impl PixelRecords {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        let pixels = &self.pixels;
        writeln!(
            output,
            "Pixel view: {} ({}), {} x {} cells",
            escaped_text(&self.contribution.title),
            self.contribution.name,
            pixels.width,
            pixels.height
        )?;
        if let Some(message) = &pixels.message {
            writeln!(output, "Message: {}", escaped_text(message))?;
        }
        let palette: Vec<String> = pixels
            .palette
            .iter()
            .map(|entry| format!("{:X}={}", entry.index, entry.color))
            .collect();
        if palette.is_empty() {
            writeln!(output, "Palette: none")?;
        } else {
            writeln!(output, "Palette: {}", palette.join(" "))?;
        }
        writeln!(output, "Rows ({}):", pixels.rows.len())?;
        for row in &pixels.rows {
            writeln!(output, "  {row}")?;
        }
        writeln!(output, "Cells ({}):", pixels.cells.len())?;
        for cell in &pixels.cells {
            writeln!(
                output,
                "  {},{} {}x{} {}",
                cell.x, cell.y, cell.width, cell.height, cell.range
            )?;
        }
        Ok(())
    }
}

impl Output<'_> {
    fn write(&self, output: &mut impl Write) -> io::Result<()> {
        self.extension.write(output)?;
        match &self.records {
            Records::Decoder(records) => records.write(output),
            Records::AddressMap(records) => records.write(output),
            Records::FormatView(records) => records.write(output),
            Records::Pixels(records) => records.write(output),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_contribution_names_its_point_and_an_optional_id() {
        assert_eq!(
            Point::parse("decoder:chip8"),
            Ok(Point::Decoder(Some("chip8".into())))
        );
        assert_eq!(Point::parse("address-map"), Ok(Point::AddressMap(None)));
        assert_eq!(
            Point::parse("format-view:0"),
            Ok(Point::FormatView(Some(0)))
        );
        assert_eq!(
            Point::parse("format-view:65535"),
            Ok(Point::FormatView(Some(65535)))
        );
        assert_eq!(
            Point::parse("pixels:grid"),
            Ok(Point::Pixels(Some("grid".into())))
        );
        for invalid in [
            "decoders",
            "",
            "decoder:",
            "decoder:Z80",
            "decoder:sixteen-letters-x",
            "format-view:01",
            "format-view:65536",
            "format-view:-1",
            "format-view:+1",
            "pixels:a.b",
        ] {
            assert!(Point::parse(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn banks_and_fields_are_decimal() {
        assert_eq!(parse_bank("0:1"), Ok((0, 1)));
        assert_eq!(parse_bank("15:1023"), Ok((15, 1023)));
        for invalid in ["16:0", "0:1024", "0", ":1", "0:", "a:1", "0x1:1", "+1:1"] {
            assert!(parse_bank(invalid).is_err(), "accepted {invalid:?}");
        }
        assert_eq!(parse_field("6=1234"), Ok((6, "1234".into())));
        assert_eq!(parse_field("3=A=B"), Ok((3, "A=B".into())));
        assert_eq!(parse_field("3="), Ok((3, String::new())));
        for invalid in ["6", "x=1", "65536=1", "+6=1", "=1"] {
            assert!(parse_field(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn each_point_names_the_options_it_takes() {
        let decoder = Point::Decoder(None);
        assert!(decoder.check_options(&[("--count", true)]).is_ok());
        let error = decoder
            .check_options(&[("--count", true), ("--extension-copy", true)])
            .unwrap_err();
        assert_eq!(
            error,
            "--contribution decoder does not take --extension-copy; it takes --offset, \
             --entry, --end, --address, --count, --references, --bank, --raw, --base, --arch, \
             --cpu, --endian and --json"
        );
        assert!(
            Point::AddressMap(None)
                .check_options(&[("--entry", true)])
                .is_err()
        );
        assert!(
            Point::FormatView(None)
                .check_options(&[("--extension-field", true), ("--bank", false)])
                .is_ok()
        );
        assert!(
            Point::Pixels(None)
                .check_options(&[("--extension-copy", true)])
                .is_err()
        );
    }
}
