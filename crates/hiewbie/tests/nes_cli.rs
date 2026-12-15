//! End-to-end NES cartridge, profile, extraction, and failure replay.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use hiewbie::file::{FileSource, save_document};
use hiewbie_core::formats::nes::{AssetProfile, TileEdit};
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
    serde_json::json!({
        "name": "Independent homebrew fixture",
        "version": 1,
        "identity": {"mapper":0,"prg_rom_bytes":32768,"chr_rom_bytes":8192,
            "marker_bank":1,"marker_offset":1024,"marker_bytes":[72,66,50,54,51,78,69,83]},
        "preview_palette": [[16,16,16],[80,120,240],[240,160,40],[250,250,250]],
        "resources": [
            {"name":"nametable","prg_bank":1,"bank_offset":2048,"kind":{"type":"nametable"}},
            {"name":"palette","prg_bank":1,"bank_offset":3072,"kind":{"type":"palette"}},
            {"name":"pointers","prg_bank":1,"bank_offset":3104,"kind":{"type":"pointer_table","entries":3}},
            {"name":"message","prg_bank":1,"bank_offset":1280,"kind":{"type":"text","length":6}}
        ]
    }).to_string()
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
    assert!(
        text.contains("CPU $C100: Cpu bank Some(1) -> FO 4110"),
        "{text}"
    );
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
    assert!(
        String::from_utf8_lossy(&output.stdout).contains("CPU $8000: Cpu bank Some(1) -> FO 4010")
    );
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
    assert!(String::from_utf8_lossy(&output.stdout).contains("PPU $0000: Ppu bank Some(1)"));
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
fn reviewed_pixel_and_asset_edits_verify_as_a_patch_and_save_exact_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let source = temp.path().join("source.nes");
    let patch = temp.path().join("change.patch");
    let reconstructed = temp.path().join("reconstructed.nes");
    let original = nes::homebrew();
    fs::write(&source, &original).unwrap();
    let mut editor = Editor::new(Document::new(FileSource::open(&source).unwrap()), false);
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let tile = TileEdit::preview(editor.document_mut(), &cartridge, 0, 0, 0, 0, 3).unwrap();
    assert!(editor.stage_nes_tile_edit(&tile).unwrap());
    editor.refresh_analysis();
    let cartridge = editor.executable().unwrap().nes.clone().unwrap();
    let profile = AssetProfile::from_json(profile().as_bytes()).unwrap();
    let assets = profile.resolve(editor.document_mut(), &cartridge).unwrap();
    let text = assets.iter().find(|view| view.name == "message").unwrap();
    let edit = text.preview_byte(editor.document_mut(), 1, b'A').unwrap();
    assert!(editor.stage_nes_asset_edit(&edit).unwrap());

    let mut expected = original.clone();
    let chr = nes::HEADER + 2 * nes::PRG_BANK;
    expected[chr + 8] = 0x8F;
    expected[nes::HEADER + nes::PRG_BANK + 0x501] = b'A';
    let plan = PatchPlan::new(editor.document()).unwrap();
    assert_eq!(plan.ranges().len(), 2);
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
}
