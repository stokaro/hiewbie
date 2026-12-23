use super::AssemblyError;
use super::syntax::expression;
use crate::formats::VirtualAddress;

mod atomic;
mod bitfield;
mod flags;
pub(super) mod float;
mod memory;
mod relative;
mod scalar;
mod system;
mod vector;

pub(super) fn encode(
    source: &str,
    address: VirtualAddress,
    mut resolve: impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u32, AssemblyError> {
    if !address.get().is_multiple_of(4) {
        return Err(AssemblyError::OutOfRange(
            "AArch64 instruction addresses must be four-byte aligned",
        ));
    }
    if !source
        .bytes()
        .all(|byte| byte.is_ascii_alphanumeric() || b" \t.,#[]!+_@$?`-{} /;".contains(&byte))
    {
        return Err(AssemblyError::Syntax(
            "Expected one ASCII AArch64 instruction",
        ));
    }
    let source = source
        .split_once(';')
        .map_or(source, |(code, _)| code)
        .trim();
    let (mnemonic, operands) = source
        .split_once(char::is_whitespace)
        .unwrap_or((source, ""));
    if mnemonic.is_empty() || !mnemonic.as_bytes()[0].is_ascii_alphabetic() {
        return Err(AssemblyError::Syntax("Expected an instruction mnemonic"));
    }
    let mnemonic = mnemonic.to_ascii_lowercase();
    let operands = split_operands(operands)?;
    let args = operands.as_slice();
    if let Some(result) = vector::advsimd::indexed::encode(&mnemonic, args, &mut resolve) {
        return result;
    }

    match mnemonic.as_str() {
        "b" | "bl" | "cbz" | "cbnz" | "tbz" | "tbnz" | "adr" | "adrp" => {
            relative::encode(&mnemonic, args, address.get(), &mut resolve)
        }
        m if m.starts_with("b.") || m.starts_with("bc.") => {
            relative::encode(m, args, address.get(), &mut resolve)
        }
        "ldr" | "ldrsw" | "prfm" if args.get(1).is_some_and(|s| !s.starts_with('[')) => {
            relative::encode(&mnemonic, args, address.get(), &mut resolve)
        }
        "ldr" | "ldrb" | "ldrh" | "ldrsb" | "ldrsh" | "ldrsw" | "ldur" | "ldurb" | "ldurh"
        | "ldursb" | "ldursh" | "ldursw" | "ldtr" | "ldtrb" | "ldtrh" | "ldtrsb" | "ldtrsh"
        | "ldtrsw" | "str" | "strb" | "strh" | "stur" | "sturb" | "sturh" | "sttr" | "sttrb"
        | "sttrh" | "ldp" | "ldpsw" | "stp" | "ldnp" | "stnp" => {
            memory::encode(&mnemonic, args, &mut resolve)
        }
        "prfm" | "prfum" => memory::prefetch(&mnemonic, args, &mut resolve),
        "rprfm" => memory::range_prefetch(args),
        "ldar" | "ldarb" | "ldarh" | "stlr" | "stlrb" | "stlrh" | "ldxr" | "ldxrb" | "ldxrh"
        | "ldaxr" | "ldaxrb" | "ldaxrh" | "stxr" | "stxrb" | "stxrh" | "stlxr" | "stlxrb"
        | "stlxrh" | "ldxp" | "ldaxp" | "stxp" | "stlxp" | "ldtxr" | "ldatxr" | "sttxr"
        | "stltxr" => memory::synchronization(&mnemonic, args, &mut resolve),
        "ldraa" | "ldrab" | "stg" => memory::authenticated_or_tag(&mnemonic, args, &mut resolve),
        "mrs" | "msr" | "mrrs" | "msrr" | "sys" | "sysl" | "sysp" | "tlbi" | "tlbip" | "at"
        | "dc" | "ic" | "brb" | "cfp" | "cpp" | "cosp" | "dvp" | "apas" | "trcit" | "gcspushx"
        | "gcspopcx" | "gcspopx" | "gcspushm" | "gcsss1" | "cfinv" | "axflag" | "xaflag"
        | "hint" | "dmb" | "dsb" | "isb" | "ssbb" | "pssbb" | "sb" | "wfet" | "wfit" | "irg"
        | "brk" | "svc" | "hvc" | "smc" | "hlt" | "dcps1" | "dcps2" | "dcps3" | "udf" | "eret"
        | "drps" | "smstart" | "smstop" => system::encode(&mnemonic, args, &mut resolve),
        "adc" | "adcs" | "sbc" | "sbcs" | "ngc" | "ngcs" => flags::carry(&mnemonic, args),
        "csel" | "csinc" | "csinv" | "csneg" | "cset" | "csetm" | "cinc" | "cinv" | "cneg" => {
            flags::select(&mnemonic, args)
        }
        "ccmp" | "ccmn" => flags::compare(&mnemonic, args, &mut resolve),
        "bfm" | "sbfm" | "ubfm" | "bfc" | "bfi" | "bfxil" | "sbfiz" | "ubfiz" | "sbfx" | "ubfx"
        | "sxtb" | "sxth" | "sxtw" | "uxtb" | "uxth" | "uxtw" | "extr" => {
            bitfield::encode(&mnemonic, args, &mut resolve)
        }
        "ptrue" | "whilelt" | "whilelo" | "sqxtnb" | "sqxtnt" | "uqxtnb" | "uqxtnt" | "sqxtunb"
        | "sqxtunt" | "ld1b" | "ld1h" | "ld1w" | "ld1d" | "st1b" | "st1h" | "st1w" | "st1d" => {
            vector::encode(&mnemonic, args, &mut resolve)
        }
        "aese" | "aesd" | "aesmc" | "aesimc" | "aesemc" | "aesdimc" | "sha1c" | "sha1h"
        | "sha1m" | "sha1p" | "sha1su0" | "sha1su1" | "sha256h" | "sha256h2" | "sha256su0"
        | "sha256su1" | "sha512h" | "sha512h2" | "sha512su0" | "sha512su1" | "eor3" | "bcax"
        | "rax1" | "xar" | "sm3ss1" | "sm3tt1a" | "sm3tt1b" | "sm3tt2a" | "sm3tt2b"
        | "sm3partw1" | "sm3partw2" | "sm4e" | "sm4ekey" | "pmullb" | "pmullt" | "pmlal" => {
            vector::crypto::encode(&mnemonic, args, &mut resolve)
        }
        "pmull" if args.first().is_some_and(|operand| operand.starts_with('{')) => {
            vector::crypto::encode(&mnemonic, args, &mut resolve)
        }
        "pmul" | "bsl"
            if args
                .first()
                .is_some_and(|operand| operand.starts_with(['z', 'Z'])) =>
        {
            vector::crypto::encode(&mnemonic, args, &mut resolve)
        }
        "bsl1n" | "bsl2n" | "nbsl" | "eorbt" | "eortb" | "bext" | "bdep" | "bgrp" => {
            vector::crypto::encode(&mnemonic, args, &mut resolve)
        }
        "fmmla" | "smmla" | "usmmla" | "ummla" | "bfmmla" => vector::matrix(&mnemonic, args),
        "urecpe" | "ursqrte" => vector::advsimd::encode(&mnemonic, args, &mut resolve),
        "ld1" | "ld2" | "ld3" | "ld4" | "st1" | "st2" | "st3" | "st4" | "ld1r" | "ld2r"
        | "ld3r" | "ld4r" => vector::advsimd::structure::encode(&mnemonic, args, &mut resolve),
        "dup" | "ins" | "umov" | "smov" | "not" | "bsl" | "bit" | "bif" | "ext" | "tbl" | "tbx"
        | "zip1" | "zip2" | "uzp1" | "uzp2" | "trn1" | "trn2" => {
            vector::advsimd::encode(&mnemonic, args, &mut resolve)
        }
        "mov"
            if args
                .first()
                .is_some_and(|operand| is_simd_register(operand))
                || args
                    .get(1)
                    .is_some_and(|operand| is_simd_register(operand) && operand.contains('[')) =>
        {
            vector::advsimd::encode(&mnemonic, args, &mut resolve)
        }
        "movi" | "mvni" => vector::advsimd::modified::encode(&mnemonic, args, &mut resolve),
        "orr" | "bic"
            if args
                .first()
                .is_some_and(|operand| is_simd_register(operand))
                && args.get(1).is_some_and(|operand| operand.starts_with('#')) =>
        {
            vector::advsimd::modified::encode(&mnemonic, args, &mut resolve)
        }
        "and" | "bic" | "orr" | "orn" | "eor" | "mvn" | "rbit" | "cnt" | "rev16" | "rev32"
        | "rev64"
            if args
                .first()
                .is_some_and(|operand| is_simd_register(operand)) =>
        {
            vector::advsimd::encode(&mnemonic, args, &mut resolve)
        }
        "fmov" | "fabs" | "fneg" | "fsqrt" | "frintn" | "frintp" | "frintm" | "frintz"
        | "frinta" | "frintx" | "frinti" | "fadd" | "fsub" | "fmul" | "fdiv" | "fmax" | "fmin"
        | "fmaxnm" | "fminnm" | "fnmul" | "fmadd" | "fmsub" | "fnmadd" | "fnmsub" | "fcmp"
        | "fcmpe" | "fccmp" | "fccmpe" | "fcsel" | "fcvt" | "scvtf" | "ucvtf" | "fcvtns"
        | "fcvtnu" | "fcvtps" | "fcvtpu" | "fcvtms" | "fcvtmu" | "fcvtzs" | "fcvtzu" | "fcvtas"
        | "fcvtau" | "fjcvtzs" => {
            if args
                .first()
                .is_some_and(|operand| is_simd_register(operand))
                && let Some(result) =
                    vector::advsimd::conversion::encode(&mnemonic, args, &mut resolve)
                        .or_else(|| vector::advsimd::floating::encode(&mnemonic, args))
            {
                return result;
            }
            float::encode(&mnemonic, args, &mut resolve)
        }
        "add" | "sub"
            if args
                .first()
                .is_some_and(|s| s.starts_with(['z', 'Z']) && s.contains('.')) =>
        {
            vector::encode(&mnemonic, args, &mut resolve)
        }
        "add" | "sub" | "mul" | "smax" | "umax" | "smin" | "umin" | "abs" | "neg" | "cls"
        | "clz"
            if args
                .first()
                .is_some_and(|r| is_simd_register(r) || is_scalar_simd_register(r)) =>
        {
            vector::advsimd::integer::encode(&mnemonic, args, &mut resolve)
        }
        "smull" | "umull"
            if args
                .first()
                .is_some_and(|operand| is_simd_register(operand)) =>
        {
            vector::advsimd::width::encode(&mnemonic, args, &mut resolve)
                .unwrap_or_else(operand_count)
        }
        "sqshl" | "uqshl" if args.get(2).is_some_and(|operand| operand.starts_with('#')) => {
            vector::advsimd::width::encode(&mnemonic, args, &mut resolve)
                .unwrap_or_else(operand_count)
        }
        "shadd" | "uhadd" | "sqadd" | "uqadd" | "srhadd" | "urhadd" | "shsub" | "uhsub"
        | "sqsub" | "uqsub" | "cmgt" | "cmhi" | "cmge" | "cmhs" | "cmle" | "cmlt" | "cmls"
        | "cmlo" | "sshl" | "ushl" | "sqshl" | "uqshl" | "srshl" | "urshl" | "sqrshl"
        | "uqrshl" | "sabd" | "uabd" | "saba" | "uaba" | "cmtst" | "cmeq" | "mla" | "mls"
        | "pmul" | "smaxp" | "umaxp" | "sminp" | "uminp" | "sqdmulh" | "sqrdmulh" | "addp"
        | "sqabs" | "sqneg" | "suqadd" | "usqadd" | "addv" | "saddlv" | "uaddlv" | "smaxv"
        | "sminv" | "umaxv" | "uminv" | "saddlp" | "uaddlp" | "sadalp" | "uadalp" => {
            vector::advsimd::integer::encode(&mnemonic, args, &mut resolve)
        }
        "br" | "blr" | "ret" | "mov" | "movk" | "movn" | "movz" | "add" | "adds" | "sub"
        | "subs" | "cmp" | "cmn" | "neg" | "negs" | "mvn" | "and" | "ands" | "orr" | "eor"
        | "tst" | "bic" | "bics" | "orn" | "eon" | "lsl" | "lsr" | "asr" | "ror" | "lslv"
        | "lsrv" | "asrv" | "rorv" | "rbit" | "rev" | "rev16" | "rev32" | "rev64" | "clz"
        | "cls" | "ctz" | "cnt" | "abs" | "smax" | "umax" | "smin" | "umin" | "mul" | "madd"
        | "msub" | "mneg" | "sdiv" | "udiv" | "smaddl" | "smsubl" | "umaddl" | "umsubl"
        | "smull" | "umull" | "smnegl" | "umnegl" | "smulh" | "umulh" | "retaa" | "retab"
        | "braa" | "brab" | "blraa" | "blrab" | "crc32b" | "crc32h" | "crc32w" | "crc32x"
        | "crc32cb" | "crc32ch" | "crc32cw" | "crc32cx" | "clrex" => {
            scalar::encode(&mnemonic, args, &mut resolve)
        }
        name if system::is_hint_alias(name) => system::hint_alias(name, args),
        _ => vector::advsimd::conversion::encode(&mnemonic, args, &mut resolve)
            .or_else(|| vector::advsimd::floating::encode(&mnemonic, args))
            .or_else(|| vector::advsimd::width::encode(&mnemonic, args, &mut resolve))
            .or_else(|| atomic::encode(&mnemonic, args))
            .unwrap_or(Err(AssemblyError::UnknownMnemonic(mnemonic))),
    }
}

fn is_simd_register(operand: &str) -> bool {
    operand.split_once('.').is_some_and(|(register, _)| {
        register.strip_prefix(['v', 'V']).is_some_and(|index| {
            !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit())
        })
    })
}

