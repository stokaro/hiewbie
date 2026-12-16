//! Layouts of the HEM interface in a 32-bit Windows process.
//!
//! Structures are packed to one byte and little-endian; `int` and pointers
//! take four bytes. A module states the size of each gateway packet in its
//! first field. Modules built against an older SDK pass the shorter packets of
//! that version, so every packet has a smallest and a current size.
//!
//! The definitions here are written from the layout that SDK 0.54 documents.
//! Modules are told SDK 0.52, the version HIEW 8.63 reports; the larger
//! packets of 0.54 still work.
//! Nothing here dereferences a pointer: the helper copies bytes out of the
//! module, these functions read and fill them, and the helper copies the
//! results back.

/// The SDK version offered to modules: the one HIEW 8.63 reports. SDK 0.53
/// and 0.54 came with later releases (0.54 with HIEW 8.86), and a module may
/// choose what to use by this number.
pub const SDK_VERSION: (u8, u8) = (0, 52);

/// The HIEW version reported to modules. Modules check it against the release
/// they were written for, so it names the release hiewbie follows.
pub const HIEW_VERSION: (u8, u8) = (8, 63);

pub const FILENAME_SIZE: usize = 260;
pub const SHORT_NAME_SIZE: usize = 16;
pub const NAME_SIZE: usize = 60;
pub const ABOUT_SIZE: usize = 48;

/// What a gateway call returns. Results below zero are errors.
pub mod status {
    pub const OK: i32 = 0;
    pub const ERROR: i32 = -1;
    pub const LOAD_DLL: i32 = -2;
    pub const NO_LOAD_ADDRESS: i32 = -3;
    pub const SDK_INCOMPATIBLE: i32 = -4;
    pub const UNLOADED: i32 = -5;
    pub const NO_ENTRY_POINT: i32 = -6;
    pub const NO_GATE_ADDRESS: i32 = -7;
    pub const HANDLE_INVALID: i32 = -8;
    pub const SERVICE_INVALID: i32 = -9;
    pub const PARAMETER_INVALID: i32 = -10;
    pub const MODULE_NOT_FOUND: i32 = -11;
    pub const HEM2HEM_NULL: i32 = -12;
    pub const MODULE_INFO_NULL: i32 = -13;
    pub const MODULE_INFO_SIZE: i32 = -14;
    pub const PACKET_SIZE: i32 = -15;
    pub const POINTER_NULL: i32 = -16;
    pub const READ_ONLY: i32 = -17;
    pub const FUNCTION_KEYS_INVALID: i32 = -18;
    pub const HIEW_VERSION_INVALID: i32 = -19;
    pub const ARGUMENT_INVALID: i32 = -20;
    pub const INTERNAL: i32 = -21;

    /// Input dialogs return this for Esc and `INPUT_ENTER` for Enter.
    pub const INPUT_ESC: i32 = 0;
    pub const INPUT_ENTER: i32 = 1;
    /// The key-break service returns this once Esc was pressed.
    pub const KEY_BREAK: i32 = 2;

    /// A short description of an error result, for the user.
    #[must_use]
    pub const fn describe(code: i32) -> Option<&'static str> {
        Some(match code {
            ERROR => "the module reported an error",
            LOAD_DLL => "the module could not be loaded",
            NO_LOAD_ADDRESS => "the module has no Hem_Load export",
            SDK_INCOMPATIBLE => "the module needs an incompatible SDK",
            UNLOADED => "the module is unloaded",
            NO_ENTRY_POINT => "the module has no entry point",
            NO_GATE_ADDRESS => "the module has no gateway address",
            HANDLE_INVALID => "the module passed another module's handle",
            SERVICE_INVALID => "the module asked for an unknown service",
            PARAMETER_INVALID => "the module passed an invalid parameter",
            MODULE_NOT_FOUND => "the module asked for a module that is not loaded",
            HEM2HEM_NULL => "the other module offers no gate",
            MODULE_INFO_NULL => "the module did not register",
            MODULE_INFO_SIZE => "the module registered a structure of the wrong size",
            PACKET_SIZE => "the module passed a packet of the wrong size",
            POINTER_NULL => "the module passed a null pointer",
            READ_ONLY => "the file is read-only",
            FUNCTION_KEYS_INVALID => "the module passed invalid function key labels",
            HIEW_VERSION_INVALID => "the module needs another HIEW version",
            ARGUMENT_INVALID => "the module passed an invalid argument",
            INTERNAL => "internal error",
            _ => return None,
        })
    }
}

/// Bits of the flags a module registers and the host passes on each call.
pub mod flag {
    pub const MARKED_BLOCK: u32 = 0x8000_0000;
    pub const FILE_MASK: u32 = 0x0003_FFD8;
    pub const TE64: u32 = 0x0002_0000;
    pub const TE: u32 = 0x0001_0000;
    pub const MACHO64: u32 = 0x8000;
    pub const MACHO: u32 = 0x4000;
    pub const ELF64: u32 = 0x2000;
    pub const PE64: u32 = 0x1000;
    pub const ELF: u32 = 0x0800;
    pub const NLM: u32 = 0x0400;
    pub const PE: u32 = 0x0200;
    pub const LX: u32 = 0x0100;
    pub const LE: u32 = 0x0080;
    pub const NE: u32 = 0x0040;
    pub const FILE: u32 = 0x0010;
    pub const DISK: u32 = 0x0008;
    pub const MODE_MASK: u32 = 0x0007;
    pub const CODE: u32 = 0x0004;
    pub const HEX: u32 = 0x0002;
    pub const TEXT: u32 = 0x0001;
}

