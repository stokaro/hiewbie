//! The interface of Hiew External Modules (HEM) and the protocol between
//! hiewbie and the helper process that runs one.
//!
//! A HEM is a 32-bit Windows DLL. A 64-bit editor cannot load it, so a 32-bit
//! helper loads the module, answers the memory services itself and forwards
//! every other gateway call to the editor. This crate holds what both sides
//! share: the packet layouts in [`abi`] and the messages in [`wire`]. It never
//! touches module memory.

pub mod abi;
pub mod imports;
pub mod wire;
