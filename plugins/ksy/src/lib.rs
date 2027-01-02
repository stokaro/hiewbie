//! Show the fields that a Kaitai Struct description (`.ksy`) finds in the open
//! document. The plugin reads the description itself: the parsers that the
//! Kaitai compiler writes for Rust and C do not keep the place of a field, and
//! without it no row could go to its bytes.

mod expr;
mod read;
mod schema;
mod yaml;

pub use hiewbie_field_view::{Field, Outcome, Tree, View};
pub use read::{Source, read};
pub use schema::Schema;

/// Read a description.
///
/// # Errors
/// Returns the line and the reason when a description is wrong or needs
/// something that this plugin does not have.
pub fn schema(text: &str) -> Result<Schema, String> {
    Schema::new(&yaml::parse(text)?)
}

#[cfg(target_arch = "wasm32")]
mod guest;
#[cfg(test)]
mod tests;
