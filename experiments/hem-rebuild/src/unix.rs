use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::mem::{size_of, transmute};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::ptr::{self, NonNull};

use hiewbie_core::formats::FileRange;
use hiewbie_core::{Command, Document, Editor, FileOffset, MemorySource};
use hiewbie_hem::abi::status;
use hiewbie_hem::wire::{CHUNK, Reply, Request};
use hiewbie_hem_editor::{Gateway, Served, read_document};

pub const USAGE: &str = "Usage: hiewbie-hem-rebuild-probe --allow-native-execution LIBRARY\n\
                          The library executes in this process with the current user's OS rights.";

#[cfg_attr(target_os = "linux", link(name = "dl"))]
unsafe extern "C" {
    fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
    fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
    fn dlclose(handle: *mut c_void) -> c_int;
    fn dlerror() -> *const c_char;
}

type Load = unsafe extern "C" fn(*mut Host) -> c_int;
type Entry = unsafe extern "C" fn(*mut Invocation) -> c_int;
type Unload = unsafe extern "C" fn() -> c_int;
type Peer = unsafe extern "C" fn(*mut c_void) -> c_int;

struct Library(NonNull<c_void>);

impl Library {
    fn open(path: &Path) -> Result<Self, String> {
        let path = path.canonicalize().map_err(|error| error.to_string())?;
        let path = CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
        // The probe accepts an explicit native execution grant before this call.
        // Resolve imports before registration so a missing dependency is reported.
        let handle = unsafe { dlopen(path.as_ptr(), 2) };
        NonNull::new(handle).map(Self).ok_or_else(loader_error)
    }

    fn load_entry(&self) -> Result<Load, String> {
        // The independently defined source API exports Hem_Load with this
        // signature. The library stays loaded through the last invocation.
        let symbol = unsafe { dlsym(self.0.as_ptr(), c"Hem_Load".as_ptr()) };
        NonNull::new(symbol)
            .map(|symbol| unsafe { transmute::<*mut c_void, Load>(symbol.as_ptr()) })
            .ok_or_else(loader_error)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        // This is the live handle acquired by dlopen.
        unsafe { dlclose(self.0.as_ptr()) };
    }
}

fn loader_error() -> String {
    // POSIX returns either a NUL-terminated diagnostic or a null pointer.
    let detail = unsafe { dlerror() };
    if detail.is_null() {
        "the native loader returned no diagnostic".into()
    } else {
        unsafe { CStr::from_ptr(detail) }.to_string_lossy().into()
    }
}

#[repr(C)]
struct Invocation {
    return_action: u32,
}

#[repr(C)]
struct DocumentData {
    size: u64,
    block_offset: u64,
    block_size: u64,
}

#[repr(C)]
struct ModuleInfo {
    size: u32,
    int_size: u16,
    reserved: u16,
    sdk_version: [u8; 2],
    version: [u8; 2],
    flags: u32,
    reserved2: u32,
    entry: Option<Entry>,
    unload: Option<Unload>,
    peer: Option<Peer>,
    reserved3: [u32; 4],
    short_name: [u8; 16],
    name: [u8; 60],
    about: [[u8; 48]; 3],
}

#[repr(C)]
struct Host {
    size: u32,
    editor_version: [u8; 2],
    context: *mut Probe,
    services: &'static Services,
    module: *const ModuleInfo,
}

#[repr(C)]
struct Services {
    document: unsafe extern "C" fn(*mut Probe, *mut DocumentData) -> c_int,
    mask: unsafe extern "C" fn(*mut Probe, *mut u8, c_int, *mut c_int) -> c_int,
    open_for_write: unsafe extern "C" fn(*mut Probe) -> c_int,
    read: unsafe extern "C" fn(*mut Probe, u64, c_int, *mut u8) -> c_int,
    write: unsafe extern "C" fn(*mut Probe, u64, c_int, *const u8) -> c_int,
}

static SERVICES: Services = Services {
    document,
    mask,
    open_for_write,
    read,
    write,
};

struct Probe {
    editor: Editor<MemorySource>,
    gateway: Gateway,
    mask: Option<u8>,
    refused_write: bool,
}

