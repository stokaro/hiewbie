//! Native command-line entry point. File bytes and commands live in the shared core.

mod batch_output;
mod capability_output;
mod clipboard;
mod command_output;
mod compare_output;
mod encoding_output;
mod extension_http;
mod extension_output;
mod extension_program;
mod extension_run;
mod hem_output;
mod hem_run;
mod hem_screen;
mod hiew_ini;
mod hiew_xlt;
mod identify_output;
mod live;
mod logical_output;
mod mcp;
mod native_plugin;
mod patch_output;
mod recovery_output;
mod search_output;
mod settings;
mod startup;
mod structure_output;
mod symbol_output;
mod terminal;
#[cfg(all(test, unix))]
mod test_script;
mod web_link;

use std::env;
use std::ffi::OsString;
use std::io::{self, IsTerminal, Write};
use std::path::PathBuf;
use std::process::ExitCode;

use hiewbie::archive::{Opening, Purpose};
use hiewbie::file::masks::{self, FileArgument};
use hiewbie::file::{DeviceOpenMode, FileSource};
use hiewbie_core::formats::Endian;
use hiewbie_core::instructions::DecodeMode;
use hiewbie_core::instructions::{AddressOperand, ArmRevision, CPU_CATALOG_VERSION, CpuProfile};
use hiewbie_core::raw_detection::RawDetection;
use hiewbie_core::symbols::SymbolKind;
use hiewbie_core::{
    ByteSource, Document, Editor, FileOffset, PlaybackStart, ViewMode, parse_goto,
    parse_virtual_address,
};

use extension_output::contribution::{self, Point};
use startup::{FileStartup, InitialPosition};

const HELP: &str = "hiewbie - a HIEW-inspired terminal hex editor and binary inspector

Usage: hiewbie [OPTIONS] [FILE ...]

FILE can lead into an archive, for example games.zip/ROGUE.EXE. Its last part can
be a mask with * and ?.

Options:
  -r, --read-only      Inspect without allowing an edit transaction
      --subfolders    Look for the masks after it in all subfolders too
                      (/s also accepted on Windows)
      --device        Explicitly open one native device for inspection
      --device-write  Explicitly open one native device for interactive editing
      --dump          Print at most 16 hex rows without requiring a terminal
      --headers       Print bounded executable fields, load mappings, and slices
      --structures    Print a page of format records and checked target ranges
      --ranges        Print file-backed ranges, padding, overlays, and zero-fill
      --pe-checksum   Print a PE checksum preview without writing
      --recovery      Verify an interrupted F9 save and report its state
      --recover-copy OUTPUT  Publish the verified bytes to a new path
      --restore-original     Put the original file or bytes back after an interrupted save
      --clear-recovery       Discard a verified interrupted-save record
      --structure-page N  Select a zero-based page of 64 records (decimal)
      --header-page N Select a zero-based page of 64 fields, regions and slices
      --range-page N  Select a zero-based page of 64 image ranges
      --range-bytes N Write the exact physical bytes of image range N to stdout
      --elf-section N Inspect the read-only decoded ELF section (decimal index)
      --le-page N     Inspect a read-only decoded LE page (one-based decimal)
      --lx-page N     Inspect a read-only decoded LX page (one-based decimal)
      --linear-range N Inspect a read-only LE/LX range from structure record N (zero-based)
      --linear-source-range N Prefer the logical source range of structure record N
      --ne-segment N  Inspect a read-only decoded NE segment (one-based decimal)
      --section-page N  Select a zero-based page of decoded bytes (decimal)
      --disassemble   Print at most 32 code rows without requiring a terminal
      --assemble INSTRUCTION  Print encoding candidates at the selected address
      --search-instructions PATTERN  Find instructions by source or Decode mask
      --search-backward  Search instructions from right to left
      --search-by-byte   Try each byte instead of decoded instruction starts
      --search-range START:END  Restrict the search to a half-open file range
      --search-limit N  Print up to N instruction matches (1–64, decimal)
      --run-extension FILE.hxe  Run a binary extension and print its report
      --extension-block START:END  Select the block a module with input=block analyzes
      --extension-copy OUTPUT  Write the proposed edit to a new file, if a saved decision allows it
      --extension-output OUTPUT  Write what the extension derives to a new file
      --extension-append OUTPUT  Add it to the end of the file, or create the file
      --extension-argument ID=VALUE  Set a value the extension asks for (repeatable)
      --extension-service FILE.hxe   Load a service the extension uses (repeatable)
      --extension-child FILE.hxe     Inspect one selected image with a read-only document plugin
      --extension-allow NAME         Let it use a server or a program of its manifest (repeatable)
      --contribution POINT[:ID]  Run one contribution point of the extension instead:
                      decoder[:ID], address-map[:ID], format-view, pixels[:VIEW], or
                      assembler[:ID] with --assemble, which changes no byte
      --address ADDR  Address of the first instruction, or an address to look up in
                      the map (hex, or decimal with suffix t)
      --count N       Decode up to N instructions (1–1024, decimal, default 16)
      --references    List up to N places that refer to the address instead
      --bank SLOT:BANK  Select a bank of the extension's map first (decimal, repeatable)
      --extension-key KEY  Press a key on the screens of the format view (repeatable,
                      in order): F2-F12, Enter, Tab, Esc, Up, Down, Left, Right, PgUp,
                      PgDn, Home, End, a character, or =TEXT to answer a prompt
      --run-hem MODULE  Run an original 32-bit HEM module through the installed isolated helper
      --hem-answer TEXT Answer its next question: a key, a menu item, text, text:TEXT,
                        hex:BYTES, Esc, or Break for a waiting loop (repeatable, in order)
      --hem-peer MODULE Load another HEM module that the first one calls through Hem2Hem
                        (repeatable)
      --hem-timeout SECONDS  Stop a module that does not answer for SECONDS (default 120)
      --symbols       Print at most 64 parsed symbols, imports, and exports
      --imports       Print at most 64 parsed imports
      --exports       Print at most 64 parsed exports
      --key-report    Inspect terminal key delivery without opening a file
      --capabilities  Report compiled features, backends, and limitations
      --commands      List semantic command IDs and argument schemas
      --encodings     List native encodings and individual operation capabilities
      --identify FILE...  Say what each file is and list facts about executables; must
                      come first. With --brief, print only one line per file
      --json          Emit a schema v1 report (with --identify, --capabilities, --commands,
                      --encodings, or an extension run; schema v3 with --contribution)
      --apply-patch PATCH FILE [OUTPUT]  Check a patch, then save FILE or write a new file
      --batch FILE...  Show what one operation would change in each file, or write it;
                      must come first. Takes these options:
          --find HEX   Replace every match of these bytes; ? matches any digit
          --replace HEX  Put these bytes there; ?? keeps the byte, \"\" deletes the match
          --matches N  Refuse a file with another number of matches (decimal)
          --script SCRIPT  Run the commands of --replay-commands instead
          --output-dir DIR  Write each changed file under its own name into DIR
          --in-place   Save each changed file
          --keep-going  Write the other files when one of them fails
          --json       Print a schema v1 report
      --compare LEFT RIGHT  Show the differences of two files; must come first. Takes
                      these options, and --json prints a schema v1 report:
          --anchor L:R  These offsets of both files belong together (hex, or decimal
                       with suffix t); can be used several times
          --align      Find inserted and removed bytes and set the anchors behind them
      --mcp           Serve the session that a running editor shares to an MCP client,
                      such as an AI assistant; must come first
          --session N  Use the editor with this process number
      --replay-commands SCRIPT FILE  Replay semantic commands in memory
      --macro SCRIPT  Replay a portable JSON macro when opening a file
      --replay-offset OFFSET  Start --macro or --replay-commands at this file offset
                      (hex, or decimal with suffix t) instead of the recorded one
      --replay-mode MODE  Start it in text, hex, or decode instead of the recorded mode
      --offset VALUE  Start at a file offset, .VA, or DOS segment:offset
      --entry         Start at the parsed entry point
      --end           Start at the last byte, or byte zero for an empty file
      --mode MODE     Start in text, hex, or decode (also code) when viewing
      /O{h,t,c}=POS   Set startup mode and position together (offset, END, or OEP)
      --arch MODE     auto, x86-16, x86-32, x86-64, arm, thumb, or aarch64;
                      PLUGIN.DECODER with --contribution decoder or assembler
      --cpu PROFILE   Qualify x86 Decode: intel-x87, intel-90672, amd-x87,
                      amd-SIGNATURE, amd-fFAMILY-mMODEL-sSTEPPING, or x86-strict;
                      Arm Decode: cortex-a9, cortex-a53, or cortex-a710 + -rNpM;
                      PLUGIN.DECODER.PROFILE with --contribution decoder or
                      assembler
      --arm-revision REV  Decode ARM/Thumb as one version: armv4t, armv5t, armv5te,
                          armv5tej, armv6, armv6k, armv6t2, armv7 or armv8
      --endian ORDER  Override instruction order: little or big
      --base VALUE    Raw virtual base (hex, or decimal with suffix t); implies raw
      --raw           Force raw interpretation; use --arch to select its decoder
      --dos-com       Interpret a headerless program at DOS segment offset 0100h
      --slice INDEX   Select a zero-based universal Mach-O slice (decimal)
      --config PATH   Read versioned local preferences
      --ini PATH      Read selected HIEW INI fields (/INI=PATH also accepted)
      --ini-mode MODE  8.63 (default) or later for supported newer INI fields
      --tab-size N    Set Text tab stops to 1..32 columns without enabling tabs
      --code-comment-color BYTE  Set the Decode comment attribute (decimal or 0xNN)
      --profile NAME  Select a saved or built-in profile
      --theme NAME    classic, high-contrast, monochrome, or forest
      --wide-layout   Up to 32 bytes per Hex row, compact Help (default)
      --hiew-layout   Up to 16 bytes per Hex row and full-width Help
      --hex-line-width N  Start Hex with fixed rows of 1..64 bytes where they fit
      --later-keys MODE  on uses the Hex and ruler keys of HIEW 8.79 to 8.89
      --save-edit-undo MODE  on keeps the bytes that F9 replaces for F3 in edit
      --alert-sound MODE  on rings the bell when a red window opens (Alt+B)
      --bar MODE      left, right, or percent: where the file position is shown
      --kbd-flush MODE  on discards queued keypresses, off preserves typeahead
      --naked-operands MODE  on starts Decode with Alt+F11 Naked operands
      --state PATH    Read and save isolated document positions (/SAV=PATH also accepted)
      --import-hiew-state SOURCE DEST [--map WINDOWS_ROOT LOCAL_ROOT] [--encoding NAME]
                      Convert HIEW 8.63 session history to a new hiewbie state file
      --write-config PATH  Write the effective preferences atomically and exit
  -h, --help           Print this help
  -V, --version        Print the version
      --              Treat remaining arguments as filenames

Select one noninteractive output mode at a time.
Raw/base interpretation cannot be combined with --slice.
Capability reporting accepts no files or inspection options.

Examples:
  hiewbie program.bin
  hiewbie --identify program.exe library.dll
  hiewbie --capabilities --json
  hiewbie --commands --json
  hiewbie --batch --find '74 ?? 48' --replace 'EB ?? ??' a.dll b.dll
  hiewbie --compare old.bin new.bin --anchor 200:240
  hiewbie --replay-commands scenario.json program.bin
  hiewbie --replay-commands scenario.json program.bin --replay-offset 200
  hiewbie --read-only program.bin
  hiewbie --dump --offset 0x100 program.bin
  hiewbie --dump --offset 256t program.bin
  hiewbie --headers program.exe
  hiewbie --structures --structure-page 0 firmware.te
  hiewbie --imports program.exe
  hiewbie --symbols --slice 1 universal-macho
  hiewbie --disassemble --entry program.exe
  hiewbie --disassemble --raw --arch x86-64 --base 0x400000 code.bin
  hiewbie --disassemble --slice 1 --entry universal-macho
  hiewbie --assemble \"adrp x0, 4000\" --arch aarch64 --base 0x1000 code.bin
  hiewbie --search-instructions \"jmp 80 / ret\" --raw --arch x86-32 code.bin
  hiewbie --run-extension zip-entries.hxe --json archive.zip
  hiewbie --run-extension chip8-decoder.hxe --contribution decoder --base 200 game.ch8
  hiewbie --run-extension header-fields.hxe --contribution format-view --json file.hdf
  hiewbie --run-extension avr.hxe --contribution assembler --assemble \"ldi r16, 1\" fw.bin

Start without a file to open the file browser.
F1 or Ctrl+/ opens contextual editor Help.
View: F9 opens the file browser. Enter cycles Text/Hex/Decode and F4 selects a mode.
      F3 begins editing in Hex or Decode. Ctrl+E also works in Text.
      F5/Ctrl+G goes to an offset. F7/Ctrl+F searches.
      Shift+F7, Ctrl+Enter, or Ctrl+R repeats the search.
      + saves a screen, - restores it, and Alt+1 through Alt+8 select bookmarks.
      Alt+- removes the active bookmark. Alt+0 clears all view bookmarks.
      Ctrl+Backspace opens History; Tab cycles visited files.
      Ctrl+F9 selects command-line files; Ctrl+F11/F12 moves between them.
Code: F8/Ctrl+O shows headers; Ctrl+A opens the analysis profile.
      Shift+F1 switches x86 and ARM; Ctrl+F1/Ctrl+B cycles the width.
      / resynchronizes; Backspace returns.
      The profile selects architecture, instruction byte order, and raw base.
      Headers: S selects a slice; F7 imports; F9 exports; N symbols; T structures.
      Symbol/structure tables: Enter follows target bytes; R follows the record.
      Displayed branch labels follow targets. JumpTable configures labels and return.
Edit: F9/Ctrl+S saves; Esc discards. Ctrl+Z/Ctrl+Y undo or redo.
      In Hex, Tab switches between byte and character entry. In Decode, Tab opens the assembler.
      During byte overwrite, a pending high digit can be saved with the existing low digit.
      Byte insertion requires both digits. F3 restores the current source byte.
