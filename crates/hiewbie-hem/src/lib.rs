//! The interface of Hiew External Modules (HEM) and the protocol between
//! hiewbie and the helper process that runs one.
//!
//! A HEM is a 32-bit Windows DLL. A 64-bit editor cannot load it, so a 32-bit
//! helper loads the module, answers the memory services itself and forwards
//! every other gateway call to the editor. This crate holds what both sides
//! share: the packet layouts in [`abi`], the messages in [`wire`], and the
//! backend-neutral packet bridge in [`gateway`]. The bridge sees guest memory
//! only through checked reader and writer traits; it never dereferences a guest
//! pointer.

pub mod abi;
pub mod gateway;
pub mod imports;
pub mod portable;
pub mod qualification;
pub mod wire;
