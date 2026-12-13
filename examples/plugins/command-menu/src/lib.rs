//! Example hiewbie integrated-command plugin, plugin ABI 1.
//!
//! Its version 3 manifest contributes the command that opens a menu of editor
//! commands. Each row names one command and no place in the file. The editor
//! runs it after the view closes.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::addr_of_mut;

const MAX_INPUT: usize = 64 * 1024;

static MENU: &[u8] = b"V File\n\
C - - file.information   Information about this file\n\
C - - file.history   Visited files\n\
C - - file.arguments   Files of the command line\n\
V Block\n\
C - - block.select-all   Mark the whole file\n\
C - - block.resize   Move the end of the block to the cursor\n\
C - - block.export   Write the block to a file\n\
V Places\n\
C - - navigate.open-goto   Go to an address\n\
C - - bookmark.recall   Go to the current bookmark\n\
C - - annotations.open   Names and comments\n\
C - - search.open   Search\n\
C - - search.repeat   Search again\n\
V Tools\n\
C - - patch.review   Pending changes\n\
C - - tools.calculator   Calculator\n\
C - - tools.strings   Strings\n\
C - - macro.record   Start or stop the recording of a macro\n\
C - - macro.open   Macros\n\
M 16 commands\n";

static mut INPUT: [u8; MAX_INPUT] = [0; MAX_INPUT];

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_input(_len: i32) -> *mut u8 {
    addr_of_mut!(INPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    MENU.as_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    MENU.len() as i32
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