fn is_scalar_simd_register(operand: &str) -> bool {
    operand
        .strip_prefix(['b', 'B', 'h', 'H', 's', 'S', 'd', 'D'])
        .is_some_and(|index| !index.is_empty() && index.bytes().all(|byte| byte.is_ascii_digit()))
}

/// Split top-level operands and retain memory and vector-list punctuation
/// for the corresponding typed parser.
fn split_operands(source: &str) -> Result<Vec<&str>, AssemblyError> {
    let mut operands = Vec::new();
    let mut start = 0;
    let mut closing = None;
    let source = source.trim();
    if source.is_empty() {
        return Ok(operands);
    }
    for (index, byte) in source.bytes().enumerate() {
        match (closing, byte) {
            (None, b'[') => closing = Some(b']'),
            (None, b'{') => closing = Some(b'}'),
            (Some(expected), byte) if expected == byte => closing = None,
            (_, b'[' | b']' | b'{' | b'}') => {
                return Err(AssemblyError::Syntax("Unbalanced AArch64 operand brackets"));
            }
            (None, b',') => {
                operands.push(source[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    operands.push(source[start..].trim());
    if closing.is_some() || operands.len() > 6 || operands.iter().any(|s| s.is_empty()) {
        return Err(AssemblyError::Syntax("Invalid AArch64 operand list"));
    }
    Ok(operands)
}

#[derive(Clone, Copy)]
struct Gpr {
    index: u32,
    wide: bool,
    stack: bool,
}

impl Gpr {
    const fn width(self) -> u32 {
        if self.wide { 64 } else { 32 }
    }

    const fn sf(self) -> u32 {
        (self.wide as u32) << 31
    }

    fn plain(self) -> Result<Self, AssemblyError> {
        if self.stack {
            return Err(AssemblyError::UnsupportedForm(
                "This operand requires a data register, not SP",
            ));
        }
        Ok(self)
    }

    fn address(self) -> Result<Self, AssemblyError> {
        if self.wide && (self.index != 31 || self.stack) {
            Ok(self)
        } else {
            Err(AssemblyError::UnsupportedForm(
                "Expected a 64-bit address register or SP",
            ))
        }
    }

    fn same_width(self, other: Self) -> Result<(), AssemblyError> {
        if self.wide == other.wide {
            Ok(())
        } else {
            Err(AssemblyError::UnsupportedForm(
                "AArch64 register widths must match",
            ))
        }
    }

    fn matching_data_index(self, operand: &str) -> Result<u32, AssemblyError> {
        let other = gpr(operand)?.plain()?;
        self.same_width(other)?;
        Ok(other.index)
    }
}

fn condition(text: &str) -> Option<u32> {
    match text.to_ascii_lowercase().as_str() {
        "eq" => Some(0),
        "ne" => Some(1),
        "hs" | "cs" => Some(2),
        "lo" | "cc" => Some(3),
        "mi" => Some(4),
        "pl" => Some(5),
        "vs" => Some(6),
        "vc" => Some(7),
        "hi" => Some(8),
        "ls" => Some(9),
        "ge" => Some(10),
        "lt" => Some(11),
        "gt" => Some(12),
        "le" => Some(13),
        "al" => Some(14),
        "nv" => Some(15),
        _ => None,
    }
}

fn gpr(text: &str) -> Result<Gpr, AssemblyError> {
    let lower = text.to_ascii_lowercase();
    let (wide, index, stack) = match lower.as_str() {
        "sp" => (true, 31, true),
        "wsp" => (false, 31, true),
        "xzr" => (true, 31, false),
        "wzr" => (false, 31, false),
        "fp" => (true, 29, false),
        "lr" => (true, 30, false),
        _ => {
            let (wide, rest) = if let Some(rest) = lower.strip_prefix('x') {
                (true, rest)
            } else if let Some(rest) = lower.strip_prefix('w') {
                (false, rest)
            } else {
                return Err(AssemblyError::Syntax("Expected an X or W register"));
            };
            (wide, reg_index(rest, 30)?, false)
        }
    };
    Ok(Gpr { index, wide, stack })
}

fn reg_index(text: &str, maximum: u32) -> Result<u32, AssemblyError> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(AssemblyError::Syntax("Invalid register number"));
    }
    text.parse::<u32>()
        .ok()
        .filter(|index| *index <= maximum)
        .ok_or(AssemblyError::OutOfRange(
            "AArch64 register number is out of range",
        ))
}

fn operand_count<T>() -> Result<T, AssemblyError> {
    Err(AssemblyError::Syntax("Wrong number of AArch64 operands"))
}

fn number(
    source: &str,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<i128, AssemblyError> {
    expression(source.strip_prefix('#').unwrap_or(source), resolve)
}

fn unsigned(
    source: &str,
    bits: u32,
    resolve: &mut impl FnMut(&str) -> Option<VirtualAddress>,
) -> Result<u64, AssemblyError> {
    let value = number(source, resolve)?;
    if !(0..1_i128 << bits).contains(&value) {
        return Err(AssemblyError::OutOfRange(
            "AArch64 immediate is out of range",
        ));
    }
    Ok(value as u64)
}

fn signed_field(value: i128, bits: u32) -> Result<u32, AssemblyError> {
    let half = 1_i128 << (bits - 1);
    if !(-half..half).contains(&value) {
        return Err(AssemblyError::OutOfRange(
            "AArch64 signed displacement is out of range",
        ));
    }
    Ok(value as u32 & ((1 << bits) - 1))
}

fn sized_field(value: i128, bits: u32, scale: i128) -> Result<u32, AssemblyError> {
    if value % scale != 0 {
        return Err(AssemblyError::OutOfRange(
            "AArch64 displacement is unaligned",
        ));
    }
    signed_field(value / scale, bits)
}