/// Whether a module's file mask includes the editor's current file kind.
///
/// HIEW 8.81 also treats the complete SDK 0.50 file mask as covering later
/// executable kinds. Match that complete mask exactly; a partial mask must
/// retain its literal meaning.
#[must_use]
pub const fn supports_file_kind(wanted: u32, current: u32) -> bool {
    const ALL_SDK_050_FILES: u32 = flag::FILE_MASK & !(flag::TE | flag::TE64);
    let kind = current & flag::FILE_MASK;
    wanted & kind != 0
        || ((kind == flag::TE || kind == flag::TE64)
            && wanted & ALL_SDK_050_FILES == ALL_SDK_050_FILES)
}

/// Whether a module that registered `wanted` runs in the state `current`
/// describes: the view mode, the kind of file and, when it asks for one, a
/// marked block.
#[must_use]
pub const fn active(wanted: u32, current: u32) -> bool {
    let mode = wanted & flag::MODE_MASK & current != 0;
    let file = supports_file_kind(wanted, current);
    let block = wanted & flag::MARKED_BLOCK == 0 || current & flag::MARKED_BLOCK != 0;
    mode && file && block
}

/// What the host does after the entry point returns a result that is not
/// negative.
pub mod action {
    pub const SET_OFFSET: u32 = 1;
    pub const RELOAD: u32 = 2;
    pub const SET_MODE: u32 = 4;

    pub const MODE_TEXT: u8 = 1;
    pub const MODE_HEX: u8 = 2;
    pub const MODE_CODE: u8 = 3;
}

/// Options of the find service.
pub mod find {
    pub const NEXT: i32 = 1;
    pub const BACKWARD: i32 = 2;
    pub const CASE_SENSITIVE: i32 = 4;
    pub const IN_BLOCK: i32 = 8;
    pub const USE_MASK: i32 = 0x10;
    /// The longest pattern the service accepts.
    pub const MAX_PATTERN: usize = 512;
}

/// Subfunctions of the names service.
pub mod names {
    pub const ADD_GLOBAL: i32 = 1;
    pub const ADD_LOCAL: i32 = 2;
    pub const DELETE_LOCAL: i32 = 3;
    pub const DELETE_GLOBAL: i32 = 4;
    pub const DELETE_NAME: i32 = 5;
    pub const CLEAR: i32 = 32;
    pub const COUNT_LOCAL: i32 = 33;
    pub const COUNT_GLOBAL: i32 = 34;
    pub const COUNT_NAME: i32 = 35;
    pub const GET_LOCAL: i32 = 36;
    pub const GET_GLOBAL: i32 = 37;
    pub const FIND_NAME: i32 = 38;
}

/// The offset the address services return when there is none.
pub const OFFSET_NOT_FOUND: u64 = u64::MAX;

/// The longest input line of the ASCII and hexadecimal input service.
pub const DUAL_INPUT_MAX: usize = 20;

/// The code a module receives for a function key with modifiers.
#[must_use]
pub const fn function_key(modifiers: Modifiers, number: u8) -> Option<u32> {
    let (first, eleven) = match modifiers {
        Modifiers::None => (0xFF3B, 0xFF85),
        Modifiers::Shift => (0xFF54, 0xFF87),
        Modifiers::Control => (0xFF5E, 0xFF89),
        Modifiers::Alt => (0xFF68, 0xFF8B),
    };
    match number {
        1..=10 => Some(first + number as u32 - 1),
        11 | 12 => Some(eleven + number as u32 - 11),
        _ => None,
    }
}

/// The modifier rows of function keys a module labels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Modifiers {
    None,
    Alt,
    Control,
    Shift,
}

/// One row of function key labels, as a module describes it.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct KeyRow {
    /// For F1 to F12: whether the key can be pressed, and its label.
    pub keys: [(bool, String); 12],
}

/// The length of a function key row without its terminating zero.
const KEY_ROW_LENGTH: usize = 12 + 1 + 12 * 6;

/// Reads a row of function keys. An empty string has none.
pub fn key_row(text: &[u8]) -> Result<Option<KeyRow>, i32> {
    if text.is_empty() {
        return Ok(None);
    }
    if text.len() != KEY_ROW_LENGTH || text[12] != b'|' {
        return Err(status::FUNCTION_KEYS_INVALID);
    }
    let mut row = KeyRow::default();
    for (index, key) in row.keys.iter_mut().enumerate() {
        key.0 = match text[index] {
            b'0' => false,
            b'1' => true,
            _ => return Err(status::FUNCTION_KEYS_INVALID),
        };
        let label = &text[13 + index * 6..13 + index * 6 + 6];
        key.1 = String::from_utf8_lossy(label).trim_end().to_owned();
    }
    Ok(Some(row))
}

/// The bytes of a zero-terminated string, without the zero.
#[must_use]
pub fn c_string(bytes: &[u8]) -> &[u8] {
    let end = bytes
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(bytes.len());
    &bytes[..end]
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap_or([0; 4]))
}

fn i32_at(bytes: &[u8], offset: usize) -> i32 {
    u32_at(bytes, offset) as i32
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap_or([0; 8]))
}

