//! A HEM module written for hiewbie's tests.
//!
//! Third-party modules may not be redistributed, so the tests of the helper
//! and the gateway load this one. It is an ordinary 32-bit Windows DLL with
//! the HEM SDK 0.54 interface, written from the published layouts, and uses
//! the services that the public modules use most: document data, reads and
//! writes, menus, windows, input, find, block marking, address conversion,
//! host memory, errors and the wait message.
//!
//! Its F11 menu offers:
//!
//! 1. XOR the marked block with a mask, then read back what it wrote.
//! 2. Find text from the cursor, mark the first match and count the rest.
//! 3. Show the document state in a window.
//! 4. Write a byte, then fail; the host must discard the write.
//! 5. Wait in a loop until the user presses Esc.
//! 6. Ask for another module's short name and call its Hem2Hem gate. The
//!    fixture's own gate answers with its handle and the document length.
//! 7. Sleep for a minute without calling the host.
//! 8. Name the cursor, comment the next byte, name a local address, color the
//!    cursor, and show what Names returns.
//!
//! The DLL also records `DLL_PROCESS_ATTACH` and `DLL_PROCESS_DETACH` in an
//! exported test-only state block, independently from its HEM callbacks.
//!
//! A copy whose `hiewbie-peer-0` marker reads `hiewbie-peer-1` registers
//! only its Hem2Hem gate, without an entry point, as the SDK sample TWO does.

#[cfg(all(windows, target_arch = "x86"))]
mod module;
