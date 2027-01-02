//! The contribution points of ADR 0015 without a terminal:
//! `--run-extension FILE.hxe --contribution POINT[:ID]`. The module runs
//! through the same calls, checks and limits as in the editor, and the command
//! prints its checked records. The command line names the module, so its
//! point applies to any file, as a choice by name does in the editor. A
//! failure of the module ends the command with its reason before anything is
//! printed, and no byte changes.

use std::io::{self, Write};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use hiewbie::file::FileSource;
use hiewbie_core::address_map::{
    AddressMap, AddressMaps, ContributedAddressSpace, MAX_MAP_BANKS, MAX_MAP_SLOTS, MapChoice,
    MapCpu,
};
use hiewbie_core::extensions::{
    AnalysisManifest, Artifact, ContributionPoint, Descriptor, ResidentViewKind,
};
use hiewbie_core::formats::VirtualAddress;
use hiewbie_core::instructions::{
    BundleLayout, ContributedArchitecture, ContributedInstruction, ContributedName, CpuProfile,
    DecodeMode, DecodeRequest, DecodeStatus, DecoderSetup, Decoders, DelaySlot,
    MAX_BATCH_INSTRUCTIONS, MAX_DECODER_CONFIG_BYTES, RecordWindow, StaticTarget, valid_local_id,
};
use hiewbie_core::pixels::PixelGrid;
use hiewbie_core::{
    BranchLink, Command, Editor, FileOffset, MAX_READ_BYTES, ReferenceListProgress, ViewMode,
};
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
use crate::startup::{FileStartup, InitialPosition};
use crate::terminal::escaped_text;

mod screens;

use screens::ScreenRecords;
pub(crate) use screens::{MAX_KEYS, Press};

const SCHEMA_VERSION: u32 = 3;
/// Instructions without `--count`.
const DEFAULT_COUNT: usize = 16;
/// The most instructions of one command. Each batch of up to 64 has the
/// decoder's own fuel and time, so this bounds the whole run.
pub(crate) const MAX_COUNT: usize = 1024;

