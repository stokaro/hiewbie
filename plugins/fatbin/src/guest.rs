use crate::{HELP, codec::Codec, index, records::Entry};
use hiewbie_document_view::{Document, Index};
use std::cell::RefCell;

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    fn emit(from: *const u8, len: i32);
}

// Keep the third-party notices in the standalone distributable too.
#[used]
static NOTICES: [u8; include_bytes!("../THIRD_PARTY.txt").len()] =
    *include_bytes!("../THIRD_PARTY.txt");

thread_local! {
    static ENTRIES: RefCell<Vec<(usize,Entry)>> = const { RefCell::new(Vec::new()) };
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    hiewbie_document_view::analyze(|doc, facts| {
        let mut list = index(doc, facts);
        let mut id = [0; 8];
        // SAFETY: the host copies the one number into this live array.
        let count = unsafe { argument(0, id.as_mut_ptr(), 8) };
        let id = u64::from_le_bytes(id);
        if count == 8 && id != 0 {
            let selected = list
                .entries
                .iter()
                .find(|(_, entry)| entry.id == id)
                .copied();
            if let Some((_, entry)) = selected {
                list.view = Index::default();
                list.view.row(Some(entry.storage), &entry.describe());
                list.entries = vec![(0, entry)];
                extract(doc, &mut list.view, entry);
            } else {
                list.view.message = format!("Unknown ID {id:X}. No image extracted.");
            }
        }
        ENTRIES.set(list.entries);
        list.view.action = Some(event);
        list.view
    })
}

fn event(doc: &Document, view: &mut Index, row: usize, key: i32) {
    view.message = HELP.into();
    if key == i32::from(b'x') {
        let selected =
            ENTRIES.with_borrow(|entries| entries.iter().find(|(i, _)| *i == row).copied());
        if let Some((_, entry)) = selected {
            extract(doc, view, entry);
        } else {
            view.message = "Select a CUDA image to extract".into();
        }
    }
}

fn extract(doc: &Document, view: &mut Index, entry: Entry) {
    match Codec::extract(doc, entry) {
        Ok(bytes) => {
            // SAFETY: this live buffer is limited to 1 MiB. The host copies
            // it now and publishes it only after the call succeeds.
            unsafe { emit(bytes.as_ptr(), bytes.len() as i32) };
            view.message = format!("ID {:X}  {} extracted bytes", entry.id, bytes.len());
        }
        Err(reason) => view.message = format!("ID {:X}  {reason}", entry.id),
    }
}
