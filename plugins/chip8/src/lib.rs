//! CHIP-8, SUPER-CHIP and XO-CHIP instructions for hiewbie. README.md describes the plugin.

#![no_std]

pub mod decode;

#[cfg(target_arch = "wasm32")]
mod exports {
    hiewbie_decoder_guest::decoder_exports!(crate::decode::decode);
}
