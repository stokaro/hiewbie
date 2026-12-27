use std::ffi::{CStr, c_void};
use std::path::Path;
use std::ptr::NonNull;

pub struct Library(NonNull<c_void>);

#[cfg(unix)]
mod unix {
    use super::*;
    use std::ffi::{CString, c_char, c_int};
    use std::os::unix::ffi::OsStrExt;

    const RTLD_NOW: c_int = 2;

    #[cfg_attr(target_os = "linux", link(name = "dl"))]
    unsafe extern "C" {
        fn dlopen(name: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, name: *const c_char) -> *mut c_void;
        fn dlclose(handle: *mut c_void) -> c_int;
        fn dlerror() -> *const c_char;
    }

    impl Library {
        pub fn open(path: &Path) -> Result<Self, String> {
            let path = path.canonicalize().map_err(|error| error.to_string())?;
            let path =
                CString::new(path.as_os_str().as_bytes()).map_err(|error| error.to_string())?;
            // The caller has authorized execution. Resolve imports before registration.
            let handle = unsafe { dlopen(path.as_ptr(), RTLD_NOW) };
            NonNull::new(handle).map(Self).ok_or_else(loader_error)
        }

        pub fn symbol(&self, name: &CStr) -> Result<NonNull<c_void>, String> {
            // The handle is live and name is NUL-terminated.
            let symbol = unsafe { dlsym(self.0.as_ptr(), name.as_ptr()) };
            NonNull::new(symbol).ok_or_else(loader_error)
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
}

#[cfg(windows)]
mod windows {
    use super::*;
    use std::io;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr;
    use windows_sys::Win32::Foundation::FreeLibrary;
    use windows_sys::Win32::System::LibraryLoader::{
        GetProcAddress, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32,
        LoadLibraryExW,
    };

    impl Library {
        pub fn open(path: &Path) -> Result<Self, String> {
            let path = path.canonicalize().map_err(|error| error.to_string())?;
            let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
            // The caller has authorized execution. Search the module's directory
            // and System32 for dependencies of the DLL at the absolute path.
            let handle = unsafe {
                LoadLibraryExW(
                    path.as_ptr(),
                    ptr::null_mut(),
                    LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
                )
            };
            NonNull::new(handle).map(Self).ok_or_else(loader_error)
        }

        pub fn symbol(&self, name: &CStr) -> Result<NonNull<c_void>, String> {
            // The handle is live and name is NUL-terminated.
            let symbol = unsafe { GetProcAddress(self.0.as_ptr(), name.as_ptr().cast()) };
            symbol
                .and_then(|address| NonNull::new(address as *mut c_void))
                .ok_or_else(loader_error)
        }
    }

    impl Drop for Library {
        fn drop(&mut self) {
            // This is the live handle acquired by LoadLibraryExW.
            unsafe { FreeLibrary(self.0.as_ptr()) };
        }
    }

    fn loader_error() -> String {
        io::Error::last_os_error().to_string()
    }
}
