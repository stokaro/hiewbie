//! The protocol between hiewbie and the helper process that hosts one module.
//!
//! Each message is a frame: a little-endian `u32` length and that many bytes.
//! The helper starts with [`FromHelper::Hello`], loads the module and reports
//! [`FromHelper::Loaded`] or [`FromHelper::LoadFailed`], then one
//! [`FromHelper::PeerLoaded`] for each peer module. A module that only serves
//! Hem2Hem calls reports [`FromHelper::PeerOnly`] instead of `Loaded` and
//! waits for [`ToHelper::Unload`]. While the module runs,
//! the helper forwards each gateway call that needs the editor as a
//! [`FromHelper::Request`] and waits for one [`ToHelper::Reply`]. Pointers never
//! leave the helper: requests and replies carry copied values and bytes.

use std::io::{self, Read, Write};

use crate::abi::{Invocation, KeyRow};

/// Changes when a message changes its meaning or layout.
pub const PROTOCOL: u32 = 11;

/// The variable in which the editor gives the helper its own path. A module
/// that asks for the path of its program gets the editor's, as a module in
/// HIEW gets HIEW's.
pub const EDITOR_VARIABLE: &str = "HIEWBIE_HEM_EDITOR";

/// The most bytes one read or write request carries. The helper splits
/// larger transfers.
pub const CHUNK: usize = 1 << 20;

/// The most text, in bytes, that the lines of one window or menu hold.
pub const MAX_LIST_TEXT: usize = 4 << 20;

/// The longest frame either side accepts: a list of lines or a chunk of
/// data, with room for the rest of the message.
pub const MAX_FRAME: usize = MAX_LIST_TEXT + 64 * 1024;

const _: () = assert!(MAX_LIST_TEXT >= CHUNK);

/// The longest text a request carries.
pub const MAX_TEXT: usize = 4096;

/// The most clipboard data one helper message carries. Clipboard content is
/// copied out of a guest allocation; a handle or pointer never crosses the
/// helper boundary.
pub const MAX_CLIPBOARD_BYTES: usize = 4 << 20;

/// The most console key records one portable invocation may return.
pub const MAX_CONSOLE_KEYS: usize = 256;

/// The most bytes one explicitly granted external file may carry across the
/// helper boundary. The portable child never opens the host filesystem: the
/// editor copies a user-selected file in and copies a completed output back.
pub const MAX_EXTERNAL_FILE_BYTES: usize = 4 << 20;

/// The console functions whose import slots the helper's program offers to
/// modules, in HIEW's layout: the first import descriptor names
/// `KERNEL32.DLL`. CURSOR replaces `WriteConsoleOutputW` there to change
/// HIEW's screens, KBD_CYR replaces `ReadConsoleInputA` to translate its keys.
/// Bit `n` of a hook mask stands for entry `n`.
pub const HOOKABLE: [&str; 4] = [
    "ReadConsoleInputA",
    "ReadConsoleInputW",
    "WriteConsoleOutputA",
    "WriteConsoleOutputW",
];

/// The bit of `ReadConsoleInputA` in a hook mask. HIEW reads its keys with
/// this function.
pub const HOOK_READ_INPUT_A: u32 = 1 << 0;

/// The bit of `WriteConsoleOutputW` in a hook mask. HIEW writes its screens
/// with this function.
pub const HOOK_WRITE_OUTPUT_W: u32 = 1 << 3;

/// A console key event as `ReadConsoleInputW` gives it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct KeyRecord {
    pub pressed: bool,
    pub repeat: u16,
    pub virtual_key: u16,
    pub scan_code: u16,
    /// The UTF-16 character, or zero for a key without one.
    pub unit: u16,
    /// The state of the modifier and lock keys, as `dwControlKeyState`.
    pub control: u32,
}

impl KeyRecord {
    fn write(&self, writer: &mut Writer) {
        writer
            .bool(self.pressed)
            .u32(u32::from(self.repeat))
            .u32(u32::from(self.virtual_key))
            .u32(u32::from(self.scan_code))
            .u32(u32::from(self.unit))
            .u32(self.control);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        fn short(reader: &mut Reader<'_>) -> Result<u16, Malformed> {
            u16::try_from(reader.u32()?).map_err(|_| Malformed("key record"))
        }
        Ok(Self {
            pressed: reader.bool()?,
            repeat: short(reader)?,
            virtual_key: short(reader)?,
            scan_code: short(reader)?,
            unit: short(reader)?,
            control: reader.u32()?,
        })
    }
}

/// The names of the functions in a hook mask.
#[must_use]
pub fn hook_names(mask: u32) -> Vec<&'static str> {
    HOOKABLE
        .iter()
        .enumerate()
        .filter(|(bit, _)| mask & (1 << bit) != 0)
        .map(|(_, name)| *name)
        .collect()
}

/// The most cells of one screen the editor passes through a module: a
/// console of 512 columns and 512 rows.
pub const MAX_CELLS: usize = 1 << 18;

/// The most lines a window or a menu shows. WhereComesFrom lists every
/// reference in a file as one menu, tens of thousands of lines.
pub const MAX_LINES: usize = 65_536;

/// Function key rows: plain, Alt, Ctrl and Shift.
pub type Keys = [Option<KeyRow>; 4];

/// A module's registration as the editor shows it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct Module {
    pub flags: u32,
    pub sdk: (u8, u8),
    pub version: (u8, u8),
    pub short_name: String,
    pub name: String,
    pub about: [String; 3],
    pub unload: bool,
    pub hem2hem: bool,
    /// Where the backend mapped the module image: the Windows load address
    /// in the native helper, the guest address in the portable runtime.
    /// `None` when the backend cannot tell. It stops being valid when the
    /// helper ends.
    pub load_address: Option<u32>,
    /// Data execution prevention in the process that loaded the module.
    pub dep: Dep,
}

