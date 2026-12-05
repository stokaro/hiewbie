#[path = "../../../tests/fixtures/pe_export_recovery.rs"]
mod conformance;
#[path = "../../../tests/fixtures/pe_loader.rs"]
mod pe_loader;

#[test]
fn malformed_forwarders_keep_address_records_and_independent_symbols() {
    assert_eq!(conformance::check(), 4);
}
