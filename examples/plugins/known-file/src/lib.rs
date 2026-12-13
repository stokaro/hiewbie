//! Example hiewbie plugin that sends a request, plugin ABI 1.
//!
//! Contributes the `extension.known-file.lookup` command. It computes the
//! SHA-256 of the open document and asks a hashlookup server about it, see
//! <https://www.circl.lu/services/hashlookup/>. The manifest names the servers
//! with `http=` lines. The editor shows the request and sends it only when the
//! user allows that.
//!
//! Build with `examples/plugins/build.sh`; the script refreshes the module
//! and the SHA-256 in the manifest.

#![no_std]

use core::ptr::{addr_of, addr_of_mut};

#[link(wasm_import_module = "hiewbie")]
unsafe extern "C" {
    fn document_len() -> i64;
    /// Copy document bytes to `to` and return how many, at most 64 KiB.
    fn read(offset: i64, to: *mut u8, len: i32) -> i32;
    /// Copy up to `len` bytes of an argument to `to`, and return its length.
    fn argument(index: i32, to: *mut u8, len: i32) -> i32;
    /// Show a short text while the analysis runs.
    fn progress(from: *const u8, len: i32);
    /// Send the request in `len` bytes of text and return the HTTP status, or a
    /// negative number if there is no answer.
    fn request(from: *const u8, len: i32) -> i32;
    /// Copy the next bytes of the answer to `to` and return how many, 0 at its
    /// end, or a negative number if it broke off.
    fn response(to: *mut u8, len: i32) -> i32;
}

const MAX_OUTPUT: usize = 4096;
const PART: usize = 64 * 1024;
/// The start of an answer has everything that a row shows.
const MAX_ANSWER: usize = 64 * 1024;
/// What `request` and `response` return if the user refused the request.
const DENIED: i32 = -1;

static mut OUTPUT: [u8; MAX_OUTPUT] = [0; MAX_OUTPUT];
static mut BUFFER: [u8; PART] = [0; PART];
static mut ANSWER: [u8; MAX_ANSWER] = [0; MAX_ANSWER];
static mut DIGEST: [u8; 32] = [0; 32];
/// The length of the last report.
static mut REPORTED: i32 = 0;

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_abi() -> i32 {
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_output() -> *const u8 {
    addr_of!(OUTPUT).cast()
}

#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_analyze(_len: i32) -> i32 {
    // SAFETY: the host calls one export at a time, on one thread.
    unsafe {
        *addr_of_mut!(DIGEST) = digest(&mut *addr_of_mut!(BUFFER));
    }
    look_up()
}

/// Ask the server again with F5, which the manifest names, or with `r`. Other
/// keys change nothing.
#[unsafe(no_mangle)]
pub extern "C" fn hiewbie_event(_row: i32, key: i32) -> i32 {
    const F5: i32 = 256 + 5;
    if key == F5 || key == i32::from(b'r') {
        return look_up();
    }
    // SAFETY: the host calls one export at a time, on one thread.
    unsafe { REPORTED }
}

/// Send the hash to the server and write the report.
fn look_up() -> i32 {
    // SAFETY: the host calls one export at a time, on one thread, and touches
    // guest memory during a call only for the imports above.
    let digest = unsafe { &*addr_of!(DIGEST) };
    // SAFETY: as before.
    let (output, buffer, answer) = unsafe {
        (
            &mut *addr_of_mut!(OUTPUT),
            &mut *addr_of_mut!(BUFFER),
            &mut *addr_of_mut!(ANSWER),
        )
    };
    let mut report = Text {
        buffer: output,
        len: 0,
    };
    let mut text = Text { buffer, len: 0 };
    text.put(b"GET ");
    // SAFETY: the pointer and the length describe the rest of `BUFFER`.
    let server = unsafe {
        argument(
            0,
            text.buffer.as_mut_ptr().add(text.len),
            (PART - text.len) as i32,
        )
    };
    text.len += server as usize;
    text.put(b"/lookup/sha256/");
    text.hash(digest);
    text.put(b"\naccept: application/json\n\n");
    // SAFETY: the pointer and the length describe the text in `BUFFER`.
    let status = unsafe { request(text.buffer.as_ptr(), text.len as i32) };

    let mut len = 0;
    while len < MAX_ANSWER {
        // SAFETY: the pointer and the length describe the rest of `ANSWER`.
        let count = unsafe { response(answer.as_mut_ptr().add(len), (MAX_ANSWER - len) as i32) };
        if count <= 0 {
            break;
        }
        len += count as usize;
    }
    let answer = &answer[..len];

    report.put(b"M ");
    match status {
        200 => report.put(b"The server knows this file"),
        404 => report.put(b"The server does not know this file"),
        DENIED => report.put(b"The server was not asked"),
        ..0 => report.put(b"The server did not answer"),
        _ => {
            report.put(b"The server answered with status ");
            report.decimal(status as u32);
        }
    }
    // The whole hash does not fit next to its name in a terminal of 80 columns.
    report.put(b"\nV SHA-256  ");
    report.hash(&digest[..16]);
    report.put(b"\nV          ");
    report.hash(&digest[16..]);
    report.put(b"\n");
    if status == 200 {
        for (name, field) in [
            (b"Name     " as &[u8], b"\"FileName\"" as &[u8]),
            (b"Size     ", b"\"FileSize\""),
            (b"Source   ", b"\"source\""),
        ] {
            if let Some(value) = string(answer, field) {
                report.put(b"V ");
                report.put(name);
                report.put(b"  ");
                report.printable(value);
                report.put(b"\n");
            }
        }
    }
    let len = report.len as i32;
    // SAFETY: as before.
    unsafe { REPORTED = len };
    len
}