View Esc quits and restores the opening modification time after a save.
View F10 quits with the current modification time.
F1 opens help. Supported prompts accept bracketed paste as data.

PE/ELF/Mach-O/TE/COFF inspection covers headers, sections, and load mappings.
Symbols are loaded on request; coverage notes identify unparsed loader metadata.
Mach-O/TE expose bounded relocation metadata; relocations are never applied.
Textual assembly covers selected little-endian x86 and AArch64 instructions, and
ARM and Thumb instructions of the selected version in both byte orders.
ARM and Thumb support big-endian instruction storage.
Linked ARM ELF BE8 and AArch64 use little-endian instructions in automatic mode.
";

const MAX_HEADER_ITEMS: usize = 64;
const MAX_DISASSEMBLY_ROWS: usize = 32;

#[derive(Debug, Eq, PartialEq)]
enum OutputMode {
    Interactive,
    Dump,
    Headers,
    Structures,
    Ranges,
    RangeBytes(usize),
    PeChecksum,
    Logical(logical_output::Kind, usize),
    Disassemble,
    Assemble(String),
    SearchInstructions(Box<search_output::Query>),
    Symbols,
    Imports,
    Exports,
    Extension(Box<extension_output::Request>),
    Hem(Box<hem_output::Request>),
}

#[derive(Debug, Eq, PartialEq)]
struct Options {
    path: PathBuf,
    additional_paths: Vec<PathBuf>,
    read_only: bool,
    device_access: Option<DeviceOpenMode>,
    output: OutputMode,
    startup: FileStartup,
    structure_page: usize,
    header_page: usize,
    range_page: usize,
    section_page: usize,
    preferences: settings::Options,
    startup_macro: Option<PathBuf>,
    /// Where the startup macro starts: the recorded mode and offset, or
    /// those given with `--replay-mode` and `--replay-offset`.
    macro_start: PlaybackStart,
}

#[derive(Debug, Eq, PartialEq)]
enum RecoveryAction {
    Inspect,
    Copy(PathBuf),
    Restore,
    Clear,
}

#[derive(Debug, Eq, PartialEq)]
enum Invocation {
    Help,
    Version,
    KeyReport,
    Identify(identify_output::Request),
    Capabilities {
        json: bool,
    },
    Commands {
        json: bool,
    },
    Encodings {
        json: bool,
    },
    ReplayCommands {
        script: PathBuf,
        source: PathBuf,
        start: PlaybackStart,
    },
    Browse {
        read_only: bool,
        preferences: settings::Options,
    },
    Run(Box<Options>),
    WriteConfig(settings::Options),
    ImportHiewState(settings::state::legacy::Import),
    ApplyPatch(patch_output::Request),
    Batch(batch_output::Request),
    Compare(compare_output::Request),
    Recovery {
        action: RecoveryAction,
        source: PathBuf,
    },
}

#[derive(Clone, Copy)]
enum Report {
    Capabilities,
    Commands,
    Encodings,
}

/// Replace the masks of the command line by the files that they match.
fn expand_masks(files: Vec<FileArgument>) -> Result<Vec<PathBuf>, String> {
    masks::expand(files, &mut |warning| {
        eprintln!("hiewbie: {}", terminal::escaped_text(&warning));
    })
    .map_err(|error| terminal::escaped_text(&error))
}

