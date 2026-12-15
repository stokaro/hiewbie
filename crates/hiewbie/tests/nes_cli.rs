//! End-to-end NES cartridge, profile, extraction, and failure replay.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use hiewbie::file::{FileSource, save_document};
use hiewbie_core::formats::nes::{AssetProfile, HeaderEdit, HeaderEditField, TileEdit};
use hiewbie_core::patch::{PatchEncoder, PatchPlan, PatchProgress};
use hiewbie_core::{Document, Editor, FileOffset};

#[path = "../../../tests/fixtures/nes_images.rs"]
mod nes;

fn run(source: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .args(args)
        .arg(source)
        .output()
        .unwrap()
}

fn profile() -> String {
    include_str!("../../../tests/fixtures/nes-assets.json").into()
}

#[test]
fn nrom_cli_reports_tile_and_profile_resources_without_changing_source() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("fixture.nes");
    let profile_path = temp.path().join("fixture.json");
    let original = nes::homebrew();
    fs::write(&source, &original).unwrap();
    fs::write(&profile_path, profile()).unwrap();
    let output = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-tile",
            "0",
            "--nes-cpu",
            "C100",
            "--nes-ppu",
            "0000",
            "--nes-profile",
            profile_path.to_str().unwrap(),
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("NES 2.0"));
    assert!(text.contains("NROM fixed/mirrored"));
    assert!(text.contains("Reset vector FO 800C -> CPU $C100"));
    assert!(text.contains("CPU $C100: bank 1 -> FO 4110"), "{text}");
    assert!(text.contains("CHR tile 0 in physical bank 0"));
    assert!(text.contains("11112222"));
    assert!(text.contains("nametable and attributes"));
    assert!(text.contains("Analyst preview palette: #101010 #5078F0 #F0A028 #FAFAFA"));
    assert!(text.contains("Raw text: HELLO"));
    let extract = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            profile_path.to_str().unwrap(),
            "--nes-extract",
            "message",
        ],
    );
    assert!(
        extract.status.success(),
        "{}",
        String::from_utf8_lossy(&extract.stderr)
    );
    assert_eq!(extract.stdout, b"HELLO\0");
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn headless_2a03_disassembly_uses_the_same_qualified_cpu_mapping() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("fixture.nes");
    fs::write(&source, nes::homebrew()).unwrap();
    let output = run(&source, &["--nes-cartridge", "--nes-disasm", "C100"]);
    assert!(output.status.success());
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(text.contains("CPU $C100 FO 4110 78       SEI"), "{text}");
    assert!(text.contains("JMP $C100 -> FO 4110 (Fixed)"), "{text}");

    let ux = temp.path().join("ux.nes");
    fs::write(&ux, nes::uxrom(3)).unwrap();
    let unavailable = run(&ux, &["--nes-cartridge", "--nes-disasm", "8000"]);
    assert!(!unavailable.status.success());
    assert!(unavailable.stdout.is_empty());
    assert!(String::from_utf8_lossy(&unavailable.stderr).contains("no qualified PRG backing"));
}

#[test]
fn bank_selection_is_explicit_and_unqualified_failures_are_reported() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("ux.nes");
    fs::write(&source, nes::uxrom(3)).unwrap();
    let output = run(&source, &["--nes-cartridge", "--nes-cpu", "8000"]);
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("unavailable (Unresolved)"));
    let output = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-prg-bank",
            "1",
            "--nes-cpu",
            "8000",
        ],
    );
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("CPU $8000: bank 1 -> FO 4010"));
    let output = run(&source, &["--nes-cartridge", "--nes-prg-bank", "3"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("PRG bank is unavailable"));
    let output = run(&source, &["--nes-cartridge", "--nes-tile", "0"]);
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("CHR bank is incomplete"));

    let cnrom = temp.path().join("cn.nes");
    fs::write(&cnrom, nes::cnrom(2)).unwrap();
    let output = run(&cnrom, &["--nes-cartridge", "--nes-ppu", "0000"]);
    assert!(String::from_utf8_lossy(&output.stdout).contains("unavailable (Unresolved)"));
    let output = run(&cnrom, &["--nes-cartridge", "--nes-tile", "0"]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("select a CNROM CHR bank"));
    let output = run(
        &cnrom,
        &[
            "--nes-cartridge",
            "--nes-chr-bank",
            "1",
            "--nes-ppu",
            "0000",
        ],
    );
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains("PPU $0000: bank 1"));
}

