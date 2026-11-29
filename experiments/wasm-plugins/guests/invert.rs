// SPDX-License-Identifier: MIT
#![no_std]

use core::{
    panic::PanicInfo,
    sync::atomic::{AtomicU8, Ordering},
};

static BYTES: [AtomicU8; 1024] = [const { AtomicU8::new(0) }; 1024];

#[unsafe(no_mangle)]
pub extern "C" fn abi_version() -> u32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn buffer() -> u32 {
    BYTES.as_ptr() as u32
}

#[unsafe(no_mangle)]
pub extern "C" fn transform(count: u32) -> u32 {
    let Some(bytes) = BYTES.get(..count as usize) else {
        return 0;
    };
    for byte in bytes {
        byte.fetch_xor(0xff, Ordering::Relaxed);
    }
    count
}

#[panic_handler]
fn panic(_: &PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
