#[path = "../../../tests/fixtures/arm_literal_conformance.rs"]
mod conformance;

#[test]
fn arm_literal_loads_share_decode_and_reference_addresses() {
    assert_eq!(conformance::check(), 126);
}