/// Data execution prevention (DEP) where a module loaded, as the backend
/// reports it: the native helper reads its own process policy after it
/// decides, and the portable runtime interprets x86, where DEP does not
/// apply.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Dep {
    /// The backend did not say, or could not read the policy.
    #[default]
    Unknown,
    Enabled,
    /// The helper turned DEP off because the module or a peer is not marked
    /// compatible with it.
    DisabledForCompatibility,
    /// DEP is off by the system's policy, not by the helper.
    DisabledBySystem,
    /// The module runs in an x86 interpreter. The interpreter does not
    /// enforce DEP or anything equivalent.
    NotApplicable,
}

impl Dep {
    /// How F6 Info and consent dialogs name the state.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "Unknown",
            Self::Enabled => "Enabled",
            Self::DisabledForCompatibility => "Disabled (legacy compatibility)",
            Self::DisabledBySystem => "Disabled (system policy)",
            Self::NotApplicable => "N/A (emulated x86 execution)",
        }
    }

    const fn code(self) -> u8 {
        match self {
            Self::Unknown => 0,
            Self::Enabled => 1,
            Self::DisabledForCompatibility => 2,
            Self::DisabledBySystem => 3,
            Self::NotApplicable => 4,
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        Ok(match reader.u8()? {
            0 => Self::Unknown,
            1 => Self::Enabled,
            2 => Self::DisabledForCompatibility,
            3 => Self::DisabledBySystem,
            4 => Self::NotApplicable,
            _ => return Err(Malformed("DEP state")),
        })
    }
}

/// What every frontend says about a module that reports
/// [`FromHelper::PeerOnly`]: it is not a failure, and it cannot run alone.
pub const PEER_ONLY: &str =
    "it serves other HEM modules through Hem2Hem and has no entry point to run on its own";

/// Counters of the SDK memory services that one module called: GetMemory,
/// FreeMemory and ReallocMemory. They cover only the blocks that the gateway
/// handed to the module, not the memory of the helper process or of the
/// portable runtime's guest.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MemoryStats {
    /// Successful GetMemory calls, and ReallocMemory calls without a block.
    pub allocations: u64,
    /// Successful FreeMemory calls.
    pub frees: u64,
    /// Successful ReallocMemory calls on an existing block.
    pub reallocations: u64,
    /// Blocks handed out and not freed.
    pub live_blocks: u64,
    /// The bytes those blocks were asked for.
    pub live_bytes: u64,
    /// The most bytes live at once.
    pub peak_bytes: u64,
}

impl MemoryStats {
    /// HIEW's balance: allocations less frees.
    #[must_use]
    pub fn balance(&self) -> i128 {
        i128::from(self.allocations) - i128::from(self.frees)
    }

    fn write(&self, writer: &mut Writer) {
        writer
            .u64(self.allocations)
            .u64(self.frees)
            .u64(self.reallocations)
            .u64(self.live_blocks)
            .u64(self.live_bytes)
            .u64(self.peak_bytes);
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        Ok(Self {
            allocations: reader.u64()?,
            frees: reader.u64()?,
            reallocations: reader.u64()?,
            live_blocks: reader.u64()?,
            live_bytes: reader.u64()?,
            peak_bytes: reader.u64()?,
        })
    }
}

/// What the helper sends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum FromHelper {
    Hello {
        protocol: u32,
        pointer_bits: u8,
    },
    Loaded(Module),
    /// A module that serves Hem2Hem calls, in the order the editor named it.
    PeerLoaded(Module),
    /// The module registered a Hem2Hem gate and no entry point: it serves
    /// other modules and cannot run on its own. The helper loads no peers
    /// and waits for [`ToHelper::Unload`].
    PeerOnly(Module),
    LoadFailed {
        status: i32,
        detail: String,
        /// DEP in the helper when the load failed.
        dep: Dep,
    },
    Request(Request),
    /// The entry point returned. `hooks` is the mask of the console
    /// functions whose slots in the helper's import table the module has
    /// replaced, at load or in this call. `memory` counts the module's SDK
    /// memory calls since it loaded.
    Returned {
        result: i32,
        actions: u32,
        offset: u64,
        mode: u8,
        hooks: u32,
        memory: MemoryStats,
    },
    /// A screen after the module's `WriteConsoleOutputW` wrote it: the cells
    /// as the module left them, or an empty list when the write failed.
    Screen {
        cells: Vec<u32>,
    },
    /// A key after the module's `ReadConsoleInputA` read it, as HIEW reads
    /// its keys: the record, with the character the module left converted
    /// from the console's input code page, and that byte. None when the read
    /// failed or gave no record.
    Key {
        record: Option<KeyRecord>,
        byte: u8,
    },
    /// Keys an emulated module queued with `WriteConsoleInputA` while the
    /// portable child was running. Only key events with ASCII characters are
    /// currently admitted; the parent decides when to deliver them.
    ConsoleInput {
        records: Vec<KeyRecord>,
    },
    /// The console functions that the module has replaced so far, sent
    /// before a request when they changed since the last report. While the
    /// helper waits for the reply, the editor may pass screens and keys
    /// through them, as HIEW draws its dialogs through them.
    Hooked {
        hooks: u32,
    },
    /// Bounded clipboard data published by an emulated module. `format` is a
    /// Windows clipboard format such as CF_TEXT, CF_OEMTEXT or CF_UNICODETEXT.
    Clipboard {
        format: u32,
        bytes: Vec<u8>,
    },
    /// A completed write to a file that the editor explicitly granted. The
    /// editor owns the real path and persists these bytes only after a
    /// successful module invocation.
    FileOutput {
        path: String,
        bytes: Vec<u8>,
    },
    /// A successful metadata change to an explicitly granted file. The editor
    /// validates the path and applies it only after the invocation returns.
    FileTimeOutput {
        path: String,
        modified_unix_nanos: i64,
    },
    /// Something the module did wrong, such as an invalid pointer. The call
    /// returns an error to the module and the module continues.
    Note(String),
    /// A module asked for another module's Hem2Hem gate by short name, and
    /// the status it received.
    GateRequested {
        short_name: String,
        result: i32,
    },
    /// The unload callbacks returned; `memory` counts the module's SDK
    /// memory calls until then.
    Unloaded {
        result: i32,
        memory: MemoryStats,
    },
    /// An exception that nothing handled is about to end the helper. The
    /// place names the module and the offset in it, and for an access
    /// violation what was accessed.
    Crashed {
        code: u32,
        place: String,
    },
}