impl Probe {
    fn new(original: &[u8], mask: Option<u8>, read_only: bool) -> Result<Self, String> {
        let mut editor = Editor::new(
            Document::new(MemorySource::new(original.to_vec())),
            read_only,
        );
        editor
            .dispatch(Command::SelectFileBlock(FileRange {
                offset: FileOffset::new(0x10),
                len: 0x10,
            }))
            .map_err(|error| error.to_string())?;
        let gateway = Gateway::new(&mut editor, "generated-xor-input.bin");
        Ok(Self {
            editor,
            gateway,
            mask,
            refused_write: false,
        })
    }

    fn reply(&mut self, request: Request) -> Reply {
        match self.gateway.serve(&mut self.editor, request) {
            Served::Reply(reply) => reply,
            Served::User(_) => Reply::Status(status::SERVICE_INVALID),
        }
    }

    fn bytes(&mut self) -> Result<Vec<u8>, String> {
        let size = self.editor.document().len() as usize;
        read_document(&mut self.editor, 0, size).map_err(|error| error.to_string())
    }
}

// The registered module calls these functions synchronously while the probe
// owns the pointed-to context. Buffers belong to the native module.
unsafe extern "C" fn document(probe: *mut Probe, out: *mut DocumentData) -> c_int {
    let (Some(probe), Some(out)) = (unsafe { probe.as_mut() }, unsafe { out.as_mut() }) else {
        return status::POINTER_NULL;
    };
    let Reply::Data { block, length, .. } = probe.reply(Request::GetData) else {
        return status::ERROR;
    };
    let (block_offset, block_size) =
        block.map_or((0, 0), |(first, last)| (first, last - first + 1));
    *out = DocumentData {
        size: length,
        block_offset,
        block_size,
    };
    status::OK
}

unsafe extern "C" fn mask(
    probe: *mut Probe,
    out: *mut u8,
    capacity: c_int,
    hex: *mut c_int,
) -> c_int {
    let Some(probe) = (unsafe { probe.as_mut() }) else {
        return status::POINTER_NULL;
    };
    let Some(value) = probe.mask else {
        return status::INPUT_ESC;
    };
    if capacity < 1 || out.is_null() || hex.is_null() {
        return status::PARAMETER_INVALID;
    }
    // A one-byte hex mask fits the module's validated capacity.
    unsafe {
        out.write(value);
        hex.write(1);
    }
    1
}

unsafe extern "C" fn open_for_write(probe: *mut Probe) -> c_int {
    let Some(probe) = (unsafe { probe.as_mut() }) else {
        return status::POINTER_NULL;
    };
    match probe.reply(Request::OpenForWrite) {
        Reply::Status(result) => result,
        _ => status::ERROR,
    }
}

unsafe extern "C" fn read(probe: *mut Probe, offset: u64, size: c_int, out: *mut u8) -> c_int {
    let Some(probe) = (unsafe { probe.as_mut() }) else {
        return status::POINTER_NULL;
    };
    if size < 0 || out.is_null() || offset.checked_add(size as u64).is_none() {
        return status::PARAMETER_INVALID;
    }
    // The native caller provides a writable buffer of size bytes.
    let out = unsafe { std::slice::from_raw_parts_mut(out, size as usize) };
    let mut copied = 0;
    for chunk in out.chunks_mut(CHUNK) {
        match probe.reply(Request::Read {
            offset: offset + copied as u64,
            length: chunk.len() as u32,
        }) {
            Reply::Read { bytes, .. } if bytes.len() <= chunk.len() => {
                chunk[..bytes.len()].copy_from_slice(&bytes);
                copied += bytes.len();
                if bytes.len() < chunk.len() {
                    break;
                }
            }
            Reply::Status(error) => return error,
            _ => return status::ERROR,
        }
    }
    copied as c_int
}

unsafe extern "C" fn write(probe: *mut Probe, offset: u64, size: c_int, input: *const u8) -> c_int {
    let Some(probe) = (unsafe { probe.as_mut() }) else {
        return status::POINTER_NULL;
    };
    if size < 0 || input.is_null() || offset.checked_add(size as u64).is_none() {
        probe.refused_write = true;
        return status::PARAMETER_INVALID;
    }
    // The native caller provides a readable buffer of size bytes.
    let input = unsafe { std::slice::from_raw_parts(input, size as usize) };
    for (index, chunk) in input.chunks(CHUNK).enumerate() {
        let result = match probe.reply(Request::Write {
            offset: offset + (index * CHUNK) as u64,
            bytes: chunk.to_vec(),
        }) {
            Reply::Status(result) => result,
            _ => status::ERROR,
        };
        if result != status::OK {
            probe.refused_write = true;
            return result;
        }
    }
    status::OK
}

