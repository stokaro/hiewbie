//! Private buffer exchange between the research worker and Wasmi.

use std::cell::RefCell;

use crate::{Guest, MAX_BLOCK_BYTES, MAX_MODULE_BYTES};

struct Exchange {
    module: Vec<u8>,
    input: Vec<u8>,
    output: Vec<u8>,
}

thread_local! {
    static EXCHANGE: RefCell<Exchange> = const { RefCell::new(Exchange {
        module: Vec::new(), input: Vec::new(), output: Vec::new(),
    }) };
}

#[unsafe(no_mangle)]
pub extern "C" fn reserve(module: usize, input: usize) -> bool {
    if module > MAX_MODULE_BYTES || input == 0 || input > MAX_BLOCK_BYTES {
        return false;
    }
    EXCHANGE.with_borrow_mut(|exchange| {
        exchange.module.resize(module, 0);
        exchange.input.resize(input, 0);
    });
    true
}

#[unsafe(no_mangle)]
pub extern "C" fn module_ptr() -> *const u8 {
    EXCHANGE.with_borrow(|exchange| exchange.module.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn input_ptr() -> *const u8 {
    EXCHANGE.with_borrow(|exchange| exchange.input.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_ptr() -> *const u8 {
    EXCHANGE.with_borrow(|exchange| exchange.output.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn output_len() -> usize {
    EXCHANGE.with_borrow(|exchange| exchange.output.len())
}

#[unsafe(no_mangle)]
pub extern "C" fn propose() -> bool {
    EXCHANGE.with_borrow_mut(|exchange| {
        let result = Guest::load(&exchange.module).and_then(|guest| guest.propose(&exchange.input));
        match result {
            Ok(bytes) => {
                exchange.output = bytes;
                true
            }
            Err(error) => {
                exchange.output = error.message().as_bytes().to_vec();
                false
            }
        }
    })
}