/// What the editor sends.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum ToHelper {
    Invoke(Invocation),
    Reply(Reply),
    Unload,
    /// A screen to write through the module's `WriteConsoleOutputW`, as
    /// HIEW writes its screens: `CHAR_INFO` cells, the character in the low
    /// 16 bits and the attribute in the high 16, row by row. A hidden
    /// screen goes to a console screen buffer that nobody sees, to observe
    /// what the module changes without drawing over the console.
    Screen {
        columns: u16,
        rows: u16,
        hidden: bool,
        cells: Vec<u32>,
    },
    /// A key for the module's `ReadConsoleInputA` to read, as HIEW reads
    /// each key.
    Key(KeyRecord),
    /// Makes one editor-authorized path available to the portable child
    /// without giving it access to the host filesystem. The open document and
    /// existing user-selected files are copied in read-only; a user-selected
    /// missing path is an empty writable output grant.
    FileGrant {
        path: String,
        bytes: Vec<u8>,
        writable: bool,
        exists: bool,
    },
}

/// A gateway call that needs the editor.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Request {
    GetData,
    OpenForWrite,
    Read {
        offset: u64,
        length: u32,
    },
    Write {
        offset: u64,
        bytes: Vec<u8>,
    },
    Message {
        title: String,
        text: String,
    },
    Window {
        title: String,
        lines: Vec<String>,
        width: i32,
        keys: Box<Keys>,
    },
    Menu {
        title: String,
        lines: Vec<String>,
        width: i32,
        /// Starting from 1.
        start: i32,
        keys: Box<Keys>,
    },
    GetString {
        title: String,
        initial: String,
        /// Bytes, with the terminating zero.
        capacity: u32,
    },
    GetStringDual {
        title: String,
        initial: Vec<u8>,
        capacity: u32,
        hex: bool,
    },
    GetFilename {
        title: String,
        initial: String,
    },
    WaitOpen {
        text: String,
    },
    WaitClose,
    KeyBreak,
    SetError {
        text: String,
    },
    MarkBlock {
        start: u64,
        end: u64,
    },
    Names {
        function: i32,
        offset: u64,
        local: bool,
        comment: bool,
        name: String,
        capacity: u32,
    },
    GlobalToLocal {
        offset: u64,
    },
    LocalToGlobal {
        offset: u64,
    },
    Find {
        flags: i32,
        offset: u64,
        data: Vec<u8>,
        mask: Option<Vec<u8>>,
    },
    ColorMarker {
        offset: u64,
        length: u32,
        color: u8,
    },
    /// A module asked for the Hem2Hem gate of a module that is not loaded.
    /// The editor answers with [`Reply::Text`]: the path of a module file to
    /// load as a peer, or "not found".
    Peer {
        short_name: String,
    },
}

/// The editor's answer to a request.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Reply {
    Status(i32),
    Data {
        path: String,
        length: u64,
        cursor: u64,
        block: Option<(u64, u64)>,
    },
    Read {
        status: i32,
        bytes: Vec<u8>,
    },
    /// A window or a menu: the result and the function key pressed, or 0.
    Choice {
        status: i32,
        key: u32,
    },
    Text {
        status: i32,
        text: String,
    },
    Dual {
        status: i32,
        bytes: Vec<u8>,
        hex: bool,
    },
    Offset {
        status: i32,
        offset: u64,
    },
    Name {
        status: i32,
        name: String,
        offset: u64,
        local: bool,
    },
}

/// A message that does not follow the protocol.
#[derive(Debug, Eq, PartialEq)]
pub struct Malformed(pub &'static str);

impl std::fmt::Display for Malformed {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "malformed helper message: {}", self.0)
    }
}

impl std::error::Error for Malformed {}

impl From<Malformed> for io::Error {
    fn from(error: Malformed) -> Self {
        Self::new(io::ErrorKind::InvalidData, error)
    }
}

#[derive(Default)]
struct Writer(Vec<u8>);

impl Writer {
    fn u8(&mut self, value: u8) -> &mut Self {
        self.0.push(value);
        self
    }

    fn u32(&mut self, value: u32) -> &mut Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn i32(&mut self, value: i32) -> &mut Self {
        self.u32(value as u32)
    }

    fn u64(&mut self, value: u64) -> &mut Self {
        self.0.extend_from_slice(&value.to_le_bytes());
        self
    }

    fn bool(&mut self, value: bool) -> &mut Self {
        self.u8(u8::from(value))
    }

    fn bytes(&mut self, value: &[u8]) -> &mut Self {
        self.u32(value.len() as u32);
        self.0.extend_from_slice(value);
        self
    }

    fn text(&mut self, value: &str) -> &mut Self {
        self.bytes(value.as_bytes())
    }

