//! The place of the archive reader in a build without one.

use std::io::Write;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use crate::{Error, Member};

/// No value of this type exists.
pub enum Reader {}

impl Reader {
    pub fn open(
        _path: &Path,
        _password: Option<&str>,
        _canceled: &AtomicBool,
    ) -> Result<(Self, Vec<Member>), Error> {
        Err(Error::Unavailable)
    }

    pub fn open_member(
        &self,
        _member: u64,
        _password: Option<&str>,
        _canceled: &AtomicBool,
    ) -> Result<(Self, Vec<Member>), Error> {
        match *self {}
    }

    pub fn read(
        &self,
        _member: u64,
        _password: Option<&str>,
        _output: &mut dyn Write,
        _canceled: &AtomicBool,
    ) -> Result<u64, Error> {
        match *self {}
    }
}
