//! Runs one HEM module for hiewbie.
//!
//! HEM modules are 32-bit Windows DLLs. The editor starts this helper with
//! the module path, talks to it over standard input and output, and stops it
//! when the module is unloaded. Only a build for `i686-pc-windows-msvc` hosts
//! modules; other builds report that and exit.

#[cfg(all(windows, target_arch = "x86"))]
mod console_hooks;
#[cfg(all(windows, target_arch = "x86"))]
mod host;
#[cfg(all(windows, target_arch = "x86"))]
mod memory;
#[cfg(all(windows, target_arch = "x86"))]
mod program;

use std::process::ExitCode;

#[cfg(all(windows, target_arch = "x86"))]
fn main() -> ExitCode {
    host::main()
}

#[cfg(not(all(windows, target_arch = "x86")))]
fn main() -> ExitCode {
    eprintln!("hiewbie-hem-host runs HEM modules only as a 32-bit Windows program");
    ExitCode::from(2)
}
