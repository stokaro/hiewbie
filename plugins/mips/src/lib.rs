//! MIPS instructions for hiewbie. README.md describes the plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    use crate::decode;

    hiewbie_decoder_guest::decoder_exports!(
        (decode::mips, decode::mips_profile),
        (decode::mips16, decode::mips16_profile),
        (decode::micromips, decode::micromips_profile),
    );
}
