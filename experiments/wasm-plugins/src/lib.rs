//! Isolated research host for a fixed-size, import-free guest ABI.

#[cfg(target_arch = "wasm32")]
mod browser;
pub mod review;

use std::fmt;

use wasmi::{
    Config, EnforcedLimits, Engine, Linker, Memory, Module, Store, StoreLimits, StoreLimitsBuilder,
    TrapCode, TypedFunc,
};

pub const ABI: i32 = 1;
pub const MAX_BLOCK_BYTES: usize = 1024;
pub const MAX_MODULE_BYTES: usize = 64 * 1024;
pub const MAX_MEMORY_BYTES: usize = 4 * 64 * 1024;
const CALL_FUEL: u64 = 100_000;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Rejection {
    ModuleSize,
    InvalidModule,
    UnexpectedImport,
    InvalidExports,
    UnsupportedVersion,
    MemoryLimit,
    InputSize,
    OutputSize,
    GuestTrap,
    Fuel,
}

impl Rejection {
    pub const fn message(self) -> &'static str {
        match self {
            Self::ModuleSize => "module exceeds the 64 KiB loading budget",
            Self::InvalidModule => "expected validated Core Wasm without a start function",
            Self::UnexpectedImport => "guest imports require an unavailable capability",
            Self::InvalidExports => "guest does not expose the required ABI functions and memory",
            Self::UnsupportedVersion => "guest requests an incompatible ABI version",
            Self::MemoryLimit => "guest memory exceeds its budget or supplied an invalid span",
            Self::InputSize => "select between 1 and 1024 bytes",
            Self::OutputSize => "guest returned a different length than the selection",
            Self::GuestTrap => "guest trapped before it returned a proposal",
            Self::Fuel => "guest exhausted its instruction budget",
        }
    }
}

impl fmt::Display for Rejection {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.message())
    }
}

impl std::error::Error for Rejection {}

pub struct Guest {
    store: Store<StoreLimits>,
    memory: Memory,
    buffer: TypedFunc<(), i32>,
    transform: TypedFunc<i32, i32>,
}

impl Guest {
    /// Validate and probe the contract without access to any editor or file.
    pub fn load(bytes: &[u8]) -> Result<Self, Rejection> {
        if bytes.len() > MAX_MODULE_BYTES {
            return Err(Rejection::ModuleSize);
        }
        let mut config = Config::default();
        config
            .consume_fuel(true)
            .allow_start_fn(false)
            .enforced_limits(EnforcedLimits::strict());
        let engine = Engine::new(&config);
        let module = Module::new(&engine, bytes).map_err(|_| Rejection::InvalidModule)?;
        if module.imports().next().is_some() {
            return Err(Rejection::UnexpectedImport);
        }
        let limits = StoreLimitsBuilder::new()
            .memory_size(MAX_MEMORY_BYTES)
            .memories(1)
            .tables(0)
            .instances(1)
            .trap_on_grow_failure(true)
            .build();
        let mut store = Store::new(&engine, limits);
        store.limiter(|limits| limits);
        store.set_fuel(CALL_FUEL).map_err(trap)?;
        let instance = Linker::new(&engine)
            .instantiate_and_start(&mut store, &module)
            .map_err(|_| Rejection::MemoryLimit)?;
        let memory = instance
            .get_memory(&store, "memory")
            .ok_or(Rejection::InvalidExports)?;
        let version = instance
            .get_typed_func::<(), i32>(&store, "abi_version")
            .map_err(|_| Rejection::InvalidExports)?;
        let buffer = instance
            .get_typed_func::<(), i32>(&store, "buffer")
            .map_err(|_| Rejection::InvalidExports)?;
        let transform = instance
            .get_typed_func::<i32, i32>(&store, "transform")
            .map_err(|_| Rejection::InvalidExports)?;
        if version.call(&mut store, ()).map_err(trap)? != ABI {
            return Err(Rejection::UnsupportedVersion);
        }
        Ok(Self {
            store,
            memory,
            buffer,
            transform,
        })
    }

    /// Run a loaded instance once. The host owns the immutable input and output.
    pub fn propose(mut self, input: &[u8]) -> Result<Vec<u8>, Rejection> {
        if input.is_empty() || input.len() > MAX_BLOCK_BYTES {
            return Err(Rejection::InputSize);
        }
        let offset = usize::try_from(self.buffer.call(&mut self.store, ()).map_err(trap)?)
            .map_err(|_| Rejection::MemoryLimit)?;
        self.memory
            .write(&mut self.store, offset, input)
            .map_err(|_| Rejection::MemoryLimit)?;
        let count = self
            .transform
            .call(&mut self.store, input.len() as i32)
            .map_err(trap)?;
        if count != input.len() as i32 {
            return Err(Rejection::OutputSize);
        }
        let mut output = vec![0; input.len()];
        self.memory
            .read(&self.store, offset, &mut output)
            .map_err(|_| Rejection::MemoryLimit)?;
        Ok(output)
    }
}

fn trap(error: wasmi::Error) -> Rejection {
    match error.as_trap_code() {
        Some(TrapCode::OutOfFuel) => Rejection::Fuel,
        Some(TrapCode::GrowthOperationLimited) => Rejection::MemoryLimit,
        _ => Rejection::GuestTrap,
    }
}