fn put_u32(bytes: &mut [u8], offset: usize, value: u32) {
    bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(bytes: &mut [u8], offset: usize, value: u64) {
    bytes[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

/// `HIEWINFO_TAG`, which the host passes to `Hem_Load`.
pub mod host_info {
    pub const SIZE: usize = 296;
    pub const GATE: usize = 8;
    pub const HANDLE: usize = 12;
    pub const FILE: usize = 16;
    /// Where the module stores the address of its registration.
    pub const REGISTRATION: usize = 276;
}

/// The bytes the host passes to `Hem_Load`: the gateway address, the handle
/// of the module and its path.
#[must_use]
pub fn host_info(gate: u32, handle: i32, file: &[u8]) -> [u8; host_info::SIZE] {
    let mut bytes = [0; host_info::SIZE];
    put_u32(&mut bytes, 0, host_info::SIZE as u32);
    bytes[4] = SDK_VERSION.0;
    bytes[5] = SDK_VERSION.1;
    bytes[6] = HIEW_VERSION.0;
    bytes[7] = HIEW_VERSION.1;
    put_u32(&mut bytes, host_info::GATE, gate);
    put_u32(&mut bytes, host_info::HANDLE, handle as u32);
    let file = &file[..file.len().min(FILENAME_SIZE - 1)];
    bytes[host_info::FILE..host_info::FILE + file.len()].copy_from_slice(file);
    bytes
}

/// The address of the registration a module stored in the host information.
#[must_use]
pub fn registration_address(host_info: &[u8; host_info::SIZE]) -> u32 {
    u32_at(host_info, host_info::REGISTRATION)
}

/// `HEMINFO_TAG`: what a module registers.
pub const REGISTRATION_SIZE: usize = 268;

/// A module's registration, with the addresses of its callbacks.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Registration {
    pub sdk: (u8, u8),
    pub version: (u8, u8),
    pub flags: u32,
    pub entry: u32,
    pub unload: u32,
    pub hem2hem: u32,
    pub short_name: Vec<u8>,
    pub name: Vec<u8>,
    pub about: [Vec<u8>; 3],
}

impl Registration {
    /// Reads the registration of a module to run, which needs an entry point.
    pub fn parse(bytes: &[u8; REGISTRATION_SIZE]) -> Result<Self, i32> {
        let registration = Self::parse_peer(bytes)?;
        if registration.entry == 0 {
            return Err(status::NO_ENTRY_POINT);
        }
        Ok(registration)
    }

    /// Reads the registration of a module that may only serve Hem2Hem calls:
    /// it needs an entry point or a Hem2Hem gate.
    pub fn parse_peer(bytes: &[u8; REGISTRATION_SIZE]) -> Result<Self, i32> {
        if u32_at(bytes, 0) as usize != REGISTRATION_SIZE {
            return Err(status::MODULE_INFO_SIZE);
        }
        if u16_at(bytes, 4) != 4 {
            return Err(status::SDK_INCOMPATIBLE);
        }
        let sdk = (bytes[8], bytes[9]);
        if sdk.0 != SDK_VERSION.0 {
            return Err(status::SDK_INCOMPATIBLE);
        }
        let entry = u32_at(bytes, 20);
        if entry == 0 && u32_at(bytes, 28) == 0 {
            return Err(status::NO_ENTRY_POINT);
        }
        let text = |offset: usize, size: usize| c_string(&bytes[offset..offset + size]).to_vec();
        Ok(Self {
            sdk,
            version: (bytes[10], bytes[11]),
            flags: u32_at(bytes, 12),
            entry,
            unload: u32_at(bytes, 24),
            hem2hem: u32_at(bytes, 28),
            short_name: text(48, SHORT_NAME_SIZE),
            name: text(64, NAME_SIZE),
            about: [
                text(124, ABOUT_SIZE),
                text(124 + ABOUT_SIZE, ABOUT_SIZE),
                text(124 + 2 * ABOUT_SIZE, ABOUT_SIZE),
            ],
        })
    }
}

/// `HEMCALL_TAG`, which the host passes to the entry point.
pub const CALL_SIZE: usize = 140;

/// What the host tells the entry point about the current state.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Invocation {
    /// The flags of the current state, as [`active`] compares them.
    pub flags: u32,
    pub columns: u32,
    pub rows: u32,
    /// Changes when another file is open.
    pub file_hash: u32,
}

impl Invocation {
    #[must_use]
    pub fn bytes(&self) -> [u8; CALL_SIZE] {
        let mut bytes = [0; CALL_SIZE];
        put_u32(&mut bytes, 0, CALL_SIZE as u32);
        put_u32(&mut bytes, 4, self.flags);
        put_u32(&mut bytes, 24, self.columns);
        put_u32(&mut bytes, 28, self.rows);
        put_u32(&mut bytes, 32, self.file_hash);
        bytes
    }
}

/// What the entry point asks the host to do after it returns.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Return {
    pub actions: u32,
    pub offset: u64,
    pub mode: u8,
}

impl Return {
    #[must_use]
    pub fn parse(bytes: &[u8; CALL_SIZE]) -> Self {
        Self {
            actions: u32_at(bytes, 8),
            offset: u64_at(bytes, 12),
            mode: bytes[20],
        }
    }
}

/// A gateway service, numbered as modules ask for it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Service {
    Null,
    GetData,
    Hem2HemGate,
    GetMemory,
    FreeMemory,
    OpenForWrite,
    Read,
    Write,
    Message,
    Window,
    Menu,
    GetString,
    WaitOpen,
    WaitClose,
    KeyBreak,
    SetError,
    GetStringDual,
    GetFilename,
    ReallocMemory,
    MarkBlock,
    Names,
    GlobalToLocal,
    LocalToGlobal,
    Find,
    ColorMarker,
}