/// The text of a JSON member with a string value, with its escapes.
fn string<'a>(json: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let at = json.windows(name.len()).position(|part| part == name)?;
    let rest = json[at + name.len()..]
        .trim_ascii_start()
        .strip_prefix(b":")?;
    let rest = rest.trim_ascii_start().strip_prefix(b"\"")?;
    let mut escaped = false;
    let end = rest.iter().position(|&byte| {
        let ends = byte == b'"' && !escaped;
        escaped = byte == b'\\' && !escaped;
        ends
    })?;
    Some(&rest[..end])
}

/// The SHA-256 of the document, which is read in parts.
fn digest(buffer: &mut [u8; PART]) -> [u8; 32] {
    // SAFETY: the host has this import for every module that reads documents.
    let len = unsafe { document_len() } as u64;
    let mut hash = Sha256::new();
    let mut offset = 0;
    while offset < len {
        show(offset, len);
        // SAFETY: the pointer and the length describe `BUFFER`.
        let count = unsafe { read(offset as i64, buffer.as_mut_ptr(), PART as i32) };
        if count <= 0 {
            break;
        }
        hash.update(&buffer[..count as usize]);
        offset += count as u64;
    }
    hash.finish()
}

/// Show how much of the file is done.
fn show(done: u64, all: u64) {
    let mut buffer = [0; 32];
    let mut text = Text {
        buffer: &mut buffer,
        len: 0,
    };
    text.decimal((done / (all / 100).max(1)).min(100) as u32);
    text.put(b"% hashed");
    // SAFETY: the pointer and the length describe `buffer`, which the host
    // copies before the call returns.
    unsafe { progress(text.buffer.as_ptr(), text.len as i32) };
}

/// SHA-256 as in FIPS 180-4. The constants are the fractional parts of the
/// cube roots of the first 64 primes.
struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    len: u64,
}

const ROUNDS: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

impl Sha256 {
    const fn new() -> Self {
        Self {
            state: [
                0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
                0x5be0cd19,
            ],
            block: [0; 64],
            len: 0,
        }
    }

    fn update(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let filled = (self.len % 64) as usize;
            let count = bytes.len().min(64 - filled);
            let (now, later) = bytes.split_at(count);
            self.block[filled..filled + count].copy_from_slice(now);
            self.len += count as u64;
            if filled + count == 64 {
                self.round();
            }
            bytes = later;
        }
    }

    fn finish(mut self) -> [u8; 32] {
        let bits = self.len * 8;
        self.update(&[0x80]);
        while self.len % 64 != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut digest = [0; 32];
        for (to, word) in digest.chunks_exact_mut(4).zip(self.state) {
            to.copy_from_slice(&word.to_be_bytes());
        }
        digest
    }

    fn round(&mut self) {
        let mut words = [0_u32; 64];
        for (word, bytes) in words.iter_mut().zip(self.block.chunks_exact(4)) {
            *word = u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
        }
        for at in 16..64 {
            let (near, far) = (words[at - 2], words[at - 15]);
            let near = near.rotate_right(17) ^ near.rotate_right(19) ^ (near >> 10);
            let far = far.rotate_right(7) ^ far.rotate_right(18) ^ (far >> 3);
            words[at] = words[at - 16]
                .wrapping_add(far)
                .wrapping_add(words[at - 7])
                .wrapping_add(near);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for (word, constant) in words.into_iter().zip(ROUNDS) {
            let sum = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let first = h
                .wrapping_add(sum)
                .wrapping_add((e & f) ^ (!e & g))
                .wrapping_add(constant)
                .wrapping_add(word);
            let sum = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let second = sum.wrapping_add((a & b) ^ (a & c) ^ (b & c));
            (h, g, f, e) = (g, f, e, d.wrapping_add(first));
            (d, c, b, a) = (c, b, a, first.wrapping_add(second));
        }
        for (state, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *state = state.wrapping_add(value);
        }
    }
}

struct Text<'a> {
    buffer: &'a mut [u8],
    len: usize,
}

impl Text<'_> {
    fn put(&mut self, bytes: &[u8]) {
        if let Some(slot) = self.buffer.get_mut(self.len..self.len + bytes.len()) {
            slot.copy_from_slice(bytes);
            self.len += bytes.len();
        }
    }

    fn hash(&mut self, digest: &[u8]) {
        for byte in digest {
            let digit = |value: u8| b"0123456789ABCDEF"[usize::from(value)];
            self.put(&[digit(byte >> 4), digit(byte & 15)]);
        }
    }

    fn decimal(&mut self, mut value: u32) {
        let mut digits = [0; 10];
        let mut start = digits.len();
        loop {
            start -= 1;
            digits[start] = b'0' + (value % 10) as u8;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        self.put(&digits[start..]);
    }

    /// The start of a text from a server. A view row must be valid text
    /// without control characters.
    fn printable(&mut self, text: &[u8]) {
        for &byte in text.iter().take(80) {
            self.put(&[if (b' '..=b'~').contains(&byte) {
                byte
            } else {
                b'.'
            }]);
        }
    }
}

#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    core::arch::wasm32::unreachable()
}
