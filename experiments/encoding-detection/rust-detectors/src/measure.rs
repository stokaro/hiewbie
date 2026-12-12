//! Allocation and execution counts for the single-threaded benchmark harness.

use std::alloc::{GlobalAlloc, Layout, System};
use std::hint::black_box;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

static MEASURING: AtomicBool = AtomicBool::new(false);
static ALLOCATION_REQUESTS: AtomicUsize = AtomicUsize::new(0);
static BYTES_REQUESTED: AtomicUsize = AtomicUsize::new(0);

struct TrackingAllocator;

#[global_allocator]
static ALLOCATOR: TrackingAllocator = TrackingAllocator;

fn record(size: usize) {
    if MEASURING.load(Ordering::Relaxed) {
        ALLOCATION_REQUESTS.fetch_add(1, Ordering::Relaxed);
        BYTES_REQUESTED.fetch_add(size, Ordering::Relaxed);
    }
}

// SAFETY: Allocation requests, returned pointers, and layouts are forwarded
// unchanged to System. The counters neither allocate nor touch the memory.
unsafe impl GlobalAlloc for TrackingAllocator {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        record(layout.size());
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, pointer: *mut u8, layout: Layout) {
        unsafe { System.dealloc(pointer, layout) };
    }

    unsafe fn realloc(&self, pointer: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        record(size);
        unsafe { System.realloc(pointer, layout, size) }
    }
}

pub struct Batch {
    pub suggestions: u32,
    pub allocations: usize,
    pub bytes: usize,
}

/// Execute the selected build's policy. Call only from the benchmark thread.
pub fn batch(sample: &[u8], complete: bool, repetitions: u32) -> Batch {
    let mut suggestions = 0;
    ALLOCATION_REQUESTS.store(0, Ordering::Relaxed);
    BYTES_REQUESTED.store(0, Ordering::Relaxed);
    MEASURING.store(true, Ordering::SeqCst);
    for _ in 0..repetitions {
        let sample = black_box(sample);
        let complete = black_box(complete);
        #[cfg(feature = "policy")]
        let found = super::policy::detected_for_measurement(sample, complete);
        #[cfg(not(feature = "policy"))]
        let found = black_box(hiewbie_core::encoding::detect(sample, complete))
            .encoding
            .is_some();
        suggestions += u32::from(found);
    }
    MEASURING.store(false, Ordering::SeqCst);
    Batch {
        suggestions,
        allocations: ALLOCATION_REQUESTS.load(Ordering::Relaxed),
        bytes: BYTES_REQUESTED.load(Ordering::Relaxed),
    }
}

#[cfg(target_arch = "wasm32")]
mod wasm {
    use std::cell::RefCell;

    use super::*;
    use crate::MAX_SAMPLE_BYTES;

    thread_local! {
        static SAMPLE: RefCell<[u8; MAX_SAMPLE_BYTES]> = const { RefCell::new([0; MAX_SAMPLE_BYTES]) };
    }

    // The single-threaded worker writes this buffer before invoking the next
    // export. No Rust borrow remains live while JavaScript writes to it.
    #[unsafe(no_mangle)]
    pub extern "C" fn measure_buffer() -> *mut u8 {
        SAMPLE.with(|sample| sample.borrow_mut().as_mut_ptr())
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn measure_batch(length: u32, complete: u32, repetitions: u32) -> u32 {
        if length as usize > MAX_SAMPLE_BYTES || complete > 1 || !(1..=1024).contains(&repetitions)
        {
            return u32::MAX;
        }
        SAMPLE.with(|sample| {
            batch(
                &sample.borrow()[..length as usize],
                complete != 0,
                repetitions,
            )
            .suggestions
        })
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn measure_allocations() -> u32 {
        ALLOCATION_REQUESTS.load(Ordering::Relaxed) as u32
    }

    #[unsafe(no_mangle)]
    pub extern "C" fn measure_bytes() -> u32 {
        BYTES_REQUESTED.load(Ordering::Relaxed) as u32
    }
}
