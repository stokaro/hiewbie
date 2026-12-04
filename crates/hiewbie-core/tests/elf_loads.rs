#[path = "../../../tests/fixtures/elf_load_conformance.rs"]
mod conformance;

#[test]
fn damaged_elf_loads_preserve_only_independent_mappings_and_bound_references() {
    assert_eq!(conformance::check(), 4);
}
