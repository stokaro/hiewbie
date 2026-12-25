//! Xtensa instructions and ESP application images for hiewbie, plugin ABI 2.
//! README.md describes the plugin.
//!
//! The module gives the editor the decoder of four chips, and the address map
//! and the F8 screens of an ESP application image (ADR 0015). It reads the file
//! and changes nothing.

// Only the exports use the modules, and a native build has none. The tests run
// natively.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

mod decode;
mod image;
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
