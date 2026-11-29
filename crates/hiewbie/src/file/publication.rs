//! One cancellation boundary for an atomic native filesystem publication.

use std::io;
use std::sync::atomic::{AtomicU8, Ordering};

use super::SaveError;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum PublicationPhase {
    Preparing,
    Canceled,
    Publishing,
    Published,
}

pub struct Publication(AtomicU8);

impl Default for Publication {
    fn default() -> Self {
        Self(AtomicU8::new(PublicationPhase::Preparing as u8))
    }
}

impl Publication {
    pub fn phase(&self) -> PublicationPhase {
        match self.0.load(Ordering::Acquire) {
            n if n == PublicationPhase::Preparing as u8 => PublicationPhase::Preparing,
            n if n == PublicationPhase::Canceled as u8 => PublicationPhase::Canceled,
            n if n == PublicationPhase::Publishing as u8 => PublicationPhase::Publishing,
            n if n == PublicationPhase::Published as u8 => PublicationPhase::Published,
            _ => unreachable!("invalid internal publication phase"),
        }
    }

    /// Return true only if cancellation won before the filesystem operation.
    pub fn cancel(&self) -> bool {
        self.transition(PublicationPhase::Canceled).is_ok()
    }

    pub(super) fn check_canceled(&self) -> Result<(), SaveError> {
        if self.phase() == PublicationPhase::Canceled {
            Err(SaveError::Canceled)
        } else {
            Ok(())
        }
    }

    fn transition(&self, next: PublicationPhase) -> Result<u8, u8> {
        self.0.compare_exchange(
            PublicationPhase::Preparing as u8,
            next as u8,
            Ordering::AcqRel,
            Ordering::Acquire,
        )
    }

    fn begin(&self) -> Result<(), SaveError> {
        match self.transition(PublicationPhase::Publishing) {
            Ok(_) => Ok(()),
            Err(n) if n == PublicationPhase::Canceled as u8 => Err(SaveError::Canceled),
            Err(_) => Err(SaveError::Unsupported(
                "this output has already attempted publication",
            )),
        }
    }

    pub(super) fn begin_rename(&self) -> io::Result<()> {
        self.begin().map_err(|error| {
            if matches!(error, SaveError::Canceled) {
                io::Error::new(io::ErrorKind::Interrupted, error)
            } else {
                io::Error::other(error)
            }
        })
    }

    pub(super) fn mark_published(&self) {
        self.0
            .store(PublicationPhase::Published as u8, Ordering::Release);
    }

    pub(super) fn perform<T>(
        &self,
        publish: impl FnOnce() -> Result<T, SaveError>,
    ) -> Result<T, SaveError> {
        self.begin()?;
        let output = publish()?;
        self.mark_published();
        Ok(output)
    }
}
