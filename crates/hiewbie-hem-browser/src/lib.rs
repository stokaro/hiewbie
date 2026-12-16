//! Browser-worker ABI for the restricted portable HEM runtime.
//!
//! The JavaScript worker owns one instance of this module and one original HEM
//! module. Gateway packets cross a synchronous import as owned wire frames;
//! guest pointers never leave the portable runtime. The import may block only
//! the dedicated HEM worker while another worker or the page obtains a reply.

#[cfg(target_arch = "wasm32")]
mod browser;
