//! NES cartridges for hiewbie, plugin ABI 2.
//!
//! The module gives the editor the CPU address map, the 2A03 decoder and the
//! F8 screens of an iNES or NES 2.0 file (ADR 0015), and one command that
//! lists the records of the cartridge. It keeps the state of the screens and
//! the loaded asset profile. The editor keeps everything else: the bytes, the
//! selected bank, the review of each change and the files.

// Only the exports use the modules, and a native build has none. The tests run
// natively.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use hiewbie_strict_json as json;

mod cartridge;
mod chr;
mod cpu;
mod decoder;
mod header;
mod map;
mod panel;
mod profile;
mod report;
mod screen;
mod text;

/// The document, as the editor shows it.
trait Source {
    fn len(&self) -> u64;
    /// Fill `to` with the bytes at `offset`.
    fn read(&mut self, offset: u64, to: &mut [u8]) -> Result<(), String>;
}

#[cfg(target_arch = "wasm32")]
mod guest;

#[cfg(test)]
mod tests;