    fn keys(&mut self, keys: &Keys) -> &mut Self {
        for row in keys {
            match row {
                None => {
                    self.u8(0);
                }
                Some(row) => {
                    self.u8(1);
                    for (active, label) in &row.keys {
                        self.bool(*active).text(label);
                    }
                }
            }
        }
        self
    }
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, count: usize) -> Result<&[u8], Malformed> {
        if self.0.len() < count {
            return Err(Malformed("truncated"));
        }
        let (taken, rest) = self.0.split_at(count);
        self.0 = rest;
        Ok(taken)
    }

    fn u8(&mut self) -> Result<u8, Malformed> {
        Ok(self.take(1)?[0])
    }

    fn u32(&mut self) -> Result<u32, Malformed> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
    }

    fn i32(&mut self) -> Result<i32, Malformed> {
        Ok(self.u32()? as i32)
    }

    fn u64(&mut self) -> Result<u64, Malformed> {
        let mut value = [0; 8];
        value.copy_from_slice(self.take(8)?);
        Ok(u64::from_le_bytes(value))
    }

    fn bool(&mut self) -> Result<bool, Malformed> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            _ => Err(Malformed("flag")),
        }
    }

    fn bytes(&mut self, limit: usize) -> Result<Vec<u8>, Malformed> {
        let length = self.u32()? as usize;
        if length > limit {
            return Err(Malformed("too long"));
        }
        Ok(self.take(length)?.to_vec())
    }

    fn text(&mut self) -> Result<String, Malformed> {
        String::from_utf8(self.bytes(MAX_TEXT * 4)?).map_err(|_| Malformed("text"))
    }

    fn lines(&mut self) -> Result<Vec<String>, Malformed> {
        let count = self.u32()? as usize;
        if count > MAX_LINES {
            return Err(Malformed("too many lines"));
        }
        (0..count).map(|_| self.text()).collect()
    }

    fn keys(&mut self) -> Result<Keys, Malformed> {
        let mut keys = Keys::default();
        for row in &mut keys {
            if self.bool()? {
                let mut read = KeyRow::default();
                for key in &mut read.keys {
                    *key = (self.bool()?, self.text()?);
                }
                *row = Some(read);
            }
        }
        Ok(keys)
    }

    fn cells(&mut self) -> Result<Vec<u32>, Malformed> {
        let count = self.u32()? as usize;
        if count > MAX_CELLS || count.saturating_mul(4) > self.0.len() {
            return Err(Malformed("screen cells"));
        }
        (0..count).map(|_| self.u32()).collect()
    }

    fn end(&self) -> Result<(), Malformed> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(Malformed("trailing bytes"))
        }
    }
}

/// Writes cells as a count and four bytes each.
fn cells_of(writer: &mut Writer, cells: &[u32]) {
    writer.u32(cells.len() as u32);
    for cell in cells {
        writer.u32(*cell);
    }
}

fn lines(writer: &mut Writer, lines: &[String]) {
    writer.u32(lines.len() as u32);
    for line in lines {
        writer.text(line);
    }
}

