//! Explicit ABI inspection without editor state or callable host services.

use std::{collections::BTreeSet, fmt};

use wasmi::errors::{ErrorKind, InstantiationError, LimiterError, MemoryError, TableError};
use wasmi::{Linker, ResourceLimiter, Store, StoreLimits, StoreLimitsBuilder, TrapCode};

use super::{ABI, INTEGRATED_ABI, LOAD_FUEL, MAX_MEMORY_BYTES, Plugin, Rejection};

/// Maximum table entries in an explicit ABI probe, including initial allocation.
pub const MAX_ABI_PROBE_TABLE_ELEMENTS: usize = 65_536;

/// Failure of an explicit ABI probe. A version is available only if the ABI
/// function returned before version/manifest compatibility was checked.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum AbiProbeError {
    UnsupportedVersion(i32),
    Incompatible { abi: i32, reason: &'static str },
    HostCall { module: String, name: String },
    Fuel,
    ResourceLimit,
    Trap,
    Instantiation,
}

impl AbiProbeError {
    /// The value returned by `hiewbie_abi`, even when it is unsupported or
    /// disagrees with the manifest. Execution failures have no returned value.
    #[must_use]
    pub const fn abi(&self) -> Option<i32> {
        match self {
            Self::UnsupportedVersion(abi) | Self::Incompatible { abi, .. } => Some(*abi),
            _ => None,
        }
    }

    fn execution(error: wasmi::Error) -> Self {
        if let Some(error) = error.downcast_ref::<Self>() {
            return error.clone();
        }
        match error.as_trap_code() {
            Some(TrapCode::OutOfFuel) => return Self::Fuel,
            Some(TrapCode::GrowthOperationLimited) => return Self::ResourceLimit,
            _ => {}
        }
        match error.kind() {
            ErrorKind::Memory(MemoryError::ResourceLimiterDeniedAllocation)
            | ErrorKind::Memory(MemoryError::OutOfSystemMemory)
            | ErrorKind::Table(TableError::ResourceLimiterDeniedAllocation)
            | ErrorKind::Table(TableError::OutOfSystemMemory)
            | ErrorKind::Instantiation(
                InstantiationError::TooManyInstances
                | InstantiationError::TooManyTables
                | InstantiationError::TooManyMemories,
            ) => Self::ResourceLimit,
            ErrorKind::Instantiation(InstantiationError::FailedToInstantiateMemory(error)) => {
                Self::execution((*error).into())
            }
            ErrorKind::Instantiation(InstantiationError::FailedToInstantiateTable(error)) => {
                Self::execution((*error).into())
            }
            _ => Self::Trap,
        }
    }

    fn instantiation(error: wasmi::Error) -> Self {
        match Self::execution(error) {
            Self::Trap => Self::Instantiation,
            error => error,
        }
    }
}

impl fmt::Display for AbiProbeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::UnsupportedVersion(abi) => write!(
                formatter,
                "ABI probe returned unsupported plugin ABI {abi}; supported ABIs are {ABI} and {INTEGRATED_ABI}"
            ),
            Self::Incompatible { abi, reason } => {
                write!(formatter, "ABI probe returned plugin ABI {abi}: {reason}")
            }
            Self::HostCall { module, name } => write!(
                formatter,
                "ABI probe called {module}.{name}; hiewbie_abi must return without host calls"
            ),
            Self::Fuel => write!(formatter, "ABI probe exceeded its {LOAD_FUEL} fuel budget"),
            Self::ResourceLimit => write!(
                formatter,
                "ABI probe allocation refused (guest maxima or probe limits: {} MiB memory, {MAX_ABI_PROBE_TABLE_ELEMENTS} table entries, one memory, table and instance)",
                MAX_MEMORY_BYTES / (1024 * 1024)
            ),
            Self::Trap => formatter.write_str("ABI probe trapped before returning a version"),
            Self::Instantiation => {
                formatter.write_str("ABI probe could not instantiate the prepared module")
            }
        }
    }
}

impl std::error::Error for AbiProbeError {}

impl wasmi::errors::HostError for AbiProbeError {}

/// Keep Wasmi's allocation limits while preserving the original cause of a
/// fuel-limited grow. StoreLimits alone turns every failed grow into a resource
/// refusal, including a request that fits the memory/table bounds but lacks fuel.
struct ProbeLimits(StoreLimits);

