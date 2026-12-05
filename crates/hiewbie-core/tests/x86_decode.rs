#[path = "../../../tests/fixtures/x86_decode_conformance.rs"]
mod conformance;
#[path = "../../../tests/fixtures/symbol_images.rs"]
#[allow(dead_code, reason = "This test only uses the generated PE image")]
mod symbol_fixture;

#[test]
fn x86_extension_corpus_preserves_length_operands_and_bounded_truncation() {
    assert!(conformance::check_portable_corpus() > 0);
}

#[test]
fn x86_decode_and_references_refresh_after_edit_and_context_changes() {
    assert_eq!(conformance::check_x86_decode_invalidation(), 25);
}

#[test]
fn hiew_fp_comparisons_and_clmul_preserve_predicate_bytes() {
    assert_eq!(conformance::check_hiew_predicate_boundaries(), 1058);
}

#[test]
fn hiew_fma3_rows_preserve_observed_boundaries_and_portable_shapes() {
    assert_eq!(conformance::check_hiew_fma3_boundaries(), 1974);
}

#[test]
fn hiew_avx_lane_rows_preserve_observed_boundaries_and_portable_shapes() {
    assert!(conformance::check_hiew_avx_lane_boundaries() > 0);
}

#[test]
fn hiew_avx_move_and_conversion_boundaries_are_preserved() {
    assert!(conformance::check_hiew_avx_move_and_conversion_boundaries() > 0);
}

#[test]
fn hiew_avx_control_rows_preserve_boundaries_and_aligned_references() {
    assert!(conformance::check_hiew_avx_control_boundaries() > 0);
}

#[test]
fn hiew_avx_memory_rows_preserve_boundaries_and_aligned_references() {
    assert!(conformance::check_hiew_avx_memory_boundaries() > 0);
}

#[test]
fn hiew_system_rows_preserve_observed_boundaries_and_diagnostics() {
    assert_eq!(conformance::check_hiew_system_boundaries(), 673);
}

#[test]
fn hiew_invalidation_rows_preserve_following_references_and_portable_shapes() {
    assert_eq!(
        conformance::check_hiew_invalidation_boundaries(symbol_fixture::pe64),
        234
    );
}

#[test]
fn hiew_special_registers_preserve_operands_and_following_references() {
    assert_eq!(conformance::check_hiew_special_register_moves(), 461);
}

#[test]
fn hiew_3dnow_rows_preserve_full_selectors_and_truncation() {
    assert!(conformance::check_hiew_3dnow_boundaries() > 0);
}

#[test]
fn hiew_x87_rows_preserve_observed_boundaries_and_diagnostics() {
    assert!(conformance::check_hiew_x87_boundaries() > 0);
}

#[test]
fn complete_legacy_only_opcodes_are_distinct_from_unknown_in_long_mode() {
    assert!(conformance::check_legacy_mode_diagnostics() > 0);
}

#[test]
fn x86_near_branches_retain_architectural_address_width() {
    assert!(conformance::check_branch_widths() > 0);
}

#[test]
fn x86_flat_branch_sources_require_the_complete_instruction_span() {
    assert_eq!(conformance::check_flat_branch_sources(), 22);
}

#[test]
fn hiew_avx_arithmetic_boundaries_are_preserved() {
    assert!(conformance::check_hiew_avx_arithmetic_boundaries() > 0);
}

#[test]
fn hiew_bit_manipulation_boundaries_are_preserved() {
    assert!(conformance::check_hiew_bit_manipulation_boundaries() > 0);
}

#[test]
fn hiew_group_nine_boundaries_are_preserved() {
    assert!(conformance::check_hiew_group_nine_boundaries() > 0);
}

#[test]
fn hiew_rtm_rows_preserve_observed_boundaries_and_portable_abort_targets() {
    assert_eq!(conformance::check_hiew_rtm_boundaries(), 132);
}

#[test]
fn hiew_crc_movbe_rows_preserve_boundaries_and_portable_widths() {
    assert_eq!(conformance::check_hiew_crc_movbe_boundaries(), 235);
}

#[test]
fn hiew_sse4a_vmx_rows_preserve_boundaries_and_aligned_references() {
    assert_eq!(conformance::check_hiew_sse4a_vmx_boundaries(), 393);
}

#[test]
fn hiew_sse_legacy_controls_preserve_boundaries_and_aligned_references() {
    assert_eq!(conformance::check_hiew_sse_legacy_control_boundaries(), 990);
}

#[test]
fn hiew_legacy_simd_map_preserves_boundaries_and_references() {
    assert_eq!(conformance::check_hiew_legacy_simd_map(), 1756);
}

#[test]
fn hiew_extension_rows_preserve_observed_boundaries_and_aligned_references() {
    assert_eq!(conformance::check_hiew_extension_boundaries(), 561);
}

#[test]
fn hiew_sha_rows_preserve_observed_boundaries_and_portable_shapes() {
    assert_eq!(conformance::check_hiew_sha_boundaries(), 480);
}

#[test]
fn hiew_prefetch_and_long_nop_preserve_row_boundaries() {
    assert_eq!(conformance::check_hiew_hint_boundaries(), 337);
}

#[test]
fn hiew_scalar_shifts_preserve_selectors_and_aligned_references() {
    assert_eq!(conformance::check_hiew_group_two_rows(), 522);
}

#[test]
fn hiew_packed_shift_boundaries_are_preserved() {
    assert!(conformance::check_hiew_packed_shift_boundaries() > 0);
}

#[test]
fn hiew_sse42_string_boundaries_are_preserved() {
    assert!(conformance::check_hiew_sse42_string_boundaries() > 0);
}

#[test]
fn hiew_lane_operand_boundaries_are_preserved() {
    assert!(conformance::check_hiew_lane_operand_boundaries() > 0);
}
