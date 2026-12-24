//! Shared, bounded fuzz properties. The stable replay and libFuzzer use these
//! exact functions; only the input producer and process isolation differ.

mod addresses;
mod corpus;
mod crypt;
mod decoder;
mod edits;
mod extensions;
mod formats;
mod identify;
mod isa;
mod microcode;
mod native_encoding;
mod search;
mod source;
mod structure_edits;

#[path = "../../../tests/fixtures/a32_data_processing_conformance.rs"]
mod a32_data_processing_conformance;
#[path = "../../../tests/fixtures/a32_multiply_conformance.rs"]
mod a32_multiply_conformance;
#[path = "../../../tests/fixtures/aarch64_decode_conformance.rs"]
mod aarch64_decode_conformance;
#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[path = "../../../tests/fixtures/arm_literal_conformance.rs"]
mod arm_literal_conformance;
#[path = "../../../tests/fixtures/arm_media_conformance.rs"]
mod arm_media_conformance;
#[path = "../../../tests/fixtures/arm_mode_navigation_conformance.rs"]
mod arm_mode_navigation_conformance;
#[path = "../../../tests/fixtures/arm_neon_conformance.rs"]
mod arm_neon_conformance;
#[path = "../../../tests/fixtures/arm_pc_write_conformance.rs"]
mod arm_pc_write_conformance;
#[path = "../../../tests/fixtures/arm_profile_conformance.rs"]
mod arm_profile_conformance;
#[path = "../../../tests/fixtures/arm_system_conformance.rs"]
mod arm_system_conformance;
#[path = "../../../tests/fixtures/assembly_review_conformance.rs"]
mod assembly_review_conformance;
#[path = "../../../tests/fixtures/dos_images.rs"]
mod dos_fixture;
#[path = "../../../tests/fixtures/dos_near_slot_conformance.rs"]
mod dos_near_slot_conformance;
#[path = "../../../tests/fixtures/macho_dyld.rs"]
mod dyld_fixture;
#[path = "../../../tests/fixtures/elf_load_conformance.rs"]
mod elf_load_conformance;
#[path = "../../../tests/fixtures/macho_data_conformance.rs"]
mod macho_data_conformance;
#[path = "../../../tests/fixtures/macho_dyld_conformance.rs"]
mod macho_dyld_conformance;
#[path = "../../../tests/fixtures/macho_segment_conformance.rs"]
mod macho_segment_conformance;
#[path = "../../../tests/fixtures/native_encoding_golden.rs"]
mod native_encoding_golden;
#[path = "../../../tests/fixtures/ne_far_slot_conformance.rs"]
mod ne_far_slot_conformance;
#[path = "../../../tests/fixtures/ne_images.rs"]
mod ne_fixture;
#[path = "../../../tests/fixtures/netware_images.rs"]
mod netware_fixture;
#[path = "../../../tests/fixtures/netware_shared_conformance.rs"]
mod netware_shared_conformance;
#[path = "../../../tests/fixtures/pe_export_recovery.rs"]
mod pe_export_recovery;
#[path = "../../../tests/fixtures/pe_loader.rs"]
mod pe_loader;
#[path = "../../../tests/fixtures/reference_mapping_conformance.rs"]
mod reference_mapping_conformance;
#[path = "../../../tests/fixtures/thumb_integer_conformance.rs"]
mod thumb_integer_conformance;
#[path = "../../../tests/fixtures/x86_decode_conformance.rs"]
mod x86_decode_conformance;

pub use corpus::{Seed, seeds};
pub use native_encoding_golden::check as replay_encoding_golden;

/// The limit is also passed to libFuzzer. Larger reproductions are rejected,
/// never silently truncated into a different test case.
pub const MAX_INPUT_BYTES: usize = 4096;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Target {
    FormatsSymbols,
    Decoder,
    Addresses,
    Search,
    EditCommands,
    Crypt,
    Extensions,
    Identify,
}

impl Target {
    pub const ALL: [Self; 8] = [
        Self::FormatsSymbols,
        Self::Decoder,
        Self::Addresses,
        Self::Search,
        Self::EditCommands,
        Self::Crypt,
        Self::Extensions,
        Self::Identify,
    ];

    pub const fn name(self) -> &'static str {
        match self {
            Self::FormatsSymbols => "formats_symbols",
            Self::Decoder => "decoder",
            Self::Addresses => "addresses",
            Self::Search => "search",
            Self::EditCommands => "edit_commands",
            Self::Crypt => "crypt",
            Self::Extensions => "extensions",
            Self::Identify => "identify",
        }
    }

    pub fn parse(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|target| target.name() == name)
    }

    pub fn check(self, data: &[u8]) {
        assert!(data.len() <= MAX_INPUT_BYTES, "oversized fuzz input");
        match self {
            Self::FormatsSymbols => formats::check(data),
            Self::Decoder => decoder::check(data),
            Self::Addresses => addresses::check(data),
            Self::Search => search::check(data),
            Self::EditCommands => edits::check(data),
            Self::Crypt => crypt::check(data),
            Self::Extensions => extensions::check(data),
            Self::Identify => identify::check(data),
        }
    }
}