#[test]
fn malicious_or_incomplete_profiles_fail_without_output_or_writes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("fixture.nes");
    let profile_path = temp.path().join("bad.json");
    let original = nes::homebrew();
    fs::write(&source, &original).unwrap();
    fs::write(&profile_path, "x".repeat(65_537)).unwrap();
    let output = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            profile_path.to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("exceeds 64 KiB"));
    fs::write(
        &profile_path,
        profile().replace("\"prg_bank\":1", "\"prg_bank\":9"),
    )
    .unwrap();
    let output = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            profile_path.to_str().unwrap(),
        ],
    );
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert_eq!(fs::read(&source).unwrap(), original);
}

#[test]
fn reviewed_header_pixel_and_asset_edits_verify_as_a_patch_and_save_exact_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.nes");
    let patch = temp.path().join("change.patch");
    let reconstructed = temp.path().join("reconstructed.nes");
    let original = nes::homebrew();
    fs::write(&source, &original).unwrap();
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), false);
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let field = HeaderEdit::preview(
        editor.document_mut(),
        &cartridge,
        HeaderEditField::Mirroring,
        0,
    )
    .unwrap();
    assert!(editor.stage_nes_header_edit(&field).unwrap());
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let tile = TileEdit::preview(editor.document_mut(), &cartridge, 0, 0, 0, 0, 3).unwrap();
    assert!(editor.stage_nes_tile_edit(&tile).unwrap());
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let profile = AssetProfile::from_json(profile().as_bytes()).unwrap();
    let assets = profile.resolve(editor.document_mut(), &cartridge).unwrap();
    let text = assets.iter().find(|view| view.name() == "message").unwrap();
    let edit = text.preview_byte(editor.document_mut(), 1, b'A').unwrap();
    assert!(editor.stage_nes_asset_edit(&edit).unwrap());

    let mut expected = original.clone();
    expected[6] = 0;
    let chr = nes::HEADER + 2 * nes::PRG_BANK;
    expected[chr + 8] = 0x8F;
    expected[nes::HEADER + nes::PRG_BANK + 0x501] = b'A';
    let mut current = vec![0; expected.len()];
    for _ in 0..3 {
        editor.dispatch(hiewbie_core::Command::Undo).unwrap();
    }
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current, original);
    assert!(!editor.document().is_dirty());
    for _ in 0..3 {
        editor.dispatch(hiewbie_core::Command::Redo).unwrap();
    }
    editor
        .document_mut()
        .read_at(FileOffset::new(0), &mut current)
        .unwrap();
    assert_eq!(current, expected);
    let plan = PatchPlan::new(editor.document()).unwrap();
    assert_eq!(plan.ranges().len(), 3);
    let mut encoder = PatchEncoder::new(plan);
    let mut encoded = Vec::new();
    loop {
        if encoder.step(editor.document_mut(), &mut encoded).unwrap() == PatchProgress::Complete {
            break;
        }
    }
    fs::write(&patch, &encoded).unwrap();
    let verifier = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/patch_verify.py");
    let result = Command::new("python3")
        .arg(verifier)
        .arg(&source)
        .arg(&patch)
        .arg(&reconstructed)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_eq!(fs::read(&reconstructed).unwrap(), expected);
    assert_eq!(fs::read(&source).unwrap(), original);

    save_document(editor.document_mut()).unwrap();
    assert_eq!(fs::read(&source).unwrap(), expected);
    let mut reopened = Document::new(FileSource::open(&source).unwrap());
    let image = hiewbie_core::formats::inspect(&mut reopened, None)
        .unwrap()
        .unwrap();
    assert_eq!(image.nes.unwrap().chr.start, chr as u64);
    let mut saved = vec![0; expected.len()];
    reopened.read_at(FileOffset::new(0), &mut saved).unwrap();
    assert_eq!(saved, expected);
    let path = temp.path().join("assets.json");
    fs::write(&path, serde_json::to_vec(&profile).unwrap()).unwrap();
    let text = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            path.to_str().unwrap(),
            "--nes-extract",
            "message",
        ],
    );
    assert!(text.status.success());
    assert_eq!(text.stdout, b"HALLO\0");
    let tile = run(&source, &["--nes-cartridge", "--nes-extract-tile", "0"]);
    assert!(tile.status.success());
    assert_eq!(tile.stdout, expected[chr..chr + 16]);
}

