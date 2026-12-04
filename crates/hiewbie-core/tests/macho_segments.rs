#[path = "../../../tests/fixtures/macho_segment_conformance.rs"]
mod conformance;

#[test]
fn damaged_macho_segment_commands_keep_independent_mappings_and_references() {
    assert_eq!(conformance::check(), 8);
}