impl Service {
    const ALL: [Self; 25] = [
        Self::Null,
        Self::GetData,
        Self::Hem2HemGate,
        Self::GetMemory,
        Self::FreeMemory,
        Self::OpenForWrite,
        Self::Read,
        Self::Write,
        Self::Message,
        Self::Window,
        Self::Menu,
        Self::GetString,
        Self::WaitOpen,
        Self::WaitClose,
        Self::KeyBreak,
        Self::SetError,
        Self::GetStringDual,
        Self::GetFilename,
        Self::ReallocMemory,
        Self::MarkBlock,
        Self::Names,
        Self::GlobalToLocal,
        Self::LocalToGlobal,
        Self::Find,
        Self::ColorMarker,
    ];

    #[must_use]
    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.get(id as usize).copied()
    }

    /// The smallest packet any SDK version defined, and the current one.
    #[must_use]
    pub const fn sizes(self) -> (usize, usize) {
        match self {
            Self::Null | Self::OpenForWrite | Self::WaitClose | Self::KeyBreak => (HEADER, HEADER),
            // The wide file name came with SDK 0.54.
            Self::GetData => (312, 832),
            Self::Hem2HemGate => (32, 32),
            Self::GetMemory | Self::Message | Self::GetFilename => (20, 20),
            Self::FreeMemory | Self::WaitOpen | Self::SetError => (16, 16),
            Self::Read | Self::Write | Self::MarkBlock => (28, 28),
            Self::GlobalToLocal | Self::LocalToGlobal => (28, 28),
            // Function keys came with SDK 0.21 and the menu callback with 0.40.
            Self::Window => (32, 52),
            Self::Menu => (32, 60),
            Self::GetString | Self::ReallocMemory => (24, 24),
            Self::GetStringDual => (32, 32),
            Self::Names => (52, 52),
            Self::Find => (44, 44),
            Self::ColorMarker => (25, 25),
        }
    }

    /// The name of the SDK function that asks for the service.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Null => "Null",
            Self::GetData => "GetData",
            Self::Hem2HemGate => "GetHem2HemGate",
            Self::GetMemory => "GetMemory",
            Self::FreeMemory => "FreeMemory",
            Self::OpenForWrite => "FileOpenForWrite",
            Self::Read => "FileRead",
            Self::Write => "FileWrite",
            Self::Message => "Message",
            Self::Window => "Window",
            Self::Menu => "Menu",
            Self::GetString => "GetString",
            Self::WaitOpen => "MessageWaitOpen",
            Self::WaitClose => "MessageWaitClose",
            Self::KeyBreak => "IsKeyBreak",
            Self::SetError => "SetErrorMsg",
            Self::GetStringDual => "GetStringDual",
            Self::GetFilename => "GetFilename",
            Self::ReallocMemory => "ReallocMemory",
            Self::MarkBlock => "MarkBlock",
            Self::Names => "Names",
            Self::GlobalToLocal => "Global2Local",
            Self::LocalToGlobal => "Local2Global",
            Self::Find => "Find",
            Self::ColorMarker => "ColorMarker",
        }
    }
}

/// The size, service and handle that start every packet.
pub const HEADER: usize = 12;

/// The header of a packet.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Header {
    pub size: u32,
    pub service: u32,
    pub handle: i32,
}

impl Header {
    #[must_use]
    pub fn parse(bytes: &[u8; HEADER]) -> Self {
        Self {
            size: u32_at(bytes, 0),
            service: u32_at(bytes, 4),
            handle: i32_at(bytes, 8),
        }
    }

    /// The service, and how many bytes of the packet to copy, or the result
    /// to return at once.
    pub fn check(&self, handle: i32) -> Result<(Service, usize), i32> {
        self.check_with(|value| value == handle)
    }

    /// As [`Header::check`], for a host whose modules have several handles.
    pub fn check_with(&self, mut known: impl FnMut(i32) -> bool) -> Result<(Service, usize), i32> {
        let service = Service::from_id(self.service).ok_or(status::SERVICE_INVALID)?;
        let (smallest, current) = service.sizes();
        let size = self.size as usize;
        if size < smallest {
            return Err(status::PACKET_SIZE);
        }
        if !known(self.handle) {
            return Err(status::HANDLE_INVALID);
        }
        Ok((service, size.min(current)))
    }
}

/// Pointers to the four function key rows of a window or a menu.
pub type KeyPointers = [u32; 4];

/// A gateway packet with its pointers still pointing into the module.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Packet {
    Null,
    GetData {
        wide: bool,
    },
    Hem2HemGate {
        short_name: Vec<u8>,
    },
    GetMemory {
        bytes: u32,
    },
    FreeMemory {
        pointer: u32,
    },
    ReallocMemory {
        pointer: u32,
        bytes: u32,
    },
    OpenForWrite,
    Read {
        offset: u64,
        buffer: u32,
        bytes: u32,
    },
    Write {
        offset: u64,
        buffer: u32,
        bytes: u32,
    },
    Message {
        title: u32,
        text: u32,
    },
    Window {
        title: u32,
        lines: u32,
        count: i32,
        width: i32,
        keys: Option<KeyPointers>,
    },
    Menu {
        title: u32,
        lines: u32,
        count: i32,
        width: i32,
        start: i32,
        keys: Option<KeyPointers>,
        callback: u32,
        data: u32,
    },
    GetString {
        title: u32,
        buffer: u32,
        capacity: i32,
    },
    WaitOpen {
        text: u32,
    },
    WaitClose,
    KeyBreak,
    SetError {
        text: u32,
    },
    GetStringDual {
        title: u32,
        buffer: u32,
        capacity: i32,
        length: i32,
        hex: bool,
    },
    GetFilename {
        title: u32,
        buffer: u32,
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
        name: u32,
        capacity: i32,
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
        data: u32,
        length: i32,
        mask: u32,
    },
    ColorMarker {
        offset: u64,
        length: u32,
        color: u8,
    },
}

