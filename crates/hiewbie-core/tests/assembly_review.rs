#[path = "../../../tests/fixtures/aarch64_images.rs"]
mod aarch64_images;
#[path = "../../../tests/fixtures/assembly_review_conformance.rs"]
mod conformance;

#[test]
fn relative_patch_review_uses_the_mapped_or_raw_pc_in_each_profile() {
    assert_eq!(conformance::check(), 20);
}
