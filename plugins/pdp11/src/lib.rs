//! PDP-11 and K1801 instructions for hiewbie. README.md describes the plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!(crate::decode::octal, crate::decode::hex);
}
