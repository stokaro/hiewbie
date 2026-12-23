//! Register names in the syntax of GNU objdump.

use super::isa::*;

const O32: [&str; 32] = [
    "zero", "at", "v0", "v1", "a0", "a1", "a2", "a3", "t0", "t1", "t2", "t3", "t4", "t5", "t6",
    "t7", "s0", "s1", "s2", "s3", "s4", "s5", "s6", "s7", "t8", "t9", "k0", "k1", "gp", "sp", "s8",
    "ra",
];
/// The n64 names of registers 8 to 15.
const N64: [&str; 8] = ["a4", "a5", "a6", "a7", "t0", "t1", "t2", "t3"];

const FLOAT: [&str; 32] = [
    "$f0", "$f1", "$f2", "$f3", "$f4", "$f5", "$f6", "$f7", "$f8", "$f9", "$f10", "$f11", "$f12",
    "$f13", "$f14", "$f15", "$f16", "$f17", "$f18", "$f19", "$f20", "$f21", "$f22", "$f23", "$f24",
    "$f25", "$f26", "$f27", "$f28", "$f29", "$f30", "$f31",
];
const NUMBER: [&str; 32] = [
    "$0", "$1", "$2", "$3", "$4", "$5", "$6", "$7", "$8", "$9", "$10", "$11", "$12", "$13", "$14",
    "$15", "$16", "$17", "$18", "$19", "$20", "$21", "$22", "$23", "$24", "$25", "$26", "$27",
    "$28", "$29", "$30", "$31",
];

/// A general register with its name in the o32 ABI, or in n32 and n64.
pub fn general(number: u32, new: bool) -> &'static str {
    let number = number as usize & 31;
    match number.checked_sub(8).and_then(|at| N64.get(at)) {
        Some(name) if new => name,
        _ => O32[number],
    }
}

pub fn float(number: u32) -> &'static str {
    FLOAT[number as usize & 31]
}

pub fn number(number: u32) -> &'static str {
    NUMBER[number as usize & 31]
}

/// A control register of the FPU.
pub fn float_control(register: u32, isa: u16) -> &'static str {
    match register {
        0 => "c1_fir",
        31 => "c1_fcsr",
        1 if isa & SINCE_32 != 0 => "c1_ufr",
        4 if isa & SINCE_32 != 0 => "c1_unfr",
        25 if isa & SINCE_32 != 0 => "c1_fccr",
        26 if isa & SINCE_32 != 0 => "c1_fexr",
        28 if isa & SINCE_32 != 0 => "c1_fenr",
        _ => number(register),
    }
}

/// A register that `rdhwr` reads.
pub fn hardware(register: u32, isa: u16) -> &'static str {
    match register {
        0 if isa & R2_ON != 0 => "hwr_cpunum",
        1 if isa & R2_ON != 0 => "hwr_synci_step",
        2 if isa & R2_ON != 0 => "hwr_cc",
        3 if isa & R2_ON != 0 => "hwr_ccres",
        _ => number(register),
    }
}

/// A register of coprocessor 0 and the select field that its name does not
/// include.
pub fn system(register: u32, select: u32, isa: u16) -> (&'static str, u32) {
    let named = if isa & SINCE_32 != 0 {
        let release_2 = if isa & R2_ON != 0 {
            select_release_2(register, select)
        } else {
            None
        };
        if let Some(name) = release_2.or_else(|| select_release_1(register, select)) {
            return (name, 0);
        }
        // Only these registers keep their name in front of a select field.
        if select == 0 || matches!((register, select), (18 | 19 | 25, _) | (27, 1..=3)) {
            system_32(register)
        } else {
            None
        }
    } else if isa == I1 {
        system_1(register)
    } else if isa == I3 {
        system_3(register)
    } else {
        None
    };
    (named.unwrap_or_else(|| number(register)), select)
}

fn system_1(register: u32) -> Option<&'static str> {
    Some(match register {
        0 => "c0_index",
        1 => "c0_random",
        2 => "c0_entrylo",
        4 => "c0_context",
        8 => "c0_badvaddr",
        10 => "c0_entryhi",
        12 => "c0_sr",
        13 => "c0_cause",
        14 => "c0_epc",
        15 => "c0_prid",
        _ => return None,
    })
}