fn parse_args(args: impl IntoIterator<Item = OsString>) -> Result<Invocation, String> {
    let mut args = args.into_iter().peekable();
    if args
        .peek()
        .is_some_and(|argument| argument == "--key-report")
    {
        args.next();
        return if args.next().is_none() {
            Ok(Invocation::KeyReport)
        } else {
            Err("--key-report must be used by itself".into())
        };
    }
    if args
        .next_if(|argument| argument == "--import-hiew-state")
        .is_some()
    {
        return settings::state::legacy::Import::parse(args).map(Invocation::ImportHiewState);
    }
    if args.peek().is_some_and(|argument| argument == "--identify") {
        args.next();
        return identify_output::Request::parse(args).map(Invocation::Identify);
    }
    if args
        .peek()
        .is_some_and(|argument| argument == "--apply-patch")
    {
        args.next();
        return patch_output::Request::parse(args).map(Invocation::ApplyPatch);
    }
    if args.peek().is_some_and(|argument| argument == "--batch") {
        args.next();
        return batch_output::Request::parse(args).map(Invocation::Batch);
    }
    if args.peek().is_some_and(|argument| argument == "--compare") {
        args.next();
        return compare_output::Request::parse(args).map(Invocation::Compare);
    }
    if args
        .peek()
        .is_some_and(|argument| argument == "--replay-commands")
    {
        args.next();
        let (Some(script), Some(source)) = (args.next(), args.next()) else {
            return Err("--replay-commands requires exactly SCRIPT and FILE".into());
        };
        let mut start = ReplayStart::default();
        while let Some(argument) = args.next() {
            let argument = argument
                .into_string()
                .map_err(|_| "--replay-commands requires exactly SCRIPT and FILE")?;
            let (flag, inline) = match argument.split_once('=') {
                Some((flag, value)) => (flag.to_owned(), Some(value.to_owned())),
                None => (argument, None),
            };
            if !ReplayStart::FLAGS.contains(&flag.as_str()) {
                return Err(
                    "--replay-commands accepts only --replay-offset and --replay-mode after SCRIPT and FILE"
                        .into(),
                );
            }
            let value = match inline {
                Some(value) => value,
                None => args
                    .next()
                    .ok_or_else(|| format!("{flag} requires a value"))?
                    .into_string()
                    .map_err(|_| format!("{flag} must be valid text"))?,
            };
            start.set(&flag, &value)?;
        }
        return Ok(Invocation::ReplayCommands {
            script: script.into(),
            source: source.into(),
            start: start.policy(),
        });
    }
    let mut files = Vec::new();
    let mut subfolders = false;
    let mut read_only = false;
    let mut device_access = None;
    let mut output = None;
    let mut recovery = None;
    let mut offset = None;
    let mut entry = false;
    let mut end = false;
    let mut mode = None;
    let mut legacy_start = None;
    let mut architecture = None;
    let mut cpu = None;
    let mut arm_revision = None;
    let mut endian = None;
    let mut base = None;
    let mut raw = false;
    let mut dos_com = false;
    let mut slice = None;
    let mut structure_page = None;
    let mut header_page = None;
    let mut range_page = None;
    let mut section_page = None;
    let mut search = search_output::Options::default();
    let mut extension_block = None;
    let mut extension_copy = None;
    let mut hem_answers = Vec::new();
    let mut hem_peers: Vec<PathBuf> = Vec::new();
    let mut hem_timeout: Option<std::time::Duration> = None;
    let mut extension_derived = None;
    let mut extension_arguments = Vec::<(String, String)>::new();
    let mut extension_services = Vec::new();
    let mut extension_child = None;
    let mut extension_allowed = Vec::new();
    let mut contribution = None;
    let mut assemble = None;
    let mut contribution_address = None;
    let mut contribution_count = None;
    let mut contribution_references = false;
    let mut contribution_banks = Vec::<(usize, usize)>::new();
    let mut extension_keys = Vec::new();
    let mut preferences = settings::Options::default();
    let mut startup_macro = None;
    let mut replay_start = ReplayStart::default();
    let mut positional_only = false;
    let mut report = None;
    let mut json = false;

    while let Some(arg) = args.next() {
        if !positional_only {
            match arg.to_str() {
                Some("--") => {
                    positional_only = true;
                    continue;
                }
                Some("--help" | "-h") => return Ok(Invocation::Help),
                Some("--version" | "-V") => return Ok(Invocation::Version),
                Some("--key-report") => return Err("--key-report must be used by itself".into()),
                Some("--capabilities" | "--commands" | "--encodings") => {
                    let selected = match arg.to_str() {
                        Some("--commands") => Report::Commands,
                        Some("--encodings") => Report::Encodings,
                        _ => Report::Capabilities,
                    };
                    if report.replace(selected).is_some() {
                        return Err(
                            "select one of --capabilities, --commands and --encodings once".into(),
                        );
                    }
                    continue;
                }
                Some(argument) if FileArgument::is_subfolder_switch(argument) => {
                    subfolders = true;
                    continue;
                }
                Some("--identify") => {
                    return Err("--identify must come first, followed by files".into());
                }
                Some("--apply-patch") => {
                    return Err("--apply-patch must come first, followed by PATCH and FILE".into());
                }
                Some("--replay-commands") => {
                    return Err(
                        "--replay-commands must come first, followed by SCRIPT and FILE".into(),
                    );
                }
                Some("--json") => {
                    if json {
                        return Err("--json may be supplied only once".into());
                    }
                    json = true;
                    continue;
                }
                Some("--read-only" | "-r") => {
                    read_only = true;
                    continue;
                }
                Some("--device" | "--device-write") => {
                    let access = if arg == "--device" {
                        DeviceOpenMode::ReadOnly
                    } else {
                        DeviceOpenMode::Write
                    };
                    if device_access.replace(access).is_some() {
                        return Err("select either --device or --device-write once".into());
                    }
                    continue;
                }
                Some("--assemble") => {
                    let source = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .filter(|value| !value.trim().is_empty())
                        .ok_or("--assemble requires an instruction")?;
                    if assemble.replace(source).is_some() {
                        return Err("noninteractive output modes are mutually exclusive".into());
                    }
                    continue;
                }
                Some("--search-instructions") => {
                    let pattern = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .filter(|value| !value.trim().is_empty())
                        .ok_or("--search-instructions requires an assembly pattern")?;
                    let query = Box::new(search_output::Query {
                        pattern,
                        options: search_output::Options::default(),
                    });
                    if output
                        .replace(OutputMode::SearchInstructions(query))
                        .is_some()
                    {
                        return Err("noninteractive output modes are mutually exclusive".into());
                    }
                    continue;
                }
                Some("--search-backward") => {
                    search.backward = true;
                    continue;
                }
                Some("--search-by-byte") => {
                    search.by_byte = true;
                    continue;
                }
                Some("--search-range") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--search-range requires file offsets START:END")?;
                    set_once(
                        &mut search.range,
                        search_output::parse_range("--search-range", &value)?,
                        "--search-range",
                    )?;
                    continue;
                }
                Some("--run-extension") => {
                    let manifest = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--run-extension requires a .hxe extension path")?;
                    let request = Box::new(extension_output::Request {
                        manifest: manifest.into(),
                        ..Default::default()
                    });
                    if output.replace(OutputMode::Extension(request)).is_some() {
                        return Err("noninteractive output modes are mutually exclusive".into());
                    }
                    continue;
                }
                Some("--run-hem") => {
                    let module = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--run-hem requires a module path")?;
                    let request = Box::new(hem_output::Request {
                        module: module.into(),
                        block: None,
                        copy: None,
                        answers: Vec::new(),
                        peers: Vec::new(),
                        quiet: hem_output::QUIET_TIME,
                        json: false,
                    });
                    if output.replace(OutputMode::Hem(request)).is_some() {
                        return Err("noninteractive output modes are mutually exclusive".into());
                    }
                    continue;
                }
                Some("--hem-answer") => {
                    let answer = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--hem-answer requires text in UTF-8")?;
                    hem_answers.push(answer);
                    continue;
                }
                Some("--hem-peer") => {
                    let peer = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--hem-peer requires a module path")?;
                    if hem_peers.len() == hem_output::MAX_PEERS {
                        return Err(format!(
                            "--hem-peer may be given at most {} times",
                            hem_output::MAX_PEERS
                        ));
                    }
                    hem_peers.push(peer.into());
                    continue;
                }
                Some("--hem-timeout") => {
                    let seconds = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .and_then(|value| value.parse::<u64>().ok())
                        .filter(|seconds| (1..=hem_output::MAX_QUIET_SECONDS).contains(seconds))
                        .ok_or(format!(
                            "--hem-timeout requires seconds from 1 to {}",
                            hem_output::MAX_QUIET_SECONDS
                        ))?;
                    set_once(
                        &mut hem_timeout,
                        std::time::Duration::from_secs(seconds),
                        "--hem-timeout",
                    )?;
                    continue;
                }
                Some("--extension-block") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--extension-block requires file offsets START:END")?;
                    set_once(
                        &mut extension_block,
                        search_output::parse_range("--extension-block", &value)?,
                        "--extension-block",
                    )?;
                    continue;
                }
                Some("--extension-copy") => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--extension-copy requires an output path")?;
                    set_once(&mut extension_copy, PathBuf::from(path), "--extension-copy")?;
                    continue;
                }
                Some("--extension-argument") => {
                    let given = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--extension-argument requires ID=VALUE in UTF-8")?;
                    let (id, value) = given
                        .split_once('=')
                        .ok_or("--extension-argument requires ID=VALUE")?;
                    if extension_arguments.iter().any(|(other, _)| other == id) {
                        return Err(format!(
                            "--extension-argument {id} may be supplied only once"
                        ));
                    }
                    extension_arguments.push((id.to_owned(), value.to_owned()));
                    continue;
                }
                Some("--extension-child") => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--extension-child requires a .hxe extension path")?;
                    set_once(
                        &mut extension_child,
                        PathBuf::from(path),
                        "--extension-child",
                    )?;
                    continue;
                }
                Some("--extension-service") => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--extension-service requires a .hxe extension path")?;
                    extension_services.push(PathBuf::from(path));
                    continue;
                }
                Some("--extension-allow") => {
                    let name = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .filter(|name| !name.is_empty())
                        .ok_or(
                            "--extension-allow requires a server or a program of the manifest",
                        )?;
                    extension_allowed.push(name);
                    continue;
                }
                Some(flag @ ("--extension-output" | "--extension-append")) => {
                    let append = flag == "--extension-append";
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or_else(|| format!("{flag} requires an output path"))?;
                    set_once(
                        &mut extension_derived,
                        (PathBuf::from(path), append),
                        "one of --extension-output and --extension-append",
                    )?;
                    continue;
                }
                Some("--contribution") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--contribution requires POINT[:ID]")?;
                    set_once(&mut contribution, Point::parse(&value)?, "--contribution")?;
                    continue;
                }
                Some("--address") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--address requires a hexadecimal address")?;
                    let address = parse_virtual_address(&value)
                        .map_err(|error| format!("invalid --address: {error}"))?;
                    set_once(&mut contribution_address, address, "--address")?;
                    continue;
                }
                Some("--count") => {
                    let count = args
                        .next()
                        .and_then(|value| value.to_str()?.parse::<usize>().ok())
                        .filter(|count| (1..=contribution::MAX_COUNT).contains(count))
                        .ok_or(format!(
                            "--count requires a decimal count from 1 to {}",
                            contribution::MAX_COUNT
                        ))?;
                    set_once(&mut contribution_count, count, "--count")?;
                    continue;
                }
                Some("--references") => {
                    contribution_references = true;
                    continue;
                }
                Some("--bank") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--bank requires SLOT:BANK")?;
                    let (slot, bank) = contribution::parse_bank(&value)?;
                    if contribution_banks.iter().any(|(other, _)| *other == slot) {
                        return Err(format!("--bank selects slot {slot} more than once"));
                    }
                    contribution_banks.push((slot, bank));
                    continue;
                }
                Some("--extension-key") => {
                    let value = args
                        .next()
                        .and_then(|value| value.into_string().ok())
                        .ok_or("--extension-key requires KEY in UTF-8")?;
                    if extension_keys.len() == contribution::MAX_KEYS {
                        return Err(format!(
                            "--extension-key can be given at most {} times",
                            contribution::MAX_KEYS
                        ));
                    }
                    extension_keys.push(contribution::Press::parse(&value)?);
                    continue;
                }
                Some("--search-limit") => {
                    let limit = args
                        .next()
                        .and_then(|value| value.to_str()?.parse::<usize>().ok())
                        .filter(|limit| (1..=search_output::MAX_MATCHES).contains(limit))
                        .ok_or("--search-limit requires a decimal count from 1 to 64")?;
                    set_once(&mut search.limit, limit, "--search-limit")?;
                    continue;
                }
                Some(
                    "--dump" | "--headers" | "--structures" | "--ranges" | "--disassemble"
                    | "--symbols" | "--imports" | "--exports" | "--pe-checksum",
                ) => {
                    let mode = match arg.to_str() {
                        Some("--dump") => OutputMode::Dump,
                        Some("--headers") => OutputMode::Headers,
                        Some("--structures") => OutputMode::Structures,
                        Some("--ranges") => OutputMode::Ranges,
                        Some("--pe-checksum") => OutputMode::PeChecksum,
                        Some("--symbols") => OutputMode::Symbols,
                        Some("--imports") => OutputMode::Imports,
                        Some("--exports") => OutputMode::Exports,
                        _ => OutputMode::Disassemble,
                    };
                    if output.replace(mode).is_some() {
                        return Err("noninteractive output modes are mutually exclusive".into());
                    }
                    continue;
                }
                Some("--recovery") => {
                    set_once(&mut recovery, RecoveryAction::Inspect, "recovery action")?;
                    continue;
                }
                Some("--recover-copy") => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--recover-copy requires an output path")?;
                    set_once(
                        &mut recovery,
                        RecoveryAction::Copy(path.into()),
                        "recovery action",
                    )?;
                    continue;
                }
                Some("--restore-original") => {
                    set_once(&mut recovery, RecoveryAction::Restore, "recovery action")?;
                    continue;
                }
                Some("--clear-recovery") => {
                    set_once(&mut recovery, RecoveryAction::Clear, "recovery action")?;
                    continue;
                }
                Some(flag @ ("--hiew-layout" | "--wide-layout")) => {
                    set_once(&mut preferences.wide, flag == "--wide-layout", "Hex layout")?;
                    continue;
                }
                Some("--macro") => {
                    let path = args
                        .next()
                        .filter(|path| !path.is_empty())
                        .ok_or("--macro requires a script path")?;
                    set_once(&mut startup_macro, PathBuf::from(path), "--macro")?;
                    continue;
                }
                Some(
                    flag @ ("--config"
                    | "--ini"
                    | "--state"
                    | "--write-config"
                    | "--profile"
                    | "--theme"
                    | "--bar"
                    | "--kbd-flush"
                    | "--naked-operands"
                    | "--ini-mode"
                    | "--tab-size"
                    | "--hex-line-width"
                    | "--later-keys"
                    | "--save-edit-undo"
                    | "--alert-sound"
                    | "--code-comment-color"),
                ) => {
                    let value = args
                        .next()
                        .filter(|value| !value.is_empty())
                        .ok_or_else(|| format!("{flag} requires a value"))?;
                    set_preference(&mut preferences, flag, value)?;
                    continue;
                }
                Some("--entry") => {
                    entry = true;
                    continue;
                }
                Some("--end") => {
                    if std::mem::replace(&mut end, true) {
                        return Err("duplicate --end".into());
                    }
                    continue;
                }
                Some("--raw") => {
                    raw = true;
                    continue;
                }
                Some("--dos-com") => {
                    if std::mem::replace(&mut dos_com, true) {
                        return Err("duplicate --dos-com".into());
                    }
                    continue;
                }
                _ => {}
            }
            if let Some(argument) = arg.to_str() {
                let (flag, inline) = argument
                    .split_once('=')
                    .map_or((argument, None), |(flag, value)| (flag, Some(value)));
                if let Some(value) = inline {
                    let legacy_mode = match flag.to_ascii_lowercase().as_str() {
                        "/oh" => Some(ViewMode::Hex),
                        "/ot" => Some(ViewMode::Text),
                        "/oc" => Some(ViewMode::Code),
                        _ => None,
                    };
                    if let Some(legacy_mode) = legacy_mode {
                        legacy_start = Some((legacy_mode, value.to_owned()));
                        continue;
                    }
                }
                if flag.eq_ignore_ascii_case("/macro0") && inline.is_some() {
                    return Err(
                        "Legacy /MACRO0 scripts are unavailable; use --macro with hiewbie JSON"
                            .into(),
                    );
                }
                if flag == "--macro" {
                    let path = inline
                        .filter(|value| !value.is_empty())
                        .ok_or("--macro requires a script path")?;
                    set_once(&mut startup_macro, PathBuf::from(path), "--macro")?;
                    continue;
                }
                let preference_flag = if flag.eq_ignore_ascii_case("/ini") {
                    "--ini"
                } else if flag.eq_ignore_ascii_case("/sav") {
                    "--state"
                } else {
                    flag
                };
                if matches!(
                    preference_flag,
                    "--config"
                        | "--ini"
                        | "--ini-mode"
                        | "--tab-size"
                        | "--hex-line-width"
                        | "--later-keys"
                        | "--save-edit-undo"
                        | "--alert-sound"
                        | "--code-comment-color"
                        | "--state"
                        | "--write-config"
                        | "--profile"
                        | "--theme"
                        | "--bar"
                        | "--kbd-flush"
                        | "--naked-operands"
                ) && let Some(value) = inline
                {
                    if value.is_empty() {
                        return Err(format!("{preference_flag} requires a value"));
                    }
                    set_preference(&mut preferences, preference_flag, value.into())?;
                    continue;
                }
                if matches!(
                    flag,
                    "--offset"
                        | "--mode"
                        | "--replay-offset"
                        | "--replay-mode"
                        | "--arch"
                        | "--endian"
                        | "--cpu"
                        | "--arm-revision"
                        | "--base"
                        | "--slice"
                        | "--structure-page"
                        | "--header-page"
                        | "--range-page"
                        | "--range-bytes"
                        | "--elf-section"
                        | "--le-page"
                        | "--lx-page"
                        | "--linear-range"
                        | "--linear-source-range"
                        | "--ne-segment"
                        | "--section-page"
                ) {
                    let value = match inline {
                        Some(value) => value.to_owned(),
                        None => args
                            .next()
                            .ok_or_else(|| format!("{flag} requires a value"))?
                            .into_string()
                            .map_err(|_| format!("{flag} must be valid text"))?,
                    };
                    match flag {
                        "--offset" => set_once(&mut offset, value, flag)?,
                        "--replay-offset" | "--replay-mode" => replay_start.set(flag, &value)?,
                        "--mode" => {
                            let selected = match value.to_ascii_lowercase().as_str() {
                                "text" => ViewMode::Text,
                                "hex" => ViewMode::Hex,
                                "decode" | "code" => ViewMode::Code,
                                _ => return Err("--mode must be text, hex, or decode".into()),
                            };
                            set_once(&mut mode, selected, flag)?;
                        }
                        "--arch" => {
                            let mode = if value == "auto" {
                                None
                            } else {
                                Some(
                                    value
                                        .parse::<DecodeMode>()
                                        .map_err(|error| format!("invalid --arch: {error}"))?,
                                )
                            };
                            set_once(&mut architecture, mode, flag)?;
                        }
                        "--cpu" => {
                            let profile = value
                                .parse::<CpuProfile>()
                                .map_err(|error| format!("--cpu: {error}"))?;
                            set_once(&mut cpu, profile, flag)?;
                        }
                        "--arm-revision" => {
                            let revision = value
                                .parse::<ArmRevision>()
                                .map_err(|error| format!("--arm-revision: {error}"))?;
                            set_once(&mut arm_revision, revision, flag)?;
                        }
                        "--endian" => {
                            let order = match value.as_str() {
                                "little" => Endian::Little,
                                "big" => Endian::Big,
                                _ => return Err("--endian must be little or big".into()),
                            };
                            set_once(&mut endian, order, flag)?;
                        }
                        "--base" => set_once(
                            &mut base,
                            parse_virtual_address(&value)
                                .map_err(|error| format!("invalid --base: {error}"))?,
                            flag,
                        )?,
                        "--slice" => {
                            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit())
                            {
                                return Err("--slice requires a non-negative decimal index".into());
                            }
                            set_once(
                                &mut slice,
                                value
                                    .parse::<usize>()
                                    .map_err(|_| "--slice index is too large")?,
                                flag,
                            )?;
                        }
                        "--structure-page"
                        | "--header-page"
                        | "--range-page"
                        | "--range-bytes"
                        | "--section-page"
                        | "--elf-section"
                        | "--le-page"
                        | "--lx-page"
                        | "--ne-segment"
                        | "--linear-range"
                        | "--linear-source-range" => {
                            if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit())
                            {
                                return Err(format!(
                                    "{flag} requires a non-negative decimal index"
                                ));
                            }
                            let index = value
                                .parse::<usize>()
                                .map_err(|_| format!("{flag} index is too large"))?;
                            match flag {
                                "--structure-page" => set_once(&mut structure_page, index, flag)?,
                                "--header-page" => set_once(&mut header_page, index, flag)?,
                                "--range-page" => set_once(&mut range_page, index, flag)?,
                                "--range-bytes" => {
                                    if output.replace(OutputMode::RangeBytes(index)).is_some() {
                                        return Err(
                                            "noninteractive output modes are mutually exclusive"
                                                .into(),
                                        );
                                    }
                                }
                                "--section-page" => set_once(&mut section_page, index, flag)?,
                                _ => {
                                    use logical_output::Kind;
                                    let kind = match flag {
                                        "--le-page" | "--lx-page" if index == 0 => {
                                            return Err(format!(
                                                "{flag} uses one-based page numbers"
                                            ));
                                        }
                                        "--ne-segment" if index == 0 => {
                                            return Err(
                                                "--ne-segment uses one-based segment numbers"
                                                    .into(),
                                            );
                                        }
                                        "--le-page" => Kind::LePage,
                                        "--lx-page" => Kind::LxPage,
                                        "--linear-range" | "--linear-source-range" => {
                                            Kind::LinearRange {
                                                source: flag == "--linear-source-range",
                                            }
                                        }
                                        "--ne-segment" => Kind::NeSegment,
                                        _ => Kind::ElfSection,
                                    };
                                    let mode = OutputMode::Logical(kind, index);
                                    if output.replace(mode).is_some() {
                                        return Err(
                                            "noninteractive output modes are mutually exclusive"
                                                .into(),
                                        );
                                    }
                                }
                            }
                        }
                        _ => unreachable!(),
                    }
                    continue;
                }
            }
            if arg.as_encoded_bytes().first() == Some(&b'-') {
                return Err(format!(
                    "unknown option {}; use -- before a filename starting with -",
                    terminal::escaped_text(&arg.to_string_lossy())
                ));
            }
        }
        let path = PathBuf::from(arg);
        files.push(if positional_only {
            FileArgument::Exact(path)
        } else {
            FileArgument::Name { path, subfolders }
        });
    }
    let paths = expand_masks(files)?;

    // `--assemble` is the text for `--contribution assembler`, and otherwise
    // an output mode of its own.
    if !matches!(contribution, Some(Point::Assembler(_)))
        && let Some(source) = assemble.take()
        && output.replace(OutputMode::Assemble(source)).is_some()
    {
        return Err("noninteractive output modes are mutually exclusive".into());
    }

    if replay_start != ReplayStart::default() && startup_macro.is_none() {
        return Err(
            "--replay-offset and --replay-mode require --macro or --replay-commands".into(),
        );
    }
    if contribution.is_none()
        && (contribution_address.is_some()
            || contribution_count.is_some()
            || contribution_references
            || !extension_keys.is_empty())
    {
        return Err("--address, --count and --extension-key require --contribution".into());
    }
    if !contribution_banks.is_empty() && !matches!(output, Some(OutputMode::Extension(_))) {
        return Err("--bank requires --run-extension".into());
    }
    if contribution.is_some() && !matches!(output, Some(OutputMode::Extension(_))) {
        return Err("--contribution requires --run-extension".into());
    }
    if extension_child.is_some() {
        if !matches!(output, Some(OutputMode::Extension(_))) {
            return Err("--extension-child requires --run-extension".into());
        }
        if contribution.is_some()
            || !contribution_banks.is_empty()
            || extension_block.is_some()
            || extension_copy.is_some()
            || extension_derived.is_some()
            || !extension_services.is_empty()
            || !extension_allowed.is_empty()
        {
            return Err("--extension-child accepts only a read-only document analysis".into());
        }
    }
    if let Some(OutputMode::SearchInstructions(query)) = &mut output {
        query.options = search;
    } else if search != search_output::Options::default() {
        return Err("instruction search modifiers require --search-instructions".into());
    }
    let mode_requested = mode.is_some() || legacy_start.is_some();
    let position_requested = entry || end || offset.is_some() || legacy_start.is_some();
    if let Some(access) = device_access {
        if paths.len() != 1 || recovery.is_some() || report.is_some() || preferences.write.is_some()
        {
            return Err("device access requires exactly one explicit device path".into());
        }
        if access == DeviceOpenMode::Write && (read_only || output.is_some()) {
            return Err("--device-write requires interactive write access".into());
        }
        if startup_macro.is_some() {
            return Err("device access cannot be combined with a startup macro".into());
        }
    }
    if let Some(action) = recovery {
        if read_only
            || output.is_some()
            || mode_requested
            || position_requested
            || architecture.is_some()
            || endian.is_some()
            || cpu.is_some()
            || arm_revision.is_some()
            || base.is_some()
            || raw
            || dos_com
            || slice.is_some()
            || structure_page.is_some()
            || header_page.is_some()
            || range_page.is_some()
            || section_page.is_some()
            || preferences != settings::Options::default()
            || startup_macro.is_some()
            || report.is_some()
            || json
        {
            return Err("a recovery action cannot be combined with other options".into());
        }
        let [source]: [PathBuf; 1] = paths
            .try_into()
            .map_err(|_| "a recovery action requires exactly one source file")?;
        return Ok(Invocation::Recovery { action, source });
    }

    if let Some(report) = report {
        if !paths.is_empty()
            || read_only
            || output.is_some()
            || mode_requested
            || position_requested
            || architecture.is_some()
            || endian.is_some()
            || cpu.is_some()
            || arm_revision.is_some()
            || base.is_some()
            || raw
            || dos_com
            || slice.is_some()
            || structure_page.is_some()
            || header_page.is_some()
            || range_page.is_some()
            || section_page.is_some()
            || preferences != settings::Options::default()
            || startup_macro.is_some()
        {
            let flag = match report {
                Report::Capabilities => "--capabilities",
                Report::Commands => "--commands",
                Report::Encodings => "--encodings",
            };
            return Err(format!(
                "{flag} does not accept files or inspection options"
            ));
        }
        return Ok(match report {
            Report::Capabilities => Invocation::Capabilities { json },
            Report::Commands => Invocation::Commands { json },
            Report::Encodings => Invocation::Encodings { json },
        });
    }
    if let Some(OutputMode::Hem(request)) = &mut output {
        if extension_copy.is_some() && (read_only || device_access.is_some()) {
            return Err("--extension-copy cannot be combined with --read-only or --device".into());
        }
        if extension_block.is_some() && position_requested {
            return Err("--extension-block already selects the position".into());
        }
        if extension_derived.is_some()
            || !extension_arguments.is_empty()
            || !extension_services.is_empty()
            || !extension_allowed.is_empty()
        {
            return Err(
                "--run-hem accepts --extension-block, --extension-copy, --hem-answer, --hem-peer, --hem-timeout and --json"
                    .into(),
            );
        }
        request.block = extension_block;
        request.copy = extension_copy;
        request.answers = hem_answers;
        request.peers = hem_peers;
        if let Some(quiet) = hem_timeout {
            request.quiet = quiet;
        }
        request.json = json;
    } else if !hem_answers.is_empty() {
        return Err("--hem-answer requires --run-hem".into());
    } else if !hem_peers.is_empty() {
        return Err("--hem-peer requires --run-hem".into());
    } else if hem_timeout.is_some() {
        return Err("--hem-timeout requires --run-hem".into());
    } else if let Some(OutputMode::Extension(request)) = &mut output {
        if extension_copy.is_some() && (read_only || device_access.is_some()) {
            return Err("--extension-copy cannot be combined with --read-only or --device".into());
        }
        if extension_block.is_some() && position_requested {
            return Err("--extension-block already selects the position".into());
        }
        if let Some(point) = contribution.take() {
            point.check_options(&[
                ("--offset", offset.is_some() || legacy_start.is_some()),
                ("--entry", entry),
                ("--end", end),
                ("--address", contribution_address.is_some()),
                ("--count", contribution_count.is_some()),
                ("--references", contribution_references),
                ("--bank", !contribution_banks.is_empty()),
                ("--arch", architecture.is_some()),
                ("--cpu", cpu.is_some()),
                ("--extension-key", !extension_keys.is_empty()),
                ("--extension-copy", extension_copy.is_some()),
                ("--extension-service", !extension_services.is_empty()),
                ("--extension-allow", !extension_allowed.is_empty()),
                ("--extension-argument", !extension_arguments.is_empty()),
                ("--extension-block", extension_block.is_some()),
                (
                    "--extension-output",
                    matches!(extension_derived, Some((_, false))),
                ),
                (
                    "--extension-append",
                    matches!(extension_derived, Some((_, true))),
                ),
                ("--raw", raw),
                ("--base", base.is_some()),
                ("--dos-com", dos_com),
                ("--slice", slice.is_some()),
                ("--endian", endian.is_some()),
                ("--arm-revision", arm_revision.is_some()),
            ])?;
            if extension_copy.is_some() && extension_keys.is_empty() {
                return Err(
                    "--extension-copy with --contribution format-view needs --extension-key".into(),
                );
            }
            let name = point.kind().name();
            let mut selected = contribution::Contribution::new(point);
            if matches!(selected.point, Point::Assembler(_)) {
                selected.assemble = Some(
                    assemble
                        .take()
                        .ok_or("--contribution assembler needs --assemble TEXT")?,
                );
            }
            selected.address = contribution_address.take();
            selected.positioned = position_requested;
            selected.count = contribution_count.take();
            selected.references = contribution_references;
            selected.banks = std::mem::take(&mut contribution_banks);
            selected.keys = std::mem::take(&mut extension_keys);
            selected.architecture = match architecture.take() {
                None => None,
                Some(Some(DecodeMode::Contributed(name))) => Some(name),
                Some(_) => {
                    return Err(format!(
                        "--contribution {name} takes the --arch of an extension's decoder, PLUGIN.DECODER"
                    ));
                }
            };
            selected.profile = match cpu.take() {
                None => None,
                Some(CpuProfile::Contributed(name)) => Some(name),
                Some(_) => {
                    return Err(format!(
                        "--contribution {name} takes the --cpu of an extension's decoder, PLUGIN.DECODER.PROFILE"
                    ));
                }
            };
            request.contribution = Some(selected);
        }
        request.block = extension_block;
        request.copy = extension_copy;
        if let Some((path, append)) = extension_derived {
            request.output = Some(path);
            request.append = append;
        }
        request.arguments = extension_arguments;
        request.child = extension_child;
        request.services = extension_services;
        request.allowed = extension_allowed;
        request.banks = contribution_banks;
        request.json = json;
    } else if extension_block.is_some()
        || extension_copy.is_some()
        || extension_derived.is_some()
        || !extension_arguments.is_empty()
        || !extension_services.is_empty()
        || !extension_allowed.is_empty()
    {
        return Err(
            "--extension-block, --extension-copy, --extension-output, --extension-append, --extension-argument, --extension-service and --extension-allow require --run-extension"
                .into(),
        );
    } else if json {
        return Err(
            "--json requires --identify, --capabilities, --commands, --encodings or --run-extension"
                .into(),
        );
    }
    // What runs an extension's decoder without the editor.
    let (verb, point) = if matches!(output, Some(OutputMode::Assemble(_))) {
        ("assemble", "assembler")
    } else {
        ("decode", "decoder")
    };
    if let Some(Some(DecodeMode::Contributed(name))) = architecture {
        return Err(format!(
            "--arch {name} is the decoder of an extension; {verb} with --run-extension FILE.hxe \
             --contribution {point}:{}, or load the extension in the editor and choose it with Ctrl+A",
            name.local()
        ));
    }
    if let Some(CpuProfile::Contributed(name)) = cpu {
        return Err(format!(
            "--cpu {name} is a profile of an extension's decoder; give it with --run-extension \
             FILE.hxe --contribution {point}, or load the extension in the editor and choose it with Ctrl+A"
        ));
    }
    if preferences.ini.is_some() && preferences.config.is_some() {
        return Err("--config and --ini select different configuration formats. Choose one".into());
    }
    if preferences.ini_mode.is_some() && preferences.config.is_some() {
        return Err("--ini-mode applies only to INI input".into());
    }
    if preferences.write.is_some() {
        if !paths.is_empty()
            || read_only
            || mode_requested
            || position_requested
            || output.is_some()
            || architecture.is_some()
            || endian.is_some()
            || cpu.is_some()
            || arm_revision.is_some()
            || raw
            || dos_com
            || base.is_some()
            || slice.is_some()
            || structure_page.is_some()
            || header_page.is_some()
            || range_page.is_some()
            || section_page.is_some()
            || startup_macro.is_some()
        {
            return Err("--write-config accepts profile options without an input file".into());
        }
        return Ok(Invocation::WriteConfig(preferences));
    }
    if preferences != settings::Options::default() && output.is_some() {
        return Err("profile and state options apply to interactive viewing".into());
    }
    if startup_macro.is_some() && output.is_some() {
        return Err("--macro applies to interactive viewing".into());
    }
    if startup_macro.is_some() && paths.is_empty() {
        return Err("--macro requires an explicit input file".into());
    }

    if structure_page.is_some() && output != Some(OutputMode::Structures) {
        return Err("--structure-page requires --structures".into());
    }
    if header_page.is_some() && output != Some(OutputMode::Headers) {
        return Err("--header-page requires --headers".into());
    }
    if range_page.is_some() && output != Some(OutputMode::Ranges) {
        return Err("--range-page requires --ranges".into());
    }
    if matches!(output, Some(OutputMode::RangeBytes(_))) && position_requested {
        return Err("--range-bytes uses a row from --ranges as its position".into());
    }
    let logical_output = match output {
        Some(OutputMode::Logical(kind, _)) => Some(kind.flag()),
        _ => None,
    };
    if section_page.is_some() && logical_output.is_none() {
        return Err(
            "--section-page requires --elf-section, --le-page, --lx-page, --ne-segment, --linear-range, or --linear-source-range"
                .into(),
        );
    }
    if let Some(flag) = logical_output
        && (position_requested || raw || dos_com || base.is_some() || slice.is_some())
    {
        return Err(format!(
            "{flag} uses relative positions. Use --section-page."
        ));
    }
    if usize::from(entry) + usize::from(end) + usize::from(offset.is_some()) > 1 {
        return Err("--entry, --end, and --offset are mutually exclusive".into());
    }
    if legacy_start.is_some() && (mode.is_some() || entry || end || offset.is_some()) {
        return Err(
            "/O startup options cannot be combined with --mode, --entry, --end, or --offset".into(),
        );
    }
    // A HEM module checks the view mode it was started in.
    if mode_requested && output.is_some() && !matches!(output, Some(OutputMode::Hem(_))) {
        return Err("--mode and /O startup options apply to interactive viewing".into());
    }
    if let Some(cpu) = cpu
        && (!accepts_arm_revision(cpu, arm_revision)
            || architecture
                .flatten()
                .is_some_and(|mode| !cpu.applies_to(mode)))
    {
        return Err(cpu_scope_error(cpu).into());
    }
    if arm_revision.is_some()
        && architecture
            .flatten()
            .is_some_and(|mode| !matches!(mode, DecodeMode::Arm | DecodeMode::Thumb))
    {
        return Err("--arm-revision applies to ARM and Thumb".into());
    }
    if slice.is_some() && (raw || base.is_some()) {
        return Err("--slice cannot be combined with --raw or --base".into());
    }
    if dos_com && (raw || base.is_some() || slice.is_some()) {
        return Err("--dos-com cannot be combined with --raw, --base, or --slice".into());
    }
    let mut paths = paths.into_iter();
    let Some(path) = paths.next() else {
        if output.is_some()
            || mode_requested
            || position_requested
            || architecture.is_some()
            || endian.is_some()
            || cpu.is_some()
            || arm_revision.is_some()
            || base.is_some()
            || raw
            || dos_com
            || slice.is_some()
        {
            return Err("a file is required for inspection and startup position options".into());
        }
        return Ok(Invocation::Browse {
            read_only,
            preferences,
        });
    };
    if output.is_some() && paths.len() != 0 {
        return Err("noninteractive inspection accepts one file".into());
    }
    let legacy_open = legacy_start.is_some();
    let (mode, position) = if let Some((mode, value)) = legacy_start {
        if value.is_empty() {
            return Err("/O startup option requires an offset, END, or OEP".into());
        }
        (Some(mode), InitialPosition::from_legacy(mode, &value))
    } else {
        let position = if let Some(expression) = offset {
            InitialPosition::Offset(expression)
        } else if entry {
            InitialPosition::Entry
        } else if end {
            InitialPosition::End
        } else {
            InitialPosition::Default
        };
        (mode, position)
    };
    Ok(Invocation::Run(Box::new(Options {
        path,
        additional_paths: paths.collect(),
        read_only,
        device_access,
        output: output.unwrap_or(OutputMode::Interactive),
        startup: FileStartup {
            mode,
            position,
            legacy_open,
            architecture: architecture.flatten(),
            architecture_requested: architecture.is_some(),
            raw_decode_default: None,
            raw_detection: RawDetection::default(),
            restore_from_state: false,
            repeat_defaults: false,
            cpu,
            arm_revision,
            endian,
            base,
            raw,
            dos_com,
            slice,
        },
        structure_page: structure_page.unwrap_or(0),
        header_page: header_page.unwrap_or(0),
        range_page: range_page.unwrap_or(0),
        section_page: section_page.unwrap_or(0),
        preferences,
        startup_macro,
        macro_start: replay_start.policy(),
    })))
}

