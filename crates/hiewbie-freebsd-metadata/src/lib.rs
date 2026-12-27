//! Safe access to FreeBSD ACLs, user extended attributes and flags of open files.

#![cfg(target_os = "freebsd")]
#![deny(unsafe_code)]

#[allow(unsafe_code)]
mod acl;
#[allow(unsafe_code)]
mod flags;
#[allow(unsafe_code)]
pub mod xattr;

pub use acl::AclSnapshot;
pub use flags::set_flags;