/// The registers that MIPS III and MIPS32 share.
fn system_common(register: u32) -> Option<&'static str> {
    Some(match register {
        0 => "c0_index",
        1 => "c0_random",
        2 => "c0_entrylo0",
        3 => "c0_entrylo1",
        4 => "c0_context",
        5 => "c0_pagemask",
        6 => "c0_wired",
        8 => "c0_badvaddr",
        9 => "c0_count",
        10 => "c0_entryhi",
        11 => "c0_compare",
        13 => "c0_cause",
        14 => "c0_epc",
        15 => "c0_prid",
        16 => "c0_config",
        17 => "c0_lladdr",
        18 => "c0_watchlo",
        19 => "c0_watchhi",
        20 => "c0_xcontext",
        27 => "c0_cacheerr",
        28 => "c0_taglo",
        29 => "c0_taghi",
        30 => "c0_errorepc",
        _ => return None,
    })
}

fn system_3(register: u32) -> Option<&'static str> {
    match register {
        12 => Some("c0_sr"),
        26 => Some("c0_ecc"),
        _ => system_common(register),
    }
}

fn system_32(register: u32) -> Option<&'static str> {
    Some(match register {
        12 => "c0_status",
        23 => "c0_debug",
        24 => "c0_depc",
        25 => "c0_perfcnt",
        26 => "c0_errctl",
        31 => "c0_desave",
        _ => return system_common(register),
    })
}

fn select_release_1(register: u32, select: u32) -> Option<&'static str> {
    Some(match (register, select) {
        (16, 1) => "c0_config1",
        (16, 2) => "c0_config2",
        (16, 3) => "c0_config3",
        (28, 1) => "c0_datalo",
        (29, 1) => "c0_datahi",
        _ => return None,
    })
}

fn select_release_2(register: u32, select: u32) -> Option<&'static str> {
    Some(match (register, select) {
        (7, 0) => "c0_hwrena",
        (0, 1) => "c0_mvpcontrol",
        (0, 2) => "c0_mvpconf0",
        (0, 3) => "c0_mvpconf1",
        (1, 1) => "c0_vpecontrol",
        (1, 2) => "c0_vpeconf0",
        (1, 3) => "c0_vpeconf1",
        (1, 4) => "c0_yqmask",
        (1, 5) => "c0_vpeschedule",
        (1, 6) => "c0_vpeschefback",
        (2, 1) => "c0_tcstatus",
        (2, 2) => "c0_tcbind",
        (2, 3) => "c0_tcrestart",
        (2, 4) => "c0_tchalt",
        (2, 5) => "c0_tccontext",
        (2, 6) => "c0_tcschedule",
        (2, 7) => "c0_tcschefback",
        (4, 1) => "c0_contextconfig",
        (5, 1) => "c0_pagegrain",
        (6, 1) => "c0_srsconf0",
        (6, 2) => "c0_srsconf1",
        (6, 3) => "c0_srsconf2",
        (6, 4) => "c0_srsconf3",
        (6, 5) => "c0_srsconf4",
        (12, 1) => "c0_intctl",
        (12, 2) => "c0_srsctl",
        (12, 3) => "c0_srsmap",
        (15, 1) => "c0_ebase",
        (23, 1) => "c0_tracecontrol",
        (23, 2) => "c0_tracecontrol2",
        (23, 3) => "c0_usertracedata",
        (23, 4) => "c0_tracebpc",
        (28, 2) => "c0_taglo1",
        (28, 3) => "c0_datalo1",
        (28, 4) => "c0_taglo2",
        (28, 5) => "c0_datalo2",
        (28, 6) => "c0_taglo3",
        (28, 7) => "c0_datalo3",
        (29, 2) => "c0_taghi1",
        (29, 3) => "c0_datahi1",
        (29, 4) => "c0_taghi2",
        (29, 5) => "c0_datahi2",
        (29, 6) => "c0_taghi3",
        (29, 7) => "c0_datahi3",
        _ => return None,
    })
}
