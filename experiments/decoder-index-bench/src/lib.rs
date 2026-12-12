use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::RefCell;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use hiewbie_core::encoding::{self, DecoderIndexProgress};
use hiewbie_core::{ByteSource, Document, Error, FileOffset};

mod lookup;
pub use lookup::{measure_lookup, prepare_lookup};

const TIB: u64 = 1 << 40;
const GIB: u64 = 1 << 30;
const MIB: u64 = 1 << 20;
const RESET_PERIOD: u64 = 8192;
const SEEK_COUNT: u32 = 512;
const CONTINUOUS_PREFIX: u64 = 8 * MIB;
const BYTE_BUDGET: usize = encoding::MAX_SEEK_BYTES;

static ALLOC_COUNT: AtomicUsize = AtomicUsize::new(0);
static LIVE_BYTES: AtomicUsize = AtomicUsize::new(0);
static PEAK_BYTES: AtomicUsize = AtomicUsize::new(0);
static SOURCE_BYTES: AtomicUsize = AtomicUsize::new(0);
static SOURCE_CALLS: AtomicUsize = AtomicUsize::new(0);
static MAX_STEP_BYTES: AtomicUsize = AtomicUsize::new(0);
static STEPS: AtomicUsize = AtomicUsize::new(0);
static CHECKSUM: AtomicUsize = AtomicUsize::new(0);
static RETAINED_BYTES: AtomicUsize = AtomicUsize::new(0);
static BASELINE_BYTES: AtomicUsize = AtomicUsize::new(0);
static SEEKS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static PREPARED: RefCell<Option<Document<Fixture>>> = const { RefCell::new(None) };
}

#[global_allocator]
static ALLOCATOR: AllocationProbe = AllocationProbe;

struct AllocationProbe;

unsafe impl GlobalAlloc for AllocationProbe {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        // The layout is the allocator caller's original allocation request.
        let pointer = unsafe { System.alloc(layout) };
        if !pointer.is_null() {
            ALLOC_COUNT.fetch_add(1, Relaxed);
            let live = LIVE_BYTES.fetch_add(layout.size(), Relaxed) + layout.size();
            PEAK_BYTES.fetch_max(live, Relaxed);
        }
        pointer
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        LIVE_BYTES.fetch_sub(layout.size(), Relaxed);
        // Forward the same allocation and layout to the backing allocator.
        unsafe { System.dealloc(pointer, layout) };
    }
}

#[derive(Clone, Copy)]
struct Fixture {
    iso2022: bool,
    continuous: bool,
}

impl Fixture {
    fn byte(self, offset: u64) -> u8 {
        let position = offset % RESET_PERIOD;
        let reset = if self.continuous { offset } else { position };
        if self.iso2022 {
            match reset {
                0 => 0x1b,
                1 => b'$',
                2 => b'B',
                _ if !self.continuous && position == RESET_PERIOD - 1 => b'\n',
                _ if position % 2 == 1 => b'$',
                _ => b'"',
            }
        } else if reset < 2 {
            b' '
        } else if position.is_multiple_of(2) {
            0x82
        } else {
            0xa6
        }
    }
}

impl ByteSource for Fixture {
    fn len(&self) -> u64 {
        TIB
    }

    fn read_at(&mut self, offset: FileOffset, output: &mut [u8]) -> io::Result<usize> {
        let length = usize::try_from((TIB - offset.get()).min(output.len() as u64)).unwrap();
        for (index, byte) in output[..length].iter_mut().enumerate() {
            *byte = self.byte(offset.get() + index as u64);
        }
        SOURCE_BYTES.fetch_add(length, Relaxed);
        SOURCE_CALLS.fetch_add(1, Relaxed);
        Ok(length)
    }
}

fn begin_measurement() {
    let baseline = LIVE_BYTES.load(Relaxed);
    BASELINE_BYTES.store(baseline, Relaxed);
    PEAK_BYTES.store(baseline, Relaxed);
    for metric in [
        &ALLOC_COUNT,
        &SOURCE_BYTES,
        &SOURCE_CALLS,
        &MAX_STEP_BYTES,
        &STEPS,
        &CHECKSUM,
    ] {
        metric.store(0, Relaxed);
    }
}