/// What `--contribution` names.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Point {
    /// `decoder[:ID]`: the decoder of a `decoder=` line.
    Decoder(Option<String>),
    /// `assembler[:ID]`: the assembler for a `decoder=` line.
    Assembler(Option<String>),
    /// `address-map[:ID]`: the space of the `address-space=` line.
    AddressMap(Option<String>),
    /// `format-view`: the screens of F8.
    FormatView,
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
            "assembler" => local(id).map(Self::Assembler),
            "address-map" => local(id).map(Self::AddressMap),
            "pixels" => local(id).map(Self::Pixels),
            "format-view" if id.is_none() => Ok(Self::FormatView),
            "format-view" => Err(
                "--contribution format-view takes no page; --extension-key presses the keys of its screens"
                    .into(),
            ),
            _ => Err(format!(
                "--contribution needs decoder, address-map, format-view, pixels or assembler; \
                 {} is none of them",
                escaped_text(point)
            )),
        }
    }

    pub(crate) const fn kind(&self) -> ContributionPoint {
        match self {
            Self::Decoder(_) => ContributionPoint::Decoder,
            Self::Assembler(_) => ContributionPoint::Assembler,
            Self::AddressMap(_) => ContributionPoint::AddressMap,
            Self::FormatView => ContributionPoint::FormatView,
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
                "--extension-argument",
            ],
            Self::Assembler(_) => &[
                "--offset",
                "--entry",
                "--end",
                "--address",
                "--raw",
                "--base",
                "--arch",
                "--cpu",
                "--endian",
            ],
            Self::AddressMap(_) => &["--offset", "--entry", "--address", "--count", "--bank"],
            Self::FormatView => &[
                "--offset",
                "--entry",
                "--end",
                "--bank",
                "--extension-key",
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
    /// `--extension-key KEY`, in order.
    pub(crate) keys: Vec<Press>,
    /// `--arch PLUGIN.DECODER`.
    pub(crate) architecture: Option<ContributedName>,
    /// `--cpu PLUGIN.DECODER.PROFILE`.
    pub(crate) profile: Option<ContributedName>,
    /// `--assemble TEXT`, for the assembler.
    pub(crate) assemble: Option<String>,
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
            keys: Vec::new(),
            architecture: None,
            profile: None,
            assemble: None,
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
            "{} does not contribute {}: its manifest has no contributes={} line",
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
            (id.as_deref(), &request.arguments),
            contribution,
            startup,
        )?),
        Point::Assembler(id) => Records::Assembler(assemble(
            editor,
            &module,
            id.as_deref(),
            contribution,
            startup,
        )?),
        Point::AddressMap(id) => {
            Records::AddressMap(map(editor, &module, id.as_deref(), contribution, startup)?)
        }
        Point::FormatView => Records::FormatView(screens::screens(
            editor,
            &module,
            request,
            contribution,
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
    /// ends the command. A file without one does so only for `--bank`: the
    /// caller knows whether it needs the map.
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
        if !banks.is_empty() || editor.address_map_failed() {
            map_problem(editor)?;
        }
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

/// Select banks of the module's address map for a run without a contribution.
pub(super) fn select_banks(
    editor: &mut Editor<FileSource>,
    manifest: &AnalysisManifest,
    plugin: &Arc<Plugin>,
    banks: &[(usize, usize)],
) -> Result<(), String> {
    let module = Module {
        manifest,
        plugin,
        decisions: None,
        data: None,
    };
    module
        .install_map(editor, |_| MapChoice::Auto, banks)
        .map(|_| ())
}

/// Why no address map applies to the document.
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
    Assembler(AssemblerRecords),
    AddressMap(MapRecords),
    FormatView(ScreenRecords),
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
            version: point.newest(),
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
    /// What the plugin read in the file that its decoder needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    configuration: Option<ConfigurationRow>,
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
struct AssemblerRecords {
    contribution: PointRow,
    /// `<plugin>.<decoder>.<profile>`, or `None` for the decoder's default.
    profile: Option<String>,
    /// The file's header selected the profile.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    profile_from_header: bool,
    address_bits: u8,
    offset: String,
    address: String,
    /// Each encoding in hexadecimal, the preferred one first.
    candidates: Vec<String>,
}

#[derive(Serialize)]
struct ConfigurationRow {
    title: String,
    /// Bytes from one record to the next. Record 0 is at the first row.
    record_bytes: u8,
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
    /// The mark of a row that is not an instruction, as in Code.
    #[serde(skip)]
    mark: Option<&'static str>,
    /// `always` or `conditional` in the delay slot of a branch.
    #[serde(serialize_with = "slot_name", skip_serializing_if = "Option::is_none")]
    delay_slot: Option<DelaySlot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    bundle: Option<BundleSlot>,
    operands: Vec<OperandRow>,
    targets: Vec<TargetRow>,
    /// The symbol of another file that the branch of an object file needs.
    #[serde(skip_serializing_if = "Option::is_none")]
    external: Option<String>,
    #[serde(skip)]
    values: (u64, u64),
}

/// The place of an instruction in its bundle.
#[derive(Serialize)]
struct BundleSlot {
    address: String,
    slot: usize,
    first_bit: u16,
    bits: u16,
}

fn slot_name<S: serde::Serializer>(
    slot: &Option<DelaySlot>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    slot.map(DelaySlot::name).serialize(serializer)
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
    Section,
    Incomplete,
}

impl End {
    const fn name(self) -> &'static str {
        match self {
            Self::Count => "count",
            Self::File => "file",
            Self::AddressSpace => "address_space",
            Self::MapRange => "map_range",
            Self::Section => "section",
            Self::Incomplete => "incomplete",
        }
    }
}

/// The decoder that `decoder:ID` or `--arch` names, or the one with the profile
/// of `--cpu`, or `claimed`, the one whose `machine=` line claims the file, or
/// the only one.
fn architecture<'a>(
    plugin: &'a Plugin,
    manifest: &AnalysisManifest,
    (point, id): (&str, Option<&str>),
    named: Option<ContributedName>,
    profile: Option<ContributedName>,
    claimed: Option<ContributedName>,
) -> Result<&'a ContributedArchitecture, String> {
    let declared = plugin.architectures();
    // The name of a profile has the name of its decoder in front, so an unknown
    // profile chooses the decoder too.
    let profiled = profile.and_then(|profile| {
        declared
            .iter()
            .find(|architecture| profile.is_profile_of(architecture.name))
    });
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
                "--contribution {point}:{} and --arch {named} name different decoders",
                id.unwrap_or_default()
            ));
        }
    }
    match id
        .or(named.as_ref().map(ContributedName::local))
        .or(profiled.map(|architecture| architecture.name.local()))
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
                "{} declares the decoders {}; name one with --contribution {point}:ID",
                manifest.name,
                list()
            )),
        },
    }
}