impl Request {
    fn write(&self, writer: &mut Writer) {
        match self {
            Self::GetData => {
                writer.u8(1);
            }
            Self::OpenForWrite => {
                writer.u8(5);
            }
            Self::Read { offset, length } => {
                writer.u8(6).u64(*offset).u32(*length);
            }
            Self::Write { offset, bytes } => {
                writer.u8(7).u64(*offset).bytes(bytes);
            }
            Self::Message { title, text } => {
                writer.u8(8).text(title).text(text);
            }
            Self::Window {
                title,
                lines: rows,
                width,
                keys,
            } => {
                writer.u8(9).text(title);
                lines(writer, rows);
                writer.i32(*width).keys(keys);
            }
            Self::Menu {
                title,
                lines: rows,
                width,
                start,
                keys,
            } => {
                writer.u8(10).text(title);
                lines(writer, rows);
                writer.i32(*width).i32(*start).keys(keys);
            }
            Self::GetString {
                title,
                initial,
                capacity,
            } => {
                writer.u8(11).text(title).text(initial).u32(*capacity);
            }
            Self::WaitOpen { text } => {
                writer.u8(12).text(text);
            }
            Self::WaitClose => {
                writer.u8(13);
            }
            Self::KeyBreak => {
                writer.u8(14);
            }
            Self::SetError { text } => {
                writer.u8(15).text(text);
            }
            Self::GetStringDual {
                title,
                initial,
                capacity,
                hex,
            } => {
                writer
                    .u8(16)
                    .text(title)
                    .bytes(initial)
                    .u32(*capacity)
                    .bool(*hex);
            }
            Self::GetFilename { title, initial } => {
                writer.u8(17).text(title).text(initial);
            }
            Self::MarkBlock { start, end } => {
                writer.u8(19).u64(*start).u64(*end);
            }
            Self::Names {
                function,
                offset,
                local,
                comment,
                name,
                capacity,
            } => {
                writer
                    .u8(20)
                    .i32(*function)
                    .u64(*offset)
                    .bool(*local)
                    .bool(*comment)
                    .text(name)
                    .u32(*capacity);
            }
            Self::GlobalToLocal { offset } => {
                writer.u8(21).u64(*offset);
            }
            Self::LocalToGlobal { offset } => {
                writer.u8(22).u64(*offset);
            }
            Self::Find {
                flags,
                offset,
                data,
                mask,
            } => {
                writer.u8(23).i32(*flags).u64(*offset).bytes(data);
                match mask {
                    Some(mask) => writer.u8(1).bytes(mask),
                    None => writer.u8(0),
                };
            }
            Self::ColorMarker {
                offset,
                length,
                color,
            } => {
                writer.u8(24).u64(*offset).u32(*length).u8(*color);
            }
            Self::Peer { short_name } => {
                writer.u8(25).text(short_name);
            }
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        Ok(match reader.u8()? {
            1 => Self::GetData,
            5 => Self::OpenForWrite,
            6 => Self::Read {
                offset: reader.u64()?,
                length: reader.u32()?,
            },
            7 => Self::Write {
                offset: reader.u64()?,
                bytes: reader.bytes(CHUNK)?,
            },
            8 => Self::Message {
                title: reader.text()?,
                text: reader.text()?,
            },
            9 => Self::Window {
                title: reader.text()?,
                lines: reader.lines()?,
                width: reader.i32()?,
                keys: Box::new(reader.keys()?),
            },
            10 => Self::Menu {
                title: reader.text()?,
                lines: reader.lines()?,
                width: reader.i32()?,
                start: reader.i32()?,
                keys: Box::new(reader.keys()?),
            },
            11 => Self::GetString {
                title: reader.text()?,
                initial: reader.text()?,
                capacity: reader.u32()?,
            },
            12 => Self::WaitOpen {
                text: reader.text()?,
            },
            13 => Self::WaitClose,
            14 => Self::KeyBreak,
            15 => Self::SetError {
                text: reader.text()?,
            },
            16 => Self::GetStringDual {
                title: reader.text()?,
                initial: reader.bytes(MAX_TEXT)?,
                capacity: reader.u32()?,
                hex: reader.bool()?,
            },
            17 => Self::GetFilename {
                title: reader.text()?,
                initial: reader.text()?,
            },
            19 => Self::MarkBlock {
                start: reader.u64()?,
                end: reader.u64()?,
            },
            20 => Self::Names {
                function: reader.i32()?,
                offset: reader.u64()?,
                local: reader.bool()?,
                comment: reader.bool()?,
                name: reader.text()?,
                capacity: reader.u32()?,
            },
            21 => Self::GlobalToLocal {
                offset: reader.u64()?,
            },
            22 => Self::LocalToGlobal {
                offset: reader.u64()?,
            },
            23 => Self::Find {
                flags: reader.i32()?,
                offset: reader.u64()?,
                data: reader.bytes(crate::abi::find::MAX_PATTERN)?,
                mask: if reader.bool()? {
                    Some(reader.bytes(crate::abi::find::MAX_PATTERN)?)
                } else {
                    None
                },
            },
            24 => Self::ColorMarker {
                offset: reader.u64()?,
                length: reader.u32()?,
                color: reader.u8()?,
            },
            25 => Self::Peer {
                short_name: reader.text()?,
            },
            _ => return Err(Malformed("request")),
        })
    }
}

impl Reply {
    fn write(&self, writer: &mut Writer) {
        match self {
            Self::Status(status) => {
                writer.u8(1).i32(*status);
            }
            Self::Data {
                path,
                length,
                cursor,
                block,
            } => {
                writer.u8(2).text(path).u64(*length).u64(*cursor);
                match block {
                    Some((first, last)) => writer.u8(1).u64(*first).u64(*last),
                    None => writer.u8(0),
                };
            }
            Self::Read { status, bytes } => {
                writer.u8(3).i32(*status).bytes(bytes);
            }
            Self::Choice { status, key } => {
                writer.u8(4).i32(*status).u32(*key);
            }
            Self::Text { status, text } => {
                writer.u8(5).i32(*status).text(text);
            }
            Self::Dual { status, bytes, hex } => {
                writer.u8(6).i32(*status).bytes(bytes).bool(*hex);
            }
            Self::Offset { status, offset } => {
                writer.u8(7).i32(*status).u64(*offset);
            }
            Self::Name {
                status,
                name,
                offset,
                local,
            } => {
                writer
                    .u8(8)
                    .i32(*status)
                    .text(name)
                    .u64(*offset)
                    .bool(*local);
            }
        }
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        Ok(match reader.u8()? {
            1 => Self::Status(reader.i32()?),
            2 => Self::Data {
                path: reader.text()?,
                length: reader.u64()?,
                cursor: reader.u64()?,
                block: if reader.bool()? {
                    Some((reader.u64()?, reader.u64()?))
                } else {
                    None
                },
            },
            3 => Self::Read {
                status: reader.i32()?,
                bytes: reader.bytes(CHUNK)?,
            },
            4 => Self::Choice {
                status: reader.i32()?,
                key: reader.u32()?,
            },
            5 => Self::Text {
                status: reader.i32()?,
                text: reader.text()?,
            },
            6 => Self::Dual {
                status: reader.i32()?,
                bytes: reader.bytes(MAX_TEXT)?,
                hex: reader.bool()?,
            },
            7 => Self::Offset {
                status: reader.i32()?,
                offset: reader.u64()?,
            },
            8 => Self::Name {
                status: reader.i32()?,
                name: reader.text()?,
                offset: reader.u64()?,
                local: reader.bool()?,
            },
            _ => return Err(Malformed("reply")),
        })
    }
}

impl Module {
    fn write(&self, writer: &mut Writer) {
        writer
            .u32(self.flags)
            .u8(self.sdk.0)
            .u8(self.sdk.1)
            .u8(self.version.0)
            .u8(self.version.1)
            .text(&self.short_name)
            .text(&self.name);
        for line in &self.about {
            writer.text(line);
        }
        writer.bool(self.unload).bool(self.hem2hem);
        writer.bool(self.load_address.is_some());
        if let Some(address) = self.load_address {
            writer.u32(address);
        }
        writer.u8(self.dep.code());
    }

