//! Headless AVR decoding, vector map, vector table and assembly through the
//! packaged plugin. No command changes the input file.

use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

use hiewbie_core::extensions::{Artifact, pack};
use serde_json::{Value, json};

#[path = "../../../tests/fixtures/avr_images.rs"]
mod avr;

/// A folder with one image and the settings of nobody.
struct Bench {
    dir: tempfile::TempDir,
    image: Vec<u8>,
}

impl Bench {
    fn new(image: Vec<u8>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("fw.bin"), &image).unwrap();
        Self { dir, image }
    }

    fn run(&self, point: &str, args: &[&str]) -> Output {
        let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/avr/avr.hxe");
        let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
            .current_dir(self.dir.path())
            .env("XDG_CONFIG_HOME", self.dir.path())
            .env("XDG_STATE_HOME", self.dir.path())
            .env("APPDATA", self.dir.path())
            .env("LOCALAPPDATA", self.dir.path())
            .arg("--run-extension")
            .arg(&plugin)
            .args(["--contribution", point])
            .args(args)
            .arg("fw.bin")
            .output()
            .unwrap();
        assert_eq!(
            fs::read(self.dir.path().join("fw.bin")).unwrap(),
            self.image
        );
        output
    }

    /// The text of an answer.
    fn text(&self, point: &str, args: &[&str]) -> String {
        let output = self.run(point, args);
        assert!(output.status.success(), "{args:?}: {}", stderr(&output));
        String::from_utf8(output.stdout).unwrap()
    }

    fn json(&self, point: &str, args: &[&str]) -> Value {
        serde_json::from_str(&self.text(point, &[args, &["--json"]].concat())).unwrap()
    }

    /// Why the command failed. Nothing reaches the output.
    fn refusal(&self, point: &str, args: &[&str]) -> String {
        let output = self.run(point, args);
        assert!(!output.status.success(), "{args:?}");
        assert!(output.stdout.is_empty(), "{args:?}");
        stderr(&output)
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn assert_has_lines(text: &str, lines: &[&str]) {
    for line in lines {
        assert!(
            text.lines().any(|shown| shown.trim_end() == *line),
            "{line:?}: {text}"
        );
    }
}

/// The options that choose AVR for an image that no map claims.
const AVR: [&str; 2] = ["--arch", "avr.avr"];

#[test]
fn the_jump_to_word_2_has_the_target_byte_4() {
    let bench = Bench::new(avr::acceptance());
    let text = bench.text("decoder", &AVR);
    assert_has_lines(
        &text,
        &[
            "Decoder: AVR (avr.avr), 32-bit addresses",
            "FO 0000000000000000 00000000  01C0      rjmp 0x4 ; word 0x2  -> jump 00000004",
            "FO 0000000000000002 00000002  0000      nop",
            "FO 0000000000000004 00000004  0AE2      ldi r16,0x2a",
            "FO 0000000000000006 00000006  0895      ret",
        ],
    );
    let records = bench.json("decoder", &[&AVR[..], &["--count", "1"]].concat());
    let jump = &records["instructions"][0];
    assert_eq!(jump["text"], "rjmp 0x4 ; word 0x2");
    assert_eq!(jump["bytes"], "01C0");
    assert_eq!(jump["targets"], json!([{"kind": "jump", "address": "4"}]));

    // --base gives the address of the first byte of the raw image.
    let text = bench.text("decoder", &[&AVR[..], &["--base", "1000"]].concat());
    assert_has_lines(
        &text,
        &["FO 0000000000000000 00001000  01C0      rjmp 0x1004 ; word 0x802  -> jump 00001004"],
    );
}

#[test]
fn a_firmware_has_its_map_and_vector_table_without_options() {
    let bench = Bench::new(avr::firmware());
    let map = bench.text("address-map", &[]);
    assert_has_lines(
        &map,
        &[
            "Address space: AVR flash (avr.flash), 23-bit addresses",
            "  000000-000093  FO 0000000000000000  rx",
            "Vectors (26):",
            "  000000 RESET entry",
            "  000040 TIMER0_OVF",
            "  000064 SPM_READY",
        ],
    );
    let records = bench.json("address-map", &[]);
    assert_eq!(records["contribution"]["name"], "avr.flash");
    assert_eq!(
        records["address_map"]["vectors"].as_array().unwrap().len(),
        26
    );

    let table = bench.text("format-view", &[]);
    assert_has_lines(
        &table,
        &[
            "Window: No  Name          Word  Byte  Instruction (table)",
            ">  0  RESET         0000  0000  jmp 0x68",
            "  16  TIMER0_OVF    0020  0040  jmp 0x92",
            "  [Flash 148 of 32768 bytes, SRAM 100-8FF, EEPROM 1 KiB]",
        ],
    );
    let entered = bench.text("format-view", &["--extension-key", "enter"]);
    assert_has_lines(&entered, &["Goes to offset 0 (code)"]);

    // The map also gives the decoder, and the rows follow the call.
    let rows = bench.text("decoder", &["--address", "76", "--count", "2"]);
    assert_has_lines(
        &rows,
        &[
            "FO 0000000000000076 00000076  0CD0      rcall 0x90 ; word 0x48  -> call 00000090",
            "FO 0000000000000078 00000078  0E944800  call 0x90 ; word 0x48  -> call 00000090",
        ],
    );
}

#[test]
fn an_assembled_instruction_is_printed_and_not_written() {
    let bench = Bench::new(avr::acceptance());
    let at_4 = [&AVR[..], &["--offset", "4", "--assemble", "ldi r16,0x2b"]].concat();
    assert_eq!(bench.text("assembler", &at_4), "0B E2\n");
    let records = bench.json("assembler", &at_4);
    assert_eq!(
        records["contribution"],
        json!({"point": "assembler", "version": 1, "name": "avr.avr", "title": "AVR"})
    );
    assert_eq!(records["extension"]["id"], "avr");
    assert_eq!(records["profile"], Value::Null);
    assert_eq!(records["address_bits"], 32);
    assert_eq!(records["offset"], "4");
    assert_eq!(records["address"], "4");
    assert_eq!(records["candidates"], json!(["0B E2"]));

    // The map of a firmware names the decoder.
    let firmware = Bench::new(avr::firmware());
    let args = ["--offset", "74", "--assemble", "ldi r16,0x2b"];
    assert_eq!(firmware.text("assembler", &args), "0B E2\n");

    // A target is an address, which --base moves.
    let moved = [&AVR[..], &["--base", "1000", "--address", "1000"]].concat();
    let args = [&moved[..], &["--assemble", "rjmp 0x1004"]].concat();
    assert_eq!(bench.text("assembler:avr", &args), "01 C0\n");
}

#[test]
fn the_report_of_the_assembler_counts_in_the_units_of_the_decoder() {
    // A copy of the package whose decoder counts words of two bytes. Its map
    // names no decoder and claims no file, since a map counts bytes.
    let plugin = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/avr/avr.hxe");
    let artifact = fs::read(plugin).unwrap();
    let parsed = Artifact::parse(&artifact).unwrap();
    let manifest = parsed
        .manifest()
        .replace("format=0:0C94\n", "")
        .replace("code=avr\n", "")
        .replace("decoder=avr:AVR:4:2:32\n", "decoder=avr:AVR:4:2:31\n")
        .replace("address-space=", "unit=avr:2\naddress-space=");
    let words = pack(&manifest, Some(&parsed.module_bytes())).unwrap();
    let bench = Bench::new(avr::acceptance());
    fs::write(bench.dir.path().join("words.hxe"), words).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_hiewbie"))
        .current_dir(bench.dir.path())
        .env("XDG_CONFIG_HOME", bench.dir.path())
        .env("XDG_STATE_HOME", bench.dir.path())
        .env("APPDATA", bench.dir.path())
        .env("LOCALAPPDATA", bench.dir.path())
        .args([
            "--run-extension",
            "words.hxe",
            "--contribution",
            "assembler",
        ])
        .args(["--arch", "avr.avr", "--address", "2", "--json"])
        .args(["--assemble", "ldi r16,0x2b", "fw.bin"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", stderr(&output));
    let records: Value = serde_json::from_slice(&output.stdout).unwrap();
    // Word 2 is byte 4 of the file.
    assert_eq!(records["offset"], "4");
    assert_eq!(records["address"], "2");
    assert_eq!(records["candidates"], json!(["0B E2"]));
}

#[test]
fn the_profile_decides_what_assembles() {
    let bench = Bench::new(avr::acceptance());
    let call = [&AVR[..], &["--assemble", "call 0x8000"]].concat();
    let error = bench.refusal("assembler", &call);
    assert!(
        error.contains("Target is beyond the 32 KiB flash"),
        "{error}"
    );
    let full = [&call[..], &["--cpu", "avr.avr.full"]].concat();
    assert_eq!(bench.text("assembler", &full), "0E 94 00 40\n");
    let unknown = [&call[..], &["--cpu", "avr.avr.nope"]].concat();
    let error = bench.refusal("assembler", &unknown);
    assert!(
        error.contains("--cpu avr.avr.nope is not a profile of avr.avr"),
        "{error}"
    );
}

#[test]
fn a_refused_instruction_exits_with_the_reason() {
    let bench = Bench::new(avr::acceptance());
    for (text, reason) in [
        ("ldi r15,0x1", "ldi needs a register from r16 to r31"),
        ("ldi r32,0x1", "Unknown register: r32"),
        ("breq 0x100", "Branch target is out of range"),
        ("jmp 0x3", "Target is odd"),
        ("elpm", "elpm is not in ATmega328P"),
    ] {
        let args = [&AVR[..], &["--offset", "4", "--assemble", text]].concat();
        let error = bench.refusal("assembler", &args);
        assert!(error.contains(reason), "{text}: {error}");
    }
}
