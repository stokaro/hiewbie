//! Z80, 8080 and 8085 instructions for hiewbie. README.md describes the plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!(crate::decode::z80, crate::decode::i8080);
}
