use hiewbie_core::instructions::ArmRevision;

#[path = "../../../tests/fixtures/arm_profile_conformance.rs"]
mod conformance;

#[test]
fn arm_and_thumb_instructions_follow_the_selected_version() {
    assert!(conformance::check_versions() > 0);
}

#[test]
fn floating_point_and_system_words_match_llvm_from_their_first_version() {
    assert!(conformance::check_floating_point_and_system() > 0);
}

#[test]
fn thumb_it_blocks_take_only_the_permitted_new_instructions() {
    assert!(conformance::check_thumb_it_blocks() > 0);
}

#[test]
fn floating_point_literal_loads_name_their_slot() {
    assert!(conformance::check_literal_loads() > 0);
}

#[test]
fn versions_form_one_line_except_armv6k_and_armv6t2() {
    use ArmRevision::{V6, V6K, V6T2, V7, V8};
    for (index, &version) in ArmRevision::ALL.iter().enumerate() {
        assert_eq!(version.name().parse(), Ok(version));
        for (other_index, &other) in ArmRevision::ALL.iter().enumerate() {
            let expected = match (version, other) {
                (V6T2, V6K) => false,
                _ => other_index <= index,
            };
            assert_eq!(version.includes(other), expected, "{version} {other}");
        }
    }
    assert!(!V6K.includes(V6T2));
    assert!(V6K.includes(V6) && V6T2.includes(V6));
    assert!(V7.includes(V6K) && V7.includes(V6T2) && V8.includes(V7));
}
