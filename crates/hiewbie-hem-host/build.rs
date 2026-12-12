//! Links the helper as modules written for HIEW's 32-bit process expect.
//!
//! Without the DEP-compatible mark, the helper can run modules that predate
//! data execution prevention; it turns DEP on for itself when the modules it
//! loads are marked compatible. With subsystem version 5.01, Windows does not
//! end the process when a module corrupts a heap, as it does for 32-bit
//! programs whose subsystem version is 6 or higher; the failing heap call
//! returns an error to the module instead.

fn main() {
    let arch = std::env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if arch == "x86" && env == "msvc" {
        println!("cargo:rustc-link-arg-bins=/NXCOMPAT:NO");
        println!("cargo:rustc-link-arg-bins=/SUBSYSTEM:CONSOLE,5.01");
    }
}
