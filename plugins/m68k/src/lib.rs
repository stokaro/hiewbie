//! Motorola 68000 family instructions for hiewbie. README.md describes the
//! plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!((crate::decode::decode, crate::decode::profile));
}