/// `--replay-offset` and `--replay-mode`: where a recording given on the
/// command line starts instead of its recorded offset and mode (MAC-05).
#[derive(Default, Eq, PartialEq)]
struct ReplayStart {
    offset: Option<FileOffset>,
    mode: Option<ViewMode>,
}

impl ReplayStart {
    const FLAGS: [&str; 2] = ["--replay-offset", "--replay-mode"];

    fn set(&mut self, flag: &str, value: &str) -> Result<(), String> {
        if flag == "--replay-mode" {
            let mode = match value.to_ascii_lowercase().as_str() {
                "text" => ViewMode::Text,
                "hex" => ViewMode::Hex,
                "decode" | "code" => ViewMode::Code,
                _ => return Err("--replay-mode must be text, hex, or decode".into()),
            };
            return set_once(&mut self.mode, mode, flag);
        }
        // A file offset, not an expression: the recording runs from a
        // place that does not depend on the startup position.
        let value = value.trim();
        if value.is_empty() || value.starts_with(['+', '-']) {
            return Err("--replay-offset must be a file offset".into());
        }
        let offset = parse_goto(value, FileOffset::new(0), u64::MAX)
            .map_err(|error| format!("invalid --replay-offset: {error}"))?;
        set_once(&mut self.offset, offset, flag)
    }