    fn read(reader: &mut Reader<'_>) -> Result<Self, Malformed> {
        Ok(Self {
            flags: reader.u32()?,
            sdk: (reader.u8()?, reader.u8()?),
            version: (reader.u8()?, reader.u8()?),
            short_name: reader.text()?,
            name: reader.text()?,
            about: [reader.text()?, reader.text()?, reader.text()?],
            unload: reader.bool()?,
            hem2hem: reader.bool()?,
            load_address: if reader.bool()? {
                Some(reader.u32()?)
            } else {
                None
            },
            dep: Dep::read(reader)?,
        })
    }
}

impl FromHelper {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Hello {
                protocol,
                pointer_bits,
            } => {
                writer.u8(1).u32(*protocol).u8(*pointer_bits);
            }
            Self::Loaded(module) => {
                module.write(writer.u8(2));
            }
            Self::PeerLoaded(module) => {
                module.write(writer.u8(8));
            }
            Self::PeerOnly(module) => {
                module.write(writer.u8(18));
            }
            Self::LoadFailed {
                status,
                detail,
                dep,
            } => {
                writer.u8(3).i32(*status).text(detail).u8(dep.code());
            }
            Self::Request(request) => {
                writer.u8(4);
                request.write(&mut writer);
            }
            Self::Returned {
                result,
                actions,
                offset,
                mode,
                hooks,
                memory,
            } => {
                writer
                    .u8(5)
                    .i32(*result)
                    .u32(*actions)
                    .u64(*offset)
                    .u8(*mode)
                    .u32(*hooks);
                memory.write(&mut writer);
            }
            Self::Screen { cells } => {
                cells_of(writer.u8(11), cells);
            }
            Self::Key { record, byte } => {
                writer.u8(12).bool(record.is_some());
                if let Some(record) = record {
                    record.write(&mut writer);
                }
                writer.u8(*byte);
            }
            Self::ConsoleInput { records } => {
                writer.u8(17).u32(records.len() as u32);
                for record in records {
                    record.write(&mut writer);
                }
            }
            Self::Hooked { hooks } => {
                writer.u8(13).u32(*hooks);
            }
            Self::Clipboard { format, bytes } => {
                writer.u8(14).u32(*format).bytes(bytes);
            }
            Self::FileOutput { path, bytes } => {
                writer.u8(15).text(path).bytes(bytes);
            }
            Self::FileTimeOutput {
                path,
                modified_unix_nanos,
            } => {
                writer.u8(16).text(path).u64(*modified_unix_nanos as u64);
            }
            Self::Note(text) => {
                writer.u8(6).text(text);
            }
            Self::Unloaded { result, memory } => {
                writer.u8(7).i32(*result);
                memory.write(&mut writer);
            }
            Self::GateRequested { short_name, result } => {
                writer.u8(9).text(short_name).i32(*result);
            }
            Self::Crashed { code, place } => {
                writer.u8(10).u32(*code).text(place);
            }
        }
        writer.0
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut reader = Reader(bytes);
        let message = match reader.u8()? {
            1 => Self::Hello {
                protocol: reader.u32()?,
                pointer_bits: reader.u8()?,
            },
            2 => Self::Loaded(Module::read(&mut reader)?),
            8 => Self::PeerLoaded(Module::read(&mut reader)?),
            18 => Self::PeerOnly(Module::read(&mut reader)?),
            9 => Self::GateRequested {
                short_name: reader.text()?,
                result: reader.i32()?,
            },
            3 => Self::LoadFailed {
                status: reader.i32()?,
                detail: reader.text()?,
                dep: Dep::read(&mut reader)?,
            },
            4 => Self::Request(Request::read(&mut reader)?),
            5 => Self::Returned {
                result: reader.i32()?,
                actions: reader.u32()?,
                offset: reader.u64()?,
                mode: reader.u8()?,
                hooks: reader.u32()?,
                memory: MemoryStats::read(&mut reader)?,
            },
            11 => Self::Screen {
                cells: reader.cells()?,
            },
            12 => {
                let record = if reader.bool()? {
                    Some(KeyRecord::read(&mut reader)?)
                } else {
                    None
                };
                Self::Key {
                    record,
                    byte: reader.u8()?,
                }
            }
            17 => {
                let count = reader.u32()? as usize;
                if count > MAX_CONSOLE_KEYS || count.saturating_mul(21) > reader.0.len() {
                    return Err(Malformed("console input records"));
                }
                Self::ConsoleInput {
                    records: (0..count)
                        .map(|_| KeyRecord::read(&mut reader))
                        .collect::<Result<_, _>>()?,
                }
            }
            13 => Self::Hooked {
                hooks: reader.u32()?,
            },
            14 => Self::Clipboard {
                format: reader.u32()?,
                bytes: reader.bytes(MAX_CLIPBOARD_BYTES)?,
            },
            15 => Self::FileOutput {
                path: reader.text()?,
                bytes: reader.bytes(MAX_EXTERNAL_FILE_BYTES)?,
            },
            16 => Self::FileTimeOutput {
                path: reader.text()?,
                modified_unix_nanos: reader.u64()? as i64,
            },
            6 => Self::Note(reader.text()?),
            7 => Self::Unloaded {
                result: reader.i32()?,
                memory: MemoryStats::read(&mut reader)?,
            },
            10 => Self::Crashed {
                code: reader.u32()?,
                place: reader.text()?,
            },
            _ => return Err(Malformed("message")),
        };
        reader.end()?;
        Ok(message)
    }
}

