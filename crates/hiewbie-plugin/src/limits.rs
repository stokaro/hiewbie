//! The limits of the memory and the table of a guest.

use wasmi::errors::{LimiterError, MemoryError, TableError};
use wasmi::{ResourceLimiter, StoreLimits};

/// Keep Wasmi's allocation limits while preserving the original cause of a
/// fuel-limited grow. `StoreLimits` alone turns every failed grow into a
/// resource refusal, including a request that fits the bounds but needs more
/// fuel than the slice of the run has left.
pub(super) struct GrowthLimits(pub(super) StoreLimits);

impl ResourceLimiter for GrowthLimits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        self.0.memory_growing(current, desired, maximum)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> Result<bool, LimiterError> {
        self.0.table_growing(current, desired, maximum)
    }

    fn memory_grow_failed(&mut self, error: &MemoryError) -> Result<(), LimiterError> {
        if matches!(error, MemoryError::OutOfFuel { .. }) {
            return Ok(());
        }
        self.0.memory_grow_failed(error)
    }

    fn table_grow_failed(&mut self, error: &TableError) -> Result<(), LimiterError> {
        if matches!(error, TableError::OutOfFuel { .. }) {
            return Ok(());
        }
        self.0.table_grow_failed(error)
    }

    fn instances(&self) -> usize {
        self.0.instances()
    }

    fn tables(&self) -> usize {
        self.0.tables()
    }

    fn memories(&self) -> usize {
        self.0.memories()
    }
}
