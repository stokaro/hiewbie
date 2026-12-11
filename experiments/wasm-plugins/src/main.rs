//! Native verification of the two unchanged guest artifacts and editor gates.

use std::{
    env,
    fs::File,
    io::{self, Read},
    path::Path,
    time::Instant,
};

use hiewbie_core::{ByteSource, Command, Document, Editor, FileOffset};
use hiewbie_wasm_plugin_probe::{Guest, MAX_MODULE_BYTES, Rejection, review::ReviewSession};

const FILE_LEN: u64 = 0x1_0000_1020;
const BLOCK: FileOffset = FileOffset::new(0x1_0000_0010);
const BEFORE: [u8; 5] = [0x00, 0xff, 0x12, 0x80, 0x5a];
const AFTER: [u8; 5] = [0xff, 0x00, 0xed, 0x7f, 0xa5];

#[derive(Default)]
struct SparseFixture {
    bytes_read: usize,
    max_read: usize,
}

impl ByteSource for SparseFixture {
    fn len(&self) -> u64 {
        FILE_LEN
    }

    fn read_at(&mut self, offset: FileOffset, out: &mut [u8]) -> io::Result<usize> {
        self.bytes_read += out.len();
        self.max_read = self.max_read.max(out.len());
        for (index, byte) in out.iter_mut().enumerate() {
            *byte = (offset.get() + index as u64)
                .checked_sub(BLOCK.get())
                .and_then(|delta| usize::try_from(delta).ok())
                .and_then(|delta| BEFORE.get(delta))
                .copied()
                .unwrap_or(0);
        }
        Ok(out.len())
    }
}

fn session(read_only: bool) -> Result<ReviewSession<SparseFixture>, hiewbie_core::Error> {
    let mut session = ReviewSession::new(Editor::new(
        Document::new(SparseFixture::default()),
        read_only,
    ));
    session.dispatch(Command::Goto(BLOCK))?;
    Ok(session)
}