fn key_pointers(bytes: &[u8], offset: usize) -> KeyPointers {
    [
        u32_at(bytes, offset),
        u32_at(bytes, offset + 4),
        u32_at(bytes, offset + 8),
        u32_at(bytes, offset + 12),
    ]
}

impl Packet {
    /// Reads the copied bytes of a packet that [`Header::check`] accepted.
    #[must_use]
    pub fn parse(service: Service, bytes: &[u8]) -> Self {
        let has = |size: usize| bytes.len() >= size;
        match service {
            Service::Null => Self::Null,
            Service::GetData => Self::GetData {
                wide: has(Service::GetData.sizes().1),
            },
            Service::Hem2HemGate => Self::Hem2HemGate {
                short_name: c_string(&bytes[12..12 + SHORT_NAME_SIZE]).to_vec(),
            },
            Service::GetMemory => Self::GetMemory {
                bytes: u32_at(bytes, 12),
            },
            Service::FreeMemory => Self::FreeMemory {
                pointer: u32_at(bytes, 12),
            },
            Service::ReallocMemory => Self::ReallocMemory {
                pointer: u32_at(bytes, 12),
                bytes: u32_at(bytes, 16),
            },
            Service::OpenForWrite => Self::OpenForWrite,
            Service::Read => Self::Read {
                offset: u64_at(bytes, 12),
                buffer: u32_at(bytes, 20),
                bytes: u32_at(bytes, 24),
            },
            Service::Write => Self::Write {
                offset: u64_at(bytes, 12),
                buffer: u32_at(bytes, 20),
                bytes: u32_at(bytes, 24),
            },
            Service::Message => Self::Message {
                title: u32_at(bytes, 12),
                text: u32_at(bytes, 16),
            },
            Service::Window => Self::Window {
                title: u32_at(bytes, 12),
                lines: u32_at(bytes, 16),
                count: i32_at(bytes, 20),
                width: i32_at(bytes, 24),
                keys: has(52).then(|| key_pointers(bytes, 32)),
            },
            Service::Menu => Self::Menu {
                title: u32_at(bytes, 12),
                lines: u32_at(bytes, 16),
                count: i32_at(bytes, 20),
                width: i32_at(bytes, 24),
                start: i32_at(bytes, 28),
                keys: has(52).then(|| key_pointers(bytes, 32)),
                callback: if has(60) { u32_at(bytes, 52) } else { 0 },
                data: if has(60) { u32_at(bytes, 56) } else { 0 },
            },
            Service::GetString => Self::GetString {
                title: u32_at(bytes, 12),
                buffer: u32_at(bytes, 16),
                capacity: i32_at(bytes, 20),
            },
            Service::WaitOpen => Self::WaitOpen {
                text: u32_at(bytes, 12),
            },
            Service::WaitClose => Self::WaitClose,
            Service::KeyBreak => Self::KeyBreak,
            Service::SetError => Self::SetError {
                text: u32_at(bytes, 12),
            },
            Service::GetStringDual => Self::GetStringDual {
                title: u32_at(bytes, 12),
                buffer: u32_at(bytes, 16),
                capacity: i32_at(bytes, 20),
                length: i32_at(bytes, 24),
                hex: i32_at(bytes, 28) != 0,
            },
            Service::GetFilename => Self::GetFilename {
                title: u32_at(bytes, 12),
                buffer: u32_at(bytes, 16),
            },
            Service::MarkBlock => Self::MarkBlock {
                start: u64_at(bytes, 12),
                end: u64_at(bytes, 20),
            },
            Service::Names => {
                let bits = u32_at(bytes, 24);
                Self::Names {
                    function: i32_at(bytes, 12),
                    offset: u64_at(bytes, 16),
                    local: bits & 1 != 0,
                    comment: bits & 2 != 0,
                    name: u32_at(bytes, 28),
                    capacity: i32_at(bytes, 32),
                }
            }
            Service::GlobalToLocal => Self::GlobalToLocal {
                offset: u64_at(bytes, 12),
            },
            Service::LocalToGlobal => Self::LocalToGlobal {
                offset: u64_at(bytes, 12),
            },
            Service::Find => Self::Find {
                flags: i32_at(bytes, 12),
                offset: u64_at(bytes, 16),
                data: u32_at(bytes, 24),
                length: i32_at(bytes, 28),
                mask: u32_at(bytes, 32),
            },
            Service::ColorMarker => Self::ColorMarker {
                offset: u64_at(bytes, 12),
                length: u32_at(bytes, 20),
                color: bytes[24],
            },
        }
    }
}

/// What the get-data service fills in.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct DocumentState {
    /// The path in the ANSI code page, without a terminating zero.
    pub file: Vec<u8>,
    /// The path in UTF-16, without a terminating zero.
    pub wide_file: Vec<u16>,
    pub length: u64,
    pub cursor: u64,
    /// The first and last offset of the marked block.
    pub block: Option<(u64, u64)>,
}