impl ToHelper {
    #[must_use]
    pub fn encode(&self) -> Vec<u8> {
        let mut writer = Writer::default();
        match self {
            Self::Invoke(call) => {
                writer
                    .u8(1)
                    .u32(call.flags)
                    .u32(call.columns)
                    .u32(call.rows)
                    .u32(call.file_hash);
            }
            Self::Reply(reply) => {
                writer.u8(2);
                reply.write(&mut writer);
            }
            Self::Unload => {
                writer.u8(3);
            }
            Self::Screen {
                columns,
                rows,
                hidden,
                cells,
            } => {
                writer
                    .u8(4)
                    .u32(u32::from(*columns))
                    .u32(u32::from(*rows))
                    .bool(*hidden);
                cells_of(&mut writer, cells);
            }
            Self::Key(record) => {
                writer.u8(5);
                record.write(&mut writer);
            }
            Self::FileGrant {
                path,
                bytes,
                writable,
                exists,
            } => {
                writer
                    .u8(6)
                    .text(path)
                    .bytes(bytes)
                    .bool(*writable)
                    .bool(*exists);
            }
        }
        writer.0
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, Malformed> {
        let mut reader = Reader(bytes);
        let message = match reader.u8()? {
            1 => Self::Invoke(Invocation {
                flags: reader.u32()?,
                columns: reader.u32()?,
                rows: reader.u32()?,
                file_hash: reader.u32()?,
            }),
            2 => Self::Reply(Reply::read(&mut reader)?),
            3 => Self::Unload,
            4 => {
                let columns = u16::try_from(reader.u32()?).map_err(|_| Malformed("screen size"))?;
                let rows = u16::try_from(reader.u32()?).map_err(|_| Malformed("screen size"))?;
                let hidden = reader.bool()?;
                let cells = reader.cells()?;
                if cells.len() != usize::from(columns) * usize::from(rows) {
                    return Err(Malformed("screen size"));
                }
                Self::Screen {
                    columns,
                    rows,
                    hidden,
                    cells,
                }
            }
            5 => Self::Key(KeyRecord::read(&mut reader)?),
            6 => Self::FileGrant {
                path: reader.text()?,
                bytes: reader.bytes(MAX_EXTERNAL_FILE_BYTES)?,
                writable: reader.bool()?,
                exists: reader.bool()?,
            },
            _ => return Err(Malformed("message")),
        };
        reader.end()?;
        Ok(message)
    }
}

/// Writes one frame.
pub fn write_frame(output: &mut impl Write, payload: &[u8]) -> io::Result<()> {
    if payload.len() > MAX_FRAME {
        return Err(Malformed("frame too long").into());
    }
    output.write_all(&(payload.len() as u32).to_le_bytes())?;
    output.write_all(payload)?;
    output.flush()
}

/// Reads one frame, or `None` at the end of the stream before a frame starts.
pub fn read_frame(input: &mut impl Read) -> io::Result<Option<Vec<u8>>> {
    let mut length = [0; 4];
    let mut filled = 0;
    while filled < length.len() {
        match input.read(&mut length[filled..]) {
            Ok(0) if filled == 0 => return Ok(None),
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(read) => filled += read,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    let length = u32::from_le_bytes(length) as usize;
    if length > MAX_FRAME {
        return Err(Malformed("frame too long").into());
    }
    let mut payload = vec![0; length];
    input.read_exact(&mut payload)?;
    Ok(Some(payload))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys() -> Keys {
        let mut row = KeyRow::default();
        row.keys[1] = (true, "Active".into());
        [Some(row), None, None, None]
    }

    #[test]
    fn helper_messages_survive_a_round_trip() {
        let messages = [
            FromHelper::Hello {
                protocol: PROTOCOL,
                pointer_bits: 32,
            },
            FromHelper::Loaded(Module {
                flags: 0x8000_0002,
                sdk: (0, 35),
                version: (1, 0),
                short_name: "Xor block".into(),
                name: "Xor block".into(),
                about: ["".into(), "Xor block (c)".into(), "".into()],
                unload: false,
                hem2hem: false,
                load_address: Some(0x2600_0000),
                dep: Dep::DisabledForCompatibility,
            }),
            FromHelper::PeerLoaded(Module {
                flags: 0x3_FFDF,
                sdk: (0, 54),
                version: (1, 2),
                short_name: "SciView".into(),
                name: "Scintilla viewer".into(),
                about: ["".into(), "".into(), "".into()],
                unload: true,
                hem2hem: true,
                load_address: None,
                dep: Dep::Unknown,
            }),
            FromHelper::PeerOnly(Module {
                flags: 0,
                sdk: (0, 52),
                version: (1, 1),
                short_name: "Sample TWO".into(),
                name: "Sample TWO".into(),
                about: ["".into(), "".into(), "".into()],
                unload: false,
                hem2hem: true,
                load_address: Some(0x1000_0000),
                dep: Dep::NotApplicable,
            }),
            FromHelper::LoadFailed {
                status: -19,
                detail: "version".into(),
                dep: Dep::Enabled,
            },
            FromHelper::GateRequested {
                short_name: "SciView".into(),
                result: -11,
            },
            FromHelper::Request(Request::Read {
                offset: 1 << 40,
                length: 16,
            }),
            FromHelper::Request(Request::Write {
                offset: 3,
                bytes: vec![1, 2, 3],
            }),
            FromHelper::Request(Request::Menu {
                title: " Menu ".into(),
                lines: vec!["One".into(), "Two".into()],
                width: 30,
                start: 2,
                keys: Box::new(keys()),
            }),
            FromHelper::Request(Request::Window {
                title: "W".into(),
                lines: vec!["line".into()],
                width: 0,
                keys: Box::default(),
            }),
            FromHelper::Request(Request::GetStringDual {
                title: "Enter Xor mask".into(),
                initial: vec![0xAA],
                capacity: 20,
                hex: true,
            }),
            FromHelper::Request(Request::Find {
                flags: 4,
                offset: 0,
                data: b"MZ".to_vec(),
                mask: Some(vec![0xFF, 0xFF]),
            }),
            FromHelper::Request(Request::Names {
                function: 1,
                offset: 0x401000,
                local: true,
                comment: false,
                name: "start".into(),
                capacity: 0,
            }),
            FromHelper::Request(Request::ColorMarker {
                offset: 4,
                length: 2,
                color: 0x1E,
            }),
            FromHelper::Request(Request::Peer {
                short_name: "SciView".into(),
            }),
            FromHelper::Returned {
                result: 0,
                actions: 2,
                offset: 0,
                mode: 0,
                hooks: HOOK_WRITE_OUTPUT_W,
                memory: MemoryStats {
                    allocations: 3,
                    frees: 2,
                    reallocations: 1,
                    live_blocks: 1,
                    live_bytes: 4096,
                    peak_bytes: 1 << 40,
                },
            },
            FromHelper::Screen {
                cells: vec![0x0071_0041, 0x0017_0020],
            },
            FromHelper::Screen { cells: Vec::new() },
            FromHelper::Hooked {
                hooks: HOOK_READ_INPUT_A | HOOK_WRITE_OUTPUT_W,
            },
            FromHelper::Key {
                record: Some(KeyRecord {
                    pressed: true,
                    repeat: 1,
                    virtual_key: 0x46,
                    scan_code: 0x21,
                    unit: 0x0430,
                    control: 0x18,
                }),
                byte: 0xA0,
            },
            FromHelper::Key {
                record: None,
                byte: 0,
            },
            FromHelper::ConsoleInput {
                records: vec![KeyRecord {
                    pressed: true,
                    repeat: 1,
                    virtual_key: 0x08,
                    scan_code: 0x0E,
                    unit: 0x7F,
                    control: 0x08,
                }],
            },
            FromHelper::Clipboard {
                format: 7,
                bytes: b"unsigned char data[] = { 0x00 };\0".to_vec(),
            },
            FromHelper::FileOutput {
                path: "report.txt".into(),
                bytes: b"result\r\n".to_vec(),
            },
            FromHelper::FileTimeOutput {
                path: "C:\\hiewbie\\sample.exe".into(),
                modified_unix_nanos: 1_700_000_000_000_000_000,
            },
            FromHelper::Note("bad pointer".into()),
            FromHelper::Unloaded {
                result: 0,
                memory: MemoryStats::default(),
            },
            FromHelper::Crashed {
                code: 0xC000_0005,
                place: "module.hem+1234, writing 00000010".into(),
            },
        ];
        for message in messages {
            assert_eq!(FromHelper::decode(&message.encode()), Ok(message));
        }
    }

    #[test]
    fn editor_messages_survive_a_round_trip() {
        let messages = [
            ToHelper::Invoke(Invocation {
                flags: 2,
                columns: 80,
                rows: 25,
                file_hash: 7,
            }),
            ToHelper::Reply(Reply::Status(-17)),
            ToHelper::Reply(Reply::Data {
                path: "C:\\a.exe".into(),
                length: 10,
                cursor: 2,
                block: Some((1, 4)),
            }),
            ToHelper::Reply(Reply::Read {
                status: 2,
                bytes: vec![9, 8],
            }),
            ToHelper::Reply(Reply::Choice {
                status: 1,
                key: 0xFF3C,
            }),
            ToHelper::Reply(Reply::Text {
                status: 1,
                text: "name".into(),
            }),
            ToHelper::Reply(Reply::Dual {
                status: 2,
                bytes: vec![0xAA, 0x55],
                hex: true,
            }),
            ToHelper::Reply(Reply::Offset {
                status: 0,
                offset: u64::MAX,
            }),
            ToHelper::Reply(Reply::Name {
                status: 0,
                name: "start".into(),
                offset: 0x401000,
                local: false,
            }),
            ToHelper::Unload,
            ToHelper::Screen {
                columns: 2,
                rows: 1,
                hidden: true,
                cells: vec![0x0071_0041, 0x0017_0020],
            },
            ToHelper::Key(KeyRecord {
                pressed: false,
                repeat: 1,
                virtual_key: 0x10,
                scan_code: 0x2A,
                unit: 0,
                control: 0x08,
            }),
            ToHelper::FileGrant {
                path: "input.bin".into(),
                bytes: vec![1, 2, 3],
                writable: false,
                exists: true,
            },
        ];
        for message in messages {
            assert_eq!(ToHelper::decode(&message.encode()), Ok(message));
        }
    }

    #[test]
    fn malformed_messages_are_rejected_without_panics() {
        let encoded = FromHelper::Note("text".into()).encode();
        for length in 0..encoded.len() {
            assert!(FromHelper::decode(&encoded[..length]).is_err());
        }
        let mut trailing = encoded.clone();
        trailing.push(0);
        assert_eq!(
            FromHelper::decode(&trailing),
            Err(Malformed("trailing bytes"))
        );
        let mut too_many_keys = vec![17];
        too_many_keys.extend(((MAX_CONSOLE_KEYS + 1) as u32).to_le_bytes());
        assert_eq!(
            FromHelper::decode(&too_many_keys),
            Err(Malformed("console input records"))
        );
        // A write longer than a chunk is refused before it is allocated.
        let mut long = vec![4, 7];
        long.extend(0u64.to_le_bytes());
        long.extend((CHUNK as u32 + 1).to_le_bytes());
        assert_eq!(FromHelper::decode(&long), Err(Malformed("too long")));
        assert_eq!(ToHelper::decode(&[9]), Err(Malformed("message")));
        // A screen whose cells do not fill its size, or that claims more
        // cells than it carries, is refused before it is allocated.
        let mut short = vec![4];
        short.extend(2u32.to_le_bytes());
        short.extend(2u32.to_le_bytes());
        short.push(0);
        short.extend(1u32.to_le_bytes());
        short.extend(0x0017_0020u32.to_le_bytes());
        assert_eq!(ToHelper::decode(&short), Err(Malformed("screen size")));
        let mut claimed = vec![11];
        claimed.extend((MAX_CELLS as u32).to_le_bytes());
        assert_eq!(FromHelper::decode(&claimed), Err(Malformed("screen cells")));
        assert_eq!(
            hook_names(HOOK_WRITE_OUTPUT_W | 1),
            ["ReadConsoleInputA", "WriteConsoleOutputW"]
        );
    }

    #[test]
    fn an_undefined_dep_state_is_malformed() {
        let mut bytes = FromHelper::LoadFailed {
            status: -1,
            detail: String::new(),
            dep: Dep::NotApplicable,
        }
        .encode();
        assert_eq!(bytes.last(), Some(&4));
        *bytes.last_mut().unwrap() = 5;
        assert!(FromHelper::decode(&bytes).is_err());
    }

    #[test]
    fn frames_carry_their_length() {
        let mut stream = Vec::new();
        write_frame(&mut stream, b"one").unwrap();
        write_frame(&mut stream, b"").unwrap();
        let mut input = stream.as_slice();
        assert_eq!(read_frame(&mut input).unwrap(), Some(b"one".to_vec()));
        assert_eq!(read_frame(&mut input).unwrap(), Some(Vec::new()));
        assert_eq!(read_frame(&mut input).unwrap(), None);
        let mut cut = &stream[..5];
        assert!(read_frame(&mut cut).is_err());
        let huge = (MAX_FRAME as u32 + 1).to_le_bytes();
        assert!(read_frame(&mut huge.as_slice()).is_err());
    }
}