impl ResourceLimiter for ProbeLimits {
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

impl Plugin {
    /// Explicitly execute only the `hiewbie_abi` entry point and check the
    /// returned version against the same contract as a normal invocation.
    ///
    /// Each probe creates and discards a fresh instance with no document or
    /// extension state. Every host import traps, including context getters.
    /// Instantiation and the call share [`LOAD_FUEL`]; `run=long` does not raise
    /// that budget. Allocation is bounded by [`MAX_MEMORY_BYTES`],
    /// [`MAX_ABI_PROBE_TABLE_ELEMENTS`], and one memory, table and instance.
    /// Start functions are already rejected by [`Self::load`]. No analysis,
    /// input, output, event or update entry point is called by the host.
    ///
    /// This does not mutate the prepared plugin, cache trust or guarantee its
    /// later analysis behavior. Normal invocations still check their own ABI.
    pub fn probe_abi(&self) -> Result<i32, AbiProbeError> {
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY_BYTES)
            .table_elements(MAX_ABI_PROBE_TABLE_ELEMENTS)
            .memories(1)
            .tables(1)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        // The store contains only its resource limiter. It cannot reach the
        // normal host's document, services, network, or extension state.
        let mut store = Store::new(&self.engine, ProbeLimits(limits));
        store.limiter(|limits| limits);
        store
            .set_fuel(LOAD_FUEL)
            .map_err(|_| AbiProbeError::Instantiation)?;
        let mut linker = Linker::new(&self.engine);
        let mut registered = BTreeSet::new();
        for import in self.module.imports() {
            // Wasm permits multiple declarations of the same host function.
            // Static preparation has already checked each declaration's type.
            if !registered.insert((import.module(), import.name())) {
                continue;
            }
            let ty = import.ty().func().ok_or(AbiProbeError::Instantiation)?;
            let denied = AbiProbeError::HostCall {
                module: import.module().to_owned(),
                name: import.name().to_owned(),
            };
            linker
                .func_new(
                    import.module(),
                    import.name(),
                    ty.clone(),
                    move |_, _, _| Err(wasmi::Error::host(denied.clone())),
                )
                .map_err(|_| AbiProbeError::Instantiation)?;
        }
        let instance = linker
            .instantiate_and_start(&mut store, &self.module)
            .map_err(AbiProbeError::instantiation)?;
        let version = instance
            .get_typed_func::<(), i32>(&store, "hiewbie_abi")
            .map_err(|_| AbiProbeError::Instantiation)?;
        let abi = version
            .call(&mut store, ())
            .map_err(AbiProbeError::execution)?;
        self.abi_contract.check(abi).map_err(|error| match error {
            Rejection::UnsupportedVersion(abi) => AbiProbeError::UnsupportedVersion(abi),
            Rejection::Manifest(reason) => AbiProbeError::Incompatible { abi, reason },
            _ => AbiProbeError::Instantiation,
        })?;
        Ok(abi)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use wasmi::{Config, Engine, Module};

    #[test]
    fn in_bounds_growth_without_enough_fuel_is_not_a_resource_refusal() {
        // Original fixtures: one exported () -> i32 function, one memory and
        // one table, both initially size 1. Each requested growth fits the
        // allocation limits but costs more than the smaller instruction budget.
        let instructions: &[&[u8]] = &[
            &[0x41, 16, 0x40, 0],                            // memory.grow by 16 pages
            &[0xd0, 0x70, 0x41, 0x80, 0x80, 2, 0xfc, 15, 0], // table.grow by 32768
        ];
        for instructions in instructions {
            let mut bytes = b"\0asm\x01\0\0\0".to_vec();
            bytes.extend([1, 5, 1, 0x60, 0, 1, 0x7f]); // function type
            bytes.extend([3, 2, 1, 0]); // function
            bytes.extend([4, 4, 1, 0x70, 0, 1]); // table
            bytes.extend([5, 3, 1, 0, 1]); // memory
            bytes.extend([7, 7, 1, 3, b'r', b'u', b'n', 0, 0]);
            bytes.extend([
                10,
                instructions.len() as u8 + 4,
                1,
                instructions.len() as u8 + 2,
                0,
            ]);
            bytes.extend_from_slice(instructions);
            bytes.push(0x0b);
            let mut config = Config::default();
            config.consume_fuel(true);
            let engine = Engine::new(&config);
            let module = Module::new(&engine, &bytes).unwrap();
            for fuel in [1000, LOAD_FUEL] {
                let limits = StoreLimitsBuilder::new()
                    .memory_size(MAX_MEMORY_BYTES)
                    .table_elements(MAX_ABI_PROBE_TABLE_ELEMENTS)
                    .trap_on_grow_failure(true)
                    .build();
                let mut store = Store::new(&engine, ProbeLimits(limits));
                store.limiter(|limits| limits);
                store.set_fuel(LOAD_FUEL).unwrap();
                let instance = Linker::new(&engine)
                    .instantiate_and_start(&mut store, &module)
                    .unwrap();
                // Isolate the growth call from instantiation costs.
                store.set_fuel(fuel).unwrap();
                let result = instance
                    .get_typed_func::<(), i32>(&store, "run")
                    .unwrap()
                    .call(&mut store, ())
                    .map_err(AbiProbeError::execution);
                if fuel == LOAD_FUEL {
                    assert_eq!(result, Ok(1));
                } else {
                    assert_eq!(result, Err(AbiProbeError::Fuel), "{instructions:?}");
                }
            }
        }
    }
}
