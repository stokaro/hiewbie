//! The two instruction sets of the plugin and the numbers of their rows.

use hiewbie_decoder_guest::{Instruction, Role};

// The paths also hold where another crate includes this file.
#[path = "sony.rs"]
mod sony;
#[path = "wdc.rs"]
mod wdc;
#[path = "widths.rs"]
mod widths;

pub use sony::decode as spc700;
pub use wdc::decode as w65816;

/// `$` and all digits of a number.
fn number(value: u32, digits: u32, out: &mut Instruction) {
    const DIGITS: &str = "0123456789ABCDEF";
    out.push("$");
    for digit in (0..digits).rev() {
        let digit = (value >> (4 * digit) & 15) as usize;
        out.push(DIGITS.get(digit..=digit).unwrap_or_default());
    }
}

fn address(value: u32, digits: u32, out: &mut Instruction) {
    out.part(Role::Address, |out| number(value, digits, out));
}

fn immediate(value: u32, digits: u32, out: &mut Instruction) {
    out.part(Role::Immediate, |out| {
        out.push("#");
        number(value, digits, out);
    });
}

fn register(name: &str, out: &mut Instruction) {
    out.part(Role::Register, |out| out.push(name));
}