    fn policy(self) -> PlaybackStart {
        PlaybackStart::Recorded {
            mode: self.mode,
            offset: self.offset,
        }
    }
}

fn set_preference(
    options: &mut settings::Options,
    flag: &str,
    value: OsString,
) -> Result<(), String> {
    let utf8 = || {
        value
            .to_str()
            .ok_or_else(|| format!("{flag} requires a UTF-8 value"))
    };
    match flag {
        "--config" => set_once(&mut options.config, value.into(), flag),
        "--ini" => set_once(&mut options.ini, value.into(), flag),
        "--ini-mode" => set_once(
            &mut options.ini_mode,
            match utf8()? {
                "8.63" => hiew_ini::Mode::Baseline,
                "later" => hiew_ini::Mode::Later,
                _ => return Err("--ini-mode requires 8.63 or later".into()),
            },
            flag,
        ),
        "--tab-size" => set_once(&mut options.tab_size, utf8()?.parse()?, flag),
        "--hex-line-width" => set_once(&mut options.hex_line_width, utf8()?.parse()?, flag),
        "--later-keys" => set_once(
            &mut options.later_keys,
            match utf8()? {
                "on" => true,
                "off" => false,
                _ => return Err("--later-keys requires on or off".into()),
            },
            flag,
        ),
        "--save-edit-undo" => set_once(
            &mut options.save_edit_undo,
            match utf8()? {
                "on" => true,
                "off" => false,
                _ => return Err("--save-edit-undo requires on or off".into()),
            },
            flag,
        ),
        "--alert-sound" => set_once(
            &mut options.alert_sound,
            match utf8()? {
                "on" => true,
                "off" => false,
                _ => return Err("--alert-sound requires on or off".into()),
            },
            flag,
        ),
        "--code-comment-color" => set_once(
            &mut options.comment_color,
            hiew_ini::color_byte(utf8()?)?,
            flag,
        ),
        "--state" => set_once(&mut options.state, value.into(), flag),
        "--write-config" => set_once(&mut options.write, value.into(), flag),
        "--profile" => set_once(&mut options.profile, utf8()?.to_owned(), flag),
        "--theme" => set_once(
            &mut options.theme,
            settings::Theme::parse(utf8()?)
                .ok_or("--theme requires classic, high-contrast, monochrome, or forest")?,
            flag,
        ),
        "--bar" => set_once(
            &mut options.bar,
            settings::PositionBar::parse(utf8()?)
                .ok_or("--bar requires left, right, or percent")?,
            flag,
        ),
        "--kbd-flush" => set_once(
            &mut options.flush,
            match utf8()? {
                "on" => true,
                "off" => false,
                _ => return Err("--kbd-flush requires on or off".into()),
            },
            flag,
        ),
        "--naked-operands" => set_once(
            &mut options.naked,
            match utf8()? {
                "on" => true,
                "off" => false,
                _ => return Err("--naked-operands requires on or off".into()),
            },
            flag,
        ),
        _ => unreachable!("only profile flags reach this parser"),
    }
}

fn set_once<T>(slot: &mut Option<T>, value: T, flag: &str) -> Result<(), String> {
    if slot.replace(value).is_some() {
        return Err(format!("{flag} may be supplied only once"));
    }
    Ok(())
}

fn run(mut options: Options) -> Result<(), String> {
    if options.device_access == Some(DeviceOpenMode::Write)
        && (!io::stdin().is_terminal() || !io::stdout().is_terminal())
    {
        return Err("--device-write requires terminal input and output".into());
    }
    let startup_macro = options
        .startup_macro
        .as_deref()
        .map(command_output::read_script)
        .transpose()?
        .map(|script| terminal::StartupMacro {
            script,
            start: options.macro_start,
        });
    if let Some(startup) = &startup_macro {
        startup
            .script
            .prepare()
            .map_err(|error| format!("startup macro: {error}"))?;
    }
    if options.output == OutputMode::Interactive
        && options.device_access.is_none()
        && io::stdin().is_terminal()
        && io::stdout().is_terminal()
        && let Some(opening) = archive_argument(&options)
    {
        return run_terminal(
            Some(terminal::Start::Archive(Box::new(
                terminal::ArchiveArgument {
                    path: &options.path,
                    opening,
                    startup: options.startup,
                },
            ))),
            options.read_only,
            options.additional_paths,
            options.preferences,
            startup_macro,
        );
    }
    let opened = match options.device_access {
        Some(access) => FileSource::open_device(&options.path, access),
        None => hiewbie::archive::open_source(&options.path),
    };
    let source = match opened {
        Ok(source) => source,
        Err(error) => {
            let shown = terminal::escaped_text(&options.path.to_string_lossy());
            // An interrupted save can leave the path empty with the original
            // in its reservation. Offer it back instead of only failing.
            let reserved = (options.device_access.is_none()
                && error.kind() == io::ErrorKind::NotFound)
                .then(|| recovery_output::restorable_original(&options.path))
                .flatten();
            let Some(reserved) = reserved else {
                return Err(format!("cannot open {shown}: {error}"));
            };
            if options.output == OutputMode::Interactive
                && io::stdin().is_terminal()
                && io::stdout().is_terminal()
            {
                return run_terminal(
                    Some(terminal::Start::Restore(Box::new(terminal::RestoreOffer {
                        path: &options.path,
                        reserved: reserved.path,
                        startup: options.startup,
                    }))),
                    options.read_only,
                    options.additional_paths,
                    options.preferences,
                    startup_macro,
                );
            }
            return Err(format!(
                "cannot open {shown}: {error}. An interrupted save left the original file in {}. Run hiewbie --recovery FILE",
                terminal::escaped_text(&reserved.path.to_string_lossy())
            ));
        }
    };
    let (mut editor, earlier) = if options.output == OutputMode::Interactive {
        terminal::open_document(source, options.read_only)
    } else {
        (
            Editor::new(
                Document::new(source),
                options.read_only || options.device_access.is_some(),
            ),
            terminal::EarlierSave::None,
        )
    };
    if options.output != OutputMode::Interactive {
        // Noninteractive output reads no profile and follows the standard one.
        if !options.startup.architecture_requested {
            options.startup.raw_detection = RawDetection::STANDARD;
        }
        if let OutputMode::Extension(request) = &options.output
            && let Some(contribution) = &request.contribution
        {
            // The point applies the position options itself, after it gave
            // the editor the module's address map.
            let name = options.path.file_name().unwrap_or_default();
            editor.set_file_name(&name.to_string_lossy());
            return contribution::run(
                &mut editor,
                request,
                contribution,
                &options.startup,
                settings::extension_grants_path().as_deref(),
                settings::extension_data_directory().as_deref(),
                &mut io::stdout().lock(),
            );
        }
        if matches!(
            options.output,
            OutputMode::Disassemble | OutputMode::Assemble(_)
        ) {
            options.startup.mode = Some(ViewMode::Code);
        }
        options.startup.apply(&mut editor)?;
        if matches!(
            options.output,
            OutputMode::Disassemble | OutputMode::Assemble(_)
        ) && let Some(problem) = options.startup.entry_problem(&editor)
        {
            return Err(format!("invalid --entry: {problem}"));
        }
        if let OutputMode::Hem(request) = &options.output {
            let settings = settings::Settings::resolve(&options.preferences);
            return hem_output::run(
                &mut editor,
                &options.path,
                request,
                &settings.hem,
                &settings.warnings,
                &mut io::stdout().lock(),
            );
        }
        if let OutputMode::Extension(request) = &options.output {
            let name = options.path.file_name().unwrap_or_default();
            editor.set_file_name(&name.to_string_lossy());
            return extension_output::run(
                &mut editor,
                request,
                settings::extension_grants_path().as_deref(),
                settings::extension_data_directory().as_deref(),
                &mut io::stdout().lock(),
            );
        }
        let offset = editor.cursor();
        let mut output = io::stdout().lock();
        let result = match options.output {
            OutputMode::Dump => write_dump(editor.document_mut(), offset, &mut output),
            OutputMode::Headers => write_headers(&mut editor, options.header_page, &mut output),
            OutputMode::Structures => {
                structure_output::write(&mut editor, options.structure_page, &mut output)
            }
            OutputMode::Ranges => {
                structure_output::write_ranges(&mut editor, options.range_page, &mut output)
            }
            OutputMode::RangeBytes(index) => {
                structure_output::write_range_bytes(&mut editor, index, &mut output)
            }
            OutputMode::Logical(kind, index) => {
                logical_output::write(&mut editor, index, options.section_page, kind, &mut output)
            }
            OutputMode::PeChecksum => write_pe_checksum(&mut editor, &mut output),
            OutputMode::Disassemble => write_disassembly(&mut editor, &mut output),
            OutputMode::Assemble(source) => write_assembly(&mut editor, &source, &mut output),
            OutputMode::SearchInstructions(query) => search_output::write(
                &mut editor,
                *query,
                options.startup.position == InitialPosition::Default,
                &mut output,
            ),
            OutputMode::Symbols => symbol_output::write(&mut editor, None, &mut output),
            OutputMode::Imports => {
                symbol_output::write(&mut editor, Some(SymbolKind::Import), &mut output)
            }
            OutputMode::Exports => {
                symbol_output::write(&mut editor, Some(SymbolKind::Export), &mut output)
            }
            OutputMode::Interactive | OutputMode::Extension(_) | OutputMode::Hem(_) => {
                unreachable!()
            }
        };
        return match result {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
            Err(error) => Err(format!("cannot print inspection: {error}")),
        };
    }
    run_terminal(
        Some(terminal::Start::Opened(Box::new(
            terminal::OpenedArgument::new(editor, &options.path, earlier, options.startup),
        ))),
        options.read_only,
        options.additional_paths,
        options.preferences,
        startup_macro,
    )
}

/// The path as one that starts with an archive or leads into one. A mode, a
/// position or another option for the document asks for the bytes.
fn archive_argument(options: &Options) -> Option<Opening> {
    let purpose = if options.startup == FileStartup::default() {
        settings::Settings::resolve(&options.preferences)
            .profile
            .archives
            .purpose()
    } else {
        Purpose::Bytes
    };
    let metadata = options.path.metadata();
    let path = &options.path;
    let holds_archive = || match purpose {
        Purpose::Bytes => Ok(false),
        Purpose::Ask => hiewbie::archive::holder_at(path).map(|holder| holder.is_some()),
        _ => hiewbie::archive::starts_archive(path),
    };
    let follows = match &metadata {
        Ok(metadata) => metadata.is_file() && holds_archive().unwrap_or(false),
        Err(error) => hiewbie::archive::leads_nowhere(error),
    };
    follows
        .then(|| Opening::inside(&options.path, purpose))
        .flatten()
}

fn run_terminal(
    mut start: Option<terminal::Start<'_>>,
    read_only: bool,
    additional_paths: Vec<PathBuf>,
    preferences: settings::Options,
    startup_macro: Option<terminal::StartupMacro>,
) -> Result<(), String> {
    let settings = settings::Settings::resolve(&preferences);
    if let Some(terminal::Start::Opened(start)) = &mut start {
        start.apply_startup(&settings.profile)?;
    }
    if !io::stdin().is_terminal() || !io::stdout().is_terminal() {
        return Err("interactive editing requires terminal input and output; use --dump, --headers, --structures, --pe-checksum, --disassemble, --assemble, --symbols, --imports, or --exports for noninteractive inspection".into());
    }
    let text_tables = hiew_xlt::load(preferences.ini.as_deref());
    terminal::run(
        start,
        read_only,
        additional_paths,
        settings,
        text_tables,
        startup_macro,
    )
    .map_err(|error| {
        match error
            .get_ref()
            .and_then(|cause| cause.downcast_ref::<terminal::StartupRefusal>())
        {
            Some(refusal) => refusal.to_string(),
            None => format!("terminal error: {error}"),
        }
    })
}

