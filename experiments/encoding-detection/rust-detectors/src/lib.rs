#[cfg(feature = "measure")]
pub mod measure;
#[cfg(feature = "policy")]
pub mod policy;

pub const MAX_SAMPLE_BYTES: usize = 65_536;

#[cfg(feature = "chardetng")]
pub fn guess_chardetng(bytes: &[u8], complete_sample: bool) -> &'static str {
    use chardetng::{EncodingDetector, Iso2022JpDetection, Utf8Detection};

    let mut detector = EncodingDetector::new(Iso2022JpDetection::Allow);
    detector.feed(bytes, complete_sample);
    detector.guess(None, Utf8Detection::Allow).name()
}
