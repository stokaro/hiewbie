//! End-to-end NES cartridge inspection, extraction and failure replay through
//! the packaged plugin.

use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

use serde_json::Value;

#[path = "../../../tests/fixtures/nes_images.rs"]
mod nes;

const PROFILE: &str = include_str!("../../../tests/fixtures/nes-assets.json");

/// A folder with one cartridge and its profile, and the settings of nobody.
struct Bench {
    dir: tempfile::TempDir,
    image: Vec<u8>,
}

impl Bench {
    fn new(image: Vec<u8>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("input.nes"), &image).unwrap();
        fs::write(dir.path().join("assets.json"), PROFILE).unwrap();
        Self { dir, image }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn run(&self, args: &[&str]) -> Output {
        let plugin = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../plugins/nes-cartridge/nes-cartridge.hxe");
        let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .current_dir(self.dir.path())
            .env("XDG_CONFIG_HOME", self.dir.path())
            .env("XDG_STATE_HOME", self.dir.path())
            .env("APPDATA", self.dir.path())
            .env("LOCALAPPDATA", self.dir.path())
            .arg("--run-extension")
            .arg(&plugin)
            .args(args)
            .arg("input.nes")
            .output()
            .unwrap();
        assert_eq!(fs::read(self.path("input.nes")).unwrap(), self.image);
        output
    }

    /// The text of an answer.
    fn text(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        String::from_utf8(output.stdout).unwrap()
    }

