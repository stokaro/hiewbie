use std::io::Write;
use std::process::{Command, Stdio};

use super::*;

/// Take the output in parts of `size` bytes.
fn read(output: &[u8], size: usize, length: u64) -> Result<(Answer, Vec<u8>), String> {
    let (mut reader, mut derived) = (Reader::default(), Vec::new());
    for part in output.chunks(size) {
        reader.push(part, |bytes| derived.extend_from_slice(bytes))?;
    }
    Ok((reader.finish(length)?, derived))
}

fn run(script: &str, document: &[u8], context: Context<'_>) -> Answer {
    run_for_bytes(script, document, context).0
}

fn run_for_bytes(script: &str, document: &[u8], context: Context<'_>) -> (Answer, Vec<u8>) {
    let folder = std::env::temp_dir().join(format!(
        "hiewbie-python-{}-{:?}",
        std::process::id(),
        std::thread::current().id()
    ));
    let _ = std::fs::remove_dir_all(&folder);
    std::fs::create_dir_all(folder.join("work")).unwrap();
    let path = folder.join("document");
    std::fs::write(&path, document).unwrap();
    let mut python = Command::new("python3")
        .args(["-I", "-"])
        .arg(&path)
        .current_dir(folder.join("work"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("python3 in PATH");
    let text = program(&Context { script, ..context }).unwrap();
    python
        .stdin
        .take()
        .unwrap()
        .write_all(text.as_bytes())
        .unwrap();
    let output = python.wait_with_output().unwrap();
    std::fs::remove_dir_all(&folder).unwrap();
    let length = document.len() as u64;
    let all = read(&output.stdout, usize::MAX, length).unwrap();
    for size in [1, 7, 4096] {
        assert_eq!(read(&output.stdout, size, length).unwrap(), all);
    }
    // An answer that broke off is an error at every place.
    for end in 0..output.stdout.len().min(200) {
        let part = &output.stdout[..end];
        assert!(read(part, 50, length).is_err(), "{end}");
    }
    all
}

fn context(block: Option<(u64, u64)>, writes: bool) -> Context<'static> {
    Context {
        script: "",
        answers: "",
        cursor: 1,
        block,
        writes,
    }
}

#[test]
fn a_script_reads_the_block_and_its_text_keeps_every_character() {
    let script = "import hiew\n\
                  data = hiew.Data.GetSelData()\n\
                  print('\"\\\\ä€😀', data, hiew.Data.GetSel(), hiew.Data.GetCurrentOffset())\n\
                  print('one\\ntwo\\x1b')";
    let answer = run(script, b"abcdef", context(Some((2, 3)), false));
    assert_eq!(answer.text, ["\"\\ä€😀 b'cde' (2, 4, 3) 1", "one", "two·"]);
    assert_eq!(answer.error, None);
}

#[test]
fn a_file_of_the_script_and_derive_open_a_document() {
    let script = "import hiew, zlib\n\
                  name = hiew.GetFilename('Save to')\n\
                  open(name, 'wb').write(zlib.decompress(zlib.compress(hiew.FileRead(0, 4)[1] * 20)))";
    let (answer, bytes) = run_for_bytes(script, b"Hiew....", context(None, false));
    assert_eq!(answer.derived, Some(("derived.bin".into(), 80)));
    assert_eq!(bytes, b"Hiew".repeat(20));
    let script = "import hiewbie\nhiewbie.derive('a b', bytes(range(256)))";
    let (answer, bytes) = run_for_bytes(script, b"x", context(None, false));
    assert_eq!(answer.derived, Some(("a b".into(), 256)));
    assert!(bytes.into_iter().eq(0..=255));
    // Too many bytes are an error, and nothing opens.
    for make in [
        "hiewbie.derive('bomb', bytes(16 << 20))",
        "open('bomb', 'wb').write(bytes(99 << 20))",
    ] {
        let script = format!("import hiewbie\n{make}");
        let answer = run(&script, b"x", context(None, false));
        assert_eq!(answer.derived, None);
        let error = answer.error.unwrap();
        assert!(error.contains("ValueError: bomb: "), "{error}");
    }
}

#[test]
fn a_damaged_stream_is_an_error_of_the_script() {
    let script = "import hiew, zlib\n\
                  zlib.decompress(hiew.Data.GetSelData())";
    let answer = run(script, b"..\x78\x9c\xf3", context(Some((2, 3)), false));
    let error = answer.error.unwrap();
    assert!(error.starts_with("line 2: error: Error -5 "), "{error}");
}

#[test]
fn a_script_sees_its_own_writes_and_a_failed_one_changes_nothing() {
    let script = "import hiew\n\
                  hiew.FileWrite(1, b'XY')\n\
                  hiew.FileWrite(2, b'Z')\n\
                  hiew.FileWrite(5, b'!')\n\
                  print(hiew.FileRead(0, 6)[1])";
    let answer = run(script, b"abcdef", context(None, true));
    assert_eq!(answer.text, ["b'aXZde!'"]);
    assert_eq!(answer.ranges(), [(1, b"XZ".to_vec()), (5, b"!".to_vec())]);

    let failed = format!("{script}\nraise KeyError('no')");
    let answer = run(&failed, b"abcdef", context(None, true));
    assert!(answer.writes.is_empty());
    assert_eq!(answer.error.as_deref(), Some("line 6: KeyError: 'no'"));
    // This plugin opens no document.
    let files = format!("{script}\nopen('out', 'w').close()");
    let answer = run(&files, b"abcdef", context(None, true));
    assert_eq!(answer.writes.len(), 3);
    assert!(answer.text[1].starts_with("out is not kept"));
    let derives = "import hiewbie\nhiewbie.derive('a', b'')";
    let answer = run(derives, b"abcdef", context(None, true));
    assert!(answer.error.unwrap().starts_with("line 2: Unavailable: "));
    // The plugin that only reads refuses the write.
    let answer = run(script, b"abcdef", context(None, false));
    assert!(answer.writes.is_empty());
    assert!(answer.error.unwrap().starts_with("line 2: Unavailable: "));
    let answer = run(
        "import hiewbie\nhiewbie.write(5, b'ab')",
        b"abcdef",
        context(None, true),
    );
    assert!(answer.error.unwrap().contains("do not fit"));
}

#[test]
fn a_block_includes_its_last_byte() {
    assert_eq!(block(Some(4), Some(4)), Some((4, 1)));
    assert_eq!(block(Some(4), Some(24)), Some((4, 21)));
    assert_eq!(block(Some(4), None), None);
    assert_eq!(block(Some(4), Some(3)), None);
    assert_eq!(block(Some(0), Some(u64::MAX)), None);
}

#[test]
fn menus_take_the_answers_and_missing_functions_say_so() {
    let script = "import hiew\n\
                  menu = hiew.Menu()\n\
                  menu.Create('Copy as', ['C', 'Hex'])\n\
                  print(menu.Show()[0], hiew.GetString('Name', 10))\n\
                  print(hiew.GetString('Path', 10, 'same'), hiew.GetString('End', 10), hiew.GetString('More', 10))\n\
                  hiew.Names.AddGlobal(2, 'start')\n\
                  hiew.ReturnOffset(3)\n\
                  print(open(hiew.Data.GetFileName(), 'rb').read(2), hasattr(hiew, 'HEM_FNKEY_F1'))\n\
                  hiew.AskYesNo('Sure?')";
    let answers = Context {
        answers: "Hex | abc | | x",
        ..context(None, false)
    };
    let answer = run(script, b"abcdef", answers);
    assert_eq!(answer.text, ["1 abc", "same x None", "b'ab' False"]);
    assert_eq!(answer.findings, [(2, 1, "start".into())]);
    assert_eq!(answer.goto, Some(3));
    assert_eq!(
        answer.error.as_deref(),
        Some("line 9: Unavailable: hiew.AskYesNo is not available here")
    );
}

#[test]
fn a_search_goes_both_ways_and_over_the_end_of_a_read() {
    let script = "import hiew\n\
                  at = (1 << 20) - 1\n\
                  print(hiew.Find(hiew.HEM_FIND_CASESENSITIVE, 0, b'Ab'), hiew.FindNext())\n\
                  print(hiew.Find(0, 5, b'AB') == at, hiew.Find(hiew.HEM_FIND_BACKWARD, at + 9, b'aB'))";
    let mut document = vec![0; (1 << 20) + 20];
    document[3..5].copy_from_slice(b"ab");
    document[(1 << 20) - 1..][..2].copy_from_slice(b"Ab");
    let answer = run(script, &document, context(None, false));
    assert_eq!(answer.text, ["1048575 None", "True 1048575"]);
}

#[test]
fn another_answer_is_an_error_and_places_have_to_be_in_the_file() {
    for text in [
        "Q x\n",
        "W 5 00\n",
        "W 0 0\n",
        "W 0 zz\n",
        "N 18446744073709551615 2 x\n",
    ] {
        let output = format!("hiewbie-python 1 {} 0\n{text}", text.len());
        assert!(read(output.as_bytes(), 9, 5).is_err(), "{text}");
    }
    for output in [
        String::new(),
        "Traceback\n".into(),
        "x".repeat(1000),
        "hiewbie-python 1 0\n".into(),
        "hiewbie-python 1 9999999999 0\n".into(),
        "hiewbie-python 1 0 3\nabc".into(),
        "hiewbie-python 1 4 3\nD x\nabcd".into(),
    ] {
        assert!(read(output.as_bytes(), 9, 5).is_err(), "{output}");
    }
    let long = "x".repeat(MAX_INPUT);
    let long = Context {
        script: &long,
        ..context(None, false)
    };
    assert!(program(&long).is_err());
}
