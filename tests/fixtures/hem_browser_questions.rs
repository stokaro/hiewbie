//! A freestanding PE32 fixture for the two prompts and the nested Menu call.
//! The nested GetData request identifies the 256-byte qualification document.
#![no_std]

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

type Gate = unsafe extern "C" fn(*mut u32) -> i32;
type Entry = extern "C" fn(*mut u32) -> i32;

static GATE: AtomicU32 = AtomicU32::new(0);
static HANDLE: AtomicU32 = AtomicU32::new(0);

#[repr(C, packed)]
struct Registration {
    size: u32,
    int_size: u16,
    reserved: u16,
    sdk: [u8; 2],
    version: [u8; 2],
    flags: u32,
    reserved2: u32,
    entry: Entry,
    reserved_functions: [u32; 6],
    short_name: [u8; 16],
    name: [u8; 60],
    about: [[u8; 48]; 3],
}

const fn c_text<const N: usize>(source: &[u8]) -> [u8; N] {
    let mut result = [0; N];
    let mut index = 0;
    while index < source.len() && index < N - 1 {
        result[index] = source[index];
        index += 1;
    }
    result
}

const _: () = assert!(size_of::<Registration>() == 268);
static REGISTRATION: Registration = Registration {
    size: 268,
    int_size: 4,
    reserved: 0,
    sdk: [0, 52],
    version: [1, 0],
    flags: 0x17,
    reserved2: 0,
    entry,
    reserved_functions: [0; 6],
    short_name: c_text(b"HEM questions"),
    name: c_text(b"Hiewbie HEM question fixture"),
    about: [[0; 48]; 3],
};

fn gateway<const N: usize>(packet: &mut [u32; N], operation: u32) -> i32 {
    packet[0] = (N * size_of::<u32>()) as u32;
    packet[1] = operation;
    packet[2] = HANDLE.load(Relaxed);
    // The host supplies a cdecl gateway in the information passed to Hem_Load.
    unsafe {
        let gate: Gate = core::mem::transmute(GATE.load(Relaxed));
        gate(packet.as_mut_ptr())
    }
}

extern "C" fn menu_line(index: i32, _: u32) -> u32 {
    if index != 0 {
        return 0;
    }
    let mut document = [0; 208];
    let result = gateway(&mut document, 1);
    let line = if result == 0 && document[68] == 256 {
        c"Two HEM questions"
    } else {
        c"Nested document request failed"
    };
    line.as_ptr() as u32
}

fn ask(title: &core::ffi::CStr, text: &core::ffi::CStr) -> i32 {
    let mut message = [0, 0, 0, title.as_ptr() as u32, text.as_ptr() as u32];
    gateway(&mut message, 8)
}

extern "C" fn entry(_: *mut u32) -> i32 {
    let mut menu = [0; 15];
    menu[3] = c"Callback menu".as_ptr() as u32;
    menu[5] = 1;
    menu[6] = 24;
    menu[7] = 1;
    menu[13] = menu_line as *const () as u32;
    if gateway(&mut menu, 10) != 1 {
        return 0;
    }
    if ask(c"Question one", c"Accept the first question") == 13 {
        ask(c"Question two", c"Cancel the second question");
    }
    0
}

/// # Safety
/// The HEM host must supply a writable 296-byte registration packet.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn Hem_Load(info: *mut u32) -> i32 {
    if info.is_null() || unsafe { info.read_unaligned() } < 296 {
        return -1;
    }
    unsafe {
        GATE.store(info.add(2).read_unaligned(), Relaxed);
        HANDLE.store(info.add(3).read_unaligned(), Relaxed);
        info.add(69)
            .write_unaligned((&raw const REGISTRATION) as u32);
    }
    0
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    loop {
        core::hint::spin_loop();
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn memset(
    destination: *mut core::ffi::c_void,
    value: i32,
    length: usize,
) -> *mut core::ffi::c_void {
    let bytes = destination.cast::<u8>();
    for offset in 0..length {
        // The compiler calls this with a writable destination of length bytes.
        // A volatile store keeps the compiler from rewriting this loop as memset.
        unsafe { bytes.add(offset).write_volatile(value as u8) };
    }
    destination
}