/// The decoder that the options name, with the module's decoders given to
/// the editor as when the module is loaded, and the decoder that claims the
/// file.
fn choose_decoder<'a>(
    editor: &mut Editor<FileSource>,
    module: &Module<'a>,
    id: Option<&str>,
    contribution: &Contribution,
) -> Result<(&'a ContributedArchitecture, Option<ContributedName>), String> {
    // The header of the file selects the decoder and its profile as when the
    // module is loaded in the editor.
    let decoders = PluginDecoders::new([Arc::clone(module.plugin)], monotonic)
        .map(|decoders| Arc::new(decoders) as Arc<dyn Decoders>);
    editor.set_decoders(decoders);
    editor.refresh_analysis();
    let claimed = editor.machine_decoder().map(|claimed| claimed.name);
    let architecture = architecture(
        module.plugin,
        module.manifest,
        (contribution.point.kind().name(), id),
        contribution.architecture,
        contribution.profile,
        claimed,
    )?;
    Ok((architecture, claimed))
}

/// The profile that the file selects: its header does, or the address map of the
/// module once it applies.
fn file_profile(
    editor: &Editor<FileSource>,
    architecture: &ContributedArchitecture,
) -> Option<usize> {
    editor
        .header_profile(architecture.name)
        .and_then(|profile| architecture.profile_index(profile.name))
}

