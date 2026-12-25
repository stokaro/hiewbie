//! The assembler point of ADR 0015 over the plugin runtime.
//!
//! The host writes one instruction with `hiewbie_input`, printable ASCII of 1
//! to 256 bytes, calls `hiewbie_assemble(length, address, decoder, profile,
//! order, destination)` and reads the reply with `hiewbie_output`. `decoder` is the index
//! of the `decoder=` line, `profile` that of the `cpu=` line or -1, and `order`
//! is 0 for little-endian and 1 for big-endian data. `destination` is
//! `i64::MIN` in the first call. Every line of the reply ends with a line feed.
//! It has one to eight encodings, the preferred one first, or the one reason
//! why the text is not an instruction, or the one plain number that the text
//! has as a destination. The host then calls again with the address that the
//! number stands for in `destination`:
//!
//! ```text
//! B <hex>
//! E <reason>
//! N <hex, with - for a negative number>
//! ```
//!
//! A call has the budget of a decoder call, [`crate::MAX_DECODE_FUEL`] and
//! [`crate::MAX_RUN_TIME`] in a fresh instance, and cannot call the host.

use std::time::Duration;

use hiewbie_core::assembly::MAX_SOURCE_BYTES;
use hiewbie_core::formats::Endian;
use hiewbie_core::instructions::{
    AssembleRequest, AssemblyReply, MAX_ASSEMBLY_CANDIDATES, MAX_ASSEMBLY_REASON_CHARS,
    MAX_INSTRUCTION_BYTES,
};

use crate::{AssembleCall, DecoderCall, Plugin, Rejection};

impl Plugin {
    /// Assemble one instruction on this thread. `clock` gives a monotonic
    /// time, as for [`Self::decode`].
    pub fn assemble(
        &self,
        request: &AssembleRequest<'_>,
        clock: fn() -> Duration,
    ) -> Result<AssemblyReply, Rejection> {
        let declared = self
            .decoders
            .get(request.architecture.index)
            .filter(|declared| declared.name == request.architecture.name)
            .ok_or(Rejection::Manifest(
                "the plugin does not declare this decoder",
            ))?;
        if !self.assembles {
            return Err(Rejection::Manifest("the plugin declares no assembler"));
        }
        let source = request.source.as_bytes();
        if source.is_empty()
            || source.len() > MAX_SOURCE_BYTES
            || !source.iter().all(|byte| (b' '..=b'~').contains(byte))
            || request
                .profile
                .is_some_and(|profile| profile >= declared.profiles.len())
            || request.destination == Some(i64::MIN)
        {
            return Err(Rejection::InputSize);
        }
        let call = AssembleCall {
            // All are bounded by small limits above.
            length: source.len() as i32,
            // The guest reads the address bits back as an unsigned number.
            address: request.address.get() as i64,
            decoder: request.architecture.index as i32,
            profile: request.profile.map_or(-1, |profile| profile as i32),
            order: i32::from(request.endian == Endian::Big),
            destination: request.destination.unwrap_or(i64::MIN),
        };
        self.run_decoder(source.to_vec(), DecoderCall::Assemble(call), clock)?
            .assembled
            .take()
            .ok_or(Rejection::Trap)
    }
}

/// Check the export of the assembler point against its declaration.
pub(crate) fn check_exports(module: &wasmi::Module, assembles: bool) -> Result<(), Rejection> {
    use wasmi::ValType::{I32, I64};

    let export = module
        .exports()
        .find(|export| export.name() == "hiewbie_assemble");
    match export {
        Some(_) if !assembles => Err(Rejection::Manifest(
            "hiewbie_assemble needs a contributes=assembler@1 line",
        )),
        Some(export) => match export.ty() {
            wasmi::ExternType::Func(ty)
                if ty.params() == [I32, I64, I32, I32, I32, I64] && ty.results() == [I32] =>
            {
                Ok(())
            }
            _ => Err(Rejection::Manifest(
                "hiewbie_assemble takes (i32, i64, i32, i32, i32, i64) and returns i32",
            )),
        },
        None if assembles => Err(Rejection::Manifest(
            "a contributes=assembler@1 line needs a module that exports hiewbie_assemble",
        )),
        None => Ok(()),
    }
}

/// The bytes of a `B` record: an even number of hexadecimal digits for one to
/// [`MAX_INSTRUCTION_BYTES`] bytes.
fn encoding(digits: &str) -> Option<Vec<u8>> {
    if !(2..=2 * MAX_INSTRUCTION_BYTES).contains(&digits.len()) || !digits.len().is_multiple_of(2) {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16);
    let (pairs, _) = digits.as_bytes().as_chunks::<2>();
    pairs
        .iter()
        .map(|&[high, low]| Some((digit(high)? * 16 + digit(low)?) as u8))
        .collect()
}

/// The number of an `N` record. `i64::MIN` is not one, as it stands for no
/// destination.
fn number(text: &str) -> Option<i64> {
    let (negative, digits) = match text.strip_prefix('-') {
        Some(digits) => (true, digits),
        None => (false, text),
    };
    if !(1..=16).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let magnitude = i64::from_str_radix(digits, 16).ok()?;
    Some(if negative { -magnitude } else { magnitude })
}

/// Read the reply of `hiewbie_assemble`. The caller checks the encodings
/// against the declaration and the decoder.
pub(crate) fn parse_assemble_reply(reply: &[u8]) -> Result<AssemblyReply, Rejection> {
    const FORM: Rejection = Rejection::Assembled(
        "an assembler reply is B <hex> lines, one E <reason> line or one N <hex> line, \
         each with a line feed",
    );
    let text =
        std::str::from_utf8(reply).map_err(|_| Rejection::Assembled("the reply is not UTF-8"))?;
    let text = text.strip_suffix('\n').ok_or(FORM)?;
    if let Some(reason) = text.strip_prefix("E ") {
        // A second line has a line feed, which is not printable.
        if !(1..=MAX_ASSEMBLY_REASON_CHARS).contains(&reason.len())
            || !reason.bytes().all(|byte| (b' '..=b'~').contains(&byte))
        {
            return Err(Rejection::Assembled(
                "a refusal is one line with a reason of 1 to 200 printable ASCII characters",
            ));
        }
        return Ok(AssemblyReply::Refused(reason.to_owned()));
    }
    if let Some(digits) = text.strip_prefix("N ") {
        return number(digits)
            .map(AssemblyReply::Number)
            .ok_or(Rejection::Assembled(
                "a number is 1 to 16 hexadecimal digits, with - for a negative one",
            ));
    }
    let mut candidates = Vec::new();
    for line in text.split('\n') {
        let digits = line.strip_prefix("B ").ok_or(FORM)?;
        if candidates.len() == MAX_ASSEMBLY_CANDIDATES {
            return Err(Rejection::Assembled("the reply has more than 8 candidates"));
        }
        candidates.push(encoding(digits).ok_or(Rejection::Assembled(
            "a candidate is 2 to 30 hexadecimal digits, two for each byte",
        ))?);
    }
    Ok(AssemblyReply::Candidates(candidates))
}