    /// Why the plugin or the host refused. Nothing reaches the output.
    fn refusal(&self, args: &[&str]) -> String {
        let output = self.run(args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        stderr(&output)
    }

    /// The bytes that a query writes to a new file.
    fn bytes(&self, args: &[&str]) -> Vec<u8> {
        let path = self.path("output.bin");
        let output = self.run(&[args, &["--extension-output", "output.bin"]].concat());
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        let bytes = fs::read(&path).unwrap();
        fs::remove_file(path).unwrap();
        bytes
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

const ASSETS: [&str; 2] = ["--extension-argument", "profile=assets.json"];

/// The arguments of a query, with the profile of the fixture.
fn with_assets(query: &str) -> [&str; 4] {
    [ASSETS[0], ASSETS[1], "--extension-argument", query]
}

fn ask(query: &str) -> [&str; 2] {
    ["--extension-argument", query]
}

#[test]
fn a_query_reports_the_header_a_tile_and_the_profile_resources() {
    let bench = Bench::new(nes::homebrew());
    let text = bench.text(&with_assets("query=header cpu=C100 ppu=0000 tile=0"));
    for expected in [
        "NES 2.0",
        "NROM fixed/mirrored",
        "Reset vector FO 800C -> CPU $C100",
        "CPU $C100: bank 1 -> FO 4110",
        "CHR tile 0 in physical bank 0",
        "11112222",
        "nametable and attributes",
        "Analyst preview palette: #101010 #5078F0 #F0A028 #FAFAFA",
        "Raw text: HELLO",
    ] {
        assert!(text.contains(expected), "{expected}: {text}");
    }
    assert_eq!(
        bench.bytes(&with_assets("query=extract=message")),
        b"HELLO\0"
    );
}

#[test]
fn a_disassembly_uses_the_same_qualified_cpu_mapping() {
    let bench = Bench::new(nes::homebrew());
    let text = bench.text(&ask("query=disasm=C100"));
    assert!(text.contains("CPU $C100 FO 4110 78       SEI"), "{text}");
    assert!(text.contains("JMP $C100 -> FO 4110 (Fixed)"), "{text}");

    let ux = Bench::new(nes::uxrom(3));
    let refusal = ux.refusal(&ask("query=disasm=8000"));
    assert!(refusal.contains("no qualified PRG backing"), "{refusal}");
}

#[test]
fn bank_selection_is_explicit_and_unqualified_failures_are_reported() {
    let ux = Bench::new(nes::uxrom(3));
    let text = ux.text(&ask("query=header cpu=8000"));
    assert!(text.contains("unavailable (Unresolved)"), "{text}");
    let text = ux.text(&["--bank", "0:1", "--extension-argument", "query=cpu=8000"]);
    assert!(text.contains("CPU $8000: bank 1 -> FO 4010"), "{text}");
    let refusal = ux.refusal(&["--bank", "0:3"]);
    assert!(refusal.contains("has banks 0 to 2"), "{refusal}");
    let refusal = ux.refusal(&ask("query=tile=0"));
    assert!(refusal.contains("CHR bank is incomplete"), "{refusal}");

    let cn = Bench::new(nes::cnrom(2));
    let text = cn.text(&ask("query=ppu=0000"));
    assert!(text.contains("unavailable (Unresolved)"), "{text}");
    let refusal = cn.refusal(&ask("query=tile=0"));
    assert!(refusal.contains("elect a CNROM CHR bank"), "{refusal}");
    let text = cn.text(&["--bank", "0:1", "--extension-argument", "query=ppu=0000"]);
    assert!(text.contains("PPU $0000: bank 1"), "{text}");
    assert_eq!(
        cn.bytes(&[
            "--bank",
            "0:1",
            "--extension-argument",
            "query=tile-bytes=511"
        ]),
        [1; 16]
    );
}

#[test]
fn malicious_or_incomplete_profiles_fail_without_output_or_writes() {
    let bench = Bench::new(nes::homebrew());
    fs::write(bench.path("assets.json"), "x".repeat(65_537)).unwrap();
    let refusal = bench.refusal(&ASSETS);
    assert!(refusal.contains("64 KiB"), "{refusal}");
    let wrong = PROFILE.replace("\"prg_bank\":1", "\"prg_bank\":9");
    assert_ne!(wrong, PROFILE);
    fs::write(bench.path("assets.json"), wrong).unwrap();
    bench.refusal(&ASSETS);
}

#[test]
fn structured_records_and_exports_use_identical_profile_and_mapping() {
    let image = nes::homebrew();
    let bench = Bench::new(image.clone());
    let json = bench.bytes(&with_assets("query=json tile=0 disasm=C100"));
    let json: Value = serde_json::from_slice(&json).unwrap();
    assert_eq!(json["schema"], 1);
    assert_eq!(json["cartridge"]["version"], "nes2");
    assert_eq!(json["cartridge"]["profile"], "nrom");
    assert_eq!(json["tile"]["logical"], 0x8010);
    assert_eq!(json["disassembly"][0]["instruction"]["text"], "SEI");
    assert_eq!(json["profile"]["identity"]["marker_bank"], 1);
    assert_eq!(json["windows"][0]["status"], "fixed");
    let records = json["records"].as_array().unwrap();
    let find = |name| records.iter().find(|record| record["id"] == name).unwrap();
    assert_eq!(find("nes.pointer.pointers.2")["target"]["file"], 0x4c10);
    assert_eq!(find("nes.pointer.pointers.2")["source"]["raw"], 0x4c34);
    assert_eq!(find("nes.vector.reset")["source"]["logical"], 0x800c);
    assert_eq!(
        find("nes.resource.runs")["resource"]["kind"]["type"],
        "rle_pairs"
    );

    assert_eq!(bench.bytes(&with_assets("query=decoded=runs")), b"AAABBC");
    assert_eq!(
        bench.bytes(&with_assets("query=extract=runs")),
        image[0x4610..0x4616]
    );
    let chr = nes::HEADER + 2 * nes::PRG_BANK;
    assert_eq!(
        bench.bytes(&ask("query=tile-bytes=0")),
        image[chr..chr + 16]
    );
    for query in [
        "query=json tile-bytes=0",
        "query=tile-bytes=512",
        "query=decoded=message",
        "query=extract=none",
        "query=cpu=10000",
        "query=what",
    ] {
        bench.refusal(&with_assets(query));
    }
}

#[test]
fn the_index_uses_checked_records_and_the_requested_context() {
    let rows = |bench: &Bench, args: &[&str]| {
        let text = bench.text(&[&["--json"], args].concat());
        let report: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(report["extension"]["id"], "nes-cartridge");
        assert!(report["proposed_edit"].is_null());
        report["view"].as_array().unwrap().clone()
    };
    let nrom = rows(&Bench::new(nes::homebrew()), &ASSETS);
    let row = |needle: &str| {
        nrom.iter()
            .find(|row| row["text"].as_str().unwrap().contains(needle))
            .unwrap()
    };
    assert_eq!(row("PRG bank 1")["target"]["offset"], "16400");
    assert_eq!(row("Asset message")["command"], "block.select-file-range");
    assert_eq!(row("Asset message")["target"]["length"], "6");
    assert_eq!(row("CPU $C500")["target"]["offset"], "17680");
    assert_eq!(row("CPU $C500")["command"], "view.set-mode=hex");
    let ux = Bench::new(nes::uxrom(3));
    for (args, offset) in [(&[][..], None), (&["--bank", "0:1"][..], Some("16400"))] {
        let rows = rows(&ux, args);
        let window = rows
            .iter()
            .find(|row| row["text"].as_str().unwrap().contains("CPU $8000"))
            .unwrap();
        assert_eq!(window["target"]["offset"].as_str(), offset);
        assert_eq!(
            window["text"].as_str().unwrap().contains("unresolved"),
            offset.is_none()
        );
    }
    let cn = rows(&Bench::new(nes::cnrom(2)), &["--bank", "0:1"]);
    assert!(
        cn.iter()
            .any(|row| row["text"].as_str().unwrap().contains("PPU $0000")
                && row["target"]["offset"] == "40976")
    );
}

/// Without the plugin a cartridge is an ordinary binary file.
#[test]
fn without_the_plugin_a_cartridge_has_no_format_and_no_nes_option() {
    let bench = Bench::new(nes::homebrew());
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .args(args)
            .arg(bench.path("input.nes"))
            .output()
            .unwrap()
    };
    let headers = run(&["--headers"]);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&headers.stdout),
        stderr(&headers)
    );
    assert!(
        !text.contains("NES") && !text.contains("PRG") && !text.contains("mapper"),
        "{text}"
    );
    for option in ["--nes-cartridge", "--nes-json"] {
        let refused = run(&[option]);
        assert!(!refused.status.success());
        assert!(refused.stdout.is_empty());
    }
    assert!(!run(&["--arch", "2a03", "--disassemble"]).status.success());
}