/// The profile of `--cpu`, and the one of the file's header.
fn choose_profile(
    editor: &Editor<FileSource>,
    architecture: &ContributedArchitecture,
    claimed: Option<ContributedName>,
    contribution: &Contribution,
) -> Result<(Option<usize>, Option<usize>), String> {
    if claimed == Some(architecture.name)
        && let Some(problem) = editor.contributed_problem(architecture.name)
    {
        return Err(format!("the decoder {}: {problem}", architecture.name));
    }
    let given = match contribution.profile {
        None => None,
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
    Ok((given, file_profile(editor, architecture)))
}

/// Show Code at the position of the options, with the module's address map.
/// Returns the address of `--address` as Code names it.
fn enter_code(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    architecture: &ContributedArchitecture,
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<Option<VirtualAddress>, String> {
    // The module's map applies as when the module is loaded in the editor,
    // and the addresses are those of Code.
    module.install_map(editor, |_| MapChoice::Auto, &contribution.banks)?;
    editor
        .dispatch(Command::SetMode(ViewMode::Code))
        .map_err(|error| error.to_string())?;
    // --offset .VA, the base and --address count in the units of the decoder,
    // so Code has to use the decoder when they are read. That also holds when
    // the decoder that the file claims counts in other units.
    let unit = u64::from(architecture.unit);
    if unit > 1 || editor.address_unit() > 1 {
        let mode = DecodeMode::Contributed(architecture.name);
        editor
            .dispatch(Command::SetDecodeMode(Some(mode)))
            .map_err(|error| error.to_string())?;
    }
    let applied = startup.apply(editor);
    // File offsets would look like addresses in the report. With raw addressing
    // or a base the map does not apply, and nothing is wrong with it.
    editor.refresh_analysis();
    map_problem(editor)?;
    applied?;
    // The bytes of a function descriptor are no instructions.
    if startup.position == InitialPosition::Entry
        && let Some(problem) = editor.entry_problem()
    {
        return Err(format!("invalid --entry: {problem}"));
    }
    if architecture.version == 1 && editor.endian_override().is_some() {
        return Err(format!(
            "--endian needs a decoder of decoder@2; {} does not receive the byte order",
            architecture.name
        ));
    }
    // An address of a bundle can name a slot, as in Code. A search is for the
    // address itself, which can be one of data.
    let named = contribution
        .address
        .map(|address| match &architecture.bundle {
            Some(bundle) if !contribution.references => {
                VirtualAddress::new(bundle.row_address(address.get()))
            }
            _ => address,
        });
    if let (Some(given), Some(named)) = (contribution.address, named)
        && !contribution.positioned
    {
        // Goto reads the slot itself when Code uses this decoder.
        let slots = editor.bundle_layout().is_some();
        let address = if slots { given } else { named };
        let moved = if slots && contribution.references {
            editor.dispatch(Command::GotoVirtual(address))
        } else {
            editor.goto_expression(&format!(".{:X}", address.get()))
        };
        moved.map_err(|error| format!("--address {:X}: {error}", given.get()))?;
    }
    Ok(named)
}

/// Assemble the text of `--assemble` at the position of the options, as Enter
/// of the editor's field does. No byte changes.
fn assemble(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    id: Option<&str>,
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<AssemblerRecords, String> {
    // The editor assembles at the address of the cursor and takes no other.
    if contribution.address.is_some() && contribution.positioned {
        return Err("--contribution assembler takes --address or a position, not both".into());
    }
    let (architecture, claimed) = choose_decoder(editor, module, id, contribution)?;
    let (given, from_header) = choose_profile(editor, architecture, claimed, contribution)?;
    enter_code(editor, module, architecture, contribution, startup)?;
    editor
        .dispatch(Command::SetDecodeMode(Some(DecodeMode::Contributed(
            architecture.name,
        ))))
        .map_err(|error| error.to_string())?;
    if let Some(chosen) = contribution.profile {
        editor
            .dispatch(Command::SetCpuProfile(Some(CpuProfile::Contributed(
                chosen,
            ))))
            .map_err(|error| error.to_string())?;
    }
    editor.refresh_analysis();
    // The map of the module can name the processor of the file too.
    let from_header = file_profile(editor, architecture).or(from_header);
    let profile = given.or(from_header);
    let offset = editor.cursor();
    let source = contribution.assemble.as_deref().unwrap_or_default();
    let candidates = editor
        .assemble_at_cursor(source)
        .map_err(|error| error.to_string())?;
    let (address, _) = editor.view_address(offset);
    // Reported in the units of the decoder, as `--address` is given.
    let address = address / u64::from(architecture.unit);
    Ok(AssemblerRecords {
        contribution: PointRow::new(
            ContributionPoint::Assembler,
            architecture.name.to_string(),
            &architecture.title,
        ),
        profile: profile.map(|index| architecture.profiles[index].name.to_string()),
        profile_from_header: contribution.profile.is_none() && from_header.is_some(),
        address_bits: architecture.address_bits,
        offset: decimal(offset.get()),
        address: decimal(address),
        candidates: candidates
            .iter()
            .map(|bytes| {
                bytes
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            })
            .collect(),
    })
}

/// Decode from the position of the options, as one run of consecutive
/// addresses.
fn decode(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    (id, arguments): (Option<&str>, &[(String, String)]),
    contribution: &Contribution,
    startup: &FileStartup,
) -> Result<DecoderRecords, String> {
    let manifest = module.manifest;
    let (architecture, claimed) = choose_decoder(editor, module, id, contribution)?;
    let file = decoder_file(manifest, architecture, arguments)?;
    let (given, from_header) = choose_profile(editor, architecture, claimed, contribution)?;
    let named = enter_code(editor, module, architecture, contribution, startup)?;
    // Addresses of the report and of the options count in these.
    let unit = u64::from(architecture.unit);
    editor.refresh_analysis();
    // The map of the module can name the processor of the file too.
    let from_header = file_profile(editor, architecture).or(from_header);
    let profile = given.or(from_header);
    let start = editor.cursor();
    // The records of the file start where the rows start, and all rows have
    // the size of a record.
    let mut architecture = architecture.clone();
    let mut setup = None;
    if let Some(file) = file {
        let name = architecture.name;
        editor
            .configure_decoder(name, &file)
            .map_err(|error| format!("the decoder {name} does not take the file: {error}"))?;
        setup = editor.decoder_setup(name).map(|(setup, _)| setup.clone());
        if let Some(setup) = &setup {
            architecture.longest = setup.record;
        }
    }
    let architecture = &architecture;
    let map = editor.address_map();
    let (address, mapped) = match named {
        Some(address) => (
            // From here on addresses count bytes, as the decoder does.
            address
                .get()
                .checked_mul(unit)
                .ok_or("--address exceeds 64 bits")?,
            !contribution.positioned,
        ),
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
            "address {:X} does not fit the {}-bit addresses of {}",
            address / unit,
            architecture.address_bits,
            architecture.title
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
            None if !contribution.positioned => {
                // A raw file without a base has no mapped addresses.
                let (_, mapped) = editor.view_address(start);
                editor.view_address(FileOffset::new(file)) == (expected, mapped)
            }
            None => true,
        }
    };
    let context_bytes = match setup {
        Some(_) => 0,
        None => architecture.context_bytes(),
    };
    let context = (1..=context_bytes)
        .take_while(|back| precedes(*back as u64))
        .count();
    let count = contribution.count.unwrap_or(DEFAULT_COUNT);
    let (instructions, references, end) = if contribution.references {
        // The rows of an ELF or COFF object have file offsets in Code too.
        if !mapped && (contribution.address.is_some() || !editor.shows_object_file()) {
            return Err("--references needs an address that the file or its map has".into());
        }
        let chosen = contribution.profile.map(CpuProfile::Contributed);
        let (rows, end) = references(editor, (architecture.name, chosen), address, count)?;
        (None, Some(rows), end)
    } else {
        let (rows, end) = decode_run(
            editor,
            module.plugin,
            (architecture, profile, setup.as_ref()),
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
        configuration: setup.map(|setup| ConfigurationRow {
            title: setup.title,
            record_bytes: setup.record,
        }),
        instructions,
        references,
        end: end.name(),
        profile_title: profile.map(|profile| profile.title.clone()),
        longest: architecture.longest,
    })
}

/// The file for the `config=` line of the decoder, which is the only argument
/// that a decoder reads.
fn decoder_file(
    manifest: &AnalysisManifest,
    architecture: &ContributedArchitecture,
    arguments: &[(String, String)],
) -> Result<Option<Vec<u8>>, String> {
    let name = architecture.name;
    let mut decoders = manifest.contributions.decoders.iter();
    let needed = decoders
        .find(|decoder| decoder.id == name.local())
        .and_then(|decoder| manifest.arguments.get(decoder.config?));
    let other = arguments
        .iter()
        .find(|(id, _)| needed.is_none_or(|argument| argument.id != *id));
    if let Some((id, _)) = other {
        return Err(format!(
            "the decoder {name} does not read the argument {}",
            escaped_text(id)
        ));
    }
    let Some(argument) = needed else {
        return Ok(None);
    };
    let (_, path) = arguments.last().ok_or_else(|| {
        format!(
            "the decoder {name} needs a file: {}; give it with --extension-argument {}=FILE",
            escaped_text(&argument.label),
            argument.id
        )
    })?;
    extension_run::read_argument_file(path, MAX_DECODER_CONFIG_BYTES)
        .map(Some)
        .map_err(|error| format!("{}: {error}", escaped_text(&argument.label)))
}

/// Search the file as the reference list of the editor does, for up to
/// `count` places that refer to the cursor, which is at the byte `address`.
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
    // The rows of an ELF or COFF object have file offsets, which count bytes.
    let unit = if editor.shows_object_file() {
        1
    } else {
        editor.address_unit()
    };
    let address = address / unit;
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
            let address = editor.view_address(offset).0 / unit;
            // Only an instruction has a slot. Data keeps its own address.
            let layout = editor.bundle_layout().filter(|_| !hit.kind.is_data());
            let address = layout.map_or(address, |layout| layout.slot_address(address));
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
/// address, for a decoder that looks back. In an image a window also ends where
/// the addresses do not go on, and the next one has the address of Code.
fn decode_run(
    editor: &mut Editor<FileSource>,
    plugin: &Plugin,
    (architecture, profile, setup): (
        &ContributedArchitecture,
        Option<usize>,
        Option<&DecoderSetup>,
    ),
    (mut offset, mut address, map_end): (u64, u64, Option<u64>),
    context: usize,
    count: usize,
) -> Result<(Vec<InstructionRow>, End), String> {
    let longest = usize::from(architecture.longest);
    let file_end = editor.document().len();
    let endian = editor.decode_context().endian;
    let mut first = offset - context as u64;
    let section = editor
        .decoder_code_range(architecture, FileOffset::new(offset))
        .map_err(|error| error.to_string())?;
    if let Some(span) = &section {
        first = first.max(span.start);
    }
    let origin = offset;
    // An address that the options give to a position is not one of the file,
    // so its relocations do not apply.
    let linked = editor.view_address(FileOffset::new(offset)).0 == address;
    let segments = linked && map_end.is_none() && editor.executable().is_some();
    let mut rows = Vec::new();
    let end = loop {
        if rows.len() == count {
            break End::Count;
        }
        let mut mapped = true;
        if segments && offset < file_end {
            let shown = editor.view_address(FileOffset::new(offset));
            if shown.0 != address {
                // Nothing in front of the border precedes the new address.
                (address, first) = (shown.0, offset);
            }
            mapped = shown.1;
        }
        // Without an address a row has its file offset, which counts bytes. So
        // do all rows of an ELF or COFF object.
        let unit = if mapped {
            u64::from(architecture.unit)
        } else {
            1
        };
        let space_room = match architecture.address_end() {
            Some(end) => Some(end.saturating_sub(address)),
            None => (u64::MAX - address).checked_add(1),
        };
        let rooms = [
            (Some(file_end.saturating_sub(offset)), End::File),
            (
                section.as_ref().map(|span| span.end.saturating_sub(offset)),
                End::Section,
            ),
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
        if segments {
            let follows = |byte: u64| {
                let (Some(offset), Some(address)) =
                    (offset.checked_add(byte), address.checked_add(byte))
                else {
                    return false;
                };
                editor.view_address(FileOffset::new(offset)) == (address, mapped)
            };
            let room = (1..len).take_while(|byte| follows(*byte as u64)).count() + 1;
            boundary = room < len;
            len = room;
        }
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
        let before = match setup {
            Some(_) => 0,
            None => (offset - first).min(architecture.context_bytes() as u64) as usize,
        };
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
            records: setup.map(|setup| RecordWindow {
                state: &setup.state,
                first: (offset - origin) / longest as u64,
            }),
        };
        let batch = plugin.decode(&request, monotonic).map_err(|rejection| {
            format!("the decoder {} stopped: {rejection}", architecture.name)
        })?;
        let mut at = 0;
        for mut instruction in batch {
            // The decoder saw every byte that this instruction can have.
            if !boundary && at + longest > len {
                break;
            }
            let next = at + instruction.length;
            let place = (offset + at as u64, address + at as u64);
            if let Some(span) = &section {
                instruction.restrict_code_targets(span, place.0, place.1, architecture.alignment);
            }
            let mut external = None;
            if linked {
                let place = (FileOffset::new(place.0), VirtualAddress::new(place.1));
                let link = editor
                    .link_instruction(architecture.name, place, &bytes[at..next], &mut instruction)
                    .map_err(|error| error.to_string())?;
                if let BranchLink::External(symbol) = link {
                    external = Some(symbol);
                }
            }
            let exchange = |target: &StaticTarget| {
                let decoder = editor.exchange_decoder(architecture.name, target)?;
                Some(decoder.to_string())
            };
            rows.push(InstructionRow {
                external,
                ..InstructionRow::new(
                    place,
                    &bytes[at..next],
                    instruction,
                    (architecture.bundle.as_ref(), unit),
                    exchange,
                )
            });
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
        (layout, unit): (Option<&BundleLayout>, u64),
        exchange: impl Fn(&StaticTarget) -> Option<String>,
    ) -> Self {
        let place = VirtualAddress::new(address);
        let bundle = layout.and_then(|layout| layout.row(place, instruction.length));
        // Code names an instruction by its bundle and the slot.
        let address = bundle.map_or(address, |bundle| bundle.slot_address()) / unit;
        Self {
            offset: decimal(offset),
            address: decimal(address),
            length: instruction.length,
            bytes: bytes.iter().map(|byte| format!("{byte:02X}")).collect(),
            status: instruction.status.name(),
            mark: DecodeStatus::from(instruction.status).mark(),
            text: instruction.text,
            delay_slot: instruction.delay_slot,
            bundle: bundle.map(|bundle| BundleSlot {
                address: decimal(bundle.address.get()),
                slot: bundle.slot,
                first_bit: bundle.bits.first,
                bits: bundle.bits.count,
            }),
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
                    address: decimal(target.address.get() / unit),
                    decoder: exchange(target),
                    value: target.address.get() / unit,
                })
                .collect(),
            external: None,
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
            _ => match &self.configuration {
                Some(file) => writeln!(
                    output,
                    "Profile: {}, {} {} in a record",
                    escaped_text(&file.title),
                    file.record_bytes,
                    if file.record_bytes == 1 {
                        "byte"
                    } else {
                        "bytes"
                    }
                )?,
                None => writeln!(output, "Profile: the decoder's default")?,
            },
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
            // The other rows of a bundle have no address of their own.
            let address = match &row.bundle {
                Some(bundle) if bundle.slot > 0 => " ".repeat(digits),
                _ => format!("{:0digits$X}", row.values.1),
            };
            write!(
                output,
                "FO {:016X} {address}  {:<width$}  ",
                row.values.0,
                row.bytes,
                width = usize::from(self.longest) * 2
            )?;
            match row.mark {
                Some(mark) if row.text.is_empty() => write!(output, "{mark}")?,
                Some(mark) => write!(output, "{mark} ; {}", escaped_text(&row.text))?,
                None if row.status == "ok" => write!(output, "{}", escaped_text(&row.text))?,
                None if row.text.is_empty() => write!(output, "{}", row.status)?,
                None => write!(output, "{} ; {}", escaped_text(&row.text), row.status)?,
            }
            if let Some(slot) = row.delay_slot {
                write!(output, " ; {}", slot.comment())?;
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
                "section" => "the end of the code section",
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
    /// What Code shows with `--count`.
    #[serde(skip_serializing_if = "Option::is_none")]
    code: Option<MapCodeRows>,
}

/// Rows of Code with the decoder that the map names.
#[derive(Serialize)]
struct MapCodeRows {
    decoder: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    arm_revision: Option<String>,
    rows: Vec<MapCodeRow>,
}

#[derive(Serialize)]
struct MapCodeRow {
    offset: String,
    /// Without one for bytes outside the map.
    address: Option<String>,
    bytes: String,
    text: String,
    /// The address that a branch or a call leads to.
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<String>,
    #[serde(skip)]
    values: (u64, Option<u64>, Option<u64>),
}

#[derive(Serialize)]
struct MapRow {
    ranges: Vec<MapRangeRow>,
    mirrors: Vec<MirrorRow>,
    slots: Vec<SlotRow>,
    banks: Vec<BankRow>,
    vectors: Vec<VectorRow>,
    /// The `C` record: `<plugin>.<decoder>.<profile>`, or `-` for code of
    /// another decoder.
    #[serde(skip_serializing_if = "Option::is_none")]
    cpu: Option<String>,
    #[serde(skip)]
    cpu_title: Option<String>,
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
        .ok_or("the module declares contributes=address-map without an address space")?;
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
    let cpu_title = match map.cpu {
        MapCpu::Profile(name) => module
            .plugin
            .architectures()
            .iter()
            .flat_map(|architecture| &architecture.profiles)
            .find(|profile| profile.name == name)
            .map(|profile| profile.title.clone()),
        MapCpu::Default | MapCpu::Other => None,
    };
    let code = match contribution.count {
        Some(count) => {
            if let Some(reason) = address.as_ref().and_then(|found| found.reason.clone()) {
                return Err(reason);
            }
            Some(map_code(editor, module, count)?)
        }
        None => None,
    };
    Ok(MapRecords {
        code,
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
            cpu: match map.cpu {
                MapCpu::Default => None,
                MapCpu::Profile(name) => Some(name.to_string()),
                MapCpu::Other => Some("-".into()),
            },
            cpu_title,
            address,
            offset,
        },
    })
}

/// The rows of Code from the cursor on, as the editor shows them with the map.
fn map_code(
    editor: &mut Editor<FileSource>,
    module: &Module<'_>,
    count: usize,
) -> Result<MapCodeRows, String> {
    let decoders = PluginDecoders::new([Arc::clone(module.plugin)], monotonic)
        .map(|decoders| Arc::new(decoders) as Arc<dyn Decoders>);
    editor.set_decoders(decoders);
    editor.refresh_analysis();
    let context = editor.decode_context();
    let (Some(mode), true) = (
        context.mode,
        editor
            .address_map()
            .is_some_and(|(space, _)| space.code.is_some()),
    ) else {
        return Err(format!(
            "--count needs a map with a code= line; the one of {} names no decoder",
            module.manifest.name
        ));
    };
    let mut rows = Vec::new();
    let (mut at, length) = (editor.cursor(), editor.document().len());
    while rows.len() < count && at.get() < length {
        let part = editor
            .code_viewport(at, (count - rows.len()).min(MAP_CODE_ROWS))
            .map_err(|error| error.to_string())?;
        let Some(last) = part.last() else { break };
        let next = last.offset.get() + last.instruction.length.max(1) as u64;
        rows.extend(part.iter().map(|row| {
            let address = row.mapped.then(|| row.instruction.address.get());
            let target = row.branch_target().map(|target| target.address.get());
            MapCodeRow {
                offset: decimal(row.offset.get()),
                address: address.map(decimal),
                bytes: row
                    .instruction
                    .bytes()
                    .iter()
                    .map(|byte| format!("{byte:02X}"))
                    .collect(),
                text: row.linked_text().into_owned(),
                target: target.map(decimal),
                values: (row.offset.get(), address, target),
            }
        }));
        at = FileOffset::new(next);
    }
    Ok(MapCodeRows {
        decoder: mode.to_string(),
        arm_revision: context.arm_revision.map(|revision| revision.to_string()),
        rows,
    })
}

/// The rows of one call to the decoder.
const MAP_CODE_ROWS: usize = 32;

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
        match (&map.cpu, &map.cpu_title) {
            (Some(name), Some(title)) => {
                writeln!(output, "Profile: {} ({name})", escaped_text(title))?;
            }
            (Some(_), None) => writeln!(output, "Profile: a processor of another decoder")?,
            (None, _) => {}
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
        let Some(code) = &self.code else {
            return Ok(());
        };
        write!(output, "Code with {}", code.decoder)?;
        if let Some(revision) = &code.arm_revision {
            write!(output, " {revision}")?;
        }
        writeln!(output, " ({}):", code.rows.len())?;
        for row in &code.rows {
            let (offset, address, target) = row.values;
            write!(output, "  FO {offset:016X} ")?;
            match address {
                Some(address) => write!(output, "{address:0digits$X}")?,
                None => write!(output, "{:digits$}", "-")?,
            }
            write!(output, "  {:<8}  {}", row.bytes, escaped_text(&row.text))?;
            if let Some(target) = target {
                write!(output, "  -> {target:0digits$X}")?;
            }
            writeln!(output)?;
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
    let (_, arguments) = argument_values(manifest, &request.arguments)?;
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
        // The encodings are printed as `--assemble` prints them.
        if let Records::Assembler(records) = &self.records {
            return records
                .candidates
                .iter()
                .try_for_each(|candidate| writeln!(output, "{candidate}"));
        }
        self.extension.write(output)?;
        match &self.records {
            Records::Decoder(records) => records.write(output),
            Records::Assembler(_) => Ok(()),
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
        assert_eq!(Point::parse("assembler"), Ok(Point::Assembler(None)));
        assert_eq!(
            Point::parse("assembler:avr"),
            Ok(Point::Assembler(Some("avr".into())))
        );
        assert_eq!(Point::parse("format-view"), Ok(Point::FormatView));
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
            "format-view:",
            "format-view:0",
            "pixels:a.b",
        ] {
            assert!(Point::parse(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn banks_are_decimal() {
        assert_eq!(parse_bank("0:1"), Ok((0, 1)));
        assert_eq!(parse_bank("15:1023"), Ok((15, 1023)));
        for invalid in ["16:0", "0:1024", "0", ":1", "0:", "a:1", "0x1:1", "+1:1"] {
            assert!(parse_bank(invalid).is_err(), "accepted {invalid:?}");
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
             --cpu, --endian, --extension-argument and --json"
        );
        let assembler = Point::Assembler(None);
        for flag in ["--offset", "--address", "--arch", "--cpu", "--endian"] {
            assert!(assembler.check_options(&[(flag, true)]).is_ok(), "{flag}");
        }
        for flag in [
            "--count",
            "--references",
            "--bank",
            "--extension-key",
            "--extension-argument",
        ] {
            let error = assembler.check_options(&[(flag, true)]).unwrap_err();
            assert!(
                error.starts_with(&format!("--contribution assembler does not take {flag};")),
                "{error}"
            );
        }
        let map = Point::AddressMap(None);
        for flag in ["--entry", "--count", "--address"] {
            assert!(map.check_options(&[(flag, true)]).is_ok(), "{flag}");
        }
        assert!(map.check_options(&[("--references", true)]).is_err());
        assert!(
            Point::FormatView
                .check_options(&[("--extension-key", true), ("--bank", true)])
                .is_ok()
        );
        assert!(
            Point::Pixels(None)
                .check_options(&[("--extension-copy", true)])
                .is_err()
        );
    }
}
