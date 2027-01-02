//! Native library loading and the version 1 read-only analysis ABI.

#[cfg(any(unix, windows))]
pub mod hem;
#[cfg(any(unix, windows))]
pub mod loader;

pub const WORKER: &str = "--native-plugin-worker";
pub const AUTHORIZE: &str = "--allow-native-execution";
pub const MAX_INPUT: usize = 64 * 1024;
pub const MAX_REPORT: usize = 4096;

#[cfg(any(unix, windows))]
pub fn invoke(
    path: &std::path::Path,
    document_length: u64,
    offset: u64,
    input: &[u8],
) -> Result<String, String> {
    use std::ffi::c_void;
    use std::mem::transmute;

    #[repr(C)]
    struct Input {
        document_length: u64,
        offset: u64,
        bytes: *const u8,
        length: u32,
    }

    type Version = unsafe extern "C" fn() -> u32;
    type Analyze = unsafe extern "C" fn(*const Input, *mut u8, u32) -> i32;

    if input.len() > MAX_INPUT
        || offset > document_length
        || input.len() as u64 > document_length - offset
    {
        return Err("Invalid native plugin input range".into());
    }
    // The caller runs this inside a dedicated process after explicit consent.
    // Loading itself can execute code. It also checks imports and architecture.
    let library = loader::Library::open(path)
        .map_err(|error| format!("Cannot load native library or a dependency: {error}"))?;
    let version = library
        .symbol(c"hiewbie_native_abi_version")
        .map_err(|_| "Missing native export hiewbie_native_abi_version".to_owned())?;
    // Both signatures are defined by the SDK. The loaded library remains live
    // through the calls, with buffers valid for the duration of analyze.
    let version = unsafe { transmute::<*mut c_void, Version>(version.as_ptr())() };
    if version != 1 {
        return Err(format!(
            "Native SDK ABI {version} is unsupported (expected 1)"
        ));
    }
    let analyze = library
        .symbol(c"hiewbie_native_analyze")
        .map_err(|_| "Missing native export hiewbie_native_analyze".to_owned())?;
    let context = Input {
        document_length,
        offset,
        bytes: input.as_ptr(),
        length: input.len() as u32,
    };
    let mut report = vec![0; MAX_REPORT];
    let written = unsafe {
        transmute::<*mut c_void, Analyze>(analyze.as_ptr())(
            &context,
            report.as_mut_ptr(),
            MAX_REPORT as u32,
        )
    };
    if written < 0 {
        return Err(format!("Native analysis failed with status {written}"));
    }
    if written == 0 || written as usize > MAX_REPORT {
        return Err("Native analysis returned an invalid report length".into());
    }
    report.truncate(written as usize);
    String::from_utf8(report).map_err(|_| "Native analysis report is not UTF-8".into())
}