fn write_headers<S: ByteSource>(
    editor: &mut Editor<S>,
    page: usize,
    output: &mut impl Write,
) -> io::Result<()> {
    editor.refresh_analysis();
    let image = editor.executable().ok_or_else(|| {
        io::Error::other(format!(
            "{}; use --dump for raw bytes",
            editor
                .analysis_problem()
                .unwrap_or("no executable metadata is available")
        ))
    })?;
    let field_count = image.header_field_count();
    let longest_table = field_count.max(image.regions.len()).max(image.slices.len());
    let (start, pages) = structure_output::page_bounds(longest_table, page, "header")?;
    writeln!(output, "Format: {}", image.format)?;
    writeln!(
        output,
        "Machine: {}; {}-bit; {}-endian",
        image.machine,
        if image.bitness == 0 {
            "unknown".to_owned()
        } else {
            image.bitness.to_string()
        },
        image.endian
    )?;
    writeln!(output, "Generation: {}", image.generation)?;
    writeln!(
        output,
        "Image: FO {:016X}; {} file bytes",
        image.slice.offset.get(),
        image.slice.len
    )?;
    if let Some(base) = image.image_base {
        writeln!(output, "Image base: VA {:016X}", base.get())?;
    }
    if let Some(dos) = image.dos {
        writeln!(
            output,
            "Entry: DOS {} (load-relative {:X})",
            dos.entry,
            dos.entry.linear().get()
        )?;
        writeln!(output, "Stack: DOS {}", dos.stack)?;
        writeln!(
            output,
            "DOS load module: FO {:X}+{:X}",
            dos.load.offset.get(),
            dos.load.len
        )?;
        if let Some(overlay) = dos.overlay {
            writeln!(
                output,
                "DOS overlay: FO {:X}+{:X}",
                overlay.offset.get(),
                overlay.len
            )?;
        }
        if let Some(offset) = dos.newer_header {
            writeln!(output, "Newer header signature: FO {:X}", offset.get())?;
        }
    } else if image.format == hiewbie_core::formats::BinaryFormat::Com {
        if let Some(entry) = image.entry {
            writeln!(output, "Entry: DOS 0000:{:04X} (PSP-relative)", entry.get())?;
        } else {
            writeln!(output, "Entry: unavailable")?;
        }
    } else if let Some(ne) = image.ne {
        writeln!(output, "NE header: FO {:X}", ne.header.offset.get())?;
        for (label, address) in [("Entry", ne.entry), ("Stack", ne.stack)] {
            if let Some(address) = address {
                writeln!(output, "{label}: NE {address}")?;
            } else {
                writeln!(output, "{label}: unavailable")?;
            }
        }
    } else if let Some(netware) = &image.netware {
        writeln!(
            output,
            "Module: {}",
            terminal::escaped_text(&netware.module_name)
        )?;
        writeln!(
            output,
            "Description: {}",
            terminal::escaped_text(&netware.description)
        )?;
        if let Some(entry) = image.entry {
            writeln!(output, "Entry: CO {:X}", entry.get())?;
        } else {
            writeln!(output, "Entry: unavailable")?;
        }
        if let Some(exit) = netware.exit {
            writeln!(output, "Exit: FO {:X}", exit.get())?;
        }
        writeln!(output, "Uninitialized data: {:X} bytes", netware.bss_size)?;
    } else if let Some(entry) = image.entry {
        writeln!(output, "Entry: VA {:016X}", entry.get())?;
        match image.entry_descriptor() {
            Some(Ok(code)) => writeln!(output, "Code entry: VA {:016X}", code.get())?,
            Some(Err(problem)) => writeln!(output, "Code entry: unavailable; {problem}")?,
            None => {}
        }
    } else {
        writeln!(output, "Entry: unavailable")?;
    }
    if let Some(mode) = image.entry_mode {
        writeln!(output, "Entry execution state: {mode:?}")?;
    }
    if let Some(index) = image.selected_slice {
        writeln!(
            output,
            "Selected slice: {index} of {} (zero-based)",
            image.slices.len()
        )?;
    }
    writeln!(output, "Regions ({}):", image.regions.len())?;
    let address_domain = if image.ne.is_some() {
        "NE"
    } else if image.netware.is_some() {
        "CO"
    } else {
        "VA"
    };
    for (index, region) in image
        .regions
        .iter()
        .enumerate()
        .skip(start)
        .take(MAX_HEADER_ITEMS)
    {
        write!(
            output,
            "  [{index}] {} FO {:016X}+{:X} {address_domain} {:016X}+{:X} {}{}{}",
            terminal::escaped_text(&region.name),
            region.file.offset.get(),
            region.file.len,
            region.address.get(),
            region.memory_size,
            if region.readable { 'R' } else { '-' },
            if region.writable { 'W' } else { '-' },
            if region.executable { 'X' } else { '-' },
        )?;
        if region.header.len != 0 {
            write!(output, "; header FO {:016X}", region.header.offset.get())?;
        }
        writeln!(output)?;
    }
    omitted(output, "regions", image.regions.len().saturating_sub(start))?;
    writeln!(output, "Fields ({field_count}):")?;
    for field in image.header_fields().skip(start).take(MAX_HEADER_ITEMS) {
        writeln!(
            output,
            "  {} = 0x{:X}; FO {:016X}+{}",
            terminal::escaped_text(field.name),
            field.value,
            field.range.offset.get(),
            field.range.len
        )?;
    }
    omitted(output, "fields", field_count.saturating_sub(start))?;
    if !image.slices.is_empty() {
        writeln!(output, "Slices ({}):", image.slices.len())?;
        for slice in image.slices.iter().skip(start).take(MAX_HEADER_ITEMS) {
            writeln!(
                output,
                "  [{}] {} FO {:016X}+{:X}; CPU 0x{:X}/0x{:X}",
                slice.index,
                slice.machine,
                slice.file.offset.get(),
                slice.file.len,
                slice.cpu_type,
                slice.cpu_subtype
            )?;
        }
        omitted(output, "slices", image.slices.len().saturating_sub(start))?;
    }
    if pages > 1 {
        writeln!(output, "Header tables page {page} of {pages} (zero-based):")?;
        if page + 1 < pages {
            writeln!(
                output,
                "Next: {}",
                structure_output::page_arguments(image, "--headers --header-page", page + 1)
            )?;
        }
    }
    writeln!(
        output,
        "Structure records: {}; browse from page 0 with {}.",
        image.structure_count(),
        structure_output::page_arguments(image, "--structures --structure-page", 0)
    )?;
    if let Some(signature) = image.signature {
        use hiewbie_core::formats::ImageSignature;
        match signature {
            ImageSignature::Pe {
                directory,
                certificates,
                ..
            } => {
                writeln!(
                    output,
                    "PE certificate directory: FO {:016X}+{}",
                    directory.offset.get(),
                    directory.len
                )?;
                if let Some(certificates) = certificates {
                    writeln!(
                        output,
                        "  Declared certificate data: FO {:016X}+{:X}",
                        certificates.offset.get(),
                        certificates.len
                    )?;
                }
                writeln!(output, "  Authenticode validity unverified")?;
            }
            ImageSignature::MachO {
                command,
                blob,
                coverage,
            } => {
                writeln!(
                    output,
                    "Mach-O code signature command: FO {:016X}+{}",
                    command.offset.get(),
                    command.len
                )?;
                if let Some(blob) = blob {
                    writeln!(
                        output,
                        "  Signature blob: FO {:016X}+{:X}",
                        blob.offset.get(),
                        blob.len
                    )?;
                }
                if let Some(coverage) = coverage {
                    writeln!(
                        output,
                        "  Declared code coverage: FO {:016X}+{:X}",
                        coverage.offset.get(),
                        coverage.len
                    )?;
                } else {
                    writeln!(output, "  Contiguous code coverage unavailable")?;
                }
                writeln!(output, "  Code signature validity unverified")?;
            }
        }
    }
    for note in &image.notes {
        writeln!(output, "Coverage: {}", terminal::escaped_text(note))?;
    }
    writeln!(
        output,
        "Scope: image headers and load mappings; --structures exposes supported format records without applying relocations. Use --symbols, --imports, or --exports for on-demand symbol tables and their coverage notes."
    )
}

fn write_pe_checksum<S: ByteSource>(
    editor: &mut Editor<S>,
    output: &mut impl Write,
) -> io::Result<()> {
    use hiewbie_core::PeChecksumProgress;
    let mut run = editor.begin_pe_checksum().map_err(io::Error::other)?;
    let proposal = loop {
        match editor.step_pe_checksum(run).map_err(io::Error::other)? {
            PeChecksumProgress::Pending(next) => run = next,
            PeChecksumProgress::Ready(proposal) => break proposal,
        }
    };
    writeln!(output, "{} CheckSum", proposal.format())?;
    writeln!(
        output,
        "Algorithm: folded little-endian words plus file length"
    )?;
    writeln!(
        output,
        "Coverage: {} bytes, treating CheckSum as zero",
        proposal.length()
    )?;
    writeln!(
        output,
        "Field: FO {:016X}+4 | {:08X} -> {:08X}",
        proposal.range().offset.get(),
        proposal.stored(),
        proposal.proposed()
    )?;
    writeln!(
        output,
        "Bytes: {:02X?} -> {:02X?}",
        proposal.stored().to_le_bytes(),
        proposal.proposed().to_le_bytes()
    )?;
    if proposal.has_certificate() {
        writeln!(
            output,
            "PE certificate table declared. Authenticode excludes CheckSum."
        )?;
    }
    Ok(())
}

fn omitted(output: &mut impl Write, category: &str, count: usize) -> io::Result<()> {
    if count > MAX_HEADER_ITEMS {
        writeln!(
            output,
            "  ... {} additional {category} omitted",
            count - MAX_HEADER_ITEMS
        )?;
    }
    Ok(())
}

fn write_assembly<S: ByteSource>(
    editor: &mut Editor<S>,
    source: &str,
    output: &mut impl Write,
) -> io::Result<()> {
    let candidates = editor
        .assemble_at_cursor(source)
        .map_err(io::Error::other)?;
    for candidate in candidates {
        for (index, byte) in candidate.iter().enumerate() {
            if index != 0 {
                write!(output, " ")?;
            }
            write!(output, "{byte:02X}")?;
        }
        writeln!(output)?;
    }
    Ok(())
}

/// Cortex-A9 is an ARMv7-A core. No other profile has an ARM or Thumb version.
fn accepts_arm_revision(cpu: CpuProfile, revision: Option<ArmRevision>) -> bool {
    match revision {
        None => true,
        Some(ArmRevision::V7) => matches!(cpu, CpuProfile::Arm(core) if !core.part.is_aarch64()),
        Some(_) => false,
    }
}

/// `--cpu` names one architecture.
fn cpu_scope_error(cpu: CpuProfile) -> &'static str {
    match cpu {
        CpuProfile::Arm(core) if core.part.is_aarch64() => {
            "--cpu cortex-a53 and cortex-a710 apply to AArch64 Decode"
        }
        CpuProfile::Arm(_) => {
            "--cpu cortex-a9 applies to ARM and Thumb Decode, as armv7 or without --arm-revision"
        }
        _ => "--cpu applies to x86 Decode",
    }
}

fn write_disassembly<S: ByteSource>(
    editor: &mut Editor<S>,
    output: &mut impl Write,
) -> io::Result<()> {
    let rows = editor
        .code_rows(MAX_DISASSEMBLY_ROWS)
        .map_err(io::Error::other)?;
    let context = editor.decode_context();
    if let Some(cpu) = editor.cpu_profile_override()
        && context.cpu.is_none()
    {
        return Err(io::Error::other(cpu_scope_error(cpu)));
    }
    if editor.arm_revision_override().is_some() && context.arm_revision.is_none() {
        return Err(io::Error::other("--arm-revision applies to ARM and Thumb"));
    }
    let mode = context
        .mode
        .ok_or_else(|| io::Error::other("raw code requires an explicit --arch"))?;
    writeln!(
        output,
        "Profile: {mode}; {}-endian; backend {}; {}{}",
        context.endian,
        mode.backend(),
        if context.raw { "raw" } else { "parsed" },
        if context.overridden {
            "; explicit override"
        } else {
            ""
        }
    )?;
    if let Some(found) = editor.raw_candidate() {
        writeln!(
            output,
            "Raw code: {}, confidence {}%{}",
            found.architecture,
            found.confidence,
            if found.architecture.decode_mode().is_none() {
                "; no decoder"
            } else {
                ""
            }
        )?;
    }
    if let Some(cpu) = context.cpu {
        writeln!(output, "CPU: {cpu} (catalog v{CPU_CATALOG_VERSION})")?;
    }
    if let Some(revision) = context.arm_revision {
        writeln!(output, "ARM revision: {revision}")?;
    }
    if context.raw {
        writeln!(output, "Raw base: VA {:016X}", context.base.get())?;
    }
    if let Some(image) = editor.executable() {
        writeln!(
            output,
            "Image: {}; declared {}; FO {:016X}+{:X}",
            image.format,
            image.machine,
            image.slice.offset.get(),
            image.slice.len
        )?;
        if image.endian != context.endian {
            writeln!(output, "Image data byte order: {}-endian", image.endian)?;
        }
        if let Some(index) = image.selected_slice {
            writeln!(
                output,
                "Selected slice: {index} of {} (zero-based)",
                image.slices.len()
            )?;
        }
    }
    if let Some(problem) = editor.analysis_problem() {
        writeln!(
            output,
            "Format fallback: {}",
            terminal::escaped_text(problem)
        )?;
    }
    if rows.is_empty() {
        return writeln!(output, "<empty file>");
    }
    let mapped_domain = match editor.executable() {
        Some(image) if image.dos.is_some() => "DOS",
        Some(image) if image.ne.is_some() => "NE",
        Some(image) if image.netware.is_some() => "CO",
        _ => "VA",
    };
    let object = editor.has_object_links();
    for row in rows {
        write!(
            output,
            "FO {:016X} {} {:016X}  ",
            row.offset.get(),
            if row.mapped { mapped_domain } else { "FO" },
            row.instruction.address.get()
        )?;
        for byte in row.instruction.bytes() {
            write!(output, "{byte:02X}")?;
        }
        write!(output, "  {}", terminal::escaped_text(&row.linked_text()))?;
        if let Some(row_mode) = row.mode.filter(|&row_mode| row_mode != mode) {
            write!(output, " ; {row_mode}")?;
        }
        if row.thumb_it_unknown {
            write!(output, " ; Thumb IT context unknown")?;
        }
        if (mapped_domain == "DOS" || matches!(row.mode, Some(DecodeMode::Arm | DecodeMode::Thumb)))
            && let Some(AddressOperand::Indirect { slot, width }) = row.operand
        {
            write!(
                output,
                "  [slot {mapped_domain} {:016X}+{width:X}]",
                slot.get()
            )?;
        }
        // A row at its file offset has a target there, if the file has it.
        let domain = if row.mapped { mapped_domain } else { "FO" };
        if let Some(target) = row
            .code_destination()
            .filter(|_| !row.branch_outside_file || row.mapped && !object)
            .filter(|_| row.external_branch.is_none())
        {
            write!(
                output,
                "  -> {domain} {:016X} ({})",
                target.address.get(),
                target.mode
            )?;
        }
        writeln!(output)?;
    }
    Ok(())
}