fn read_guest(path: &Path) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    File::open(path)?
        .take(MAX_MODULE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn read_bytes(editor: &mut ReviewSession<SparseFixture>) -> Result<[u8; 5], hiewbie_core::Error> {
    let mut bytes = [0; 5];
    assert_eq!(editor.read_at(BLOCK, &mut bytes)?, bytes.len());
    Ok(bytes)
}

fn verify_unchanged(
    session: &mut ReviewSession<SparseFixture>,
    generation: u64,
) -> Result<(), hiewbie_core::Error> {
    assert_eq!(read_bytes(session)?, BEFORE);
    assert_eq!(session.editor().document().generation(), generation);
    assert!(!session.editor().document().is_dirty());
    assert!(!session.editor().is_editing());
    assert_eq!(session.editor().cursor(), BLOCK);
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let directory = env::args_os()
        .nth(1)
        .ok_or("usage: hiewbie-wasm-plugin-probe FIXTURE_DIRECTORY")?;
    let directory = Path::new(&directory);
    for name in ["c", "rust"] {
        let mut session = session(false)?;
        let generation = session.editor().document().generation();
        let module = read_guest(&directory.join(format!("{name}.wasm")))?;
        let (id, before) = session.capture(BEFORE.len())?;
        let clock = Instant::now();
        let guest = Guest::load(&module)?;
        let load = clock.elapsed();
        let clock = Instant::now();
        let output = guest.propose(before)?;
        let exec = clock.elapsed();
        assert_eq!(output, AFTER);
        verify_unchanged(&mut session, generation)?;
        session.confirm(&id, output)?;
        assert!(session.editor().is_editing());
        assert!(session.editor().document().is_dirty());
        assert_eq!(read_bytes(&mut session)?, AFTER);
        session.dispatch(Command::Undo)?;
        assert_eq!(read_bytes(&mut session)?, BEFORE);
        assert!(!session.editor().document().is_dirty());
        session.dispatch(Command::Redo)?;
        assert_eq!(read_bytes(&mut session)?, AFTER);
        session.dispatch(Command::DiscardEdit)?;
        assert_eq!(read_bytes(&mut session)?, BEFORE);
        let source = session.editor().document().source();
        assert!(source.max_read <= BEFORE.len());
        assert!(source.bytes_read <= 64);
        println!(
            "{{\"engine\":\"wasmi-2.0.5\",\"language\":\"{name}\",\"module_bytes\":{},\"load_us\":{},\"run_us\":{},\"file_bytes\":{FILE_LEN},\"offset\":{},\"source_read_bytes\":{},\"source_max_read\":{}}}",
            module.len(),
            load.as_micros(),
            exec.as_micros(),
            BLOCK.get(),
            source.bytes_read,
            source.max_read,
        );
    }

    for (name, expected) in [
        ("wrong-version", Rejection::UnsupportedVersion),
        ("capability", Rejection::UnexpectedImport),
        ("start", Rejection::InvalidModule),
        ("memory", Rejection::MemoryLimit),
        ("grow", Rejection::MemoryLimit),
        ("bad-pointer", Rejection::MemoryLimit),
        ("bad-length", Rejection::OutputSize),
        ("trap", Rejection::GuestTrap),
        ("spin", Rejection::Fuel),
        ("missing-entry", Rejection::InvalidExports),
    ] {
        let mut session = session(false)?;
        let generation = session.editor().document().generation();
        let module = read_guest(&directory.join(format!("{name}.wasm")))?;
        let (id, input) = session.capture(BEFORE.len())?;
        let error = Guest::load(&module)
            .and_then(|guest| guest.propose(input))
            .unwrap_err();
        assert_eq!(error, expected, "{name}");
        session.cancel();
        assert!(session.confirm(&id, AFTER.to_vec()).is_err());
        verify_unchanged(&mut session, generation)?;
        println!("{{\"case\":\"{name}\",\"result\":\"{error}\"}}");
    }

    assert!(matches!(
        Guest::load(&[0; MAX_MODULE_BYTES + 1]),
        Err(Rejection::ModuleSize)
    ));
    let mut read_only = session(true)?;
    assert!(matches!(
        read_only.capture(BEFORE.len()),
        Err(hiewbie_core::Error::ReadOnly)
    ));
    assert_eq!(read_only.editor().document().source().bytes_read, 0);
    let mut cancelled = session(false)?;
    let generation = cancelled.editor().document().generation();
    let (old_id, _) = cancelled.capture(BEFORE.len())?;
    cancelled.cancel();
    assert!(cancelled.confirm(&old_id, AFTER.to_vec()).is_err());
    let (new_id, _) = cancelled.capture(BEFORE.len())?;
    assert!(cancelled.confirm(&old_id, AFTER.to_vec()).is_err());
    assert!(
        cancelled
            .confirm(&new_id, vec![0; BEFORE.len() + 1])
            .is_err()
    );
    let (no_change, _) = cancelled.capture(BEFORE.len())?;
    cancelled.confirm(&no_change, BEFORE.to_vec())?;
    verify_unchanged(&mut cancelled, generation)?;

    let mut stale = session(false)?;
    let (id, _) = stale.capture(BEFORE.len())?;
    assert!(stale.confirm(&no_change, AFTER.to_vec()).is_err());
    stale.dispatch(Command::BeginEdit)?;
    stale.dispatch(Command::WriteByte(0x42))?;
    stale.dispatch(Command::DiscardEdit)?;
    stale.dispatch(Command::Goto(BLOCK))?;
    let generation = stale.editor().document().generation();
    assert!(stale.confirm(&id, AFTER.to_vec()).is_err());
    verify_unchanged(&mut stale, generation)?;
    println!("{{\"case\":\"document-gates\",\"result\":\"pass\"}}");
    Ok(())
}
