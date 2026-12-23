use sha2::{Digest as _, Sha256};

use super::rules::{Kind, Relation};
use super::*;

const RULES: &str = include_str!("../../../../data/magic/magic.txt");

/// Runs a small database over the bytes.
fn run(rules: &'static str, bytes: &[u8]) -> (String, Option<Limit>) {
    let (database, rejected) = Database::parse(rules);
    assert!(rejected.is_empty(), "{rejected:#?}");
    let mode = Mode {
        text_rules: false,
        looks_like_text: false,
        executable: false,
    };
    Matcher::new(&database, &mut &*bytes, mode).run()
}

#[test]
fn every_bundled_rule_is_valid() {
    let (database, rejected) = Database::parse(RULES);
    assert!(rejected.is_empty(), "{rejected:#?}");
    for rule in database.rules() {
        match rule.kind {
            Kind::Regex if rule.relation != Relation::Any => {
                assert!(rule.pattern().is_some(), "{rule:?}");
            }
            Kind::Use => {
                let name = rule.string.strip_prefix(b"^").unwrap_or(&rule.string);
                assert!(database.named(name).is_some(), "{rule:?}");
            }
            _ => {}
        }
    }
}

#[test]
fn the_bundled_rules_match_the_manifest() {
    let manifest: serde_json::Value =
        serde_json::from_str(include_str!("../../../../data/magic/manifest.json")).unwrap();
    let digest: String = Sha256::digest(RULES)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    assert_eq!(manifest["magic_txt_sha256"], digest);
}

#[test]
fn the_first_rule_selects_the_pass() {
    // The number below it does not make a text rule a binary one.
    let rules = "0\tsearch/16\tword\tfound\n>&0\tbyte\tx\t\\b, then %c\n";
    let (database, _) = Database::parse(rules);
    let rule = &database.rules()[0];
    assert!(rule.for_text && !rule.for_binary);
}

#[test]
fn rules_that_repeat_themselves_stop() {
    // An entry that starts again on the rest of the file, and one that calls
    // itself.
    let bytes = vec![b'M'; 4096];
    let (text, limit) = run("0\tbyte\t0x4d\tM\n>1\tindirect\tx\t\\b,\n", &bytes);
    assert!(text.starts_with("M,M,M"), "{text}");
    assert_eq!(limit, Some(Limit::Work));
    let (text, _) = run(
        "0\tname\tagain\n>0\tbyte\tx\tx\n>1\tuse\tagain\n0\tbyte\t0x4d\tM\n>0\tuse\tagain\n",
        &bytes,
    );
    assert!(text.starts_with("M x x"), "{text}");
}

#[test]
fn deep_calls_fit_a_small_stack() {
    let bytes = vec![b'M'; 4096];
    std::thread::Builder::new()
        .stack_size(1 << 20)
        .spawn(move || {
            run("0\tbyte\t0x4d\tM\n>1\tindirect\tx\t\\b,\n", &bytes);
            run(
                "0\tname\tagain\n>1\tuse\tagain\n0\tbyte\t0x4d\tM\n>0\tuse\tagain\n",
                &bytes,
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn too_much_work_gives_a_partial_answer() {
    // Every name calls the next one twice.
    let mut rules = String::from("0\tbyte\tx\tfound\n>0\tuse\tn0\n");
    for name in 0..40 {
        let next = name + 1;
        rules.push_str(&format!(
            "0\tname\tn{name}\n>0\tuse\tn{next}\n>0\tuse\tn{next}\n"
        ));
    }
    rules.push_str("0\tname\tn40\n>0\tbyte\tx\n");
    let (text, limit) = run(rules.leak(), b"MM");
    assert_eq!(text, "found");
    assert_eq!(limit, Some(Limit::Work));
}

struct Failing;

impl ByteSource for Failing {
    fn len(&self) -> u64 {
        1 << 20
    }

    fn read_at(&mut self, _: FileOffset, _: &mut [u8]) -> std::io::Result<usize> {
        Err(std::io::Error::other("bad sector"))
    }
}

#[test]
fn a_failed_read_is_reported() {
    let found = identify(&mut Document::new(Failing));
    assert_eq!(found.description, "data");
    let limit = found.limit.expect("the reason");
    assert!(limit.to_string().contains("bad sector"), "{limit}");
}
