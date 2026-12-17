#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[path = "../../../tests/fixtures/aarch64_decode_conformance.rs"]
mod conformance;

#[test]
fn aarch64_assembly_reproduces_independent_llvm_words() {
    assert_eq!(conformance::check_assembly_words(), 2951);
}

#[test]
fn aarch64_assembly_tracks_the_source_pc_in_both_elf_data_orders() {
    assert_eq!(conformance::check_assembly_addresses(), 8);
}

#[test]
fn aarch64_versioned_baseline_and_extension_vectors() {
    assert!(conformance::check_versioned_corpus() > 0);
}

#[test]
fn aarch64_advsimd_copy_checks_lane_and_vector_width_encodings() {
    assert_eq!(conformance::check_advsimd_copy_fields(), 6145);
}

#[test]
fn aarch64_branch_and_pc_relative_data_use_checked_architectural_addresses() {
    assert!(conformance::check_pc_relative_corpus() > 0);
}

#[test]
fn aarch64_compare_branch_forms_and_checked_addresses() {
    assert!(conformance::check_compare_branch_corpus() > 0);
}

#[test]
fn aarch64_branch_follow_requires_a_complete_aligned_destination() {
    assert!(conformance::check_branch_destination_spans() > 0);
}

#[test]
fn aarch64_register_offset_and_prefetch_operands_keep_encoded_fields() {
    assert_eq!(conformance::check_register_offset_and_prefetch(), 1091);
}

#[test]
fn aarch64_instruction_and_reference_sources_fit_the_raw_address_domain() {
    assert!(conformance::check_address_domain() > 0);
}

#[test]
fn aarch64_system_aliases_preserve_operands_and_other_selectors() {
    assert!(conformance::check_sys_aliases() > 0);
}

#[test]
fn aarch64_mops_reports_all_copy_and_set_forms_and_operand_constraints() {
    assert_eq!(conformance::check_mops(), 1953);
}

#[test]
fn aarch64_elf_mapping_symbols_bound_decode_navigation_and_references() {
    assert_eq!(conformance::check_elf_mapping_symbols(), 42);
}

#[test]
fn aarch64_instruction_search_skips_elf_mapping_symbol_data() {
    assert_eq!(conformance::check_elf_mapping_instruction_search(), 18);
}
