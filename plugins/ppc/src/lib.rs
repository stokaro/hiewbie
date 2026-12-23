//! PowerPC instructions for hiewbie. README.md describes the plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    use crate::decode;

    hiewbie_decoder_guest::decoder_exports!((decode::ppc, decode::ppc_profile));
}