/// Fills a get-data packet.
pub fn write_document_state(packet: &mut [u8], state: &DocumentState) {
    // Header::check has already limited this slice to the published layout.
    // SDK 0.54 returns that actual size, even if the caller supplied a larger buffer.
    put_u32(
        packet,
        0,
        packet.len().min(Service::GetData.sizes().1) as u32,
    );
    let file = &state.file[..state.file.len().min(FILENAME_SIZE - 1)];
    packet[12..12 + FILENAME_SIZE].fill(0);
    packet[12..12 + file.len()].copy_from_slice(file);
    let base = 12 + FILENAME_SIZE;
    put_u64(packet, base, state.length);
    put_u64(packet, base + 8, state.cursor);
    let (first, last, size) = match state.block {
        Some((first, last)) => (first, last, last.saturating_sub(first).saturating_add(1)),
        None => (OFFSET_NOT_FOUND, OFFSET_NOT_FOUND, 0),
    };
    put_u64(packet, base + 16, first);
    put_u64(packet, base + 24, last);
    put_u64(packet, base + 32, size);
    let wide_base = base + 40;
    if packet.len() >= wide_base + 2 * FILENAME_SIZE {
        packet[wide_base..wide_base + 2 * FILENAME_SIZE].fill(0);
        let mut wide_end = state.wide_file.len().min(FILENAME_SIZE - 1);
        if wide_end > 0 && (0xd800..=0xdbff).contains(&state.wide_file[wide_end - 1]) {
            // Leave room for a terminator without splitting a surrogate pair.
            wide_end -= 1;
        }
        let wide = &state.wide_file[..wide_end];
        for (index, unit) in wide.iter().enumerate() {
            let at = wide_base + 2 * index;
            packet[at..at + 2].copy_from_slice(&unit.to_le_bytes());
        }
    }
}

/// Stores the address the memory services return.
pub fn write_memory_address(packet: &mut [u8], service: Service, address: u32) {
    let offset = match service {
        Service::GetMemory => 16,
        Service::ReallocMemory => 20,
        _ => return,
    };
    put_u32(packet, offset, address);
}

/// Stores the function key a window or a menu was left with.
pub fn write_function_key(packet: &mut [u8], key: u32) {
    if packet.len() >= 52 {
        put_u32(packet, 48, key);
    }
}

/// Stores whether the input ended on the hexadecimal line.
pub fn write_dual_line(packet: &mut [u8], hex: bool) {
    put_u32(packet, 28, u32::from(hex));
}

/// Stores the offset an address or find service found.
pub fn write_offset(packet: &mut [u8], service: Service, offset: u64) {
    let at = match service {
        Service::GlobalToLocal | Service::LocalToGlobal => 20,
        Service::Find => 36,
        Service::Names => 16,
        _ => return,
    };
    put_u64(packet, at, offset);
}

/// Stores whether a name the names service found is local.
pub fn write_name_scope(packet: &mut [u8], local: bool) {
    let bits = u32_at(packet, 24) & !1 | u32::from(local);
    put_u32(packet, 24, bits);
}

/// Clears the gate pointer of a module-to-module request.
pub fn write_hem2hem_gate(packet: &mut [u8], gate: u32) {
    put_u32(packet, 28, gate);
}

