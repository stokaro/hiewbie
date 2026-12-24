//! Profiles of control stores. A profile is a JSON file that describes the
//! words of one microarchitecture: their size, their fields, the names of the
//! values and the operations of each kind of word. The
//! [format](../../microcode/PROFILES.md) has version 1.
//!
//! [`Profile::parse`] checks a profile once and turns its names into indexes.
//! [`Profile::decode`] reads one word with it, and [`listing::page`] writes
//! the rows of the microcode plugin. [`Profile::instruction`] writes a row of
//! Decode, and [`Profile::state`] is the profile between two decode calls.

mod code;
mod decode;
pub mod listing;
mod node;
mod profile;
mod state;
#[cfg(test)]
mod tests;

pub use decode::{Operand, Operation, Part, Record, Role, Status, Symbol, Target};
pub use profile::{Layout, Padding, Profile, TargetKind};