/// A deterministic, bounded first viewport, also useful through SSH or a pipe.
fn write_dump<S: ByteSource>(
    document: &mut Document<S>,
    offset: FileOffset,
    output: &mut impl Write,
) -> io::Result<()> {
    let mut buffer = [0u8; 16 * 16];
    let count = document
        .read_at(offset, &mut buffer)
        .map_err(io::Error::other)?;
    if count == 0 {
        return writeln!(output, "<empty file>");
    }
    for (row, bytes) in buffer[..count].chunks(16).enumerate() {
        // A returned byte necessarily has a representable offset in the source.
        let row_offset = offset.get().saturating_add((row * 16) as u64);
        write!(output, "{row_offset:016X}  ")?;
        for column in 0..16 {
            if column == 8 {
                write!(output, " ")?;
            }
            if let Some(byte) = bytes.get(column) {
                write!(output, "{byte:02X} ")?;
            } else {
                write!(output, "   ")?;
            }
        }
        write!(output, " |")?;
        for byte in bytes {
            write!(output, "{}", terminal::printable(*byte))?;
        }
        writeln!(output, "|")?;
    }
    Ok(())
}

fn main() -> ExitCode {
    let mut args = env::args_os().skip(1).peekable();
    let result = if args
        .next_if(|argument| argument == hiewbie_native_plugin::WORKER)
        .is_some()
    {
        native_plugin::worker(args)
    } else if args
        .next_if(|argument| argument == hiewbie_native_plugin::hem::WORKER)
        .is_some()
    {
        native_plugin::hem_worker(args)
    } else if args.next_if(|argument| argument == "--mcp").is_some() {
        mcp::run(args)
    } else {
        run_invocation(parse_args(args))
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("hiewbie: {}", terminal::escaped_text(&error));
            ExitCode::FAILURE
        }
    }
}