/// Run known-answer specifications, source-generated seeds, and bounded,
/// deterministic truncation and bit-flip regressions.
pub fn replay(target: Target) -> usize {
    let mut count = if target == Target::Decoder {
        x86_decode_conformance::check_portable_corpus()
            + x86_decode_conformance::check_x86_decode_invalidation()
            + x86_decode_conformance::check_hiew_x87_boundaries()
            + x86_decode_conformance::check_hiew_3dnow_boundaries()
            + x86_decode_conformance::check_hiew_system_boundaries()
            + x86_decode_conformance::check_hiew_invalidation_boundaries(
                corpus::symbol_fixture::pe64,
            )
            + x86_decode_conformance::check_hiew_special_register_moves()
            + x86_decode_conformance::check_hiew_predicate_boundaries()
            + x86_decode_conformance::check_hiew_fma3_boundaries()
            + x86_decode_conformance::check_hiew_avx_lane_boundaries()
            + x86_decode_conformance::check_hiew_avx_control_boundaries()
            + x86_decode_conformance::check_hiew_avx_memory_boundaries()
            + x86_decode_conformance::check_hiew_avx_move_and_conversion_boundaries()
            + x86_decode_conformance::check_hiew_avx_arithmetic_boundaries()
            + x86_decode_conformance::check_hiew_lane_operand_boundaries()
            + x86_decode_conformance::check_hiew_group_nine_boundaries()
            + x86_decode_conformance::check_hiew_rtm_boundaries()
            + x86_decode_conformance::check_hiew_crc_movbe_boundaries()
            + x86_decode_conformance::check_hiew_sse4a_vmx_boundaries()
            + x86_decode_conformance::check_hiew_sse_legacy_control_boundaries()
            + x86_decode_conformance::check_hiew_legacy_simd_map()
            + x86_decode_conformance::check_hiew_extension_boundaries()
            + x86_decode_conformance::check_hiew_sha_boundaries()
            + x86_decode_conformance::check_hiew_group_two_rows()
            + x86_decode_conformance::check_hiew_hint_boundaries()
            + x86_decode_conformance::check_hiew_packed_shift_boundaries()
            + x86_decode_conformance::check_hiew_sse42_string_boundaries()
            + x86_decode_conformance::check_hiew_bit_manipulation_boundaries()
            + x86_decode_conformance::check_legacy_mode_diagnostics()
            + x86_decode_conformance::check_branch_widths()
            + x86_decode_conformance::check_flat_branch_sources()
            + aarch64_decode_conformance::check_versioned_corpus()
            + aarch64_decode_conformance::check_assembly_words()
            + aarch64_decode_conformance::check_assembly_addresses()
            + arm_mode_navigation_conformance::check_mode_switches()
            + aarch64_decode_conformance::check_advsimd_copy_fields()
            + aarch64_decode_conformance::check_sys_aliases()
            + aarch64_decode_conformance::check_mops()
            + aarch64_decode_conformance::check_pc_relative_corpus()
            + aarch64_decode_conformance::check_compare_branch_corpus()
            + aarch64_decode_conformance::check_branch_destination_spans()
            + aarch64_decode_conformance::check_address_domain()
            + aarch64_decode_conformance::check_elf_mapping_symbols()
            + aarch64_decode_conformance::check_elf_mapping_instruction_search()
            + aarch64_decode_conformance::check_register_offset_and_prefetch()
            + arm_neon_conformance::check()
            + arm_neon_conformance::check_structure_transfers()
            + arm_neon_conformance::check_miscellaneous()
            + arm_neon_conformance::check_immediates()
            + arm_neon_conformance::check_mixed_and_permute()
            + arm_neon_conformance::check_register_transfers()
            + arm_profile_conformance::check_versions()
            + arm_profile_conformance::check_floating_point_and_system()
            + arm_profile_conformance::check_thumb_it_blocks()
            + arm_profile_conformance::check_literal_loads()
            + arm_pc_write_conformance::check()
            + arm_pc_write_conformance::check_register_exchange()
            + arm_mode_navigation_conformance::check_instruction_search()
            + arm_mode_navigation_conformance::check()
            + arm_mode_navigation_conformance::check_a32_multiply_navigation()
            + arm_mode_navigation_conformance::check_a32_media_navigation()
            + arm_mode_navigation_conformance::check_a32_bit_field_navigation()
            + arm_mode_navigation_conformance::check_a32_register_branch_navigation()
            + arm_mode_navigation_conformance::check_a32_monitor_call_navigation()
            + arm_mode_navigation_conformance::check_cp15_memory_navigation()
            + arm_mode_navigation_conformance::check_a32_preload_navigation()
            + arm_mode_navigation_conformance::check_a32_pli_navigation()
            + arm_mode_navigation_conformance::check_thumb_dual_navigation()
            + arm_mode_navigation_conformance::check_thumb_reference_history()
            + dos_near_slot_conformance::check()
            + dos_near_slot_conformance::check_com()
            + ne_far_slot_conformance::check()
            + ne_far_slot_conformance::check_near()
            + reference_mapping_conformance::check()
            + reference_mapping_conformance::check_hiew_hint_references()
            + reference_mapping_conformance::check_selection_scope()
            + reference_mapping_conformance::check_branch_navigation()
            + elf_load_conformance::check()
            + macho_segment_conformance::check()
            + macho_data_conformance::check_mapped_inline_data()
            + macho_data_conformance::check_malformed_inline_data()
            + macho_data_conformance::check_member_selection_and_edits()
            + macho_data_conformance::check_x86_boundary()
            + macho_data_conformance::check_instruction_search_data_boundaries()
            + macho_data_conformance::check_marked_branch_destination()
            + macho_data_conformance::check_x86_marked_branch_navigation()
            + macho_data_conformance::check_x86_marked_branch_references()
            + macho_dyld_conformance::check_independent_chains()
            + macho_dyld_conformance::check_malformed_chain_imports()
            + macho_dyld_conformance::check_segmented_chains()
            + macho_dyld_conformance::check_four_byte_chains()
            + macho_dyld_conformance::check_cache_chains()
            + macho_dyld_conformance::check_firmware_chains()
            + macho_dyld_conformance::check_threaded_binds()
            + netware_shared_conformance::check_packed()
            + netware_shared_conformance::check_shared()
            + netware_shared_conformance::check_file_references()
            + a32_data_processing_conformance::check_operands()
            + a32_data_processing_conformance::check_pc_writes()
            + a32_multiply_conformance::check()
            + arm_literal_conformance::check()
            + arm_literal_conformance::check_arm_transfer_zero_offsets()
            + arm_literal_conformance::check_a32_single_transfers()
            + arm_literal_conformance::check_a32_extra_transfers()
            + arm_literal_conformance::check_thumb_dual_transfers()
            + arm_literal_conformance::check_raw_arm_data_navigation()
            + arm_literal_conformance::check_arm_branch_slot_address_limit()
            + arm_media_conformance::check_a32()
            + arm_media_conformance::check_a32_bit_fields_and_wide_moves()
            + arm_media_conformance::check_t32()
            + arm_system_conformance::check()
            + arm_system_conformance::check_a32_multiple_transfers()
            + arm_system_conformance::check_exception_returns()
            + arm_system_conformance::check_return_state_stores()
            + arm_system_conformance::check_a32_literal_preload()
            + arm_system_conformance::check_a32_preload_profiles()
            + arm_system_conformance::check_exclusive_transfers()
            + arm_system_conformance::check_processor_state_changes()
            + arm_system_conformance::check_breakpoints_and_wide_hints()
            + arm_system_conformance::check_monitor_call_fields()
            + arm_system_conformance::check_thumb_monitor_call_it()
            + arm_system_conformance::check_banked_register_transfers()
            + thumb_integer_conformance::check()
            + thumb_integer_conformance::check_thumb_fetch_address_limit()
            + thumb_integer_conformance::check_thumb_link_and_pc_move()
            + thumb_integer_conformance::check_a32_fetch_address_limit()
            + assembly_review_conformance::check()
    } else if target == Target::FormatsSymbols {
        pe_export_recovery::check()
            + formats::check_pe_ordinary_import_recovery()
            + formats::check_coff_auxiliary_overrun()
            + formats::check_aarch64_ilp32_shared_slot()
    } else {
        0
    };
    for seed in seeds().into_iter().filter(|seed| seed.target == target) {
        target.check(&seed.bytes);
        count += 1;
        for length in [0, 1, 2, 3, 4, 7, 15, 31, seed.bytes.len() / 2] {
            if length < seed.bytes.len() {
                target.check(&seed.bytes[..length]);
                count += 1;
            }
        }
        for index in (0..seed.bytes.len()).step_by((seed.bytes.len() / 16).max(1)) {
            let mut changed = seed.bytes.clone();
            changed[index] ^= 0xff;
            target.check(&changed);
            count += 1;
        }
    }
    assert!(count > 0, "target has no replay corpus");
    count
}

/// Missing bytes read as zero, keeping short fuzz inputs useful and bounded.
pub(crate) fn word(data: &[u8], offset: usize) -> u64 {
    let mut value = [0; 8];
    for (destination, source) in value.iter_mut().zip(data.get(offset..).unwrap_or_default()) {
        *destination = *source;
    }
    u64::from_le_bytes(value)
}

#[cfg(test)]
mod tests {
    use super::{Target, replay};

    #[test]
    fn every_target_replays_the_portable_corpus() {
        for target in Target::ALL {
            assert!(replay(target) >= 2, "{}", target.name());
        }
    }
}