/// Whether a requested short name names a module. HIEW users type short
/// names in any case, so the comparison ignores ASCII case.
#[must_use]
pub fn same_short_name(requested: &[u8], registered: &[u8]) -> bool {
    !requested.is_empty() && requested.eq_ignore_ascii_case(registered)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(service: Service, size: usize) -> Vec<u8> {
        let mut bytes = vec![0; size];
        put_u32(&mut bytes, 0, size as u32);
        put_u32(&mut bytes, 4, service as u32);
        put_u32(&mut bytes, 8, 7);
        bytes
    }

    #[test]
    fn packet_sizes_follow_the_packed_layout() {
        // Header, 260-byte name, five 64-bit values, 260 UTF-16 units.
        assert_eq!(
            Service::GetData.sizes(),
            (12 + 260 + 40, 12 + 260 + 40 + 520)
        );
        // Title, lines, count, width, start, four keys, key, callback, data.
        assert_eq!(Service::Menu.sizes().1, 12 + 4 * 5 + 16 + 4 * 3);
        assert_eq!(Service::Window.sizes().1, 12 + 4 * 5 + 16 + 4);
        assert_eq!(Service::Find.sizes().1, 12 + 4 + 8 + 4 + 4 + 4 + 8);
        assert_eq!(Service::Names.sizes().1, 12 + 4 + 8 + 4 + 4 + 4 + 16);
        assert_eq!(Service::ColorMarker.sizes().1, 12 + 8 + 4 + 1);
        assert_eq!(Service::from_id(24), Some(Service::ColorMarker));
        assert_eq!(Service::from_id(25), None);
    }

    #[test]
    fn headers_reject_short_packets_and_foreign_handles() {
        let header = |size, service, handle| Header {
            size,
            service,
            handle,
        };
        assert_eq!(header(28, 6, 7).check(7), Ok((Service::Read, 28)));
        assert_eq!(header(27, 6, 7).check(7), Err(status::PACKET_SIZE));
        assert_eq!(header(28, 6, 8).check(7), Err(status::HANDLE_INVALID));
        assert_eq!(header(28, 99, 7).check(7), Err(status::SERVICE_INVALID));
        // A larger packet from a newer SDK is copied up to the known size.
        assert_eq!(header(900, 1, 7).check(7), Ok((Service::GetData, 832)));
        // An SDK 0.53 module passes no wide name.
        assert_eq!(header(312, 1, 7).check(7), Ok((Service::GetData, 312)));
    }

    #[test]
    fn packets_read_their_fields() {
        let mut bytes = packet(Service::Read, 28);
        put_u64(&mut bytes, 12, 0x1_0000_0010);
        put_u32(&mut bytes, 20, 0x4000);
        put_u32(&mut bytes, 24, 16);
        assert_eq!(
            Packet::parse(Service::Read, &bytes),
            Packet::Read {
                offset: 0x1_0000_0010,
                buffer: 0x4000,
                bytes: 16,
            }
        );
        let mut bytes = packet(Service::Menu, 52);
        put_u32(&mut bytes, 20, 3);
        put_u32(&mut bytes, 28, 2);
        put_u32(&mut bytes, 32, 0x100);
        let Packet::Menu {
            count,
            start,
            keys,
            callback,
            ..
        } = Packet::parse(Service::Menu, &bytes)
        else {
            panic!("menu");
        };
        assert_eq!(
            (count, start, keys, callback),
            (3, 2, Some([0x100, 0, 0, 0]), 0)
        );
        let mut bytes = packet(Service::Names, 52);
        put_u32(&mut bytes, 12, names::GET_LOCAL as u32);
        put_u32(&mut bytes, 24, 3);
        let Packet::Names { local, comment, .. } = Packet::parse(Service::Names, &bytes) else {
            panic!("names");
        };
        assert!(local && comment);
    }

    #[test]
    fn registrations_need_the_size_int_width_and_entry_point() {
        let mut bytes = [0; REGISTRATION_SIZE];
        put_u32(&mut bytes, 0, REGISTRATION_SIZE as u32);
        bytes[4] = 4;
        bytes[9] = 35;
        bytes[10] = 1;
        put_u32(&mut bytes, 12, flag::MARKED_BLOCK | flag::HEX);
        put_u32(&mut bytes, 20, 0x1000_1000);
        bytes[48..57].copy_from_slice(b"Xor block");
        bytes[64..73].copy_from_slice(b"Xor block");
        bytes[220..224].copy_from_slice(b"(c)X");
        let registration = Registration::parse(&bytes).unwrap();
        assert_eq!(registration.sdk, (0, 35));
        assert_eq!(registration.name, b"Xor block");
        assert_eq!(registration.about[2], b"(c)X");
        let mut wrong = bytes;
        wrong[4] = 2;
        assert_eq!(Registration::parse(&wrong), Err(status::SDK_INCOMPATIBLE));
        let mut wrong = bytes;
        put_u32(&mut wrong, 20, 0);
        assert_eq!(Registration::parse(&wrong), Err(status::NO_ENTRY_POINT));
        assert_eq!(
            Registration::parse_peer(&wrong),
            Err(status::NO_ENTRY_POINT)
        );
        // A module with only a Hem2Hem gate can serve others but not run.
        put_u32(&mut wrong, 28, 0x1000_2000);
        assert_eq!(Registration::parse(&wrong), Err(status::NO_ENTRY_POINT));
        assert_eq!(
            Registration::parse_peer(&wrong).unwrap().hem2hem,
            0x1000_2000
        );
        let mut wrong = bytes;
        put_u32(&mut wrong, 0, 264);
        assert_eq!(Registration::parse(&wrong), Err(status::MODULE_INFO_SIZE));
    }

    #[test]
    fn packets_from_any_known_handle_pass_and_short_names_ignore_case() {
        let mut bytes = [0; HEADER];
        put_u32(&mut bytes, 0, 32);
        put_u32(&mut bytes, 4, 2);
        put_u32(&mut bytes, 8, 3);
        let header = Header::parse(&bytes);
        assert_eq!(header.check(1), Err(status::HANDLE_INVALID));
        assert_eq!(
            header.check_with(|handle| (1..=3).contains(&handle)),
            Ok((Service::Hem2HemGate, 32))
        );
        assert!(same_short_name(b"SciView", b"SCIVIEW"));
        assert!(!same_short_name(b"SciView", b"SciView2"));
        assert!(!same_short_name(b"", b""));
    }

    #[test]
    fn host_information_carries_versions_gate_and_path() {
        let bytes = host_info(0x1234, 3, b"C:\\hem\\x.hem");
        assert_eq!(u32_at(&bytes, 0), 296);
        // HIEW 8.63 tells modules SDK 0.52.
        assert_eq!((bytes[4], bytes[5]), (0, 52));
        assert_eq!((bytes[6], bytes[7]), (8, 63));
        assert_eq!(u32_at(&bytes, 8), 0x1234);
        assert_eq!(i32_at(&bytes, 12), 3);
        assert_eq!(c_string(&bytes[16..276]), b"C:\\hem\\x.hem");
    }

    #[test]
    fn calls_carry_the_state_and_return_actions() {
        let call = Invocation {
            flags: flag::HEX | flag::PE,
            columns: 80,
            rows: 25,
            file_hash: 9,
        };
        let mut bytes = call.bytes();
        assert_eq!(u32_at(&bytes, 4), flag::HEX | flag::PE);
        put_u32(&mut bytes, 8, action::SET_OFFSET | action::SET_MODE);
        put_u64(&mut bytes, 12, 0x400);
        bytes[20] = action::MODE_HEX;
        assert_eq!(
            Return::parse(&bytes),
            Return {
                actions: action::SET_OFFSET | action::SET_MODE,
                offset: 0x400,
                mode: action::MODE_HEX,
            }
        );
    }

    #[test]
    fn document_state_fills_marks_and_both_names() {
        let mut bytes = packet(Service::GetData, 832);
        write_document_state(
            &mut bytes,
            &DocumentState {
                file: b"a.exe".to_vec(),
                wide_file: "a.exe".encode_utf16().collect(),
                length: 100,
                cursor: 5,
                block: Some((0x10, 0x1F)),
            },
        );
        assert_eq!(c_string(&bytes[12..272]), b"a.exe");
        assert_eq!(u64_at(&bytes, 272), 100);
        assert_eq!(u64_at(&bytes, 280), 5);
        assert_eq!((u64_at(&bytes, 288), u64_at(&bytes, 296)), (0x10, 0x1F));
        assert_eq!(u64_at(&bytes, 304), 16);
        assert_eq!(&bytes[312..316], &[b'a', 0, b'.', 0]);
        let mut short = packet(Service::GetData, 312);
        write_document_state(&mut short, &DocumentState::default());
        assert_eq!(u64_at(&short, 288), OFFSET_NOT_FOUND);
        assert_eq!(u64_at(&short, 304), 0);
    }

    #[test]
    fn document_state_truncates_wide_filename_at_character_boundaries() {
        for (bmp_count, expected) in [
            (257, format!("{}😀", "a".repeat(257))),
            (258, "a".repeat(258)),
        ] {
            let name = format!("{}😀", "a".repeat(bmp_count));
            let mut bytes = packet(Service::GetData, 832);
            write_document_state(
                &mut bytes,
                &DocumentState {
                    wide_file: name.encode_utf16().collect(),
                    ..DocumentState::default()
                },
            );
            let units: Vec<u16> = bytes[312..832]
                .as_chunks::<2>()
                .0
                .iter()
                .map(|pair| u16::from_le_bytes(*pair))
                .collect();
            let terminator = units.iter().position(|&unit| unit == 0).unwrap();
            assert_eq!(String::from_utf16(&units[..terminator]).unwrap(), expected);
            assert_eq!(units[terminator], 0);
        }
    }

    #[test]
    fn function_key_rows_follow_the_documented_format() {
        let mut text = b"010000000001|".to_vec();
        for label in [
            "", "Active", "", "Pasive", "", "", "", "", "", "", "", "Exit",
        ] {
            text.extend(format!("{label:<6}").bytes());
        }
        let row = key_row(&text).unwrap().unwrap();
        assert_eq!(row.keys[1], (true, "Active".into()));
        assert_eq!(row.keys[3], (false, "Pasive".into()));
        assert_eq!(row.keys[11], (true, "Exit".into()));
        assert_eq!(key_row(b""), Ok(None));
        assert_eq!(key_row(&text[1..]), Err(status::FUNCTION_KEYS_INVALID));
        text[0] = b'x';
        assert_eq!(key_row(&text), Err(status::FUNCTION_KEYS_INVALID));
        assert_eq!(function_key(Modifiers::None, 2), Some(0xFF3C));
        assert_eq!(function_key(Modifiers::Shift, 10), Some(0xFF5D));
        assert_eq!(function_key(Modifiers::Alt, 12), Some(0xFF8C));
        assert_eq!(function_key(Modifiers::Control, 11), Some(0xFF89));
        assert_eq!(function_key(Modifiers::None, 13), None);
    }

    #[test]
    fn activity_needs_mode_file_kind_and_a_block_when_asked() {
        let xor = flag::MARKED_BLOCK | flag::HEX | flag::CODE | flag::FILE_MASK;
        assert!(active(xor, flag::HEX | flag::PE | flag::MARKED_BLOCK));
        assert!(!active(xor, flag::HEX | flag::PE));
        assert!(!active(xor, flag::TEXT | flag::PE | flag::MARKED_BLOCK));
        assert!(active(flag::HEX | flag::FILE, flag::HEX | flag::FILE));
        assert!(!active(flag::HEX | flag::PE, flag::HEX | flag::FILE));
    }

    #[test]
    fn sdk_050_complete_file_mask_covers_newer_te_executables() {
        const ALL_050: u32 = 0x0000_ffd8;
        assert_eq!(ALL_050, flag::FILE_MASK & !(flag::TE | flag::TE64));
        for mask in [ALL_050, ALL_050 | flag::TE, ALL_050 | flag::TE | flag::TE64] {
            let wanted = flag::HEX | mask;
            for kind in [flag::TE, flag::TE64, flag::PE] {
                assert!(
                    active(wanted, flag::HEX | kind),
                    "mask {mask:08X}, kind {kind:08X}"
                );
            }
            assert!(!active(wanted, flag::TEXT | flag::TE64));
            assert!(!active(wanted | flag::MARKED_BLOCK, flag::HEX | flag::TE64));
            assert!(active(
                wanted | flag::MARKED_BLOCK,
                flag::HEX | flag::TE64 | flag::MARKED_BLOCK
            ));
        }
        let incomplete = ALL_050 & !flag::MACHO64;
        assert!(!active(flag::HEX | incomplete, flag::HEX | flag::TE));
        assert!(!active(flag::HEX | incomplete, flag::HEX | flag::TE64));
        assert!(!active(flag::HEX | flag::PE, flag::HEX | flag::TE64));
        assert!(!active(flag::HEX | flag::PE, flag::HEX | flag::FILE));
        assert!(!active(flag::HEX | flag::PE, flag::HEX | flag::DISK));
    }
}