pub fn qualify(path: &Path) -> Result<(), String> {
    let original: Vec<u8> = (0..=255).collect();
    let mut probe = Probe::new(&original, Some(0xff), false)?;
    let mut host = Host {
        size: size_of::<Host>() as u32,
        editor_version: [8, 63],
        context: ptr::addr_of_mut!(probe),
        services: &SERVICES,
        module: ptr::null(),
    };
    // Drop the library before the context its unload code may still use.
    let library = Library::open(path)?;
    let load = library.load_entry()?;
    // The host vtable and context stay at the same address through unloading.
    let loaded = unsafe { load(&mut host) };
    if loaded != status::OK || host.module.is_null() {
        return Err(format!(
            "native Hem_Load returned {loaded} without a usable registration"
        ));
    }
    // Read the size before interpreting the rest of the registration.
    let size = unsafe { host.module.cast::<u32>().read() };
    if size != size_of::<ModuleInfo>() as u32 {
        return Err(format!(
            "the native registration has an unsupported size {size}"
        ));
    }
    let module = unsafe { &*host.module };
    if module.int_size != size_of::<c_int>() as u16 || module.sdk_version != [0, 52] {
        return Err(
            "the native registration has incompatible integer widths or SDK version".into(),
        );
    }
    let entry = module.entry.ok_or("the module registered no entry point")?;
    let mut patched = original.clone();
    for byte in &mut patched[0x10..0x20] {
        *byte ^= 0xff;
    }
    let mut patched_pending = patched.clone();
    patched_pending[0x10] = 0xcc;
    for (name, mask, read_only, pending, bytes, expected_status) in [
        (
            "review and Undo/Redo",
            Some(0xff),
            false,
            None,
            &patched,
            status::OK,
        ),
        (
            "read and preserve a pending edit through Undo",
            Some(0xff),
            false,
            Some(0x33),
            &patched_pending,
            status::OK,
        ),
        ("canceled prompt", None, false, None, &original, status::OK),
        (
            "read-only document",
            Some(0xff),
            true,
            None,
            &original,
            status::READ_ONLY,
        ),
        ("no-op mask", Some(0), false, None, &original, status::OK),
    ] {
        probe = Probe::new(&original, mask, read_only)?;
        let mut before = original.clone();
        if let Some(value) = pending {
            probe
                .editor
                .document_mut()
                .overwrite(FileOffset::new(0x10), &[value])
                .map_err(|error| error.to_string())?;
            probe.gateway = Gateway::new(&mut probe.editor, "generated-xor-input.bin");
            before[0x10] = value;
        }
        let mut invocation = Invocation { return_action: 0 };
        // The invocation and host context remain valid for the synchronous call.
        let result = unsafe { entry(&mut invocation) };
        if result != expected_status || probe.bytes()? != before {
            return Err(format!(
                "{name}: result {result} or unpublished bytes did not match"
            ));
        }
        let proposal = if result == status::OK && !probe.refused_write {
            probe.gateway.proposal(&mut probe.editor)?
        } else {
            None
        };
        if let Some(proposal) = proposal {
            probe
                .editor
                .apply_extension_edit(&proposal)
                .map_err(|error| error.to_string())?;
            if &probe.bytes()? != bytes {
                return Err(format!("{name}: accepted bytes differ"));
            }
            probe
                .editor
                .dispatch(Command::Undo)
                .map_err(|error| error.to_string())?;
            if probe.bytes()? != before {
                return Err(format!("{name}: Undo bytes differ"));
            }
            probe
                .editor
                .dispatch(Command::Redo)
                .map_err(|error| error.to_string())?;
        }
        if &probe.bytes()? != bytes {
            return Err(format!("{name}: final bytes differ"));
        }
        println!("Passed: {name}");
    }
    if let Some(unload) = module.unload {
        // The registered unload callback runs before closing the library.
        let result = unsafe { unload() };
        if result != status::OK {
            return Err(format!("the native unload callback returned {result}"));
        }
    }
    Ok(())
}