#[test]
fn structured_records_and_exports_use_identical_profile_and_mapping() {
    let dir = tempfile::tempdir().unwrap();
    let source = dir.path().join("homebrew.nes");
    let profile_path = dir.path().join("assets.json");
    let bytes = nes::homebrew();
    fs::write(&source, &bytes).unwrap();
    fs::write(&profile_path, profile()).unwrap();
    let path = profile_path.to_str().unwrap();
    let output = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-json",
            "--nes-profile",
            path,
            "--nes-tile",
            "0",
            "--nes-disasm",
            "C100",
        ],
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let json: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(json["schema"], 1);
    assert_eq!(json["cartridge"]["version"], "nes2");
    assert_eq!(json["cartridge"]["profile"], "nrom");
    assert_eq!(json["tile"]["logical"], 0x8010);
    assert_eq!(json["disassembly"][0]["instruction"]["text"], "SEI");
    assert_eq!(json["profile"]["identity"]["marker_bank"], 1);
    assert_eq!(json["windows"][0]["status"], "fixed");
    let records = json["records"].as_array().unwrap();
    let find = |name| records.iter().find(|r| r["id"] == name).unwrap();
    assert_eq!(find("nes.pointer.pointers.2")["target"]["file"], 0x4c10);
    assert_eq!(find("nes.pointer.pointers.2")["source"]["raw"], 0x4c34);
    assert_eq!(find("nes.vector.reset")["source"]["logical"], 0x800c);
    assert_eq!(
        find("nes.resource.runs")["resource"]["kind"]["type"],
        "rle_pairs"
    );
    let runs = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            path,
            "--nes-extract-decoded",
            "runs",
        ],
    );
    assert!(runs.status.success());
    assert_eq!(runs.stdout, b"AAABBC");
    let raw = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-profile",
            path,
            "--nes-extract",
            "runs",
        ],
    );
    assert_eq!(raw.stdout, bytes[0x4610..0x4616]);
    for args in [
        vec!["--nes-cartridge", "--nes-json", "--nes-json"],
        vec!["--nes-cartridge", "--nes-json", "--nes-extract-tile", "0"],
        vec!["--nes-cartridge", "--nes-extract-tile", "512"],
        vec![
            "--nes-cartridge",
            "--nes-profile",
            path,
            "--nes-extract-decoded",
            "message",
        ],
    ] {
        let out = run(&source, &args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
    }
    assert_eq!(fs::read(&source).unwrap(), bytes);
    fs::write(&source, nes::cnrom(2)).unwrap();
    let tile = run(
        &source,
        &[
            "--nes-cartridge",
            "--nes-chr-bank",
            "1",
            "--nes-extract-tile",
            "511",
        ],
    );
    assert_eq!(tile.stdout, vec![1; 16]);
}

#[test]
fn packaged_index_uses_checked_logical_records_and_the_requested_context() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let plugin =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/nes-cartridge/nes-cartridge.hxe");
    let inspect = |image: &[u8], args: &[&str]| {
        fs::write(root.join("input.nes"), image).unwrap();
        let out = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .current_dir(root)
            .env("XDG_CONFIG_HOME", root)
            .env("XDG_STATE_HOME", root)
            .env("APPDATA", root)
            .env("LOCALAPPDATA", root)
            .args(["--json", "--run-extension"])
            .arg(&plugin)
            .args(args)
            .arg("input.nes")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(fs::read(root.join("input.nes")).unwrap(), image);
        let report: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(report["extension"]["id"], "nes-cartridge");
        assert!(report["proposed_edit"].is_null());
        report["view"].as_array().unwrap().clone()
    };
    fs::write(root.join("layout.json"), profile()).unwrap();
    let nrom = inspect(&nes::homebrew(), &["--nes-profile", "layout.json"]);
    let row = |needle: &str| {
        nrom.iter()
            .find(|r| r["text"].as_str().unwrap().contains(needle))
            .unwrap()
    };
    assert_eq!(row("PRG bank 1")["target"]["offset"], "16400");
    assert_eq!(row("Asset message")["command"], "block.select-file-range");
    assert_eq!(row("Asset message")["target"]["length"], "6");
    assert_eq!(row("CPU $C500")["target"]["offset"], "17680");
    assert_eq!(row("CPU $C500")["command"], "view.set-mode=hex");
    let ux = nes::uxrom(3);
    for (args, offset) in [
        (&[][..], None),
        (&["--nes-prg-bank", "1"][..], Some("16400")),
    ] {
        let rows = inspect(&ux, args);
        let window = rows
            .iter()
            .find(|v| v["text"].as_str().unwrap().contains("CPU $8000"))
            .unwrap();
        assert_eq!(window["target"]["offset"].as_str(), offset);
        assert_eq!(
            window["text"].as_str().unwrap().contains("unresolved"),
            offset.is_none()
        );
    }
    let cn = inspect(&nes::cnrom(2), &["--nes-chr-bank", "1"]);
    assert!(
        cn.iter()
            .any(|r| r["text"].as_str().unwrap().contains("PPU $0000")
                && r["target"]["offset"] == "40976")
    );
}
