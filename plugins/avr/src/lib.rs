//! AVR firmware for hiewbie, plugin ABI 2. README.md describes the plugin.
//!
//! The module gives the editor the AVR decoder, the one-instruction assembler,
//! the Flash vector map and the F8 vector table of the ATmega328P (ADR 0015).
//! It reads the file and changes nothing: the editor writes what the user
//! accepts.

// Only the exports use the modules, and a native build has none. The tests run
// natively.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod asm;
mod decode;
mod map;
mod panel;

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