fn run_invocation(invocation: Result<Invocation, String>) -> Result<(), String> {
    match invocation {
        Ok(Invocation::Help) => {
            print!("{HELP}");
            Ok(())
        }
        Ok(Invocation::Version) => {
            println!("hiewbie {}", hiewbie::version());
            Ok(())
        }
        Ok(Invocation::KeyReport) => {
            if io::stdin().is_terminal() && io::stdout().is_terminal() {
                terminal::key_report().map_err(|error| format!("terminal key report: {error}"))
            } else {
                Err("--key-report requires terminal input and output".into())
            }
        }
        Ok(Invocation::Identify(request)) => request.run(&mut io::stdout().lock()),
        Ok(Invocation::Capabilities { json }) => {
            match capability_output::write(json, &mut io::stdout().lock()) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                Err(error) => Err(format!("cannot print capabilities: {error}")),
            }
        }
        Ok(Invocation::Commands { json }) => {
            match command_output::write_catalog(json, &mut io::stdout().lock()) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                Err(error) => Err(format!("cannot print commands: {error}")),
            }
        }
        Ok(Invocation::Encodings { json }) => {
            match encoding_output::write(json, &mut io::stdout().lock()) {
                Ok(()) => Ok(()),
                Err(error) if error.kind() == io::ErrorKind::BrokenPipe => Ok(()),
                Err(error) => Err(format!("cannot print encoding catalog: {error}")),
            }
        }
        Ok(Invocation::ReplayCommands {
            script,
            source,
            start,
        }) => command_output::replay(&script, &source, start, &mut io::stdout().lock()),
        Ok(Invocation::Browse {
            read_only,
            preferences,
        }) => run_terminal(None, read_only, Vec::new(), preferences, None),
        Ok(Invocation::ImportHiewState(request)) => request.run(),
        Ok(Invocation::WriteConfig(options)) => settings::Settings::write(
            &options,
            options.write.as_deref().expect("write destination"),
        )
        .map(|notices| {
            for notice in notices {
                eprintln!("hiewbie: {}", terminal::escaped_text(&notice));
            }
        }),
        Ok(Invocation::Run(options)) => run(*options),
        Ok(Invocation::ApplyPatch(request)) => patch_output::run(&request),
        Ok(Invocation::Batch(request)) => request.run(&mut io::stdout().lock()),
        Ok(Invocation::Compare(request)) => request.run(&mut io::stdout().lock()),
        Ok(Invocation::Recovery { action, source }) => recovery_output::run(action, &source),
        Err(error) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hiewbie_core::MemorySource;
    use hiewbie_core::formats::VirtualAddress;

    fn args(values: &[&str]) -> Result<Invocation, String> {
        parse_args(values.iter().map(OsString::from))
    }

    #[test]
    fn cli_help_version_and_invalid_invocations() {
        assert_eq!(args(&["--help"]).unwrap(), Invocation::Help);
        assert_eq!(args(&["--version"]).unwrap(), Invocation::Version);
        assert_eq!(
            args(&[]).unwrap(),
            Invocation::Browse {
                read_only: false,
                preferences: settings::Options::default()
            }
        );
        assert_eq!(
            args(&["-r"]).unwrap(),
            Invocation::Browse {
                read_only: true,
                preferences: settings::Options::default()
            }
        );
        for invalid in [
            &["--dump"][..],
            &["--entry"],
            &["--offset", "12"],
            &["--dump", "a", "b"],
            &["--bad"],
            &["--offset"],
            &["--offset", "1", "--offset=2", "a"],
        ] {
            assert!(args(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn startup_inventory_covers_every_advertised_native_option_once() {
        use std::collections::BTreeSet;

        let section = HELP.split_once("\nOptions:\n").unwrap().1;
        let section = section.split_once("\n\n").unwrap().0;
        let advertised: BTreeSet<_> = section
            .lines()
            .flat_map(|line| line.split_ascii_whitespace().take(2))
            .map(|field| field.trim_end_matches(','))
            .filter(|field| field.starts_with('-'))
            .collect();

        let reference = include_str!("../../../docs/reference/native-startup-commands.md");
        let (table, _) = reference
            .split_once("## Startup and configuration states")
            .unwrap();
        let mut inventoried = BTreeSet::new();
        for row in table.lines().filter(|line| line.starts_with("| ")) {
            let options = row.split('|').nth(2).unwrap();
            for option in options.split('`').skip(1).step_by(2) {
                assert!(inventoried.insert(option), "duplicate CLI option {option}");
            }
        }
        assert_eq!(inventoried, advertised);
    }

    #[test]
    fn startup_macro_requires_an_explicit_interactive_target() {
        for command in [
            &["--macro", "script.json"][..],
            &["--macro", "script.json", "--dump", "input.bin"],
            &["--macro", "script.json", "--macro=b.json", "input.bin"],
            &["/MACRO0=reference.macro", "input.bin"],
        ] {
            assert!(args(command).is_err(), "accepted {command:?}");
        }
        let Invocation::Run(options) =
            args(&["--macro=script.json", "--offset", "10", "input.bin"]).unwrap()
        else {
            panic!("expected interactive options");
        };
        assert_eq!(options.startup_macro, Some(PathBuf::from("script.json")));
        assert_eq!(
            options.startup.position,
            InitialPosition::Offset("10".into())
        );
        assert_eq!(options.macro_start, PlaybackStart::default());
    }

    #[test]
    fn replay_offset_and_mode_replace_the_recorded_start_on_the_command_line() {
        // MAC-05: interactive slots play at the cursor; a recording given on
        // the command line keeps its recorded start unless these replace it.
        let Invocation::Run(options) = args(&[
            "--macro=script.json",
            "--replay-offset",
            "20t",
            "--replay-mode=TEXT",
            "input.bin",
        ])
        .unwrap() else {
            panic!("expected interactive options");
        };
        assert_eq!(
            options.macro_start,
            PlaybackStart::Recorded {
                mode: Some(ViewMode::Text),
                offset: Some(FileOffset::new(20)),
            }
        );
        assert_eq!(
            args(&[
                "--replay-commands",
                "s.json",
                "f.bin",
                "--replay-mode",
                "decode"
            ])
            .unwrap(),
            Invocation::ReplayCommands {
                script: "s.json".into(),
                source: "f.bin".into(),
                start: PlaybackStart::Recorded {
                    mode: Some(ViewMode::Code),
                    offset: None,
                },
            }
        );
        assert_eq!(
            args(&[
                "--replay-commands",
                "s.json",
                "f.bin",
                "--replay-offset=0x1F"
            ])
            .unwrap(),
            Invocation::ReplayCommands {
                script: "s.json".into(),
                source: "f.bin".into(),
                start: PlaybackStart::Recorded {
                    mode: None,
                    offset: Some(FileOffset::new(0x1f)),
                },
            }
        );
        for invalid in [
            &["--replay-offset", "10", "input.bin"][..],
            &["--replay-mode", "hex", "--dump", "input.bin"],
            &["--macro", "s.json", "--replay-offset", "+4", "input.bin"],
            &["--macro", "s.json", "--replay-offset", "-4", "input.bin"],
            &[
                "--macro",
                "s.json",
                "--replay-offset",
                ".401000",
                "input.bin",
            ],
            &["--macro", "s.json", "--replay-mode", "bytes", "input.bin"],
            &[
                "--macro",
                "s.json",
                "--replay-offset",
                "1",
                "--replay-offset=2",
                "input.bin",
            ],
            &["--replay-commands", "s.json", "f.bin", "--offset", "1"],
            &["--replay-commands", "s.json", "f.bin", "--replay-offset"],
            &[
                "--replay-commands",
                "s.json",
                "f.bin",
                "--replay-mode",
                "hex",
                "--replay-mode=text",
            ],
            &["--replay-commands", "s.json"],
        ] {
            assert!(args(invalid).is_err(), "accepted {invalid:?}");
        }
    }

    #[test]
    fn cli_preserves_filenames_and_offset_expression() {
        assert_eq!(
            args(&["--dump", "--offset=256t", "-r", "--", "-a b.bin"]).unwrap(),
            Invocation::Run(Box::new(Options {
                path: PathBuf::from("-a b.bin"),
                additional_paths: Vec::new(),
                read_only: true,
                device_access: None,
                output: OutputMode::Dump,
                startup: FileStartup {
                    position: InitialPosition::Offset("256t".into()),
                    ..FileStartup::default()
                },
                structure_page: 0,
                header_page: 0,
                range_page: 0,
                section_page: 0,
                preferences: settings::Options::default(),
                startup_macro: None,
                macro_start: PlaybackStart::default(),
            }))
        );
    }

    #[test]
    fn startup_modes_accept_legacy_and_native_options() {
        for (arguments, expected_mode, expected_position) in [
            (
                vec!["/Oh=0", "one.bin", "two.bin"],
                ViewMode::Hex,
                InitialPosition::Offset("0".into()),
            ),
            (
                vec!["/oT=end", "one.bin", "two.bin"],
                ViewMode::Text,
                InitialPosition::TextEnd,
            ),
            (
                vec!["/Ot=27", "one.bin", "two.bin"],
                ViewMode::Text,
                InitialPosition::TextOffset("27".into()),
            ),
            (
                vec!["--mode=text", "--offset=27", "one.bin", "two.bin"],
                ViewMode::Text,
                InitialPosition::Offset("27".into()),
            ),
            (
                vec!["/OC=Oep", "one.bin", "two.bin"],
                ViewMode::Code,
                InitialPosition::Entry,
            ),
            (
                vec!["/Oh=11", "/oT=38", "one.bin", "two.bin"],
                ViewMode::Text,
                InitialPosition::TextOffset("38".into()),
            ),
            (
                vec!["/Ot=38", "/Oh=11", "/Oh=21", "one.bin", "two.bin"],
                ViewMode::Hex,
                InitialPosition::Offset("21".into()),
            ),
            (
                vec!["/Oh=", "/OC=Oep", "one.bin", "two.bin"],
                ViewMode::Code,
                InitialPosition::Entry,
            ),
            (
                vec!["--mode=decode", "--end", "one.bin", "two.bin"],
                ViewMode::Code,
                InitialPosition::End,
            ),
        ] {
            let legacy_open = arguments[0].starts_with('/');
            let Invocation::Run(options) =
                parse_args(arguments.into_iter().map(OsString::from)).unwrap()
            else {
                panic!("expected interactive startup");
            };
            assert_eq!(options.startup.legacy_open, legacy_open);
            assert_eq!(options.startup.mode, Some(expected_mode));
            assert_eq!(options.startup.position, expected_position);
            assert_eq!(options.path, PathBuf::from("one.bin"));
            assert_eq!(options.additional_paths, [PathBuf::from("two.bin")]);
        }
        for arguments in [vec!["/Ot"], vec!["/tmp/file=one"], vec!["--", "/Oh=0"]] {
            let path = PathBuf::from(arguments.last().unwrap());
            let Invocation::Run(options) =
                parse_args(arguments.into_iter().map(OsString::from)).unwrap()
            else {
                panic!("expected a file argument");
            };
            assert_eq!(options.path, path);
            assert_eq!(options.startup, FileStartup::default());
        }
    }

    #[test]
    fn startup_rejects_conflicting_or_invalid_options() {
        for arguments in [
            vec!["/Oh=", "file"],
            vec!["/Oh=0"],
            vec!["/Oh=0", "/Ot=", "file"],
            vec!["/Oh=0", "--offset=1", "file"],
            vec!["/Oh=0", "--mode=text", "file"],
            vec!["/Oh=0", "--dump", "file"],
            vec!["--end", "--entry", "file"],
            vec!["--end", "--end", "file"],
            vec!["--offset=0", "--end", "file"],
            vec!["--mode=word", "file"],
            vec!["--mode=text", "--dump", "file"],
        ] {
            assert!(
                parse_args(arguments.iter().map(OsString::from)).is_err(),
                "{arguments:?}"
            );
        }
    }

    #[test]
    fn hex_layout_is_a_single_interactive_profile_override() {
        for (flag, expected) in [("--hiew-layout", false), ("--wide-layout", true)] {
            let Invocation::Run(run) = args(&[flag, "data.bin"]).unwrap() else {
                panic!("expected an interactive editor");
            };
            assert_eq!(run.preferences.wide, Some(expected));
            let Invocation::WriteConfig(config) =
                args(&[flag, "--write-config", "preferences.json"]).unwrap()
            else {
                panic!("expected a profile export");
            };
            assert_eq!(config.wide, Some(expected));
            assert!(args(&[flag, flag, "data.bin"]).is_err());
            assert!(args(&[flag, "--dump", "data.bin"]).is_err());
        }
        assert!(args(&["--wide-layout", "--hiew-layout", "data.bin"]).is_err());
        assert!(args(&["--hiew-layout=true", "data.bin"]).is_err());
    }

    #[test]
    fn cli_jump_table_accepts_original_and_native_ini_options() {
        for arguments in [
            &["--ini", "different name.ini", "input.bin"][..],
            &["--ini=different name.ini", "input.bin"],
            &["/InI=different name.ini", "input.bin"],
        ] {
            let Invocation::Run(options) = args(arguments).unwrap() else {
                panic!("expected interactive invocation");
            };
            assert_eq!(
                options.preferences.ini,
                Some(PathBuf::from("different name.ini"))
            );
            assert_eq!(options.path, PathBuf::from("input.bin"));
        }
        assert_eq!(
            args(&["/INI=other.ini"]).unwrap(),
            Invocation::Browse {
                read_only: false,
                preferences: settings::Options {
                    ini: Some(PathBuf::from("other.ini")),
                    ..Default::default()
                },
            }
        );
        let Invocation::Run(options) = args(&["--", "/INI=file.bin"]).unwrap() else {
            panic!("expected a literal path");
        };
        assert_eq!(options.path, PathBuf::from("/INI=file.bin"));
        assert!(options.preferences.ini.is_none());
        for arguments in [
            &["--ini"][..],
            &["/INI="],
            &["--ini=one", "/INI=two", "input.bin"],
            &["--dump", "--ini=config", "input.bin"],
            &["--capabilities", "/INI=config"],
        ] {
            assert!(args(arguments).is_err(), "{arguments:?}");
        }
    }

    #[test]
    fn cli_contribution_options_belong_to_their_point() {
        let Invocation::Run(options) = args(&[
            "--run-extension",
            "chip8.hxe",
            "--contribution",
            "decoder:chip8",
            "--offset",
            "2",
            "--address",
            "200",
            "--count",
            "4",
            "--arch",
            "chip8-decoder.chip8",
            "--cpu",
            "chip8-decoder.chip8.schip",
            "file",
        ])
        .unwrap() else {
            panic!("expected a run");
        };
        let OutputMode::Extension(request) = &options.output else {
            panic!("expected an extension run");
        };
        let contribution = request.contribution.as_ref().unwrap();
        assert_eq!(contribution.point, Point::Decoder(Some("chip8".into())));
        assert_eq!(contribution.address, Some(VirtualAddress::new(0x200)));
        assert!(contribution.positioned);
        assert_eq!(contribution.count, Some(4));
        assert_eq!(
            contribution.architecture.map(|name| name.to_string()),
            Some("chip8-decoder.chip8".into())
        );
        assert_eq!(
            contribution.profile.map(|name| name.to_string()),
            Some("chip8-decoder.chip8.schip".into())
        );
        // The decoder's names leave the editor's startup alone.
        assert_eq!(options.startup.architecture, None);
        assert_eq!(options.startup.cpu, None);

        let Invocation::Run(options) = args(&[
            "--run-extension",
            "map.hxe",
            "--contribution",
            "address-map",
            "--bank",
            "0:1",
            "--bank",
            "1:0",
            "file",
        ])
        .unwrap() else {
            panic!("expected a run");
        };
        let OutputMode::Extension(request) = &options.output else {
            panic!("expected an extension run");
        };
        let contribution = request.contribution.as_ref().unwrap();
        assert_eq!(contribution.banks, [(0, 1), (1, 0)]);
        assert!(!contribution.positioned);

        for (invalid, expected) in [
            (
                &["--contribution", "decoder", "file"][..],
                "--contribution requires --run-extension",
            ),
            (
                &["--disassemble", "--contribution", "decoder", "file"],
                "--contribution requires --run-extension",
            ),
            (
                &["--run-extension", "a.hxe", "--count", "2", "file"],
                "require --contribution",
            ),
            (&["--address", "200", "file"], "require --contribution"),
            (
                &["--run-extension", "a.hxe", "--extension-key", "F3", "file"],
                "require --contribution",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "decoder",
                    "--contribution",
                    "pixels",
                    "file",
                ],
                "--contribution",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "pixels",
                    "--count",
                    "2",
                    "file",
                ],
                "--contribution pixels does not take --count",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "address-map",
                    "--extension-output",
                    "o",
                    "file",
                ],
                "does not take --extension-output",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "format-view",
                    "--extension-copy",
                    "o",
                    "file",
                ],
                "needs --extension-key",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "decoder",
                    "--arch",
                    "x86-32",
                    "file",
                ],
                "takes the --arch of an extension's decoder",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "decoder",
                    "--cpu",
                    "x86-strict",
                    "file",
                ],
                "takes the --cpu of an extension's decoder",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "decoder",
                    "--count",
                    "0",
                    "file",
                ],
                "--count requires a decimal count from 1 to 1024",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "address-map",
                    "--bank",
                    "0:1",
                    "--bank",
                    "0:2",
                    "file",
                ],
                "--bank selects slot 0 more than once",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--arch",
                    "chip8-decoder.chip8",
                    "file",
                ],
                "--contribution decoder:chip8",
            ),
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "pixels",
                    "--arch",
                    "chip8-decoder.chip8",
                    "file",
                ],
                "--contribution pixels does not take --arch",
            ),
        ] {
            let error = args(invalid).unwrap_err();
            assert!(error.contains(expected), "{invalid:?}: {error}");
        }
    }

    #[test]
    fn cli_assemble_is_the_text_of_the_assembler_point() {
        let run = [
            "--run-extension",
            "avr.hxe",
            "--contribution",
            "assembler:avr",
        ];
        let rest = [
            "--assemble",
            "ldi r16, 1",
            "--address",
            "200",
            "--arch",
            "avr.avr",
            "--cpu",
            "avr.avr.avr5",
            "--json",
            "file",
        ];
        let Invocation::Run(options) = args(&[&run[..], &rest[..]].concat()).unwrap() else {
            panic!("expected a run");
        };
        let OutputMode::Extension(request) = &options.output else {
            panic!("expected an extension run");
        };
        let contribution = request.contribution.as_ref().unwrap();
        assert_eq!(contribution.point, Point::Assembler(Some("avr".into())));
        assert_eq!(contribution.assemble.as_deref(), Some("ldi r16, 1"));
        assert_eq!(contribution.address, Some(VirtualAddress::new(0x200)));
        assert_eq!(
            contribution.profile.map(|name| name.to_string()),
            Some("avr.avr.avr5".into())
        );
        assert_eq!(options.startup.architecture, None);
        assert_eq!(options.startup.cpu, None);
        // Without the point, the text is an output mode of its own.
        let Invocation::Run(options) = args(&["--assemble", "nop", "file"]).unwrap() else {
            panic!("expected a run");
        };
        assert_eq!(options.output, OutputMode::Assemble("nop".into()));

        for (tail, expected) in [
            (
                &["file"][..],
                "--contribution assembler needs --assemble TEXT",
            ),
            (
                &["--assemble", "nop", "--assemble", "ret", "file"],
                "mutually exclusive",
            ),
            (
                &["--assemble", "nop", "--disassemble", "file"],
                "mutually exclusive",
            ),
            (
                &["--assemble", "nop", "--count", "2", "file"],
                "--contribution assembler does not take --count",
            ),
            (
                &["--assemble", "nop", "--extension-argument", "a=b", "file"],
                "--contribution assembler does not take --extension-argument",
            ),
            (
                &["--assemble", "nop", "--arch", "x86-64", "file"],
                "--contribution assembler takes the --arch of an extension's decoder",
            ),
        ] {
            let invalid = [&run[..], tail].concat();
            let error = args(&invalid).unwrap_err();
            assert!(error.contains(expected), "{invalid:?}: {error}");
        }
        for (invalid, expected) in [
            (
                &[
                    "--run-extension",
                    "a.hxe",
                    "--contribution",
                    "decoder",
                    "--assemble",
                    "nop",
                    "file",
                ][..],
                "mutually exclusive",
            ),
            (
                &["--assemble", "nop", "--arch", "avr.avr", "file"],
                "assemble with --run-extension FILE.hxe --contribution assembler:avr",
            ),
            (
                &["--assemble", "nop", "--contribution", "assembler", "file"],
                "--contribution requires --run-extension",
            ),
        ] {
            let error = args(invalid).unwrap_err();
            assert!(error.contains(expected), "{invalid:?}: {error}");
        }
    }

    #[test]
    fn cli_keeps_multiple_native_paths_in_argument_order() {
        let Invocation::Run(options) =
            args(&["first.bin", "--", "-second file.bin", "first.bin"]).unwrap()
        else {
            panic!("expected interactive invocation");
        };
        assert_eq!(options.path, PathBuf::from("first.bin"));
        assert_eq!(
            options.additional_paths,
            [
                PathBuf::from("-second file.bin"),
                PathBuf::from("first.bin")
            ]
        );
    }

    #[test]
    fn a_mask_fills_the_list_of_files() {
        let folder = tempfile::tempdir().unwrap();
        for name in ["one.bin", "two.bin", "sub/three.bin"] {
            let path = folder.path().join(name);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, name).unwrap();
        }
        let mask = folder.path().join("*.bin");
        let mask = mask.to_str().unwrap();
        let Invocation::Run(options) = args(&[mask, "last"]).unwrap() else {
            panic!("expected interactive invocation");
        };
        assert_eq!(options.path, folder.path().join("one.bin"));
        assert_eq!(
            options.additional_paths,
            [folder.path().join("two.bin"), PathBuf::from("last")]
        );
        let Invocation::Run(options) = args(&["--subfolders", mask]).unwrap() else {
            panic!("expected interactive invocation");
        };
        assert_eq!(options.additional_paths.len(), 2);
        assert!(options.additional_paths[1].ends_with("three.bin"));
        // One match is a file as any other, and an inspection takes only one.
        let one = mask.replace('*', "on?");
        assert!(matches!(args(&["--dump", &one]), Ok(Invocation::Run(_))));
        assert!(args(&["--dump", mask]).unwrap_err().contains("one file"));
        let none = mask.replace('*', "none*");
        let error = args(&["--dump", &none]).unwrap_err();
        assert!(error.starts_with("no file matches ") && error.ends_with("none*.bin"));
        let Invocation::Identify(_) = args(&["--identify", mask]).unwrap() else {
            panic!("expected a report");
        };
        if cfg!(windows) {
            let Invocation::Run(options) = args(&["/S", mask]).unwrap() else {
                panic!("expected interactive invocation");
            };
            assert_eq!(options.additional_paths.len(), 2);
        }
    }

    #[test]
    fn cli_rejects_conflicting_or_repeated_analysis_options() {
        for invalid in [
            &["--dump", "--headers", "file"][..],
            &["--headers", "--disassemble", "file"],
            &["--entry", "--offset=10", "file"],
            &["--raw", "--slice=0", "file"],
            &["--base=0", "--slice=0", "file"],
            &["--arch=auto", "--arch=x86-64", "file"],
            &["--arch=not-an-isa", "file"],
            &["--arch=chip8-decoder.chip8", "file"],
            &["--cpu=chip8-decoder.chip8.schip", "file"],
            &["--endian=middle", "file"],
            &["--slice=-1", "file"],
            &["--base=+100", "file"],
        ] {
            assert!(args(invalid).is_err(), "accepted {invalid:?}");
        }
        for first in [
            "--dump",
            "--headers",
            "--disassemble",
            "--symbols",
            "--imports",
            "--exports",
        ] {
            for second in [
                "--dump",
                "--headers",
                "--disassemble",
                "--symbols",
                "--imports",
                "--exports",
            ] {
                assert!(
                    args(&[first, second, "file"]).is_err(),
                    "accepted {first} with {second}"
                );
            }
        }
    }

    #[test]
    fn cli_parses_explicit_raw_profile_without_assuming_the_host() {
        let Invocation::Run(options) = args(&[
            "--disassemble",
            "--arch",
            "arm64",
            "--endian",
            "little",
            "--base",
            "4096t",
            "--raw",
            "file",
        ])
        .unwrap() else {
            panic!("expected run");
        };
        assert_eq!(options.output, OutputMode::Disassemble);
        assert_eq!(options.startup.architecture, Some(DecodeMode::Aarch64));
        assert_eq!(options.startup.endian, Some(Endian::Little));
        assert_eq!(options.startup.base, Some(VirtualAddress::new(4096)));
        assert!(options.startup.raw);
    }

    #[cfg(unix)]
    #[test]
    fn cli_accepts_non_unicode_filename() {
        use std::os::unix::ffi::OsStringExt;
        let name = OsString::from_vec(vec![b'f', 0xff]);
        let Invocation::Run(options) = parse_args([name.clone()]).unwrap() else {
            panic!("expected a file invocation");
        };
        assert_eq!(options.path.into_os_string(), name);
    }

    #[test]
    fn dump_is_bounded_and_escapes_binary_data() {
        let mut document = Document::new(MemorySource::new((0..512).map(|n| n as u8).collect()));
        let mut output = Vec::new();
        write_dump(&mut document, FileOffset::new(0), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert_eq!(output.lines().count(), 16);
        assert!(output.starts_with("0000000000000000  00 01 02"));
        assert!(output.contains("00000000000000F0"));
        assert!(!output.contains("0000000000000100"));
        assert!(!output.contains('\x1b'));
    }

    #[test]
    fn dump_empty_document_and_unaligned_tail() {
        let mut empty = Document::new(MemorySource::new(Vec::new()));
        let mut output = Vec::new();
        write_dump(&mut empty, FileOffset::new(0), &mut output).unwrap();
        assert_eq!(output, b"<empty file>\n");
        let mut document = Document::new(MemorySource::new(b"ABC\0".to_vec()));
        output.clear();
        write_dump(&mut document, FileOffset::new(1), &mut output).unwrap();
        let output = String::from_utf8(output).unwrap();
        assert!(output.starts_with("0000000000000001  42 43 00"));
        assert!(output.ends_with("|BC.|\n"));
    }
}
