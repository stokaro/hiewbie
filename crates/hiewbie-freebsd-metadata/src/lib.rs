//! Safe access to FreeBSD ACLs and user extended attributes on open files.

#![cfg(target_os = "freebsd")]
#![deny(unsafe_code)]

#[allow(unsafe_code)]
mod acl;
#[allow(unsafe_code)]
pub mod xattr;

pub use acl::AclSnapshot;