fn measure_step<T>(step: impl FnOnce() -> T) -> T {
    let before = SOURCE_BYTES.load(Relaxed);
    let outcome = step();
    let read = SOURCE_BYTES.load(Relaxed) - before;
    MAX_STEP_BYTES.fetch_max(read, Relaxed);
    STEPS.fetch_add(1, Relaxed);
    assert!(read <= BYTE_BUDGET);
    outcome
}

#[unsafe(no_mangle)]
pub extern "C" fn prepare(case: u32) {
    let fixture = Fixture {
        iso2022: case & 1 != 0,
        continuous: case & 8 != 0,
    };
    PREPARED.with_borrow_mut(|slot| {
        assert!(slot.is_none());
        RETAINED_BYTES.store(LIVE_BYTES.load(Relaxed), Relaxed);
        let mut document = Document::new(fixture);
        if case & 4 != 0 {
            run(case & !4, &mut document, fixture);
        }
        *slot = Some(document);
    });
}

#[unsafe(no_mangle)]
pub extern "C" fn measure(case: u32) {
    let mut document = PREPARED.with_borrow_mut(|slot| slot.take().unwrap());
    let fixture = *document.source();
    begin_measurement();
    run(case, &mut document, fixture);
    RETAINED_BYTES.store(
        LIVE_BYTES
            .load(Relaxed)
            .saturating_sub(RETAINED_BYTES.load(Relaxed)),
        Relaxed,
    );
}

fn run(case: u32, doc: &mut Document<Fixture>, fixture: Fixture) {
    let random = case & 2 != 0;
    let warm = case & 4 != 0;
    let id = encoding::resolve(if fixture.iso2022 {
        "iso-2022-jp"
    } else {
        "whatwg-shift-jis"
    })
    .unwrap();
    let count = if fixture.continuous { 96 } else { SEEK_COUNT };
    let first = if warm && !fixture.continuous {
        count - 128
    } else {
        0
    };
    let mut order = 0u32;
    for seek in first..count {
        let slot = if random {
            (seek * 125 + 39) % count
        } else {
            seek
        };
        let offset = if fixture.continuous {
            CONTINUOUS_PREFIX + u64::from(slot) * 112 + u64::from(fixture.iso2022)
        } else {
            let base = if slot < SEEK_COUNT / 2 {
                4 * GIB
            } else {
                TIB - 8 * MIB
            };
            base + u64::from(slot % (SEEK_COUNT / 2)) * RESET_PERIOD
                + 255
                + u64::from(!fixture.iso2022)
        };
        let decoder = match measure_step(|| encoding::decoder_at(doc, id, offset)) {
            Ok(decoder) => decoder,
            Err(Error::DecoderCheckpointRequired { .. }) if fixture.continuous => loop {
                match measure_step(|| {
                    encoding::index_decoder_step(doc, id, offset, BYTE_BUDGET, || false)
                })
                .unwrap()
                {
                    DecoderIndexProgress::Pending { .. } => (),
                    DecoderIndexProgress::Ready(decoder) => break decoder,
                }
            },
            Err(error) => panic!("synthetic seek failed: {error}"),
        };
        assert_eq!(decoder.offset(), offset);
        order ^= ((offset ^ (offset >> 32)) as u32)
            .wrapping_mul(65599)
            .rotate_left(seek % 32);
    }
    CHECKSUM.store(order as usize, Relaxed);
    SEEKS.store((count - first) as usize, Relaxed);
}

#[unsafe(no_mangle)]
pub extern "C" fn metric(selector: u32) -> usize {
    match selector {
        0 => SOURCE_BYTES.load(Relaxed),
        1 => SOURCE_CALLS.load(Relaxed),
        2 => MAX_STEP_BYTES.load(Relaxed),
        3 => STEPS.load(Relaxed),
        4 => ALLOC_COUNT.load(Relaxed),
        5 => RETAINED_BYTES.load(Relaxed),
        6 => PEAK_BYTES
            .load(Relaxed)
            .saturating_sub(BASELINE_BYTES.load(Relaxed)),
        7 => CHECKSUM.load(Relaxed),
        8 => SEEKS.load(Relaxed),
        _ => 0,
    }
}
