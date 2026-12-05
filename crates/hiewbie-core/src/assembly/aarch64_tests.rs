use super::*;

fn encoded(source: &str, pc: u64) -> Result<Vec<Vec<u8>>, AssemblyError> {
    assemble(
        source,
        DecodeMode::Aarch64,
        Endian::Little,
        VirtualAddress::new(pc),
        |_| None,
    )
}

#[test]
fn aarch64_assembly_reproduces_independent_llvm_words() {
    for row in include_str!("../../../../tests/fixtures/aarch64-assembly.tsv").lines() {
        if row.starts_with('#') {
            continue;
        }
        let [pc, bytes, source, _]: [&str; 4] =
            row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let pc = u64::from_str_radix(pc, 16).unwrap();
        let expected = u32::from_str_radix(bytes, 16).unwrap().to_be_bytes();
        assert_eq!(encoded(source, pc), Ok(vec![expected.to_vec()]), "{row}");
    }
}

#[test]
fn aarch64_assembly_checks_crypto_and_matrix_operands() {
    for (source, reason) in [
        (
            "sha1c q0, q1, v2.4s",
            "Unexpected AArch64 vector or predicate register class",
        ),
        (
            "sha512h q0, q1, v2.4s",
            "Unexpected AArch64 vector arrangement",
        ),
        (
            "sm3tt2b v0.4s, v1.4s, v31.h[3]",
            "requires an indexed S element",
        ),
        ("sm3tt2b v0.4s, v1.4s, v31.s[4]", "lane must be 0 through 3"),
        (
            "xar v0.2d, v1.2d, v31.2d, #0x40",
            "immediate is out of range",
        ),
        ("xar z0.d, z0.d, z31.d, #0", "rotation must be 1 through"),
        ("xar z0.h, z0.h, z31.h, #17", "rotation must be 1 through"),
        ("xar z0.d, z1.d, z31.d, #64", "must be the same Z register"),
        (
            "aese {z2.b-z5.b}, {z2.b-z5.b}, z31.q[0]",
            "aligned to its size",
        ),
        (
            "aesdimc {z0.b-z3.b}, {z4.b-z7.b}, z16.q[2]",
            "must be the same register group",
        ),
        (
            "aese {z0.b,z2.b}, {z0.b,z2.b}, z31.q[0]",
            "must be consecutive",
        ),
        (
            "aese {z30.b,z31.b}, {z30.b,z31.b}, z0.q[4]",
            "lane must be 0 through 3",
        ),
        (
            "pmlal {z0.q-z3.q}, z1.d, z2.d",
            "requires two destination registers",
        ),
        ("pmullb z0.s, z1.h, z2.h", "requires H, D or Q destinations"),
        (
            "bfmmla z0.s, z1.b, z2.h",
            "Unexpected AArch64 vector arrangement",
        ),
        (
            "smmla v0.4s, v1.16b, z2.b",
            "Unexpected AArch64 vector or predicate register class",
        ),
        (
            "fmmla v0.2d, v1.2d, v2.2d",
            "Unsupported matrix multiply register layout",
        ),
        ("ursqrte v0.8h, v1.8h", "require a 2S or 4S arrangement"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_simd_constants_and_indexed_elements() {
    for (source, reason) in [
        (
            "movi v0.2d, #0x0100000000000000",
            "each byte to be 0x00 or 0xff",
        ),
        ("movi v0.4h, #0x100", "immediate is out of range"),
        ("movi v0.4h, #1, lsl #16", "Invalid SIMD immediate shift"),
        ("bic v0.4s, #1, msl #8", "Invalid SIMD immediate shift"),
        ("mvni v0.8b, #1", "Unsupported arrangement or shift"),
        (
            "fmla v0.4h, v1.4h, v16.h[0]",
            "source register is out of range",
        ),
        ("fmla v0.2s, v1.2s, v31.s[4]", "lane is out of range"),
        (
            "fmla v0.2s, v1.2s, v31.h[3]",
            "element or group does not match",
        ),
        ("sqdmlal2 v0.4s, v1.4h, v2.h[0]", "selected source half"),
        (
            "sdot v0.4s, v1.8b, v2.4b[0]",
            "equal vector register widths",
        ),
        (
            "fcmla v0.4h, v1.4h, v31.h[2], #0x5a",
            "lane is out of range",
        ),
        ("fcmla v0.4s, v1.4s, v31.s[1], #1", "rotation must be"),
        (
            "fmlalltt v0.4s, v1.16b, v8.b[15]",
            "source register is out of range",
        ),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_simd_conversion_operands() {
    for (source, reason) in [
        ("fcvtn v0.8h, v17.4s", "selected narrow half"),
        ("fcvtn2 v0.4h, v17.4s", "selected narrow half"),
        ("fcvtl v0.2s, v17.4h", "full wide register"),
        ("fcvtxn v0.4h, v17.4s", "precision conversion widths"),
        (
            "fcvtxn s0, s17",
            "requires H from S for BFCVT or S from D for FCVTXN",
        ),
        ("bfcvtn2 v0.4s, v17.2d", "precision conversion widths"),
        (
            "fcvtn2 v0.16b, v17.8h, v31.8h",
            "Unsupported FP8 narrowing arrangement",
        ),
        ("fcvtn v0.16b, v17.8h, v31.4h", "arrangements must match"),
        (
            "f2cvtl2 v0.8h, v17.8b",
            "Unexpected AArch64 vector arrangement",
        ),
        (
            "fcvtzs v0.16b, v17.16b",
            "requires an H, S or D arrangement",
        ),
        ("scvtf v0.4h, v17.8h", "arrangements must match"),
        ("fcvtps v0.4h, v17.4h, #1", "accept a fixed-point scale"),
        ("scvtf v0.4h, v17.4h, #17t", "1 through the integer width"),
        ("ucvtf v0.2s, v17.2s, #0", "1 through the integer width"),
        ("fcvtzu v0.2d, v17.2d, #65t", "1 through the integer width"),
        ("fcvtzs v0.2d, v17.2d, 40", "Expected a #fixed-point scale"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_floating_point_simd_operands() {
    for (source, reason) in [
        ("fadd v0.4h, v1.8h, v2.4h", "arrangements must match"),
        ("fsub v0.8b, v1.8b, v2.8b", "floating-point element size"),
        (
            "fmul v0.1d, v1.1d, v2.1d",
            "Unsupported Advanced SIMD arrangement",
        ),
        (
            "fmulx s0, s1, d2",
            "matching floating-point register widths",
        ),
        (
            "famin d0, d1, d2",
            "supported vector floating-point arrangement",
        ),
        (
            "fcmle h0, h1, h2",
            "supported vector floating-point arrangement",
        ),
        ("fcmlt h0, h1, #-0.0", "requires a register or #0.0"),
        ("fcmeq v0.4h, v1.4h, #0.25", "requires a register or #0.0"),
        ("faddp h0, v1.4h", "Unexpected AArch64 vector arrangement"),
        ("fmaxv s0, v1.2s", "Expected H with 4H/8H or S with 4S"),
        ("frint32x v0.4h, v1.4h", "floating-point element size"),
        ("frint64z h0, h1", "floating-point element size"),
        ("frecpx v0.4s, v1.4s", "Unsupported scalar or vector"),
        ("fmov v0.2d, #0.0", "not encodable as an FMOV immediate"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_advanced_simd_arrangements_and_lanes() {
    for (source, reason) in [
        ("dup v0.2d, w1", "requires W for B/H/S or X for D"),
        ("dup v0.8b, wsp", "data register, not SP"),
        ("dup v0.16b, v1.b[16]", "Invalid Advanced SIMD lane index"),
        ("dup d0, v1.s[2]", "element sizes must match"),
        (
            "dup v0.1d, v1.d[1]",
            "Unsupported Advanced SIMD arrangement",
        ),
        ("ins v0.d[1], v1.s[0]", "element sizes must match"),
        ("ins v0.b[15], v1.b[-1]", "Invalid Advanced SIMD lane index"),
        ("ins v1.d[2], x0", "Invalid Advanced SIMD lane index"),
        ("umov x0, v1.s[3]", "destination width does not match"),
        ("smov w0, v1.s[3]", "destination width does not match"),
        ("smov x0, v1.d[1]", "destination width does not match"),
        ("mov w0, v1.b[15]", "destination width does not match"),
        (
            "mov v0.16b, v1.b[2]",
            "Expected a B, H, S or D element width",
        ),
        ("mov v0.8h, v1.16b", "arrangements must match"),
        (
            "and v0.4s, v1.4s, v2.4s",
            "requires an 8B or 16B arrangement",
        ),
        ("cnt v0.8b, v1.16b", "arrangements must match"),
        ("rev32 v0.4s, v1.4s", "at least two elements"),
        ("ext v0.8b, v1.8b, v2.8b, #8", "immediate is out of range"),
        (
            "ext v0.16b, v1.16b, v2.16b, #16t",
            "immediate is out of range",
        ),
        (
            "tbl v0.8b, {v31.16b, v1.16b}, v1.8b",
            "consecutive 16B registers",
        ),
        (
            "tbx v0.8b, {v31.16b-v3.16b}, v2.8b",
            "consecutive 16B registers",
        ),
        (
            "tbl v0.8b, {v0.8b}, v1.8b",
            "Unexpected AArch64 vector arrangement",
        ),
        ("zip2 v0.2s, v1.2s, v2.4h", "arrangements must match"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_simd_integer_scalar_and_vector_forms() {
    for (source, reason) in [
        (
            "mul v0.2d, v1.2d, v2.2d",
            "Unsupported Advanced SIMD element width",
        ),
        ("cmgt s0, s1, s2", "Unsupported Advanced SIMD element width"),
        (
            "pmul v0.8h, v1.8h, v2.8h",
            "Unsupported Advanced SIMD element width",
        ),
        (
            "sqrdmulh b0, b1, b2",
            "Unsupported Advanced SIMD element width",
        ),
        ("abs h0, h1", "Unsupported Advanced SIMD element width"),
        ("sqadd d0, v1.2d, v2.2d", "arrangements must match"),
        ("sqrshl v0.4h, v1.8h, v2.4h", "arrangements must match"),
        ("cmle v0.2d, v1.2d, #1", "immediate is out of range"),
        (
            "addv s0, v1.2s",
            "Invalid source arrangement or scalar result width",
        ),
        (
            "uaddlv s0, v1.4s",
            "Invalid source arrangement or scalar result width",
        ),
        (
            "saddlv d0, v1.2d",
            "Invalid source arrangement or scalar result width",
        ),
        ("addp d0, v1.4s", "requires a D destination and a 2D source"),
        ("saddlp v0.2d, v1.2s", "half as many result elements"),
        ("uadalp v0.8h, v1.8b", "half as many result elements"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_simd_widening_narrowing_and_immediate_bounds() {
    for (source, reason) in [
        ("smull v0.2d, v17.4s, v31.4s", "selected source half"),
        ("saddw2 v0.4s, v17.2s, v31.8h", "arrangements must match"),
        (
            "sqdmlal v0.8h, v17.8b, v31.8b",
            "requires H or S source elements",
        ),
        ("sqdmlsl d0, h17, h31", "double-width result"),
        (
            "pmull2 v0.1q, v17.1d, v31.2d",
            "Unexpected AArch64 vector arrangement",
        ),
        ("addhn2 v0.2s, v17.2d, v31.2d", "selected result half"),
        ("sqxtn b0, s17", "source elements twice the result width"),
        ("sshll2 v0.2d, v17.4s, #32t", "left shift must be less"),
        ("shll v0.8h, v17.8b, #7", "SHLL shift must equal"),
        ("shrn2 v0.4s, v17.2d, #33t", "right shift must be from one"),
        ("sqshrn b0, h17, #9", "right shift must be from one"),
        ("sshr d0, d17, #0", "right shift must be from one"),
        ("sshr d0, d17, #65t", "right shift must be from one"),
        ("shl b0, b17, #1", "D for non-saturating forms"),
        ("sqshl b0, b17, #8", "left shift must be less"),
        ("sli v0.4s, v17.2s, #1", "arrangements must match"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_checks_simd_structure_lists_lanes_and_post_index() {
    for (source, reason) in [
        ("ld1 v0.8b, [x3]", "registers in braces"),
        ("ld1 {v0.8b, v2.8b}, [x3]", "consecutive registers"),
        ("ld1 {v31.8b, v0.16b}, [x3]", "matching arrangements"),
        ("ld1 {v1.8b-v1.8b}, [x3]", "consecutive registers"),
        ("ld1 {v30.8b-v2.8b}, [x3]", "consecutive registers"),
        ("st2 {v31.1d, v0.1d}, [x3]", "1D is reserved"),
        ("st3 {v31.8b, v0.8b}, [x3]", "count must match"),
        ("ld2 {v31.b}[0], [x3]", "lane count must match"),
        (
            "ld2 {v31.b, v0.b}[16], [x3]",
            "Invalid SIMD structure lane index",
        ),
        ("st1 {v31.d}[2], [x3]", "Invalid SIMD structure lane index"),
        (
            "ld1r {v31.b}[0], [x3]",
            "replicate loads require one arranged vector",
        ),
        (
            "ld4r {v31.1d-v1.1d}, [x3]",
            "replicate loads require one arranged vector",
        ),
        (
            "ld1 {v31.8b}, [x3, #0]",
            "bracketed SIMD structure base register",
        ),
        (
            "ld1 {v31.8b}, [x3]!",
            "bracketed SIMD structure base register",
        ),
        (
            "ld1 {v31.8b}, [xzr]",
            "Expected a 64-bit address register or SP",
        ),
        (
            "ld1 {v31.8b}, [x3], w4",
            "post-index requires a numbered X register",
        ),
        (
            "st1 {v31.8b}, [x3], xzr",
            "post-index requires a numbered X register",
        ),
        (
            "ld1 {v31.2d-v2.2d}, [sp], #32t",
            "must equal the bytes transferred",
        ),
        (
            "ld3 {v30.b-v0.b}[15], [sp], #24t",
            "must equal the bytes transferred",
        ),
        (
            "ld4r {v31.1d-v2.1d}, [x24], #64t",
            "must equal the bytes transferred",
        ),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_reproduces_named_system_operation_fixtures() {
    let single = include_str!("../../../../tests/fixtures/aarch64-sys.tsv");
    for row in single.lines().filter(|row| !row.starts_with('#')) {
        let [bytes, _, text]: [&str; 3] = row.split('\t').collect::<Vec<_>>().try_into().unwrap();
        let expected = u32::from_str_radix(bytes, 16).unwrap().to_be_bytes();
        assert_eq!(encoded(text, 0x1000), Ok(vec![expected.to_vec()]), "{row}");
    }

    for fixture in [
        include_str!("../../../../tests/fixtures/aarch64-sysinstr128.tsv"),
        include_str!("../../../../tests/fixtures/aarch64-sysreg128.tsv"),
    ] {
        for row in fixture.lines().filter(|row| !row.starts_with('#')) {
            let [_, bytes, _, text]: [&str; 4] =
                row.split('\t').collect::<Vec<_>>().try_into().unwrap();
            if !matches!(
                text.split_ascii_whitespace().next(),
                Some("tlbip" | "sysp" | "mrrs" | "msrr")
            ) {
                continue;
            }
            let expected = u32::from_str_radix(bytes, 16).unwrap().to_be_bytes();
            assert_eq!(encoded(text, 0x1000), Ok(vec![expected.to_vec()]), "{row}");
        }
    }
}

#[test]
fn aarch64_assembly_reproduces_lse_and_lsui_fixtures() {
    for fixture in [
        include_str!("../../../../tests/fixtures/aarch64-ordered-memory.tsv"),
        include_str!("../../../../tests/fixtures/aarch64-lsui-atomics.tsv"),
    ] {
        for row in fixture.lines().filter(|row| !row.starts_with('#')) {
            let [family, bytes, source, expected]: [&str; 4] =
                row.split('\t').collect::<Vec<_>>().try_into().unwrap();
            if !matches!(
                family,
                "lse" | "lse128" | "a64-lsui-cas" | "a64-lsui-rmw" | "a64-lsui-exclusive"
            ) || source.starts_with(".inst")
                || matches!(expected, "unknown" | "invalid" | "-")
                || expected.contains(';')
            {
                continue;
            }
            let bytes = u32::from_str_radix(bytes, 16).unwrap().to_be_bytes();
            assert_eq!(encoded(source, 0x1000), Ok(vec![bytes.to_vec()]), "{row}");
            assert_eq!(encoded(expected, 0x1000), Ok(vec![bytes.to_vec()]), "{row}");
        }
    }
}

#[test]
fn aarch64_assembly_checks_atomic_operands_and_register_pairs() {
    for (source, reason) in [
        ("ldaddb x1, x2, [x3]", "require W registers"),
        ("swpalh w1, x2, [x3]", "widths must match"),
        ("ldclral x1, x2, [x3, #0]", "no displacement or writeback"),
        ("ldclral x1, x2, [x3]!", "no displacement or writeback"),
        ("staddl w1, [xzr]", "64-bit address register or SP"),
        ("ldsetal sp, x0, [x1]", "data register, not SP"),
        ("ldeorala x0, x1, [x2]", "Illegal instruction"),
        ("stuminab w0, [x2]", "Illegal instruction"),
        ("swpph w1, w2, [sp]", "Illegal instruction"),
        ("caspb w0, w1, w2, w3, [sp]", "Illegal instruction"),
        (
            "caspt x1, x2, x30, xzr, [sp]",
            "even register and its successor",
        ),
        (
            "casp x2, x3, x30, x0, [sp]",
            "even register and its successor",
        ),
        ("casp x2, w3, x30, xzr, [sp]", "widths must match"),
        ("casp x2, x3, x30, [sp]", "Wrong number"),
        ("casalt w0, w1, [sp]", "requires X registers"),
        ("ldclrpal x0, x0, [sp]", "requires distinct data registers"),
        ("ldsetp xzr, x0, [sp]", "requires numbered X registers"),
        ("swpp w0, w1, [sp]", "requires numbered X registers"),
        ("ldteor x0, x1, [sp]", "Illegal instruction"),
        ("sttadda x0, [sp]", "Illegal instruction"),
        ("ldtxr x1, [sp, #1]", "no displacement or writeback"),
        (
            "stltxr w3, x3, [sp]",
            "status overlaps a source or base register",
        ),
        (
            "sttxr w29, w3, [x29]",
            "status overlaps a source or base register",
        ),
        (
            "stltxr wzr, xzr, [sp]",
            "status overlaps a source or base register",
        ),
        ("sttxr x9, x3, [sp]", "status requires a W register"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_system_assembly_checks_operand_widths_and_roles() {
    for (source, reason) in [
        ("sys #8, c1, c2, #0", "immediate is out of range"),
        ("sys #0, c1, c2, #-1", "immediate is out of range"),
        (
            "sysl x0, #0, c16, c0, #0",
            "register number is out of range",
        ),
        ("sys #0, c1, x2, #0", "control register C0 through C15"),
        ("sys #0, c1, c2, #0, w7", "Expected an X register"),
        ("mrs sp, fpcr", "data register, not SP"),
        ("msr currentel, x0", "read-only"),
        ("msr icc_iar0_el1, x0", "read-only"),
        ("mrs x0, icc_eoir0_el1", "write-only"),
        ("msr icc_hppir0_el1, x0", "read-only"),
        ("mrs x0, icc_dir_el1", "write-only"),
        ("msr icc_rpr_el1, x0", "read-only"),
        ("mrs x0, icc_sgi1r_el1", "write-only"),
        ("mrs x0, icc_asgi1r_el1", "write-only"),
        ("mrs x0, icc_sgi0r_el1", "write-only"),
        ("msr icc_iar1_el1, x0", "read-only"),
        ("mrs x0, icc_eoir1_el1", "write-only"),
        ("msr icc_hppir1_el1, x0", "read-only"),
        ("mrs x0, pmswinc_el0", "write-only"),
        ("msr pmceid0_el0, x0", "read-only"),
        ("msr pmceid1_el0, x0", "read-only"),
        ("msr ich_vtr_el2, x0", "read-only"),
        ("msr ich_misr_el2, x0", "read-only"),
        ("msr ich_eisr_el2, x0", "read-only"),
        ("msr ich_elrsr_el2, x0", "read-only"),
        ("msr midr_el1, x0", "read-only"),
        ("msr cntpct_el0, x0", "read-only"),
        ("msr mpidr_el1, x0", "read-only"),
        ("msr dbgdtrrx_el0, x0", "read-only"),
        ("mrs x0, dbgdtrtx_el0", "write-only"),
        ("mrs x0, oslar_el1", "write-only"),
        (
            "mrrs x0, x1, mair_el1",
            "Unqualified AArch64 system register",
        ),
        ("mrs x0, s1_0_c0_c0_0", "op0 must be 2 or 3"),
        ("mrs x0, s3_0_c0_c0_8", "register number is out of range"),
        ("mrrs xzr, xzr, ttbr0_el1", "even X register"),
        ("mrrs x30, x0, ttbr0_el1", "and its successor"),
        ("msrr ttbr0_el1, x1, x2", "even X register"),
        ("msrr fpcr, x0, x1", "Unqualified AArch64 system register"),
        ("sysp #0, c1, c2, #0, x2", "Wrong number"),
        ("sysp #0, c1, c2, #0, xzr, x0", "or xzr, xzr"),
        ("tlbip vae1is, x0, x2", "and its successor"),
        ("tlbip vmalle1is, x0, x1", "Unqualified AArch64 TLBIP"),
        ("tlbi paallnxs", "Unqualified AArch64 system operation"),
        ("tlbi vae1is", "Register operand does not match"),
        ("ic ialluis, xzr", "Register operand does not match"),
        ("gcsss1", "Register operand does not match"),
        ("msr allint, #2", "immediate is out of range"),
        ("msr daifset, #16t", "immediate is out of range"),
        ("msr nzcv, #0", "Unqualified AArch64 PSTATE"),
        ("hint #128t", "immediate is out of range"),
        ("chkfeat x0", "Invalid AArch64 HINT alias operands"),
        ("isb ish", "ISB requires SY"),
        ("dmb synxs", "Unknown AArch64 barrier option"),
        ("udf #65536t", "immediate is out of range"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_names_resolve_at_distinct_addresses_and_decode_back() {
    let target = VirtualAddress::new(0x0001_4000_4234);
    let code = |source, pc| {
        assemble(
            source,
            DecodeMode::Aarch64,
            Endian::Little,
            VirtualAddress::new(pc),
            |name| (name == "PageTarget").then_some(target),
        )
    };
    for (pc, bytes) in [
        (0x0001_4000_1ff8, [0x01, 0x00, 0x00, 0xf0]),
        (0x0001_4000_2004, [0x01, 0x00, 0x00, 0xd0]),
    ] {
        let output = code("ADRP X1, @PageTarget", pc).unwrap();
        assert_eq!(output, vec![bytes.to_vec()]);
        let row = crate::instructions::decode_one(
            &output[0],
            VirtualAddress::new(pc),
            DecodeMode::Aarch64,
            Endian::Little,
        )
        .unwrap();
        assert_eq!(
            row.address_operand,
            Some(crate::instructions::AddressOperand::Literal(
                VirtualAddress::new(0x0001_4000_4000)
            ))
        );
    }
    assert_eq!(
        code("ldr q9, @PageTarget-4", 0x0001_4000_4224),
        Ok(vec![vec![0x69, 0, 0, 0x9c]])
    );
    assert_eq!(
        code("adrp x1, @pagetarget", 0x1000),
        Err(AssemblyError::UnresolvedSymbol("pagetarget".into()))
    );
}

#[test]
fn aarch64_synchronization_rejects_unencodable_or_unpredictable_operands() {
    for (source, reason) in [
        ("ldaxrb x0, [x1]", "require a W register"),
        ("stlrh x0, [x1]", "require a W register"),
        ("ldxp x0, w1, [x2]", "widths must match"),
        ("ldaxp w1, w1, [x0]", "distinct destination registers"),
        ("ldxp xzr, xzr, [sp]", "distinct destination registers"),
        ("stxr x0, x1, [x2]", "status requires a W register"),
        ("stlxr w1, x1, [sp]", "status overlaps"),
        ("stxr wzr, xzr, [sp]", "status overlaps"),
        ("stxr w1, w2, [x1]", "status overlaps"),
        ("stlxp w9, x8, x10, [x9]", "status overlaps"),
        ("stxp w3, w1, w3, [sp]", "status overlaps"),
        ("ldar x0, [x1, #1]", "no displacement or writeback"),
        ("stlr x0, [x1, #0]!", "no displacement or writeback"),
        ("ldxr x0, [x1, x2]", "no displacement or writeback"),
        ("ldar sp, [x0]", "data register, not SP"),
        ("ldxr w0, [w1]", "64-bit address register or SP"),
        ("ldxr x0, [xzr]", "64-bit address register or SP"),
        ("stxr w0, x1, [x2], #0", "Wrong number"),
        ("clrex #0x10", "immediate is out of range"),
        ("clrex #-1", "immediate is out of range"),
        ("wfi #0", "Wrong number"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_memory_assembly_checks_registers_offsets_and_prefetch_allocation() {
    for (source, reason) in [
        ("ldp b0, b1, [x2]", "require S, D, or Q"),
        ("stnp h0, h1, [x2]", "require S, D, or Q"),
        ("strb b0, [x1]", "require a W register"),
        ("ldtr h0, [x1]", "require a W or X register"),
        (
            "str h0, [x1, #8192t]",
            "signed displacement is out of range",
        ),
        ("ldr h0, [x1, x2, lsl #2]", "Address shift must match"),
        ("ldr b0, [x1, w2, uxtw #1]", "Address shift must match"),
        ("ldr b0, [x1, x2, uxtw]", "index width do not match"),
        ("ldur b0, [x1, x2]", "require a signed immediate"),
        ("stur h0, [x1, #2]!", "do not allow writeback"),
        ("ldrsb s1, [x2]", "require a W or X register"),
        ("ldrsh w1, [x1, #2]!", "Writeback address overlaps"),
        ("ldrsh w1, [x2, w3, sxtw #2]", "Address shift must match"),
        (
            "ldursb w1, [x2], #1",
            "Unscaled mnemonics do not allow writeback",
        ),
        ("ldtrsw w1, [sp]", "require an X register"),
        (
            "ldtr d0, [sp]",
            "Unprivileged transfers require a W or X register",
        ),
        ("ldtr w1, [x2, x3]", "require a signed immediate"),
        (
            "sttrb w0, [sp, #1]!",
            "Unprivileged mnemonics do not allow writeback",
        ),
        ("sttrh x0, [x1]", "require a W register"),
        (
            "ldtr w1, [sp, #256t]",
            "signed displacement is out of range",
        ),
        (
            "ldtrsh w1, [sp, #-257t]",
            "signed displacement is out of range",
        ),
        ("ldpsw w1, w2, [x0]", "LDPSW requires two X registers"),
        ("ldpsw x1, x1, [sp]", "distinct load destinations"),
        ("ldpsw x1, x2, [x2, #4]!", "Writeback address overlaps"),
        (
            "ldpsw x1, x2, [sp, #256t]",
            "signed displacement is out of range",
        ),
        ("ldnp s1, s1, [sp]", "distinct load destinations"),
        ("ldnp q1, d2, [sp]", "matching widths"),
        (
            "ldnp w1, w2, [sp, #4]!",
            "Non-temporal pairs do not allow writeback",
        ),
        (
            "stnp x1, x2, [sp], #8",
            "Non-temporal pairs do not allow writeback",
        ),
        ("stnp q1, q2, [sp, #4]", "displacement is unaligned"),
        ("prfm #24t, [x1, x2]", "use the RPRFM encoding"),
        ("prfm ir, [sp, #7]", "Unknown AArch64 prefetch operation"),
        ("prfum ir, [sp]", "Unknown AArch64 prefetch operation"),
        (
            "prfum pldl1keep, [sp, x0]",
            "Prefetch requires a valid offset",
        ),
        (
            "prfm pldl1keep, [sp, #4]!",
            "Prefetch requires a valid offset",
        ),
        ("rprfm #64t, x1, [sp]", "immediate is out of range"),
        ("rprfm pstkeep, w0, [sp]", "requires an X range register"),
        ("rprfm pstkeep, x1, [xzr]", "64-bit address register or SP"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_integer_assembly_checks_register_classes_and_immediate_ranges() {
    for (source, reason) in [
        ("neg sp, x1", "data register, not SP"),
        ("negs x1, x2, ror #1", "Unsupported shift"),
        ("mvn w1, w2, lsl #32t", "Shift exceeds"),
        ("mvn x1, #0", "Expected an X or W register"),
        (
            "orn w1, w2, #0x100000000",
            "Immediate exceeds the selected register width",
        ),
        (
            "bic x0, x1, #0xffffffffffffffff",
            "not an AArch64 logical bitmask",
        ),
        ("eon x1, x2, w3", "register widths must match"),
        ("lslv x1, x2, #1", "Variable shifts require a register"),
        ("asrv x1, x2, w3", "register widths must match"),
        ("rev32 w1, w2", "REV32 and REV64 require X registers"),
        ("rev64 w1, w2", "REV32 and REV64 require X registers"),
        ("rbit w1, x2", "register widths must match"),
        ("smulh x1, w2, x3", "Expected an X register"),
        ("smaddl x1, x2, w3, x4", "Expected a W register"),
        ("umsubl x1, w2, w3, w4", "Expected an X register"),
        ("umull x1, w2, w3, x4", "Wrong number"),
        ("crc32b w1, w2, x3", "Expected a W register"),
        ("crc32cx x1, w2, x3", "Expected a W register"),
        ("crc32x w1, w2, w3", "Expected an X register"),
        ("smax w1, w2, #128t", "signed displacement is out of range"),
        ("smin x1, x2, #-129t", "signed displacement is out of range"),
        ("umax w1, w2, #256t", "immediate is out of range"),
        ("umin w1, w2, #-1", "immediate is out of range"),
        ("umin w1, w2, x3", "register widths must match"),
        ("add w0, w1, x2, uxtx", "extension or shift does not match"),
        (
            "add w0, w1, w2, sxtx #5",
            "extension or shift does not match",
        ),
        ("add x0, x1, w2, uxtx", "extension or shift does not match"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_scalar_float_assembly_rejects_unencodable_operands() {
    for (source, reason) in [
        ("fneg s0, d0", "matching H, S or D"),
        ("frintn q0, q1", "Expected an H, S or D"),
        ("fminnm d0, d1, d32", "register number is out of range"),
        ("fnmadd h0, h1, h2, s3", "matching H, S or D"),
        ("fmadd s0, s1, s2", "Wrong number"),
        ("fcmp s0, #1.0", "or #0.0"),
        ("fcmpe d0, #-0.0", "or #0.0"),
        ("fccmp d0, d1, #16t, ne", "immediate is out of range"),
        ("fccmpe h0, h1, #-1, eq", "immediate is out of range"),
        ("fcsel d0, d1, d2, zz", "Invalid AArch64 condition"),
        ("fcvt d0, d1", "requires different scalar"),
        ("fmov x0, #1.0", "Expected an H, S or D"),
        ("fmov s0, #0.0", "not encodable"),
        ("fmov h0, #0.123", "not encodable"),
        ("fmov d0, #32.0", "not encodable"),
        ("fmov d0, #1.0001", "not encodable"),
        ("fmov d0, #nan", "not encodable"),
        ("fmov d0, #0x1", "Expected a decimal"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_scalar_conversions_validate_register_roles_and_fixed_point_scales() {
    for (source, reason) in [
        ("fcvtns sp, d0", "data register, not SP"),
        ("ucvtf h0, wsp", "data register, not SP"),
        ("scvtf h0, h1, #17t", "scale must be 1 through"),
        ("fcvtzs w0, d0, #33t", "scale must be 1 through"),
        ("fcvtzu x0, h0, #65t", "scale must be 1 through"),
        ("scvtf d0, x9, #0", "scale must be 1 through"),
        ("scvtf d0, x9, #64", "scale must be 1 through"),
        ("ucvtf d0, d1, 4", "Expected a #fixed-point scale"),
        ("fcvtps d0, h1, #1", "Only SCVTF, UCVTF, FCVTZS and FCVTZU"),
        (
            "fcvtzs s0, d1, #1",
            "requires matching scalar register widths",
        ),
        ("fcvtms h31, s1", "requires an S or D integer register"),
        ("ucvtf d0, h31", "requires an S or D integer register"),
        ("fcvtns x31, s0", "register number is out of range"),
        ("fmov w0, d0", "requires W with S"),
        ("fmov d0, w0", "requires W with S"),
        ("fmov v31.d[0], x30", "requires Vn.D[1] and X"),
        ("fmov w0, v2.d[1]", "requires Vn.D[1] and X"),
        ("fmov sp, v0.d[1]", "data register, not SP"),
        ("fjcvtzs x0, d0", "requires a W destination and D source"),
        ("fjcvtzs w0, s0", "requires a W destination and D source"),
    ] {
        let error = encoded(source, 0x1000).unwrap_err();
        assert!(error.to_string().contains(reason), "{source}: {error}");
    }
}

#[test]
fn aarch64_assembly_diagnoses_address_register_and_shape_boundaries() {
    for (source, pc) in [
        ("adr x0, 201000", 0x1000), // no ADRP+ADD expansion
        ("adr x0, 0", 0x100004),
        ("adrp x0, 0", 0x1_0000_1000),
        ("adrp x0, 0x100000000", 0),
        ("b FFFFFFFFFFFFFFFC", 0),
        ("b 0", u64::MAX - 3),
        ("b 2001", 0x1000),
        ("ldr x0, 1001", 0x1000),
        ("ldr q9, 101000", 0x1000),
        ("ldr q9, 0", 0x100004),
        ("nop", 0x1001),
        ("tbz w0, #20, 1000", 0x1000),
        ("movk w0, #1, lsl #20", 0x1000),
        ("stp q1, q2, [sp, #8]", 0x1000),
        ("ldraa x1, [x2, #7]", 0x1000),
        ("ld1d {z1.d}, p0/z, [x0, #8, mul vl]", 0x1000),
        ("ccmp x0, #0x20, #0xf, eq", 0x1000),
        ("ccmn x0, x1, #0x10, eq", 0x1000),
        ("ubfm w0, w1, #0x20, #1", 0x1000),
        ("sbfm x0, x1, #1, #0x40", 0x1000),
        ("bfi x3, x1, #0x3c, #5", 0x1000),
        ("ubfx w0, w1, #0x1f, #2", 0x1000),
        ("sbfiz w0, w1, #1, #0", 0x1000),
        ("extr w0, w1, w2, #0x20", 0x1000),
    ] {
        assert!(
            matches!(encoded(source, pc), Err(AssemblyError::OutOfRange(_))),
            "{source}: {:?}",
            encoded(source, pc)
        );
    }
    assert_eq!(
        encoded("ldr x0, FFFFFFFFFFFFFFF8", u64::MAX - 3),
        Ok(vec![vec![0xe0, 0xff, 0xff, 0x58]])
    );
    assert_eq!(
        encoded("adr x0, FFFFFFFFFFFFFFFF", u64::MAX - 3),
        Ok(vec![vec![0x00, 0x00, 0x00, 0x70]])
    );
    for source in [
        "ldr w32, 1008",
        "ldrsw w1, 1008",
        "ldr b0, 1008",
        "adr w0, 1000",
        "ldp x0, w1, [x3]",
        "ldr xzr, [xzr]",
        "ldr x1, [x1, #8]!",
        "ldur x1, [x2, x3]",
        "ldr x1, [x2, w3]",
        "ldr x1, [x2, #8], #8",
        "mov xzr, sp",
        "add x0, x1, w2",
        "fadd d0, s1, d2",
        "ld1w {z0.d}, p1/z, [x3]",
        "ld1w {z0.s}, p8/z, [x3]",
        "ld1w {z0.s}, p1/m, [x3]",
        "eor3 z0.d, z1.d, z2.d, z3.d",
        "sqxtnb z1.s, z2.h",
        "prfm bogus, 1008",
        "msr cntvct_el0, x0",
        "adc x0, sp, x1",
        "sbc w0, w1, x2",
        "ngc x0, x1, x2",
        "csel x0, x1, x2, bogus",
        "csel x0, x1, w2, le",
        "cinc x0, x1, al",
        "cset w4, nv",
        "ccmn w0, x1, #1, eq",
        "ubfm x0, w1, #1, #2",
        "bfm x0, sp, #1, #2",
        "sxtw w0, w1",
        "sxth x0, x1",
        "smopa za0.s, p0/m, p0/m, z0.s, z0.s",
        "mov x0, #0x1122334455667788",
        "and x0, x1, #0x123456",
        ".word 0",
        "nop\nret",
        "nop: nop",
        "add x0,, x2",
        "ldr x1, [[x2]]",
    ] {
        assert!(encoded(source, 0x1000).is_err(), "{source}");
    }
    assert_eq!(
        encoded(&" ".repeat(MAX_SOURCE_BYTES + 1), 0),
        Err(AssemblyError::SourceLimit)
    );
    assert_eq!(
        assemble(
            "nop",
            DecodeMode::Aarch64,
            Endian::Big,
            VirtualAddress::new(0),
            |_| None
        ),
        Err(AssemblyError::UnsupportedProfile)
    );
}
