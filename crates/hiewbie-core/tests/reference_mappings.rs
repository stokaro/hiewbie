#[path = "../../../tests/fixtures/reference_mapping_conformance.rs"]
mod conformance;

#[test]
fn references_require_complete_unambiguous_mappings() {
    assert_eq!(conformance::check(), 34);
}
