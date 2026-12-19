//! Restricted portable execution of original x86 HEM modules.
//!
//! This module is compiled only for explicit legacy-enabled builds. The x86
//! interpreter remains outside the ordinary editor dependency graph and sees
//! only an in-memory copy of the user-selected module.

#![forbid(unsafe_code)]

mod program;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io::{Cursor, Read, Seek, Write};
use std::rc::Rc;

use hiewbie_hem::abi::{self, REGISTRATION_SIZE, Registration, Service, status};
use hiewbie_hem::gateway::{
    self, GatewayHost, GuestMemory, MemoryEvent, MemoryLedgers, TextEncoding,
};
use hiewbie_hem::portable::{self, ResourcePolicy};
use hiewbie_hem::qualification::QualifiedModule;
use hiewbie_hem::wire::{
    self, KeyRecord, MAX_CLIPBOARD_BYTES, MAX_CONSOLE_KEYS, MAX_EXTERNAL_FILE_BYTES, MemoryStats,
    Reply, Request,
};
use retrowin32::host;
use retrowin32::{FileMappingLimits, GuestCall, Machine, MachineLimits, Status};
use sha2::{Digest, Sha256};

const MODULE_HANDLE: i32 = 1;
/// retrowin32's standard input handle in its embedded Win32 process.
const GUEST_STDIN_HANDLE: u32 = 0xF11E_0100;
const STDOUT_LIMIT: usize = 64 * 1024;
/// A guest worker gets a bounded chance to publish console input after the
/// entry point returns. The machine's cumulative instruction budget also
/// applies to these steps.
const BACKGROUND_STEPS: usize = 10_000;
/// Default bytes accepted from one user-supplied HEM image.
pub const DEFAULT_MODULE_BYTES: usize = portable::DEFAULT_MODULE_BYTES as usize;
/// Implementation ceiling for one user-supplied HEM image.
pub const MAX_SUPPORTED_MODULE_BYTES: usize = portable::MAX_MODULE_BYTES as usize;
const MAX_GATEWAY_HEAP_BYTES: usize = 8 << 20;
const MAX_GATEWAY_IO_BYTES: u64 = 256 << 20;
const MAX_GATEWAY_CALLS: usize = 65_536;
/// One host callback may call HiewGate once while its outer service is active.
const MAX_GATEWAY_DEPTH: usize = 2;
const MAX_GUEST_CALLBACK_CALLS: usize = 65_536;
const MAX_BULK_MEMORY_BYTES: usize = 1 << 30;
const DEFAULT_INSTRUCTION_LIMIT: usize = 10_000_000;
const KIEWTAI_INSTRUCTION_LIMIT: usize = 400_000_000;
const DEFAULT_HOST_CALL_LIMIT: usize = 16_384;
const KIEWTAI_HOST_CALL_LIMIT: usize = 200_000;
// One scheduler step runs either a guest basic block or one host call. Keep the
// phase guard just above the independent machine budgets so it catches a stuck
// scheduler without rejecting a valid instruction-heavy module first.
const DEFAULT_PHASE_STEPS: usize = DEFAULT_INSTRUCTION_LIMIT + DEFAULT_HOST_CALL_LIMIT + 1;
const MAX_PHASE_STEPS: usize = KIEWTAI_INSTRUCTION_LIMIT + KIEWTAI_HOST_CALL_LIMIT + 1;
const DEFAULT_GUEST_MEMORY_BYTES: usize = portable::DEFAULT_MEMORY_BYTES as usize;
const DEFAULT_GUEST_ADDRESS_SPACE_BYTES: usize = portable::DEFAULT_ADDRESS_SPACE_BYTES as usize;
const ALLOWED_WIN32_SERVICES: &[&str] = &[
    "DecodePointer",
    "DeleteCriticalSection",
    "DisableThreadLibraryCalls",
    "EncodePointer",
    "EnterCriticalSection",
    "FreeEnvironmentStringsW",
    "GetACP",
    "GetCPInfo",
    "GetCommandLineA",
    "GetCurrentThreadId",
    "GetEnvironmentStringsW",
    "GetFileAttributesA",
    "GetFileType",
    "GetKeyNameTextA",
    "GetModuleFileNameA",
    "GetModuleHandleW",
    "MapVirtualKeyA",
    "GetStartupInfoA",
    "GetStdHandle",
    "GetTickCount",
    "GetVersion",
    "GetVersionExA",
    "HeapAlloc",
    "HeapCreate",
    "HeapDestroy",
    "HeapFree",
    "HeapSize",
    "InitializeCriticalSection",
    "InitializeCriticalSectionAndSpinCount",
    "IsBadCodePtr",
    "IsBadReadPtr",
    "LeaveCriticalSection",
    "SetHandleCount",
    "TlsAlloc",
    "TlsFree",
    "TlsSetValue",
    "VirtualQuery",
    "WideCharToMultiByte",
    "WriteConsoleInputA",
];
const GENERATED_FIXTURE_WIN32_SERVICES: &[&str] = &[
    "FlsAlloc",
    "FlsFree",
    "FlsGetValue",
    "FlsSetValue",
    "FreeLibrary",
    "GetCommandLineW",
    "GetCurrentProcessId",
    "GetLastError",
    "GetModuleFileNameW",
    "GetProcessHeap",
    "GetProcAddress",
    "GetSystemTimeAsFileTime",
    "GetStartupInfoW",
    "GetStringTypeA",
    "HeapReAlloc",
    "InitializeCriticalSectionEx",
    "InitializeSListHead",
    "InterlockedFlushSList",
    "IsProcessorFeaturePresent",
    "IsValidCodePage",
    "LoadLibraryExW",
    "QueryPerformanceCounter",
    "SetLastError",
    "TlsGetValue",
    "VirtualProtect",
];
const HASH_WIN32_SERVICES: &[&str] = &[
    "BCryptCloseAlgorithmProvider",
    "BCryptCreateHash",
    "BCryptDestroyHash",
    "BCryptFinishHash",
    "BCryptHashData",
    "BCryptOpenAlgorithmProvider",
    "CreateThread",
    "LoadLibraryW",
    "RtlComputeCrc32",
    "WaitForMultipleObjects",
    "retrowin32_thread_main",
];
const DOSPROG_WIN32_SERVICES: &[&str] = &[
    "CloseHandle",
    "CloseClipboard",
    "CreateFileA",
    "CreateFileMappingA",
    "DeleteFileA",
    "EmptyClipboard",
    "ExitProcess",
    "GetEnvironmentStrings",
    "GetFileSize",
    "GetModuleHandleA",
    "GetProcAddress",
    "GlobalAlloc",
    "GlobalFree",
    "GlobalLock",
    "GlobalUnlock",
    "LoadLibraryA",
    "LoadLibraryExA",
    "MapViewOfFile",
    "OpenClipboard",
    "ReadConsoleInputA",
    "RaiseException",
    "ReadFile",
    "RtlUnwind",
    "SetClipboardData",
    "SetEndOfFile",
    "SetFilePointer",
    "SetFileTime",
    "UnlockFile",
    "UnmapViewOfFile",
    "VirtualAlloc",
    "VirtualFree",
    "VirtualProtect",
    "WriteConsoleOutputW",
    "WriteFile",
    "wsprintfA",
];
const KIEWTAI_WIN32_SERVICES: &[&str] = &[
    "FlsAlloc",
    "FlsFree",
    "FlsGetValue",
    "FlsSetValue",
    "FreeLibrary",
    "GetCommandLineW",
    "GetCurrentProcessId",
    "GetLastError",
    "GetModuleFileNameW",
    "GetProcessHeap",
    "GetProcAddress",
    "GetStartupInfoW",
    "GetSystemTimeAsFileTime",
    "GetSystemTimePreciseAsFileTime",
    "HeapReAlloc",
    "InitializeCriticalSectionEx",
    "InitializeSListHead",
    "InterlockedFlushSList",
    "IsDebuggerPresent",
    "IsProcessorFeaturePresent",
    "IsValidCodePage",
    "LoadLibraryA",
    "LoadLibraryExW",
    "PulseEvent",
    "QueryPerformanceCounter",
    "SetLastError",
    "SystemTimeToFileTime",
    "TlsGetValue",
];
const SDK_SAMPLE_WIN32_SERVICES: &[&str] = &[
    "CloseHandle",
    "DeleteCriticalSection",
    "ExitProcess",
    "FlushFileBuffers",
    "FreeEnvironmentStringsA",
    "GetCurrentProcess",
    "GetEnvironmentStrings",
    "GetEnvironmentVariableA",
    "GetLastError",
    "GetModuleHandleA",
    "GetOEMCP",
    "HeapReAlloc",
    "InterlockedDecrement",
    "InterlockedIncrement",
    "LCMapStringA",
    "LCMapStringW",
    "MultiByteToWideChar",
    "RtlUnwind",
    "SetFilePointer",
    "SetLastError",
    "SetStdHandle",
    "Sleep",
    "TerminateProcess",
    "TlsFree",
    "TlsGetValue",
    "VirtualAlloc",
    "VirtualFree",
    "WriteFile",
];
const COPYAS_WIN32_SERVICES: &[&str] = &[
    "CloseClipboard",
    "EmptyClipboard",
    "FlsAlloc",
    "FlsFree",
    "FlsGetValue",
    "FlsSetValue",
    "FreeLibrary",
    "GetCommandLineW",
    "GetCurrentProcessId",
    "GetLastError",
    "GetModuleFileNameW",
    "GetProcAddress",
    "GetProcessHeap",
    "GetStartupInfoW",
    "GetSystemTimeAsFileTime",
    "GlobalAlloc",
    "GlobalLock",
    "GlobalUnlock",
    "InitializeCriticalSectionEx",
    "InitializeSListHead",
    "InterlockedFlushSList",
    "IsProcessorFeaturePresent",
    "IsValidCodePage",
    "LoadLibraryExW",
    "OpenClipboard",
    "QueryPerformanceCounter",
    "SetClipboardData",
    "SetLastError",
];
#[cfg(test)]
const COPYAS_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::Menu,
];
#[cfg(test)]
const HASHES_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::KeyBreak,
    Service::Menu,
    Service::WaitOpen,
    Service::WaitClose,
];
#[cfg(test)]
const SVD_HASHES_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::Menu,
    Service::WaitOpen,
    Service::WaitClose,
];
#[cfg(test)]
const SVD_KEYHELP_SERVICES: &[Service] = &[Service::GetMemory, Service::FreeMemory, Service::Menu];
const KEYHELP_WIN32_SERVICES: &[&str] = &[
    "CloseHandle",
    "CreateThread",
    "GetEnvironmentStrings",
    "GetProcAddress",
    "InitOnceExecuteOnce",
    "LoadLibraryA",
    "MultiByteToWideChar",
    "Sleep",
    "VirtualAlloc",
    "VirtualFree",
    "VirtualProtect",
    "retrowin32_thread_main",
];
#[cfg(test)]
const PE_ENTRY_POINT_HERE_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::Message,
    Service::GlobalToLocal,
];
#[cfg(test)]
const BLOCK_ARITHMETIC_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetStringDual,
];
#[cfg(test)]
const FILE_WALKER_SERVICES: &[Service] = &[
    Service::Message,
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::WaitOpen,
    Service::WaitClose,
    Service::Menu,
];
#[cfg(test)]
const BASE64_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::GetString,
];
#[cfg(test)]
const MBYTES2CSRC_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::Menu,
];
#[cfg(test)]
const CHECKSUM_ADJUST_SERVICES: &[Service] = &[
    Service::GetData,
    Service::KeyBreak,
    Service::Menu,
    Service::WaitOpen,
    Service::WaitClose,
];
#[cfg(test)]
const LIBVIEW_SERVICES: &[Service] = &[Service::GetData, Service::Menu];
#[cfg(test)]
const ELTORITO_SERVICES: &[Service] = &[Service::Read, Service::Menu, Service::Message];
#[cfg(test)]
const XOR_BLOCK_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::WaitOpen,
    Service::WaitClose,
    Service::KeyBreak,
    Service::GetStringDual,
];
#[cfg(test)]
const DOSPROG_GOTO_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Menu,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_BLOCK_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::Menu,
    Service::GetStringDual,
];
#[cfg(test)]
const DOSPROG_BLOCK_MD5_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::OpenForWrite,
    Service::Read,
    Service::GetString,
];
#[cfg(test)]
const DOSPROG_MBYTES2_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::OpenForWrite,
    Service::Read,
    Service::Menu,
];
#[cfg(test)]
const DOSPROG_CRACK_SERVICES: &[Service] = &[
    Service::GetData,
    Service::Read,
    Service::GetString,
    Service::WaitOpen,
    Service::WaitClose,
    Service::KeyBreak,
    Service::GetFilename,
    Service::Names,
    Service::GlobalToLocal,
];
#[cfg(test)]
const DOSPROG_BL_FILE_SERVICES: &[Service] = &[
    Service::GetData,
    Service::Read,
    Service::GetFilename,
    Service::GlobalToLocal,
    Service::KeyBreak,
];
#[cfg(test)]
const DOSPROG_LOCATE_SERVICES: &[Service] = &[Service::GetData, Service::Menu, Service::GetString];
#[cfg(test)]
const DOSPROG_PE_TAIL_SERVICES: &[Service] =
    &[Service::GetData, Service::GetString, Service::WaitClose];
#[cfg(test)]
const DOSPROG_PE_TIME_SERVICES: &[Service] = &[
    Service::GetData,
    Service::Menu,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_PE_RWE_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_PE_TAILS_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_PE_HINTS_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::LocalToGlobal,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_PE_OVL_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Menu,
    Service::GetFilename,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const DOSPROG_PE_ASLR_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];
#[cfg(test)]
const KIEWTAI_SERVICES: &[Service] = &[
    Service::GetData,
    Service::GetMemory,
    Service::FreeMemory,
    Service::Read,
    Service::Menu,
    Service::Names,
    Service::ColorMarker,
];
#[cfg(test)]
const SDK_SAMPLE1_SERVICES: &[Service] = &[
    Service::GetData,
    Service::Hem2HemGate,
    Service::Message,
    Service::Window,
    Service::Menu,
    Service::GetString,
    Service::WaitOpen,
    Service::WaitClose,
    Service::KeyBreak,
];
#[cfg(test)]
const SDK_SAMPLE2_SERVICES: &[Service] = &[Service::Message];
#[cfg(test)]
const DOSPROG_PE_SPLIT_SERVICES: &[Service] =
    &[Service::GetData, Service::GetString, Service::Menu];
#[cfg(test)]
const DOSPROG_KBD_CYR_SERVICES: &[Service] = &[Service::GetData, Service::Menu, Service::WaitClose];
#[cfg(test)]
const DOSPROG_CURSOR_SERVICES: &[Service] = &[Service::GetData, Service::Menu, Service::WaitClose];
#[cfg(test)]
const DOSPROG_PE_WIN9X_SERVICES: &[Service] = &[
    Service::GetData,
    Service::OpenForWrite,
    Service::Read,
    Service::Write,
    Service::GetString,
    Service::WaitClose,
    Service::SetError,
];

/// An original module whose exact public artifact and observed service profile
/// are qualified for the first restricted portable runtime.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OriginalModule {
    PeEntryPointHere105,
    SubBlock100,
    AddBlock100,
    FileWalker112,
    DosprogBase64100,
    Mbytes2Csrc100,
    CheckSumAdjust133,
    LibView101,
    ElTorito100,
    XorBlock100,
    DosprogGoto001a,
    DosprogBlock100,
    DosprogBlockMd5100,
    DosprogMbytes2100,
    DosprogCrack004a,
    DosprogPeSplit100,
    DosprogPeWin9x100,
    DosprogKbdCyr001a,
    DosprogCursor001a,
    Kiewtai050,
    SdkSample1120,
    SdkSample201,
    DosprogBlFile100,
    DosprogLocate001a,
    MercesCopyAs200,
    MercesHashes200,
    SvdCopyAs100,
    SvdHashes102,
    SvdKeyhelp102,
    TavisoHiewkey01,
    DosprogPeTail100,
    DosprogPeTime100,
    DosprogPeRwe100,
    DosprogPeTails100,
    DosprogPeHints100,
    DosprogPeOvl100,
    DosprogPeAslr100,
}

impl OriginalModule {
    #[cfg(test)]
    const ALL: [Self; 37] = [
        Self::PeEntryPointHere105,
        Self::SubBlock100,
        Self::AddBlock100,
        Self::FileWalker112,
        Self::DosprogBase64100,
        Self::Mbytes2Csrc100,
        Self::CheckSumAdjust133,
        Self::LibView101,
        Self::ElTorito100,
        Self::XorBlock100,
        Self::DosprogGoto001a,
        Self::DosprogBlock100,
        Self::DosprogBlockMd5100,
        Self::DosprogMbytes2100,
        Self::DosprogCrack004a,
        Self::DosprogPeSplit100,
        Self::DosprogPeWin9x100,
        Self::DosprogKbdCyr001a,
        Self::DosprogCursor001a,
        Self::Kiewtai050,
        Self::SdkSample1120,
        Self::SdkSample201,
        Self::DosprogBlFile100,
        Self::DosprogLocate001a,
        Self::MercesCopyAs200,
        Self::MercesHashes200,
        Self::SvdCopyAs100,
        Self::SvdHashes102,
        Self::SvdKeyhelp102,
        Self::TavisoHiewkey01,
        Self::DosprogPeTail100,
        Self::DosprogPeTime100,
        Self::DosprogPeRwe100,
        Self::DosprogPeTails100,
        Self::DosprogPeHints100,
        Self::DosprogPeOvl100,
        Self::DosprogPeAslr100,
    ];

    /// Returns the qualified profile for these exact public module bytes.
    ///
    /// The observed digest is deliberately not returned or included in an
    /// error. A caller can use the profile name for a stable diagnostic.
    #[must_use]
    pub fn identify(module: &[u8]) -> Option<Self> {
        let digest = Sha256::digest(module);
        QualifiedModule::identify_digest(&digest).map(Self::from_qualified)
    }

    #[must_use]
    pub const fn name(self) -> &'static str {
        self.qualified().name()
    }

    const fn file_name(self) -> &'static str {
        self.qualified().file_name()
    }

    const fn digest(self) -> &'static [u8; 32] {
        self.qualified().digest()
    }

    const fn qualified(self) -> QualifiedModule {
        match self {
            Self::PeEntryPointHere105 => QualifiedModule::PeEntryPointHere105,
            Self::SubBlock100 => QualifiedModule::SubBlock100,
            Self::AddBlock100 => QualifiedModule::AddBlock100,
            Self::FileWalker112 => QualifiedModule::FileWalker112,
            Self::DosprogBase64100 => QualifiedModule::DosprogBase64100,
            Self::Mbytes2Csrc100 => QualifiedModule::Mbytes2Csrc100,
            Self::CheckSumAdjust133 => QualifiedModule::CheckSumAdjust133,
            Self::LibView101 => QualifiedModule::LibView101,
            Self::ElTorito100 => QualifiedModule::ElTorito100,
            Self::XorBlock100 => QualifiedModule::XorBlock100,
            Self::DosprogGoto001a => QualifiedModule::DosprogGoto001a,
            Self::DosprogBlock100 => QualifiedModule::DosprogBlock100,
            Self::DosprogBlockMd5100 => QualifiedModule::DosprogBlockMd5100,
            Self::DosprogMbytes2100 => QualifiedModule::DosprogMbytes2100,
            Self::DosprogCrack004a => QualifiedModule::DosprogCrack004a,
            Self::DosprogPeSplit100 => QualifiedModule::DosprogPeSplit100,
            Self::DosprogPeWin9x100 => QualifiedModule::DosprogPeWin9x100,
            Self::DosprogKbdCyr001a => QualifiedModule::DosprogKbdCyr001a,
            Self::DosprogCursor001a => QualifiedModule::DosprogCursor001a,
            Self::Kiewtai050 => QualifiedModule::Kiewtai050,
            Self::SdkSample1120 => QualifiedModule::SdkSample1120,
            Self::SdkSample201 => QualifiedModule::SdkSample201,
            Self::DosprogBlFile100 => QualifiedModule::DosprogBlFile100,
            Self::DosprogLocate001a => QualifiedModule::DosprogLocate001a,
            Self::MercesCopyAs200 => QualifiedModule::MercesCopyAs200,
            Self::MercesHashes200 => QualifiedModule::MercesHashes200,
            Self::SvdCopyAs100 => QualifiedModule::SvdCopyAs100,
            Self::SvdHashes102 => QualifiedModule::SvdHashes102,
            Self::SvdKeyhelp102 => QualifiedModule::SvdKeyhelp102,
            Self::TavisoHiewkey01 => QualifiedModule::TavisoHiewkey01,
            Self::DosprogPeTail100 => QualifiedModule::DosprogPeTail100,
            Self::DosprogPeTime100 => QualifiedModule::DosprogPeTime100,
            Self::DosprogPeRwe100 => QualifiedModule::DosprogPeRwe100,
            Self::DosprogPeTails100 => QualifiedModule::DosprogPeTails100,
            Self::DosprogPeHints100 => QualifiedModule::DosprogPeHints100,
            Self::DosprogPeOvl100 => QualifiedModule::DosprogPeOvl100,
            Self::DosprogPeAslr100 => QualifiedModule::DosprogPeAslr100,
        }
    }

    const fn from_qualified(module: QualifiedModule) -> Self {
        match module {
            QualifiedModule::PeEntryPointHere105 => Self::PeEntryPointHere105,
            QualifiedModule::SubBlock100 => Self::SubBlock100,
            QualifiedModule::AddBlock100 => Self::AddBlock100,
            QualifiedModule::FileWalker112 => Self::FileWalker112,
            QualifiedModule::DosprogBase64100 => Self::DosprogBase64100,
            QualifiedModule::Mbytes2Csrc100 => Self::Mbytes2Csrc100,
            QualifiedModule::CheckSumAdjust133 => Self::CheckSumAdjust133,
            QualifiedModule::LibView101 => Self::LibView101,
            QualifiedModule::ElTorito100 => Self::ElTorito100,
            QualifiedModule::XorBlock100 => Self::XorBlock100,
            QualifiedModule::DosprogGoto001a => Self::DosprogGoto001a,
            QualifiedModule::DosprogBlock100 => Self::DosprogBlock100,
            QualifiedModule::DosprogBlockMd5100 => Self::DosprogBlockMd5100,
            QualifiedModule::DosprogMbytes2100 => Self::DosprogMbytes2100,
            QualifiedModule::DosprogCrack004a => Self::DosprogCrack004a,
            QualifiedModule::DosprogPeSplit100 => Self::DosprogPeSplit100,
            QualifiedModule::DosprogPeWin9x100 => Self::DosprogPeWin9x100,
            QualifiedModule::DosprogKbdCyr001a => Self::DosprogKbdCyr001a,
            QualifiedModule::DosprogCursor001a => Self::DosprogCursor001a,
            QualifiedModule::Kiewtai050 => Self::Kiewtai050,
            QualifiedModule::SdkSample1120 => Self::SdkSample1120,
            QualifiedModule::SdkSample201 => Self::SdkSample201,
            QualifiedModule::DosprogBlFile100 => Self::DosprogBlFile100,
            QualifiedModule::DosprogLocate001a => Self::DosprogLocate001a,
            QualifiedModule::MercesCopyAs200 => Self::MercesCopyAs200,
            QualifiedModule::MercesHashes200 => Self::MercesHashes200,
            QualifiedModule::SvdCopyAs100 => Self::SvdCopyAs100,
            QualifiedModule::SvdHashes102 => Self::SvdHashes102,
            QualifiedModule::SvdKeyhelp102 => Self::SvdKeyhelp102,
            QualifiedModule::TavisoHiewkey01 => Self::TavisoHiewkey01,
            QualifiedModule::DosprogPeTail100 => Self::DosprogPeTail100,
            QualifiedModule::DosprogPeTime100 => Self::DosprogPeTime100,
            QualifiedModule::DosprogPeRwe100 => Self::DosprogPeRwe100,
            QualifiedModule::DosprogPeTails100 => Self::DosprogPeTails100,
            QualifiedModule::DosprogPeHints100 => Self::DosprogPeHints100,
            QualifiedModule::DosprogPeOvl100 => Self::DosprogPeOvl100,
            QualifiedModule::DosprogPeAslr100 => Self::DosprogPeAslr100,
        }
    }

    #[cfg(test)]
    const fn services(self) -> &'static [Service] {
        match self {
            Self::PeEntryPointHere105 => PE_ENTRY_POINT_HERE_SERVICES,
            Self::SubBlock100 | Self::AddBlock100 => BLOCK_ARITHMETIC_SERVICES,
            Self::FileWalker112 => FILE_WALKER_SERVICES,
            Self::DosprogBase64100 => BASE64_SERVICES,
            Self::Mbytes2Csrc100 => MBYTES2CSRC_SERVICES,
            Self::CheckSumAdjust133 => CHECKSUM_ADJUST_SERVICES,
            Self::LibView101 => LIBVIEW_SERVICES,
            Self::ElTorito100 => ELTORITO_SERVICES,
            Self::XorBlock100 => XOR_BLOCK_SERVICES,
            Self::DosprogGoto001a => DOSPROG_GOTO_SERVICES,
            Self::DosprogBlock100 => DOSPROG_BLOCK_SERVICES,
            Self::DosprogBlockMd5100 => DOSPROG_BLOCK_MD5_SERVICES,
            Self::DosprogMbytes2100 => DOSPROG_MBYTES2_SERVICES,
            Self::DosprogCrack004a => DOSPROG_CRACK_SERVICES,
            Self::DosprogPeSplit100 => DOSPROG_PE_SPLIT_SERVICES,
            Self::DosprogPeWin9x100 => DOSPROG_PE_WIN9X_SERVICES,
            Self::DosprogKbdCyr001a => DOSPROG_KBD_CYR_SERVICES,
            Self::DosprogCursor001a => DOSPROG_CURSOR_SERVICES,
            Self::Kiewtai050 => KIEWTAI_SERVICES,
            Self::SdkSample1120 => SDK_SAMPLE1_SERVICES,
            Self::SdkSample201 => SDK_SAMPLE2_SERVICES,
            Self::DosprogBlFile100 => DOSPROG_BL_FILE_SERVICES,
            Self::DosprogLocate001a => DOSPROG_LOCATE_SERVICES,
            Self::MercesCopyAs200 | Self::SvdCopyAs100 => COPYAS_SERVICES,
            Self::MercesHashes200 => HASHES_SERVICES,
            Self::SvdHashes102 => SVD_HASHES_SERVICES,
            Self::SvdKeyhelp102 | Self::TavisoHiewkey01 => SVD_KEYHELP_SERVICES,
            Self::DosprogPeTail100 => DOSPROG_PE_TAIL_SERVICES,
            Self::DosprogPeTime100 => DOSPROG_PE_TIME_SERVICES,
            Self::DosprogPeRwe100 => DOSPROG_PE_RWE_SERVICES,
            Self::DosprogPeTails100 => DOSPROG_PE_TAILS_SERVICES,
            Self::DosprogPeHints100 => DOSPROG_PE_HINTS_SERVICES,
            Self::DosprogPeOvl100 => DOSPROG_PE_OVL_SERVICES,
            Self::DosprogPeAslr100 => DOSPROG_PE_ASLR_SERVICES,
        }
    }

    #[cfg(test)]
    const fn win32_profile(self) -> Win32Profile {
        match self {
            Self::PeEntryPointHere105 => Win32Profile::NoServices,
            Self::SubBlock100
            | Self::AddBlock100
            | Self::FileWalker112
            | Self::XorBlock100
            | Self::DosprogPeWin9x100 => Win32Profile::RecordedOriginalModules,
            Self::Mbytes2Csrc100
            | Self::CheckSumAdjust133
            | Self::LibView101
            | Self::ElTorito100
            | Self::DosprogBase64100
            | Self::DosprogGoto001a
            | Self::DosprogBlock100
            | Self::DosprogBlockMd5100
            | Self::DosprogMbytes2100
            | Self::DosprogCrack004a
            | Self::DosprogPeSplit100
            | Self::DosprogKbdCyr001a
            | Self::DosprogCursor001a
            | Self::DosprogBlFile100
            | Self::DosprogLocate001a
            | Self::DosprogPeTail100
            | Self::DosprogPeTime100
            | Self::DosprogPeRwe100
            | Self::DosprogPeTails100
            | Self::DosprogPeHints100
            | Self::DosprogPeOvl100
            | Self::DosprogPeAslr100 => Win32Profile::DosprogRuntime,
            Self::Kiewtai050 => Win32Profile::KiewtaiRuntime,
            Self::SdkSample1120 | Self::SdkSample201 => Win32Profile::SdkSampleRuntime,
            Self::MercesCopyAs200 | Self::SvdCopyAs100 => Win32Profile::CopyAsRuntime,
            Self::MercesHashes200 | Self::SvdHashes102 => Win32Profile::HashRuntime,
            Self::SvdKeyhelp102 | Self::TavisoHiewkey01 => Win32Profile::KeyhelpRuntime,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Win32Profile {
    /// A module with no imported Win32 service, such as PeEntryPointHere 1.05.
    NoServices,
    /// Calls reached by the qualified XorBlock workflow.
    RecordedOriginalModules,
    /// Calls reached by the selected dosprog modules and their shared runtime.
    DosprogRuntime,
    /// Calls reached by the exact Kiewtai 0.5 structured-parser workflow.
    KiewtaiRuntime,
    /// Runtime imports of the exact SDK 0.54 Sample1 and Sample2 binaries.
    SdkSampleRuntime,
    /// Calls reached by the exact Merces CopyAs clipboard workflow.
    CopyAsRuntime,
    /// Deterministic CNG hashes, CRC-32, and worker waits used by hash modules.
    HashRuntime,
    /// Guest worker and bounded console input used by Keyhelp variants.
    KeyhelpRuntime,
    /// Additional deterministic runtime initialization used by our generated fixture.
    GeneratedFixture,
}

impl Win32Profile {
    fn additional_services(self) -> &'static [&'static str] {
        match self {
            Self::NoServices | Self::RecordedOriginalModules => &[],
            Self::DosprogRuntime => DOSPROG_WIN32_SERVICES,
            Self::KiewtaiRuntime => KIEWTAI_WIN32_SERVICES,
            Self::SdkSampleRuntime => SDK_SAMPLE_WIN32_SERVICES,
            Self::CopyAsRuntime => COPYAS_WIN32_SERVICES,
            Self::HashRuntime => HASH_WIN32_SERVICES,
            Self::KeyhelpRuntime => KEYHELP_WIN32_SERVICES,
            Self::GeneratedFixture => GENERATED_FIXTURE_WIN32_SERVICES,
        }
    }

    const fn includes_recorded_original_services(self) -> bool {
        !matches!(self, Self::NoServices)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Limits {
    pub module_bytes: usize,
    /// The guest's allocation budget. See [`portable::ResourcePolicy`].
    pub memory_bytes: usize,
    /// The ceiling of the guest's address space; images at their preferred
    /// bases may use it above the budget. See [`portable::plan_guest`].
    pub address_space_bytes: usize,
    pub gateway_heap_bytes: usize,
    pub gateway_io_bytes: u64,
    pub gateway_calls: usize,
    pub guest_callback_calls: usize,
    pub instructions: usize,
    pub host_calls: usize,
    pub bulk_memory_bytes: usize,
    pub initialization_steps: usize,
    pub execution_steps: usize,
    pub teardown_steps: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            module_bytes: DEFAULT_MODULE_BYTES,
            memory_bytes: DEFAULT_GUEST_MEMORY_BYTES,
            address_space_bytes: DEFAULT_GUEST_ADDRESS_SPACE_BYTES,
            gateway_heap_bytes: 8 << 20,
            gateway_io_bytes: MAX_GATEWAY_IO_BYTES,
            gateway_calls: 16_384,
            guest_callback_calls: 16_384,
            instructions: DEFAULT_INSTRUCTION_LIMIT,
            host_calls: DEFAULT_HOST_CALL_LIMIT,
            bulk_memory_bytes: 64 << 20,
            initialization_steps: DEFAULT_PHASE_STEPS,
            execution_steps: DEFAULT_PHASE_STEPS,
            teardown_steps: DEFAULT_PHASE_STEPS,
        }
    }
}

impl Limits {
    /// Resource budgets shared by every portable HEM artifact.
    ///
    /// Qualification never changes runtime authority or ceilings. The larger
    /// measured Kiewtai budget is therefore the bounded generic ceiling for
    /// qualified and best-effort modules alike.
    #[must_use]
    pub fn for_portable_module() -> Self {
        Self {
            instructions: KIEWTAI_INSTRUCTION_LIMIT,
            host_calls: KIEWTAI_HOST_CALL_LIMIT,
            execution_steps: MAX_PHASE_STEPS,
            ..Self::default()
        }
    }

    /// Compatibility spelling for callers that qualify an exact artifact.
    #[must_use]
    pub fn for_original_module(_module: OriginalModule) -> Self {
        Self::for_portable_module()
    }
}

/// Guest memory for a module and its peers, from their PE headers. An image
/// whose header does not parse gets no room above the budget; the loader
/// reports what is wrong with it.
fn guest_layout(
    limits: &Limits,
    module: &[u8],
    peers: &[(String, Vec<u8>)],
) -> Result<portable::GuestLayout, Error> {
    let budget = u32::try_from(limits.memory_bytes)
        .map_err(|_| Error::Create("guest memory does not fit the guest ABI".into()))?;
    let ceiling = u32::try_from(limits.address_space_bytes)
        .map_err(|_| Error::Create("guest address space does not fit the guest ABI".into()))?;
    let images: Vec<(u32, u32)> = std::iter::once(module)
        .chain(peers.iter().map(|(_, bytes)| bytes.as_slice()))
        .filter_map(|bytes| hiewbie_hem::imports::header(bytes).ok())
        .map(|image| (image.image_base, image.size_of_image))
        .collect();
    Ok(portable::plan_guest(budget, ceiling, &images))
}

/// The editor-facing side of one portable HEM session.
///
/// Guest pointers never cross this boundary. The runtime translates checked
/// SDK packets into owned [`Request`] values and copies owned [`Reply`] values
/// back into guest memory.
pub trait GatewayExchange {
    /// Whether this module profile exposes one checked SDK service.
    fn service_allowed(&mut self, service: Service) -> bool;
    /// Exchange one owned request with the editor or a headless oracle.
    fn request(&mut self, request: Request) -> Reply;
    /// Record a stable diagnostic about a malformed or unsupported call.
    fn note(&mut self, text: String);
    /// Decode module text into UTF-8 without exposing a guest pointer.
    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String;
    /// Encode UTF-8 text for a checked guest buffer.
    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8>;
    /// Record one Hem2Hem lookup after the portable runtime has resolved it.
    fn gate_requested(&mut self, _short_name: &[u8], _result: i32) {}
}

#[derive(Default)]
struct RejectAll;

impl GatewayExchange for RejectAll {
    fn service_allowed(&mut self, _service: Service) -> bool {
        false
    }

    fn request(&mut self, _request: Request) -> Reply {
        Reply::Status(status::SERVICE_INVALID)
    }

    fn note(&mut self, _text: String) {}

    fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
        String::from_utf8_lossy(bytes).into_owned()
    }

    fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
        text.as_bytes().to_vec()
    }
}

struct GatewayState {
    exchange: Box<dyn GatewayExchange>,
    allowed_services: Option<Vec<Service>>,
    module: String,
    phase: &'static str,
    known_handles: Vec<i32>,
    peer_gates: Vec<(Vec<u8>, u32)>,
    heap: GuestHeap,
    io_limit: u64,
    io_bytes: u64,
    io_failure: Option<GatewayIoFailure>,
    call_limit: usize,
    calls: usize,
    depth: usize,
    call_failure: Option<GatewayCallFailure>,
    callback_ranges: Vec<std::ops::Range<u32>>,
    callback_limit: usize,
    callback_calls: usize,
    callback_depth: usize,
    denied: Vec<String>,
    notes: Vec<String>,
    trace: Vec<GatewayTraceEvent>,
    /// The SDK memory calls of each module, for F6 Info.
    ledgers: MemoryLedgers,
}

impl GatewayState {
    fn new(
        exchange: Box<dyn GatewayExchange>,
        allowed_services: Option<Vec<Service>>,
        module: String,
        heap: GuestHeap,
        io_limit: u64,
        call_limit: usize,
        callback_limit: usize,
    ) -> Self {
        Self {
            exchange,
            allowed_services,
            module,
            phase: "initialization",
            known_handles: vec![MODULE_HANDLE],
            peer_gates: Vec::new(),
            heap,
            io_limit,
            io_bytes: 0,
            io_failure: None,
            call_limit,
            calls: 0,
            depth: 0,
            call_failure: None,
            callback_ranges: Vec::new(),
            callback_limit,
            callback_calls: 0,
            callback_depth: 0,
            denied: Vec::new(),
            notes: Vec::new(),
            trace: Vec::new(),
            ledgers: MemoryLedgers::default(),
        }
    }

    fn note(&mut self, text: String) {
        self.notes.push(text.clone());
        self.exchange.note(text);
    }

    fn charge_io(&mut self, bytes: u64) -> bool {
        let Some(total) = self.io_bytes.checked_add(bytes) else {
            self.fail_io(bytes);
            return false;
        };
        if total > self.io_limit {
            self.fail_io(bytes);
            return false;
        }
        self.io_bytes = total;
        true
    }

    fn fail_io(&mut self, requested: u64) {
        if self.io_failure.is_none() {
            let failure = GatewayIoFailure {
                used: self.io_bytes,
                requested,
                limit: self.io_limit,
            };
            self.note(format!(
                "cumulative gateway I/O limit reached: used {}, requested {}, limit {} bytes",
                failure.used, failure.requested, failure.limit
            ));
            self.io_failure = Some(failure);
        }
    }

    fn begin_call(&mut self) -> bool {
        if self.depth >= MAX_GATEWAY_DEPTH {
            if self.call_failure.is_none() {
                self.note(format!(
                    "portable HEM gateway callback depth limit reached: limit {MAX_GATEWAY_DEPTH}"
                ));
                self.call_failure = Some(GatewayCallFailure::Reentrant);
            }
            return false;
        }
        if self.depth != 0 && self.callback_depth == 0 {
            if self.call_failure.is_none() {
                self.note(
                    "portable HEM nested gateway call is outside a registered guest callback"
                        .into(),
                );
                self.call_failure = Some(GatewayCallFailure::Reentrant);
            }
            return false;
        }
        if self.calls >= self.call_limit {
            if self.call_failure.is_none() {
                self.note(format!(
                    "portable HEM gateway call limit reached: used {}, limit {}",
                    self.calls, self.call_limit
                ));
                self.call_failure = Some(GatewayCallFailure::Count {
                    used: self.calls,
                    limit: self.call_limit,
                });
            }
            return false;
        }
        self.calls += 1;
        self.depth += 1;
        true
    }

    fn end_call(&mut self) {
        debug_assert_ne!(self.depth, 0);
        self.depth -= 1;
    }

    fn begin_guest_callback(&mut self, callback: u32) -> bool {
        if !self
            .callback_ranges
            .iter()
            .any(|image| image.contains(&callback))
        {
            self.note(format!(
                "portable HEM guest callback address {callback:#010x} is outside every registered module image"
            ));
            return false;
        }
        if self.callback_depth != 0 {
            self.note("portable HEM guest callback depth limit reached: limit 1".into());
            return false;
        }
        if self.callback_calls >= self.callback_limit {
            self.note(format!(
                "portable HEM guest callback call limit reached: used {}, limit {}",
                self.callback_calls, self.callback_limit
            ));
            return false;
        }
        self.callback_calls += 1;
        self.callback_depth = 1;
        true
    }

    fn end_guest_callback(&mut self) {
        debug_assert_eq!(self.callback_depth, 1);
        self.callback_depth = 0;
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct GatewayIoFailure {
    used: u64,
    requested: u64,
    limit: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum GatewayCallFailure {
    Count { used: usize, limit: usize },
    Reentrant,
}

#[derive(Debug)]
struct GuestHeap {
    free: BTreeMap<u32, u32>,
    live: BTreeMap<u32, u32>,
}

impl GuestHeap {
    fn new(address: u32, bytes: u32) -> Self {
        Self {
            free: BTreeMap::from([(address, bytes)]),
            live: BTreeMap::new(),
        }
    }

    fn aligned(bytes: u32) -> Option<u32> {
        bytes.max(1).checked_add(3).map(|size| size & !3)
    }

    fn allocate(&mut self, bytes: u32) -> Option<(u32, u32)> {
        let bytes = Self::aligned(bytes)?;
        let (&address, &available) = self.free.iter().find(|(_, size)| **size >= bytes)?;
        let next = address.checked_add(bytes)?;
        self.free.remove(&address);
        if available > bytes {
            self.free.insert(next, available - bytes);
        }
        self.live.insert(address, bytes);
        Some((address, bytes))
    }

    fn release(&mut self, address: u32) -> Option<u32> {
        let bytes = self.live.remove(&address)?;
        self.insert_free(address, bytes);
        Some(bytes)
    }

    fn live_bytes(&self, address: u32) -> Option<u32> {
        self.live.get(&address).copied()
    }

    fn resize_in_place(&mut self, address: u32, requested: u32) -> Option<(u32, u32)> {
        let old = self.live_bytes(address)?;
        let new = Self::aligned(requested)?;
        if new == old {
            return Some((old, new));
        }
        if new < old {
            let remainder = address.checked_add(new)?;
            self.live.insert(address, new);
            self.insert_free(remainder, old - new);
            return Some((old, new));
        }

        let end = address.checked_add(old)?;
        let available = self.free.get(&end).copied()?;
        let growth = new - old;
        if available < growth {
            return None;
        }
        let remainder = end.checked_add(growth)?;
        self.free.remove(&end);
        if available > growth {
            self.free.insert(remainder, available - growth);
        }
        self.live.insert(address, new);
        Some((old, new))
    }

    fn insert_free(&mut self, mut address: u32, mut bytes: u32) {
        if let Some((&previous, &previous_bytes)) = self.free.range(..address).next_back()
            && previous.checked_add(previous_bytes) == Some(address)
        {
            self.free.remove(&previous);
            address = previous;
            bytes = bytes.saturating_add(previous_bytes);
        }
        if let Some((&next, &next_bytes)) = self.free.range(address..).next()
            && address.checked_add(bytes) == Some(next)
        {
            self.free.remove(&next);
            bytes = bytes.saturating_add(next_bytes);
        }
        self.free.insert(address, bytes);
    }
}

#[derive(Debug)]
pub enum Error {
    Create(String),
    Lifecycle(String),
    Load(String),
    ModuleIdentity(&'static str),
    MissingExport(&'static str),
    ModuleStatus(i32),
    Registration(i32),
    GuestMemory(String),
    GuestPointer {
        purpose: &'static str,
        address: u32,
    },
    DeniedHostOperation {
        module: String,
        phase: &'static str,
        operation: String,
    },
    GatewayIoLimit {
        used: u64,
        requested: u64,
        limit: u64,
    },
    GatewayCallLimit {
        used: usize,
        limit: usize,
    },
    GatewayReentry,
    Retired,
    Unloaded,
    SchedulerLimit {
        phase: &'static str,
        steps: usize,
    },
    Engine {
        module: String,
        phase: &'static str,
        detail: String,
    },
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Create(message) => {
                write!(formatter, "cannot create portable HEM runtime: {message}")
            }
            Self::Lifecycle(message) => {
                write!(formatter, "portable HEM lifecycle failed: {message}")
            }
            Self::Load(message) => write!(formatter, "cannot load HEM module: {message}"),
            Self::ModuleIdentity(profile) => write!(
                formatter,
                "portable HEM module does not match the qualified {profile} artifact"
            ),
            Self::MissingExport(name) => write!(formatter, "HEM module has no {name} export"),
            Self::ModuleStatus(code) => write!(formatter, "HEM module returned status {code}"),
            Self::Registration(code) => match status::describe(*code) {
                Some(reason) => write!(formatter, "invalid HEM registration: {reason} ({code})"),
                None => write!(formatter, "invalid HEM registration: {code}"),
            },
            Self::GuestMemory(message) => write!(formatter, "invalid guest memory: {message}"),
            Self::GuestPointer { purpose, address } => write!(
                formatter,
                "HEM {purpose} address {address:#010x} is outside the module image"
            ),
            Self::DeniedHostOperation {
                module, operation, ..
            } if operation == READ_ONLY_CHANGE => write!(
                formatter,
                "{module} tried to change a read-only file; the change was refused"
            ),
            Self::DeniedHostOperation {
                module,
                phase,
                operation,
            } => write!(
                formatter,
                "portable HEM module {module} stopped during {phase}: denied host operation {operation}"
            ),
            Self::GatewayIoLimit {
                used,
                requested,
                limit,
            } => write!(
                formatter,
                "portable HEM cumulative gateway I/O limit reached: used {used}, requested {requested}, limit {limit} bytes"
            ),
            Self::GatewayCallLimit { used, limit } => write!(
                formatter,
                "portable HEM gateway call limit reached: used {used}, limit {limit}"
            ),
            Self::GatewayReentry => write!(
                formatter,
                "portable HEM gateway callback depth limit reached: limit {MAX_GATEWAY_DEPTH}"
            ),
            Self::Retired => write!(
                formatter,
                "portable HEM module is retired after a failed guest call"
            ),
            Self::Unloaded => write!(formatter, "portable HEM module is unloaded"),
            Self::SchedulerLimit { phase, steps } => {
                write!(
                    formatter,
                    "portable HEM {phase} scheduler limit reached at {steps} steps"
                )
            }
            Self::Engine {
                module,
                phase,
                detail,
            } => write!(
                formatter,
                "portable HEM module {module} stopped during {phase}: {detail}"
            ),
        }
    }
}

impl std::error::Error for Error {}

#[derive(Default)]
struct HostState {
    exit: Cell<Option<u32>>,
    /// Deterministic guest milliseconds. A finite wait advances this clock to
    /// its deadline without holding the editor's child process asleep.
    ticks: Cell<u32>,
    denied: RefCell<Option<String>>,
    stdout: RefCell<Vec<u8>>,
    console_input: RefCell<Vec<KeyRecord>>,
    fed_input: RefCell<Option<[u8; 20]>>,
    fed_input_taken: Cell<bool>,
}

/// The denial recorded when a module tries to change a file that the editor
/// granted only for reading, such as a document open read-only. The editor
/// shows it as the reason the module stopped.
const READ_ONLY_CHANGE: &str = "change to a read-only file";

impl HostState {
    fn deny(&self, operation: impl Into<String>) {
        let mut denied = self.denied.borrow_mut();
        if denied.is_none() {
            *denied = Some(operation.into());
        }
    }
}

struct RestrictedHost {
    files: BTreeMap<String, Vec<u8>>,
    external: FileAuthority,
    state: Rc<HostState>,
}

impl RestrictedHost {
    fn new(
        module_name: &str,
        module: Vec<u8>,
        peers: Vec<(String, Vec<u8>)>,
        external: FileAuthority,
        state: Rc<HostState>,
    ) -> Self {
        let mut files = BTreeMap::from([(module_name.to_ascii_lowercase(), module)]);
        files.extend(
            peers
                .into_iter()
                .map(|(name, bytes)| (name.to_ascii_lowercase(), bytes)),
        );
        Self {
            files,
            external,
            state,
        }
    }

    fn file_name(path: &host::WindowsPath) -> String {
        String::from_utf8_lossy(path.file_name().unwrap_or(path.as_bytes())).to_ascii_lowercase()
    }

    fn deny(&self, operation: impl Into<String>) {
        self.state.deny(operation);
    }
}

struct MemoryFile(Cursor<Vec<u8>>);

impl Read for MemoryFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer)
    }
}

impl Write for MemoryFile {
    fn write(&mut self, _buffer: &[u8]) -> std::io::Result<usize> {
        Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "portable HEM module files are read-only",
        ))
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for MemoryFile {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.seek(position)
    }
}

impl host::File for MemoryFile {
    fn stat(&self) -> Result<host::Stat, host::ERROR> {
        Ok(file_stat(self.0.get_ref().len()))
    }

    fn set_len(&self, _length: u64) -> Result<(), host::ERROR> {
        Err(host::ERROR::ACCESS_DENIED)
    }
}

fn file_stat(length: usize) -> host::Stat {
    host::Stat {
        kind: host::StatKind::File,
        size: length as u64,
        atime: 0,
        ctime: 0,
        mtime: 0,
    }
}

#[derive(Debug)]
struct GrantedFile {
    path: String,
    bytes: Vec<u8>,
    writable: bool,
    existed: bool,
    dirty: bool,
    modified_unix_nanos: Option<i64>,
    published_modified_unix_nanos: Option<i64>,
    time_dirty: bool,
    derived: bool,
}

/// Explicit in-memory file authority shared by the portable gateway and its
/// restricted Win32 host. A grant carries bytes selected by the editor; this
/// type never opens a host path itself.
#[derive(Clone, Default)]
pub struct FileAuthority(Rc<RefCell<BTreeMap<String, Rc<RefCell<GrantedFile>>>>>);

/// One completed write to an explicitly granted file.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileOutput {
    pub path: String,
    pub bytes: Vec<u8>,
}

/// A metadata change made to a granted file during a successful invocation.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct FileTimeOutput {
    pub path: String,
    pub modified_unix_nanos: i64,
}

impl FileAuthority {
    fn key(path: &str) -> Option<String> {
        (!path.is_empty()).then(|| path.replace('/', "\\").to_ascii_lowercase())
    }

    fn windows_key(path: &host::WindowsPath) -> Option<String> {
        Self::key(&String::from_utf8_lossy(path.as_bytes()))
    }

    fn derived_name(&self, path: &host::WindowsPath) -> Option<String> {
        let raw = std::str::from_utf8(path.as_bytes()).ok()?;
        let normalized = raw.replace('/', "\\");
        let leaf = normalized
            .strip_prefix("C:\\hiewbie\\")
            .or_else(|| normalized.strip_prefix("c:\\hiewbie\\"))
            .unwrap_or(&normalized);
        if portable::safe_output_leaf(leaf) {
            return Some(leaf.to_owned());
        }
        // Some modules append an extension to GetData's exact document path.
        // This creates another private output, never a host file handle.
        self.0.borrow().values().find_map(|file| {
            let file = file.borrow();
            if file.derived {
                return None;
            }
            normalized
                .strip_prefix(&file.path.replace('/', "\\"))
                .and_then(|suffix| suffix.strip_prefix('.'))
                .filter(|suffix| portable::safe_output_leaf(suffix))
                .map(|_| raw.to_owned())
        })
    }

    fn derived_key(name: &str) -> String {
        format!("derived:{}", name.to_ascii_lowercase())
    }

    pub fn grant(
        &self,
        path: String,
        bytes: Vec<u8>,
        writable: bool,
        exists: bool,
    ) -> Result<(), String> {
        if bytes.len() > MAX_EXTERNAL_FILE_BYTES {
            return Err(format!(
                "external file {} is {} bytes; portable grant limit is {MAX_EXTERNAL_FILE_BYTES} bytes",
                path,
                bytes.len()
            ));
        }
        let key = Self::key(&path).ok_or_else(|| "external file name is empty".to_owned())?;
        self.0.borrow_mut().insert(
            key,
            Rc::new(RefCell::new(GrantedFile {
                path,
                existed: exists,
                bytes,
                writable,
                dirty: false,
                modified_unix_nanos: None,
                published_modified_unix_nanos: None,
                time_dirty: false,
                derived: false,
            })),
        );
        Ok(())
    }

    fn open(
        &self,
        path: &host::WindowsPath,
        options: host::FileOptions,
        state: Rc<HostState>,
    ) -> Result<Box<dyn host::File>, host::ERROR> {
        let Some(key) = Self::windows_key(path) else {
            return Err(host::ERROR::FILE_NOT_FOUND);
        };
        let explicit = { self.0.borrow().get(&key).cloned() };
        let file = if let Some(file) = explicit {
            file
        } else if let Some(name) = self.derived_name(path) {
            let derived_key = Self::derived_key(&name);
            let existing = self.0.borrow().get(&derived_key).cloned();
            if let Some(file) = existing {
                file
            } else if options.create || options.create_new {
                let mut files = self.0.borrow_mut();
                if files.values().filter(|file| file.borrow().derived).count()
                    >= portable::MAX_DERIVED_OUTPUTS
                {
                    state.deny("derived output count");
                    return Err(host::ERROR::ACCESS_DENIED);
                }
                let file = Rc::new(RefCell::new(GrantedFile {
                    path: name,
                    bytes: Vec::new(),
                    writable: true,
                    existed: false,
                    dirty: false,
                    modified_unix_nanos: None,
                    published_modified_unix_nanos: None,
                    time_dirty: false,
                    derived: true,
                }));
                files.insert(derived_key, Rc::clone(&file));
                file
            } else {
                return Err(host::ERROR::FILE_NOT_FOUND);
            }
        } else {
            if options.create || options.create_new {
                state.deny("filesystem write");
                return Err(host::ERROR::ACCESS_DENIED);
            }
            return Err(host::ERROR::FILE_NOT_FOUND);
        };
        {
            let mut file = file.borrow_mut();
            // Some legacy modules ask CreateFile for read/write access even
            // when the selected operation only reads. Let them receive the
            // bounded in-memory handle, but keep every mutation denied by the
            // handle itself. Creating or truncating still needs a writable
            // grant because those operations mutate during open.
            if (options.truncate || options.create || options.create_new) && !file.writable {
                state.deny(READ_ONLY_CHANGE);
                return Err(host::ERROR::ACCESS_DENIED);
            }
            if options.create_new && file.existed {
                return Err(host::ERROR::FILE_EXISTS);
            }
            if !file.existed && !options.create && !options.create_new {
                return Err(host::ERROR::FILE_NOT_FOUND);
            }
            if options.create || options.create_new {
                file.existed = true;
                file.dirty = true;
            }
            if options.truncate {
                file.bytes.clear();
                file.existed = true;
                file.dirty = true;
            }
        }
        Ok(Box::new(GrantedMemoryFile {
            file,
            position: 0,
            readable: options.read,
            writable: options.write,
            state,
        }))
    }

    fn stat(&self, path: &host::WindowsPath) -> Result<host::Stat, host::ERROR> {
        let Some(key) = Self::windows_key(path) else {
            return Err(host::ERROR::FILE_NOT_FOUND);
        };
        let derived = self.derived_name(path).map(|name| Self::derived_key(&name));
        let files = self.0.borrow();
        let Some(file) = files
            .get(&key)
            .or_else(|| derived.as_ref().and_then(|key| files.get(key)))
            .cloned()
        else {
            return Err(host::ERROR::FILE_NOT_FOUND);
        };
        let file = file.borrow();
        if !file.existed {
            return Err(host::ERROR::FILE_NOT_FOUND);
        }
        let mut stat = file_stat(file.bytes.len());
        stat.mtime = file.modified_unix_nanos.unwrap_or_default();
        Ok(stat)
    }

    fn remove(&self, path: &host::WindowsPath, state: Rc<HostState>) -> Result<(), host::ERROR> {
        let Some(name) = self.derived_name(path) else {
            state.deny("filesystem write");
            return Err(host::ERROR::ACCESS_DENIED);
        };
        let key = Self::derived_key(&name);
        let Some(file) = self.0.borrow().get(&key).cloned() else {
            // Legacy splitters often delete a possible output before creating
            // it. A missing sibling is an ordinary Win32 "not found" result.
            return Err(host::ERROR::FILE_NOT_FOUND);
        };
        let mut file = file.borrow_mut();
        if !file.existed {
            return Err(host::ERROR::FILE_NOT_FOUND);
        }
        file.existed = false;
        file.bytes.clear();
        file.dirty = false;
        Ok(())
    }

    #[must_use]
    pub fn take_outputs(&self) -> Vec<FileOutput> {
        self.0
            .borrow()
            .values()
            .filter_map(|file| {
                let mut file = file.borrow_mut();
                (file.writable && file.existed && file.dirty).then(|| {
                    file.dirty = false;
                    FileOutput {
                        path: file.path.clone(),
                        bytes: file.bytes.clone(),
                    }
                })
            })
            .collect()
    }

    #[must_use]
    pub fn take_time_outputs(&self) -> Vec<FileTimeOutput> {
        self.0
            .borrow()
            .values()
            .filter_map(|file| {
                let mut file = file.borrow_mut();
                if !file.writable || !file.existed || !file.time_dirty {
                    return None;
                }
                file.time_dirty = false;
                file.published_modified_unix_nanos = file.modified_unix_nanos;
                file.modified_unix_nanos
                    .map(|modified_unix_nanos| FileTimeOutput {
                        path: file.path.clone(),
                        modified_unix_nanos,
                    })
            })
            .collect()
    }

    /// A failed invocation must not publish a later successful invocation's
    /// uncommitted metadata change.
    pub fn discard_time_outputs(&self) {
        for file in self.0.borrow().values() {
            let mut file = file.borrow_mut();
            if file.time_dirty {
                file.modified_unix_nanos = file.published_modified_unix_nanos;
                file.time_dirty = false;
            }
        }
    }
}

struct GrantedMemoryFile {
    file: Rc<RefCell<GrantedFile>>,
    position: u64,
    readable: bool,
    writable: bool,
    state: Rc<HostState>,
}

/// A fixed-size view of a grant. No pathname is resolved at map or unmap.
struct GrantedMapping {
    file: Rc<RefCell<GrantedFile>>,
    writable: bool,
}

impl GrantedMapping {
    fn range(offset: u64, length: usize) -> Result<std::ops::Range<usize>, host::ERROR> {
        let start = usize::try_from(offset).map_err(|_| host::ERROR::INVALID_PARAMETER)?;
        let end = start
            .checked_add(length)
            .ok_or(host::ERROR::INVALID_PARAMETER)?;
        Ok(start..end)
    }
}

impl host::FileMapping for GrantedMapping {
    fn read_at(&self, offset: u64, buffer: &mut [u8]) -> Result<(), host::ERROR> {
        let file = self.file.borrow();
        let range = Self::range(offset, buffer.len())?;
        let bytes = file
            .bytes
            .get(range)
            .ok_or(host::ERROR::INVALID_PARAMETER)?;
        buffer.copy_from_slice(bytes);
        Ok(())
    }

    fn write_at(&self, offset: u64, buffer: &[u8]) -> Result<(), host::ERROR> {
        let mut file = self.file.borrow_mut();
        if !self.writable || !file.writable || !file.existed {
            return Err(host::ERROR::ACCESS_DENIED);
        }
        let range = Self::range(offset, buffer.len())?;
        let bytes = file
            .bytes
            .get_mut(range)
            .ok_or(host::ERROR::INVALID_PARAMETER)?;
        if bytes != buffer {
            bytes.copy_from_slice(buffer);
            file.dirty = true;
        }
        Ok(())
    }
}

impl Read for GrantedMemoryFile {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let file = self.file.borrow();
        let start = usize::try_from(self.position).unwrap_or(usize::MAX);
        if start >= file.bytes.len() {
            return Ok(0);
        }
        let length = buffer.len().min(file.bytes.len() - start);
        buffer[..length].copy_from_slice(&file.bytes[start..start + length]);
        self.position += length as u64;
        Ok(length)
    }
}

impl Write for GrantedMemoryFile {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        let mut file = self.file.borrow_mut();
        if !file.writable {
            self.state.deny(READ_ONLY_CHANGE);
            return Err(std::io::ErrorKind::PermissionDenied.into());
        }
        let start = usize::try_from(self.position)
            .map_err(|_| std::io::Error::from(std::io::ErrorKind::FileTooLarge))?;
        let end = start
            .checked_add(buffer.len())
            .filter(|&end| end <= MAX_EXTERNAL_FILE_BYTES)
            .ok_or_else(|| std::io::Error::from(std::io::ErrorKind::FileTooLarge))?;
        if file.bytes.len() < end {
            file.bytes.resize(end, 0);
        }
        file.bytes[start..end].copy_from_slice(buffer);
        file.existed = true;
        file.dirty = true;
        self.position = end as u64;
        Ok(buffer.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

impl Seek for GrantedMemoryFile {
    fn seek(&mut self, position: std::io::SeekFrom) -> std::io::Result<u64> {
        let length = self.file.borrow().bytes.len() as i128;
        let next = match position {
            std::io::SeekFrom::Start(value) => i128::from(value),
            std::io::SeekFrom::End(value) => length + i128::from(value),
            std::io::SeekFrom::Current(value) => i128::from(self.position) + i128::from(value),
        };
        if !(0..=MAX_EXTERNAL_FILE_BYTES as i128).contains(&next) {
            return Err(std::io::ErrorKind::InvalidInput.into());
        }
        self.position = next as u64;
        Ok(self.position)
    }
}

impl host::File for GrantedMemoryFile {
    fn mapping(&self, writable: bool) -> Result<Box<dyn host::FileMapping>, host::ERROR> {
        let file = self.file.borrow();
        if file.derived || !file.existed {
            return Err(host::ERROR::NOT_SUPPORTED);
        }
        if writable && !file.writable {
            self.state.deny(READ_ONLY_CHANGE);
            return Err(host::ERROR::ACCESS_DENIED);
        }
        if !self.readable || (writable && !self.writable) {
            self.state.deny("file mapping access");
            return Err(host::ERROR::ACCESS_DENIED);
        }
        Ok(Box::new(GrantedMapping {
            file: Rc::clone(&self.file),
            writable,
        }))
    }

    fn stat(&self) -> Result<host::Stat, host::ERROR> {
        let file = self.file.borrow();
        let mut stat = file_stat(file.bytes.len());
        stat.mtime = file.modified_unix_nanos.unwrap_or_default();
        Ok(stat)
    }

    fn set_times(&self, times: host::FileTimeChanges) -> Result<(), host::ERROR> {
        let mut file = self.file.borrow_mut();
        if !file.writable {
            self.state.deny(READ_ONLY_CHANGE);
            return Err(host::ERROR::ACCESS_DENIED);
        }
        if file.derived || !file.existed {
            return Err(host::ERROR::NOT_SUPPORTED);
        }
        if times.created.is_some() || times.accessed.is_some() {
            return Err(host::ERROR::NOT_SUPPORTED);
        }
        if let Some(modified_unix_nanos) = times.modified {
            file.modified_unix_nanos = Some(modified_unix_nanos);
            file.time_dirty = true;
        }
        Ok(())
    }

    fn set_len(&self, length: u64) -> Result<(), host::ERROR> {
        let length = usize::try_from(length).map_err(|_| host::ERROR::INVALID_PARAMETER)?;
        if length > MAX_EXTERNAL_FILE_BYTES {
            return Err(host::ERROR::INVALID_PARAMETER);
        }
        let mut file = self.file.borrow_mut();
        if !file.writable {
            self.state.deny(READ_ONLY_CHANGE);
            return Err(host::ERROR::ACCESS_DENIED);
        }
        file.bytes.resize(length, 0);
        file.existed = true;
        file.dirty = true;
        Ok(())
    }
}

impl host::FileSystem for RestrictedHost {
    fn current_dir(&self) -> Result<host::WindowsPathBuf, host::ERROR> {
        Ok(host::WindowsPathBuf::from("C:\\hiewbie"))
    }

    fn open(
        &self,
        path: &host::WindowsPath,
        options: host::FileOptions,
    ) -> Result<Box<dyn host::File>, host::ERROR> {
        if let Some(bytes) = self.files.get(&Self::file_name(path)) {
            if !options.read
                || options.write
                || options.truncate
                || options.create
                || options.create_new
            {
                self.deny("filesystem write");
                return Err(host::ERROR::ACCESS_DENIED);
            }
            return Ok(Box::new(MemoryFile(Cursor::new(bytes.clone()))));
        }
        self.external.open(path, options, Rc::clone(&self.state))
    }

    fn stat(&self, path: &host::WindowsPath) -> Result<host::Stat, host::ERROR> {
        match self.files.get(&Self::file_name(path)) {
            Some(bytes) => Ok(file_stat(bytes.len())),
            None => self.external.stat(path),
        }
    }

    fn read_dir(&self, _path: &host::WindowsPath) -> Result<Box<dyn host::ReadDir>, host::ERROR> {
        self.deny("directory enumeration");
        Err(host::ERROR::ACCESS_DENIED)
    }

    fn create_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
        self.deny("filesystem write");
        Err(host::ERROR::ACCESS_DENIED)
    }

    fn remove_file(&self, path: &host::WindowsPath) -> Result<(), host::ERROR> {
        if self.files.contains_key(&Self::file_name(path)) {
            self.deny("filesystem write");
            return Err(host::ERROR::ACCESS_DENIED);
        }
        self.external.remove(path, Rc::clone(&self.state))
    }

    fn remove_dir(&self, _path: &host::WindowsPath) -> Result<(), host::ERROR> {
        self.deny("filesystem write");
        Err(host::ERROR::ACCESS_DENIED)
    }
}

struct DeniedWindow(Rc<HostState>);

impl host::Window for DeniedWindow {
    fn set_title(&self, _title: &str) {
        self.0.deny("GUI window");
    }

    fn set_size(&self, _width: u32, _height: u32) {
        self.0.deny("GUI window");
    }

    fn fullscreen(&self) {
        self.0.deny("GUI window");
    }
}

struct DeniedSurface(Rc<HostState>);

impl host::Surface for DeniedSurface {
    fn write_pixels(&self, _pixels: &[u8]) {
        self.0.deny("GUI surface");
    }

    fn show(&self) {
        self.0.deny("GUI surface");
    }

    fn bit_blt(
        &self,
        _destination: &retrowin32::RECT,
        _source: &dyn host::Surface,
        _source_rect: &retrowin32::RECT,
    ) {
        self.0.deny("GUI surface");
    }
}

struct DeniedAudio(Rc<HostState>);

impl host::Audio for DeniedAudio {
    fn write(&mut self, _buffer: &[u8]) {
        self.0.deny("audio");
    }

    fn pos(&mut self) -> usize {
        self.0.deny("audio");
        0
    }
}

impl host::Host for RestrictedHost {
    fn read_console_input_a(&self, _max_records: u32) -> Result<Vec<[u8; 20]>, host::ERROR> {
        let Some(record) = self.state.fed_input.borrow_mut().take() else {
            return Err(host::ERROR::NOT_SUPPORTED);
        };
        self.state.fed_input_taken.set(true);
        Ok(vec![record])
    }

    fn write_console_input(&self, records: &[[u8; 20]]) -> Result<u32, host::ERROR> {
        let mut queued = self.state.console_input.borrow_mut();
        if records.len() > MAX_CONSOLE_KEYS.saturating_sub(queued.len()) {
            return Err(host::ERROR::NOT_ENOUGH_MEMORY);
        }
        let parsed = records
            .iter()
            .map(parse_console_input_key)
            .collect::<Result<Vec<_>, _>>()?;
        queued
            .try_reserve(parsed.len())
            .map_err(|_| host::ERROR::NOT_ENOUGH_MEMORY)?;
        queued.extend(parsed);
        Ok(records.len() as u32)
    }

    fn exit(&self, status: u32) {
        self.state.exit.set(Some(status));
    }

    fn ticks(&self) -> u32 {
        self.state.ticks.get()
    }

    fn system_time(&self) -> chrono::DateTime<chrono::FixedOffset> {
        // Keep the native host's local offset for GetLocalTime. The raw
        // browser worker has no wasm-bindgen clock import and uses UTC.
        #[cfg(not(target_arch = "wasm32"))]
        {
            chrono::DateTime::from_timestamp(0, 0)
                .expect("the Unix epoch is representable")
                .with_timezone(&chrono::Local)
                .fixed_offset()
        }
        #[cfg(target_arch = "wasm32")]
        {
            chrono::DateTime::from_timestamp(0, 0)
                .expect("the Unix epoch is representable")
                .fixed_offset()
        }
    }

    fn get_message(&self) -> Option<host::Message> {
        None
    }

    fn block(&self, wait: Option<u32>) -> bool {
        let Some(deadline) = wait else {
            return false;
        };
        self.state.ticks.set(deadline);
        true
    }

    fn stdout(&self, bytes: &[u8]) {
        let mut output = self.state.stdout.borrow_mut();
        let available = STDOUT_LIMIT.saturating_sub(output.len());
        output.extend_from_slice(&bytes[..bytes.len().min(available)]);
        if bytes.len() > available {
            self.deny("stdout limit");
        }
    }

    fn create_window(&self, _handle: u32) -> Box<dyn host::Window> {
        self.deny("GUI window");
        Box::new(DeniedWindow(Rc::clone(&self.state)))
    }

    fn create_surface(
        &self,
        _handle: u32,
        _options: &host::SurfaceOptions,
    ) -> Box<dyn host::Surface> {
        self.deny("GUI surface");
        Box::new(DeniedSurface(Rc::clone(&self.state)))
    }

    fn init_audio(
        &self,
        _sample_rate: u32,
        _callback: host::AudioCallback,
    ) -> Box<dyn host::Audio> {
        self.deny("audio");
        Box::new(DeniedAudio(Rc::clone(&self.state)))
    }
}

/// An ANSI `INPUT_RECORD` has EventType at 0 and its 16-byte key payload at
/// 4. The portable editor currently admits ASCII key events; other console
/// event kinds and code-page-dependent characters remain explicit failures.
fn parse_console_input_key(record: &[u8; 20]) -> Result<KeyRecord, host::ERROR> {
    if u16::from_le_bytes([record[0], record[1]]) != 1 || record[14] > 0x7F {
        return Err(host::ERROR::NOT_SUPPORTED);
    }
    let word = |at| u16::from_le_bytes([record[at], record[at + 1]]);
    Ok(KeyRecord {
        pressed: u32::from_le_bytes([record[4], record[5], record[6], record[7]]) != 0,
        repeat: word(8),
        virtual_key: word(10),
        scan_code: word(12),
        unit: u16::from(record[14]),
        control: u32::from_le_bytes([record[16], record[17], record[18], record[19]]),
    })
}

pub struct Runtime {
    module_name: String,
    peer_names: Vec<String>,
    machine: Machine,
    program: Option<program::Program>,
    host: Rc<HostState>,
    files: FileAuthority,
    initialization_steps: usize,
    initialization_steps_used: usize,
    execution_steps: usize,
    teardown_steps: usize,
    gateway: Rc<RefCell<GatewayState>>,
}

const TEXT_CLIPBOARD_FORMATS: [u32; 3] = [1, 7, 13];

/// A bounded copy of text data that the guest published on its process-local
/// Windows clipboard.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ClipboardData {
    pub format: u32,
    pub bytes: Vec<u8>,
}

struct RuntimeInputs {
    win32_profiles: Vec<Win32Profile>,
    allowed_services: Option<Vec<Service>>,
    peers: Vec<(String, Vec<u8>)>,
    files: FileAuthority,
}

impl Runtime {
    fn clipboard_data(&self) -> Result<Vec<ClipboardData>, Error> {
        let mut copied = Vec::new();
        for (format, handle) in self.machine.clipboard_handles() {
            if !TEXT_CLIPBOARD_FORMATS.contains(&format) {
                continue;
            }
            let Some(size) = self.machine.guest_allocation_size(handle) else {
                return Err(Error::GuestMemory(format!(
                    "clipboard format {format} names unknown allocation {handle:#010x}"
                )));
            };
            if size > MAX_CLIPBOARD_BYTES {
                return Err(Error::GuestMemory(format!(
                    "clipboard format {format} is {size} bytes; limit is {MAX_CLIPBOARD_BYTES}"
                )));
            }
            let bytes = self
                .machine
                .read_guest_bytes(handle, size)
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
            copied.push(ClipboardData { format, bytes });
        }
        Ok(copied)
    }

    pub fn new(module_name: &str, module: Vec<u8>, limits: Limits) -> Result<Self, Error> {
        Self::with_gateway_profile(
            module_name,
            module,
            limits,
            Win32Profile::NoServices,
            RejectAll,
        )
    }

    pub fn with_gateway(
        module_name: &str,
        module: Vec<u8>,
        limits: Limits,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        Self::with_gateway_profile(
            module_name,
            module,
            limits,
            Win32Profile::NoServices,
            exchange,
        )
    }

    pub fn with_gateway_profile(
        module_name: &str,
        module: Vec<u8>,
        limits: Limits,
        win32_profile: Win32Profile,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        Self::with_policy(
            module_name,
            module,
            limits,
            RuntimeInputs {
                win32_profiles: vec![win32_profile],
                allowed_services: None,
                peers: Vec::new(),
                files: FileAuthority::default(),
            },
            exchange,
        )
    }

    /// Creates a runtime only when `module` is the exact public artifact of a
    /// qualified original module. Qualification verifies evidence; it does
    /// not narrow the generic runtime policy.
    pub fn with_original_module(
        profile: OriginalModule,
        module: Vec<u8>,
        limits: Limits,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        Self::with_original_peers(profile, module, Vec::new(), limits, exchange)
    }

    /// Creates one runtime for a qualified main module and exact qualified
    /// Hem2Hem peers. The images share one guest address space and gateway,
    /// under the same policy as best-effort artifacts.
    pub fn with_original_peers(
        profile: OriginalModule,
        module: Vec<u8>,
        peers: Vec<(OriginalModule, Vec<u8>)>,
        limits: Limits,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let mut policy = ResourcePolicy {
            module_bytes: u64::try_from(limits.module_bytes).map_err(|_| {
                Error::Create("per-module image limit does not fit the portable policy".into())
            })?,
            memory_bytes: u64::try_from(limits.memory_bytes).map_err(|_| {
                Error::Create("guest memory limit does not fit the portable policy".into())
            })?,
            address_space_bytes: u64::try_from(limits.address_space_bytes).map_err(|_| {
                Error::Create("guest address space does not fit the portable policy".into())
            })?,
            ..ResourcePolicy::default()
        };
        policy.total_module_bytes = policy.total_module_bytes.max(policy.module_bytes);
        Self::with_original_peers_policy(profile, module, peers, limits, policy, exchange)
    }

    fn enforce_resource_policy(
        policy: &ResourcePolicy,
        primary_name: &str,
        module: &[u8],
        peers: &[(&str, &[u8])],
    ) -> Result<portable::EffectivePolicy, Error> {
        policy
            .validate()
            .map_err(|error| Error::Create(error.to_string()))?;
        let primary_digest: [u8; 32] = Sha256::digest(module).into();
        let primary_policy = policy.effective(&primary_digest, true);
        let module_count = peers
            .len()
            .checked_add(1)
            .ok_or_else(|| Error::Create("portable HEM module count overflowed".into()))?;
        let module_count_limit = usize::try_from(primary_policy.module_count)
            .expect("the portable HEM module-count maximum fits usize");
        if module_count > module_count_limit {
            return Err(Error::Create(format!(
                "portable HEM instance has {module_count} modules; effective hem.portable.module_count limit is {module_count_limit}; supported maximum is {}",
                portable::MAX_MODULE_COUNT
            )));
        }
        let total_module_bytes = peers.iter().try_fold(module.len(), |total, (_, bytes)| {
            total.checked_add(bytes.len())
        });
        let Some(total_module_bytes) = total_module_bytes else {
            return Err(Error::Create(
                "portable HEM aggregate module size overflowed".into(),
            ));
        };
        let total_module_limit = usize::try_from(primary_policy.total_module_bytes)
            .expect("the portable HEM aggregate maximum fits usize");
        if total_module_bytes > total_module_limit {
            return Err(Error::Create(format!(
                "portable HEM images total {total_module_bytes} bytes; effective hem.portable.total_module_bytes limit is {total_module_limit}; supported maximum is {} bytes",
                portable::MAX_TOTAL_MODULE_BYTES
            )));
        }
        let validate_image = |name: &str, bytes: &[u8], primary: bool| {
            let digest: [u8; 32] = Sha256::digest(bytes).into();
            let effective = policy.effective(&digest, primary);
            let module_limit = usize::try_from(effective.module_bytes)
                .expect("the portable HEM per-module maximum fits usize");
            if bytes.len() > module_limit {
                return Err(Error::Create(format!(
                    "{name} is {} bytes; effective hem.portable.module_bytes limit is {module_limit}; supported maximum is {} bytes",
                    bytes.len(),
                    portable::MAX_MODULE_BYTES
                )));
            }
            Ok(())
        };
        validate_image(primary_name, module, true)?;
        for (name, bytes) in peers {
            validate_image(name, bytes, false)?;
        }
        Ok(primary_policy)
    }

    /// Creates one runtime using an immutable input and guest-memory policy.
    /// Artifact overrides are selected by the bytes that are revalidated here.
    pub fn with_original_peers_policy(
        profile: OriginalModule,
        module: Vec<u8>,
        peers: Vec<(OriginalModule, Vec<u8>)>,
        limits: Limits,
        policy: ResourcePolicy,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let resource_peers: Vec<_> = peers
            .iter()
            .map(|(peer, bytes)| (peer.file_name(), bytes.as_slice()))
            .collect();
        Self::enforce_resource_policy(&policy, profile.file_name(), &module, &resource_peers)?;
        let validate_identity = |profile: OriginalModule, bytes: &[u8]| -> Result<(), Error> {
            let digest: [u8; 32] = Sha256::digest(bytes).into();
            if digest != *profile.digest() {
                return Err(Error::ModuleIdentity(profile.name()));
            }
            Ok(())
        };
        validate_identity(profile, &module)?;
        let mut peer_files = Vec::new();
        for (peer, bytes) in peers {
            validate_identity(peer, &bytes)?;
            peer_files.push((peer.file_name().to_owned(), bytes));
        }
        Self::with_restricted_peers_policy(
            profile.file_name(),
            module,
            peer_files,
            limits,
            policy,
            exchange,
        )
    }

    /// Creates a portable runtime for any validated PE32 x86 HEM image.
    ///
    /// The caller may report the artifact as qualified or best effort, but
    /// that status does not change the checked HEM bridge, Win32 shim set, or
    /// resource ceilings. External host authority remains denied by
    /// [`RestrictedHost`].
    pub fn with_restricted_peers(
        module_name: &str,
        module: Vec<u8>,
        peers: Vec<(String, Vec<u8>)>,
        limits: Limits,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let mut policy = ResourcePolicy {
            module_bytes: u64::try_from(limits.module_bytes).map_err(|_| {
                Error::Create("per-module image limit does not fit the portable policy".into())
            })?,
            memory_bytes: u64::try_from(limits.memory_bytes).map_err(|_| {
                Error::Create("guest memory limit does not fit the portable policy".into())
            })?,
            address_space_bytes: u64::try_from(limits.address_space_bytes).map_err(|_| {
                Error::Create("guest address space does not fit the portable policy".into())
            })?,
            ..ResourcePolicy::default()
        };
        policy.total_module_bytes = policy.total_module_bytes.max(policy.module_bytes);
        Self::with_restricted_peers_policy(module_name, module, peers, limits, policy, exchange)
    }

    /// Creates a restricted portable runtime under one immutable resource
    /// policy, without requiring the module bytes to match a qualification.
    pub fn with_restricted_peers_policy(
        module_name: &str,
        module: Vec<u8>,
        peers: Vec<(String, Vec<u8>)>,
        limits: Limits,
        policy: ResourcePolicy,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        Self::with_restricted_peers_policy_and_files(
            module_name,
            module,
            peers,
            limits,
            policy,
            FileAuthority::default(),
            exchange,
        )
    }

    /// As [`Self::with_restricted_peers_policy`], with explicit in-memory
    /// external-file authority shared with the protocol adapter.
    pub fn with_restricted_peers_policy_and_files(
        module_name: &str,
        module: Vec<u8>,
        peers: Vec<(String, Vec<u8>)>,
        mut limits: Limits,
        policy: ResourcePolicy,
        files: FileAuthority,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let resource_peers: Vec<_> = peers
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let primary =
            Self::enforce_resource_policy(&policy, module_name, &module, &resource_peers)?;
        limits.module_bytes = usize::try_from(primary.module_bytes)
            .expect("the portable HEM per-module maximum fits usize");
        limits.memory_bytes = usize::try_from(primary.memory_bytes)
            .expect("the portable HEM guest-memory maximum fits usize");
        limits.address_space_bytes = usize::try_from(primary.address_space_bytes)
            .expect("the portable HEM guest-memory maximum fits usize");

        let primary_file = module_name
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| Error::Create("module name is empty".into()))?;
        let mut names = vec![primary_file.to_ascii_lowercase()];
        for (name, _) in &peers {
            let file = name
                .rsplit(['/', '\\'])
                .next()
                .filter(|name| !name.is_empty())
                .ok_or_else(|| Error::Create("peer module name is empty".into()))?;
            let normalized = file.to_ascii_lowercase();
            if names.contains(&normalized) {
                return Err(Error::Create(format!(
                    "duplicate portable HEM module file {file}"
                )));
            }
            names.push(normalized);
        }

        let generic_win32 = vec![
            Win32Profile::RecordedOriginalModules,
            Win32Profile::DosprogRuntime,
            Win32Profile::KiewtaiRuntime,
            Win32Profile::SdkSampleRuntime,
            Win32Profile::CopyAsRuntime,
            Win32Profile::HashRuntime,
            Win32Profile::KeyhelpRuntime,
            Win32Profile::GeneratedFixture,
        ];
        Self::with_policy(
            module_name,
            module,
            limits,
            RuntimeInputs {
                win32_profiles: generic_win32,
                allowed_services: None,
                peers,
                files,
            },
            exchange,
        )
    }

    /// Builds the redistributable ABI fixture under the same resource-policy
    /// checks as production artifacts. This does not qualify another original
    /// module identity and is absent from ordinary release builds.
    #[cfg(any(test, feature = "research-fixtures"))]
    #[doc(hidden)]
    pub fn with_generated_fixture_policy(
        module: Vec<u8>,
        peers: Vec<(String, Vec<u8>)>,
        mut limits: Limits,
        policy: ResourcePolicy,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let resource_peers: Vec<_> = peers
            .iter()
            .map(|(name, bytes)| (name.as_str(), bytes.as_slice()))
            .collect();
        let primary = Self::enforce_resource_policy(
            &policy,
            "hiewbie_hem_fixture.hem",
            &module,
            &resource_peers,
        )?;
        limits.module_bytes = usize::try_from(primary.module_bytes)
            .expect("the portable HEM per-module maximum fits usize");
        limits.memory_bytes = usize::try_from(primary.memory_bytes)
            .expect("the portable HEM guest-memory maximum fits usize");
        limits.address_space_bytes = usize::try_from(primary.address_space_bytes)
            .expect("the portable HEM guest-memory maximum fits usize");
        let mut names = vec!["hiewbie_hem_fixture.hem".to_owned()];
        for (name, _) in &peers {
            let normalized = name.to_ascii_lowercase();
            if names
                .iter()
                .any(|existing| existing.eq_ignore_ascii_case(&normalized))
            {
                return Err(Error::Create(format!(
                    "duplicate generated HEM fixture file {name}"
                )));
            }
            names.push(normalized);
        }
        Self::with_policy(
            "hiewbie_hem_fixture.hem",
            module,
            limits,
            RuntimeInputs {
                win32_profiles: vec![Win32Profile::GeneratedFixture; peers.len() + 1],
                allowed_services: None,
                peers,
                files: FileAuthority::default(),
            },
            exchange,
        )
    }

    fn with_policy(
        module_name: &str,
        module: Vec<u8>,
        limits: Limits,
        inputs: RuntimeInputs,
        exchange: impl GatewayExchange + 'static,
    ) -> Result<Self, Error> {
        let RuntimeInputs {
            win32_profiles,
            allowed_services,
            peers,
            files,
        } = inputs;
        if limits.module_bytes == 0 || limits.module_bytes > MAX_SUPPORTED_MODULE_BYTES {
            return Err(Error::Create(format!(
                "per-module image limit is {} bytes; supported range is 1..={MAX_SUPPORTED_MODULE_BYTES}",
                limits.module_bytes
            )));
        }
        if module.len() > limits.module_bytes {
            return Err(Error::Create(format!(
                "module is {} bytes; limit is {}",
                module.len(),
                limits.module_bytes
            )));
        }
        if limits.gateway_heap_bytes == 0 || limits.gateway_heap_bytes > MAX_GATEWAY_HEAP_BYTES {
            return Err(Error::Create(format!(
                "gateway heap is {} bytes; supported range is 1..={MAX_GATEWAY_HEAP_BYTES}",
                limits.gateway_heap_bytes
            )));
        }
        if limits.gateway_io_bytes == 0 || limits.gateway_io_bytes > MAX_GATEWAY_IO_BYTES {
            return Err(Error::Create(format!(
                "cumulative gateway I/O limit is {} bytes; supported range is 1..={MAX_GATEWAY_IO_BYTES}",
                limits.gateway_io_bytes
            )));
        }
        if limits.gateway_calls == 0 || limits.gateway_calls > MAX_GATEWAY_CALLS {
            return Err(Error::Create(format!(
                "gateway call limit is {}; supported range is 1..={MAX_GATEWAY_CALLS}",
                limits.gateway_calls
            )));
        }
        if limits.guest_callback_calls == 0
            || limits.guest_callback_calls > MAX_GUEST_CALLBACK_CALLS
        {
            return Err(Error::Create(format!(
                "guest callback call limit is {}; supported range is 1..={MAX_GUEST_CALLBACK_CALLS}",
                limits.guest_callback_calls
            )));
        }
        if limits.bulk_memory_bytes == 0 || limits.bulk_memory_bytes > MAX_BULK_MEMORY_BYTES {
            return Err(Error::Create(format!(
                "bulk-memory work limit is {} bytes; supported range is 1..={MAX_BULK_MEMORY_BYTES}",
                limits.bulk_memory_bytes
            )));
        }
        for (resource, value, maximum) in [
            (
                "guest memory from hem.portable.memory_bytes",
                limits.memory_bytes,
                usize::try_from(portable::MAX_MEMORY_BYTES)
                    .expect("the portable HEM guest-memory maximum fits usize"),
            ),
            (
                "guest address space from hem.portable.address_space_bytes",
                limits.address_space_bytes,
                usize::try_from(portable::MAX_MEMORY_BYTES)
                    .expect("the portable HEM guest-memory maximum fits usize"),
            ),
            (
                "guest instruction",
                limits.instructions,
                KIEWTAI_INSTRUCTION_LIMIT,
            ),
            (
                "guest host-call",
                limits.host_calls,
                KIEWTAI_HOST_CALL_LIMIT,
            ),
        ] {
            if value == 0 || value > maximum {
                return Err(Error::Create(format!(
                    "{resource} limit is {value}; supported range is 1..={maximum}"
                )));
            }
        }
        for (phase, steps) in [
            ("initialization", limits.initialization_steps),
            ("execution", limits.execution_steps),
            ("teardown", limits.teardown_steps),
        ] {
            if steps == 0 || steps > MAX_PHASE_STEPS {
                return Err(Error::Create(format!(
                    "{phase} scheduler limit is {steps}; supported range is 1..={MAX_PHASE_STEPS}"
                )));
            }
        }
        let module_name = module_name
            .rsplit(['/', '\\'])
            .next()
            .filter(|name| !name.is_empty())
            .ok_or_else(|| Error::Create("module name is empty".into()))?
            .to_string();
        let peer_names = peers.iter().map(|(name, _)| name.clone()).collect();
        let layout = guest_layout(&limits, &module, &peers)?;
        let host = Rc::new(HostState::default());
        let engine_host =
            RestrictedHost::new(&module_name, module, peers, files.clone(), Rc::clone(&host));
        let mut machine = Machine::with_limits(
            Box::new(engine_host),
            MachineLimits {
                memory_bytes: layout.guest_bytes as usize,
                instructions: Some(limits.instructions),
                host_calls: Some(limits.host_calls),
                bulk_memory_bytes: Some(limits.bulk_memory_bytes),
                // A granted file holds at most MAX_EXTERNAL_FILE_BYTES, so the
                // view bounds never bind before guest memory and the copy budget.
                file_mappings: FileMappingLimits::DEFAULT,
            },
        )
        .map_err(|error| Error::Create(error.to_string()))?;
        // Above the budget the guest holds only images at their preferred
        // bases: every other allocation, including a relocated image, goes
        // below it.
        for range in &layout.reserved {
            machine
                .reserve_guest_range(range.start, range.end - range.start)
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
        }
        let mut shims = Vec::new();
        if win32_profiles
            .iter()
            .any(|profile| profile.includes_recorded_original_services())
        {
            shims.extend_from_slice(ALLOWED_WIN32_SERVICES);
        }
        for profile in win32_profiles {
            shims.extend_from_slice(profile.additional_services());
        }
        shims.sort_unstable();
        shims.dedup();
        machine.restrict_shims(shims);
        machine
            .prepare_process(format!("C:\\hiewbie\\{module_name}"))
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        // Keep the gateway's dedicated mapping below a quarter of the selected
        // guest-memory budget, so a valid small policy can still start a module.
        let gateway_heap_bytes = limits.gateway_heap_bytes.min(limits.memory_bytes / 4);
        let heap_address = machine
            .allocate_guest_mapping(gateway_heap_bytes)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let heap_length = u32::try_from(gateway_heap_bytes)
            .map_err(|_| Error::Create("gateway heap size does not fit the guest ABI".into()))?;
        let gateway = Rc::new(RefCell::new(GatewayState::new(
            Box::new(exchange),
            allowed_services,
            module_name.clone(),
            GuestHeap::new(heap_address, heap_length),
            limits.gateway_io_bytes,
            limits.gateway_calls,
            limits.guest_callback_calls,
        )));
        Ok(Self {
            module_name,
            peer_names,
            machine,
            program: None,
            host,
            files,
            initialization_steps: limits.initialization_steps,
            initialization_steps_used: 0,
            execution_steps: limits.execution_steps,
            teardown_steps: limits.teardown_steps,
            gateway,
        })
    }

    pub fn initialize(mut self) -> Result<Loaded, Error> {
        // The guest program's import slots hold actual kernel32 export
        // addresses, so load the built-in DLL before publishing its image.
        self.load_image("kernel32.dll")?;
        self.program = Some(program::Program::install(&mut self.machine)?);
        let gateway = Rc::clone(&self.gateway);
        let gate = self
            .machine
            .install_cdecl_callback(move |call: GuestCall<'_>| serve_gateway(call, &gateway))
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        let module_name = self.module_name.clone();
        // A module with only a Hem2Hem gate registers too; it serves other
        // modules and refuses invocation.
        let (registration, load_address) =
            self.register_image(&module_name, MODULE_HANDLE, gate)?;
        let peer_names = self.peer_names.clone();
        let mut peers = Vec::new();
        let mut peer_load_addresses = Vec::new();
        for (index, name) in peer_names.iter().enumerate() {
            let handle = i32::try_from(index + 2)
                .map_err(|_| Error::Create("too many portable HEM peers".into()))?;
            self.gateway.borrow_mut().known_handles.push(handle);
            let (peer, peer_address) = self.register_image(name, handle, gate)?;
            peer_load_addresses.push(peer_address);
            if peer.hem2hem != 0 {
                self.gateway
                    .borrow_mut()
                    .peer_gates
                    .push((peer.short_name.clone(), peer.hem2hem));
            }
            peers.push(peer);
        }
        let call_address = self
            .machine
            .allocate_guest_bytes(&abi::Invocation::default().bytes())
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let key_address = self
            .machine
            .allocate_guest_bytes(&[0; 24])
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        Ok(Loaded {
            runtime: self,
            registration,
            peers,
            load_address,
            peer_load_addresses,
            call_address,
            key_address,
            screen_address: None,
            stdin_handle: GUEST_STDIN_HANDLE,
            state: LoadedState::Active,
        })
    }

    /// Loads and registers one image; returns its registration and the
    /// guest address where the image was mapped.
    fn register_image(
        &mut self,
        name: &str,
        handle: i32,
        gate: u32,
    ) -> Result<(Registration, u32), Error> {
        self.load_image(name)?;
        let image = self
            .machine
            .module_image_range(name)
            .ok_or_else(|| Error::Load("loaded module image range is unavailable".into()))?;
        self.gateway
            .borrow_mut()
            .callback_ranges
            .push(image.clone());
        let load = self
            .machine
            .export_address(name, "Hem_Load")
            .ok_or(Error::MissingExport("Hem_Load"))?;
        validate_guest_span(&image, "Hem_Load", load, 1)?;
        let info = abi::host_info(gate, handle, name.as_bytes());
        let info_address = self
            .machine
            .allocate_guest_bytes(&info)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        self.machine
            .start_guest_call(load, vec![info_address])
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        let result = self.drive_initialization()? as i32;
        if result != status::OK {
            return Err(Error::ModuleStatus(result));
        }
        let info = self
            .machine
            .read_guest_bytes(info_address, abi::host_info::SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let info: [u8; abi::host_info::SIZE] = info
            .try_into()
            .map_err(|_| Error::GuestMemory("truncated host information".into()))?;
        let registration_address = abi::registration_address(&info);
        validate_guest_span(
            &image,
            "registration",
            registration_address,
            REGISTRATION_SIZE,
        )?;
        let registration = self
            .machine
            .read_guest_bytes(registration_address, REGISTRATION_SIZE)
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let registration: [u8; REGISTRATION_SIZE] = registration
            .try_into()
            .map_err(|_| Error::GuestMemory("truncated module registration".into()))?;
        let registration = Registration::parse_peer(&registration).map_err(Error::Registration)?;
        if registration.entry != 0 {
            validate_guest_span(&image, "entry callback", registration.entry, 1)?;
        }
        if registration.unload != 0 {
            validate_guest_span(&image, "unload callback", registration.unload, 1)?;
        }
        if registration.hem2hem != 0 {
            validate_guest_span(&image, "Hem2Hem callback", registration.hem2hem, 1)?;
        }
        Ok((registration, image.start))
    }

    fn load_image(&mut self, name: &str) -> Result<u32, Error> {
        self.machine
            .start_load_dll(name.to_owned())
            .map_err(|error| Error::Lifecycle(error.to_string()))?;
        self.drive_initialization().map_err(|error| match error {
            Error::Engine {
                module,
                phase,
                detail,
            } => Error::Load(format!("{module} during {phase}: {detail}")),
            other => other,
        })
    }

    fn drive(&mut self) -> Result<u32, Error> {
        self.drive_with_limit("execution", self.execution_steps, self.execution_steps)
            .map(|(result, _)| result)
    }

    fn drive_initialization(&mut self) -> Result<u32, Error> {
        let remaining = self
            .initialization_steps
            .saturating_sub(self.initialization_steps_used);
        let (result, used) =
            self.drive_with_limit("initialization", remaining, self.initialization_steps)?;
        self.initialization_steps_used = self.initialization_steps_used.saturating_add(used);
        Ok(result)
    }

    fn drive_teardown(&mut self) -> Result<u32, Error> {
        self.drive_with_limit("teardown", self.teardown_steps, self.teardown_steps)
            .map(|(result, _)| result)
    }

    fn drive_with_limit(
        &mut self,
        phase: &'static str,
        available: usize,
        limit: usize,
    ) -> Result<(u32, usize), Error> {
        self.gateway.borrow_mut().phase = phase;
        for used in 1..=available {
            if !self.machine.run() {
                if let Some(operation) = self.host.denied.borrow().clone() {
                    return Err(Error::DeniedHostOperation {
                        module: self.module_name.clone(),
                        phase,
                        operation,
                    });
                }
                if let Some(failure) = self.gateway.borrow().call_failure {
                    return Err(match failure {
                        GatewayCallFailure::Count { used, limit } => {
                            Error::GatewayCallLimit { used, limit }
                        }
                        GatewayCallFailure::Reentrant => Error::GatewayReentry,
                    });
                }
                if let Some(failure) = self.gateway.borrow().io_failure {
                    return Err(Error::GatewayIoLimit {
                        used: failure.used,
                        requested: failure.requested,
                        limit: failure.limit,
                    });
                }
                if let Some(result) = self.machine.take_task_result() {
                    return result
                        .map(|result| (result, used))
                        .map_err(|detail| Error::Engine {
                            module: self.module_name.clone(),
                            phase,
                            detail,
                        });
                }
                return Err(Error::Engine {
                    module: self.module_name.clone(),
                    phase,
                    detail: machine_status(&self.machine),
                });
            }
        }
        Err(Error::SchedulerLimit {
            phase,
            steps: limit,
        })
    }
}

fn validate_guest_span(
    image: &std::ops::Range<u32>,
    purpose: &'static str,
    address: u32,
    length: usize,
) -> Result<(), Error> {
    let length = u32::try_from(length).map_err(|_| Error::GuestPointer { purpose, address })?;
    let Some(end) = address.checked_add(length) else {
        return Err(Error::GuestPointer { purpose, address });
    };
    if address < image.start || end > image.end {
        return Err(Error::GuestPointer { purpose, address });
    }
    Ok(())
}

fn machine_status(machine: &Machine) -> String {
    match &machine.emu.status {
        Status::Running => "running without a pending task".into(),
        Status::Blocked => "blocked without a task result".into(),
        Status::Error { message } => {
            let instruction_pointer = machine.instruction_pointer();
            let location = instruction_pointer
                .and_then(|address| machine.module_location(address))
                .map_or_else(
                    || "unknown module".into(),
                    |(module, relative)| format!("{module}+{relative:08X}"),
                );
            let instruction_pointer = instruction_pointer
                .map_or_else(|| "unavailable".into(), |address| format!("{address:08X}"));
            let registers = machine.guest_registers().map_or_else(
                || "registers unavailable".into(),
                |registers| {
                    format!(
                        "eax={:08X} ebx={:08X} ecx={:08X} edx={:08X} esi={:08X} edi={:08X} esp={:08X} ebp={:08X}",
                        registers.eax,
                        registers.ebx,
                        registers.ecx,
                        registers.edx,
                        registers.esi,
                        registers.edi,
                        registers.esp,
                        registers.ebp
                    )
                },
            );
            format!(
                "{message}; eip={instruction_pointer} ({location}); {registers}; instructions={}; host_calls={}",
                machine.instruction_count(),
                machine.host_call_count()
            )
        }
        Status::DebugBreak => "guest debug break".into(),
        Status::Exit(code) => format!("guest process exited with {code}"),
    }
}

struct PortableGateway<'a> {
    call: GuestCall<'a>,
    state: Rc<RefCell<GatewayState>>,
}

impl GuestMemory for PortableGateway<'_> {
    fn readable(&mut self, address: u32, length: usize) -> bool {
        self.call.read(address, length).is_ok()
    }

    fn writable(&mut self, address: u32, length: usize) -> bool {
        self.call.read(address, length).is_ok()
    }

    fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
        self.call.read(address, length).ok().map(<[u8]>::to_vec)
    }

    fn write(&mut self, address: u32, bytes: &[u8]) -> bool {
        self.call.write(address, bytes).is_ok()
    }

    fn read_c_string(&mut self, address: u32, maximum: usize) -> Option<Vec<u8>> {
        if address == 0 {
            return Some(Vec::new());
        }
        let mut bytes = Vec::new();
        for offset in 0..maximum {
            let address = address.checked_add(u32::try_from(offset).ok()?)?;
            let byte = *self.call.read(address, 1).ok()?.first()?;
            if byte == 0 {
                break;
            }
            bytes.push(byte);
        }
        Some(bytes)
    }
}

impl GatewayHost for PortableGateway<'_> {
    fn known_handle(&mut self, handle: i32) -> bool {
        self.state.borrow().known_handles.contains(&handle)
    }

    fn service_allowed(&mut self, service: Service) -> bool {
        let mut state = self.state.borrow_mut();
        let module = state.module.clone();
        let phase = state.phase;
        state.trace.push(GatewayTraceEvent {
            module: module.clone(),
            phase,
            service: service.name(),
        });
        let implemented = !matches!(service, Service::Null);
        let profile_allows = state
            .allowed_services
            .as_ref()
            .is_none_or(|allowed| allowed.contains(&service));
        if implemented && profile_allows && state.exchange.service_allowed(service) {
            return true;
        }
        state.denied.push(service.name().into());
        state.note(format!(
            "portable HEM module {module} denied {} during {phase}",
            service.name()
        ));
        false
    }

    fn request(&mut self, request: Request) -> Reply {
        let io_bytes = match &request {
            Request::Read { length, .. } => u64::from(*length),
            Request::Write { bytes, .. } => u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            _ => 0,
        };
        if io_bytes != 0 && !self.state.borrow_mut().charge_io(io_bytes) {
            return match request {
                Request::Read { .. } => Reply::Read {
                    status: status::ERROR,
                    bytes: Vec::new(),
                },
                _ => Reply::Status(status::ERROR),
            };
        }
        self.state.borrow_mut().exchange.request(request)
    }

    fn note(&mut self, text: String) {
        self.state.borrow_mut().note(text);
    }

    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String {
        self.state.borrow_mut().exchange.decode(bytes, encoding)
    }

    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8> {
        self.state.borrow_mut().exchange.encode(text, encoding)
    }

    fn allocate(&mut self, bytes: u32) -> u32 {
        let allocation = self.state.borrow_mut().heap.allocate(bytes);
        let Some((address, allocated)) = allocation else {
            return 0;
        };
        let Ok(length) = usize::try_from(allocated) else {
            self.state.borrow_mut().heap.release(address);
            return 0;
        };
        if self.call.write(address, &vec![0; length]).is_err() {
            self.state.borrow_mut().heap.release(address);
            return 0;
        }
        address
    }

    fn release(&mut self, pointer: u32) -> i32 {
        if self.state.borrow_mut().heap.release(pointer).is_some() {
            status::OK
        } else {
            status::PARAMETER_INVALID
        }
    }

    fn reallocate(&mut self, pointer: u32, bytes: u32) -> u32 {
        if pointer == 0 {
            return self.allocate(bytes);
        }
        let Some(old_bytes) = self.state.borrow().heap.live_bytes(pointer) else {
            return 0;
        };
        if let Some((old, new)) = self.state.borrow_mut().heap.resize_in_place(pointer, bytes) {
            if new > old {
                let Some(start) = pointer.checked_add(old) else {
                    return 0;
                };
                let Ok(length) = usize::try_from(new - old) else {
                    return 0;
                };
                if self.call.write(start, &vec![0; length]).is_err() {
                    let restored = self.state.borrow_mut().heap.resize_in_place(pointer, old);
                    debug_assert_eq!(restored, Some((new, old)));
                    return 0;
                }
            }
            return pointer;
        }

        let replacement = self.allocate(bytes);
        if replacement == 0 {
            return 0;
        }
        let copy = old_bytes.min(GuestHeap::aligned(bytes).unwrap_or(0));
        let Ok(length) = usize::try_from(copy) else {
            self.release(replacement);
            return 0;
        };
        let Ok(contents) = self.call.read(pointer, length).map(<[u8]>::to_vec) else {
            self.release(replacement);
            return 0;
        };
        if self.call.write(replacement, &contents).is_err() {
            self.release(replacement);
            return 0;
        }
        if self.release(pointer) != status::OK {
            self.release(replacement);
            return 0;
        }
        replacement
    }

    fn record_memory(&mut self, handle: i32, event: MemoryEvent) {
        self.state.borrow_mut().ledgers.record(handle, event);
    }

    fn hem2hem_gate(&mut self, short_name: &[u8]) -> (u32, i32) {
        let mut state = self.state.borrow_mut();
        let gate = state
            .peer_gates
            .iter()
            .find(|(registered, _)| abi::same_short_name(short_name, registered))
            .map(|(_, gate)| *gate);
        let result = if gate.is_some() {
            status::OK
        } else {
            status::MODULE_NOT_FOUND
        };
        state.exchange.gate_requested(short_name, result);
        (gate.unwrap_or(0), result)
    }

    fn call_line(&mut self, callback: u32, index: i32, data: u32) -> Result<u32, i32> {
        if !self.state.borrow_mut().begin_guest_callback(callback) {
            return Err(status::SERVICE_INVALID);
        }
        let result = self.call.call_cdecl(callback, vec![index as u32, data]);
        self.state.borrow_mut().end_guest_callback();
        match result {
            Ok(address) => Ok(address),
            Err(error) => {
                self.state.borrow_mut().note(format!(
                    "portable HEM guest callback {callback:#010x} failed: {error}"
                ));
                Err(status::ERROR)
            }
        }
    }
}

fn serve_gateway(call: GuestCall<'_>, state: &Rc<RefCell<GatewayState>>) -> Result<u32, String> {
    if !state.borrow_mut().begin_call() {
        return Err("gateway callback limit reached".into());
    }
    let result = (|| {
        let packet = call.argument_u32(0).map_err(|error| error.to_string())?;
        let mut host = PortableGateway {
            call,
            state: Rc::clone(state),
        };
        Ok(gateway::serve(&mut host, packet) as u32)
    })();
    state.borrow_mut().end_call();
    if state.borrow().call_failure.is_some() {
        return Err("gateway callback limit reached".into());
    }
    if state.borrow().io_failure.is_some() {
        return Err("cumulative gateway I/O limit reached".into());
    }
    result
}

pub struct Loaded {
    runtime: Runtime,
    pub registration: Registration,
    pub peers: Vec<Registration>,
    /// The guest address where the module image was mapped.
    pub load_address: u32,
    /// The same for each peer, in the order of `peers`.
    pub peer_load_addresses: Vec<u32>,
    call_address: u32,
    key_address: u32,
    screen_address: Option<u32>,
    stdin_handle: u32,
    state: LoadedState,
}

/// One HEM gateway service reached by the guest.
///
/// Qualification tooling records these events independently from admission.
/// The production runtime never refuses an otherwise safe call because it is
/// absent from a recorded trace.
#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct GatewayTraceEvent {
    pub module: String,
    pub phase: &'static str,
    pub service: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum LoadedState {
    Active,
    Retired,
    Unloaded,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct InvocationResult {
    pub result: i32,
    pub returned: abi::Return,
    pub clipboard: Vec<ClipboardData>,
    /// Keys the guest posted to its console after the entry point returned.
    pub console_input: Vec<KeyRecord>,
}

/// Cumulative work performed by one initialized portable runtime.
///
/// The counters come from the same bounded machine and gateway instances that
/// enforce the production limits. Callers may take snapshots around an
/// invocation to measure its work without exposing guest state.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct RuntimeMetrics {
    pub instructions: usize,
    pub host_calls: usize,
    pub gateway_calls: usize,
    pub guest_callback_calls: usize,
    pub gateway_io_bytes: u64,
}

impl Loaded {
    /// Grants one editor-selected in-memory file to the already loaded guest.
    /// The guest never receives a host filesystem handle.
    pub fn grant_file(
        &mut self,
        path: String,
        bytes: Vec<u8>,
        writable: bool,
        exists: bool,
    ) -> Result<(), String> {
        if self.state != LoadedState::Active {
            return Err("the portable HEM module is not active".into());
        }
        self.runtime.files.grant(path, bytes, writable, exists)
    }

    pub fn hooks(&self) -> Result<u32, Error> {
        self.runtime
            .program
            .as_ref()
            .ok_or_else(|| Error::Lifecycle("guest program image is unavailable".into()))?
            .hooks(&self.runtime.machine)
    }

    /// Pass a console record through a resident module's ReadConsoleInputA
    /// replacement. The guest sees one fed ANSI record through its own import.
    pub fn pass_key(&mut self, key: KeyRecord) -> Result<(Option<KeyRecord>, u8), Error> {
        if self.state != LoadedState::Active {
            return Err(Error::Retired);
        }
        let hook = self
            .runtime
            .program
            .as_ref()
            .ok_or_else(|| Error::Lifecycle("guest program image is unavailable".into()))?
            .read_input_hook(&self.runtime.machine)?
            .ok_or_else(|| Error::Lifecycle("no module hooked ReadConsoleInputA".into()))?;
        let byte = u8::try_from(key.unit)
            .ok()
            .filter(|byte| byte.is_ascii())
            .ok_or_else(|| Error::Lifecycle("portable console hook supports ASCII keys".into()))?;
        let mut input = [0u8; 20];
        input[..2].copy_from_slice(&1u16.to_le_bytes());
        input[4..8].copy_from_slice(&u32::from(key.pressed).to_le_bytes());
        input[8..10].copy_from_slice(&key.repeat.to_le_bytes());
        input[10..12].copy_from_slice(&key.virtual_key.to_le_bytes());
        input[12..14].copy_from_slice(&key.scan_code.to_le_bytes());
        input[14] = byte;
        input[16..20].copy_from_slice(&key.control.to_le_bytes());
        self.runtime.host.fed_input.replace(Some(input));
        self.runtime.host.fed_input_taken.set(false);
        self.runtime
            .machine
            .write_guest_bytes(self.key_address, &[0; 24])
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let outcome = (|| {
            self.runtime
                .machine
                .start_guest_stdcall(
                    hook,
                    vec![
                        self.stdin_handle,
                        self.key_address,
                        1,
                        self.key_address + 20,
                    ],
                )
                .map_err(|error| Error::Lifecycle(error.to_string()))?;
            let result = self.runtime.drive()?;
            if !self.runtime.host.fed_input_taken.get() {
                return Err(Error::Lifecycle(
                    "console hook did not read the fed input through ReadConsoleInputA".into(),
                ));
            }
            let bytes = self
                .runtime
                .machine
                .read_guest_bytes(self.key_address, 24)
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
            let count = u32::from_le_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
            if result == 0 || count == 0 {
                return Ok((None, 0));
            }
            if count != 1 || bytes[0..2] != [1, 0] {
                return Err(Error::Lifecycle(
                    "console hook returned an invalid key record".into(),
                ));
            }
            let word = |at| u16::from_le_bytes([bytes[at], bytes[at + 1]]);
            let left = bytes[14];
            Ok((
                Some(KeyRecord {
                    pressed: u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]) != 0,
                    repeat: word(8),
                    virtual_key: word(10),
                    scan_code: word(12),
                    unit: if left == byte {
                        key.unit
                    } else {
                        u16::from(left)
                    },
                    control: u32::from_le_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]),
                }),
                left,
            ))
        })();
        self.runtime.host.fed_input.replace(None);
        if outcome.is_err() {
            self.state = LoadedState::Retired;
        }
        outcome
    }

    /// Pass a bounded CHAR_INFO frame through a resident module's
    /// WriteConsoleOutputW replacement and read the module's edited cells.
    pub fn pass_screen(
        &mut self,
        columns: u16,
        rows: u16,
        _hidden: bool,
        cells: &[u32],
    ) -> Result<Vec<u32>, Error> {
        if self.state != LoadedState::Active {
            return Err(Error::Retired);
        }
        let count = usize::from(columns) * usize::from(rows);
        if columns == 0
            || rows == 0
            || columns > i16::MAX as u16
            || rows > i16::MAX as u16
            || count != cells.len()
            || count > wire::MAX_CELLS
        {
            return Err(Error::Lifecycle(
                "invalid portable console screen size".into(),
            ));
        }
        let hook = self
            .runtime
            .program
            .as_ref()
            .ok_or_else(|| Error::Lifecycle("guest program image is unavailable".into()))?
            .write_output_hook(&self.runtime.machine)?
            .ok_or_else(|| Error::Lifecycle("no module hooked WriteConsoleOutputW".into()))?;
        let address = match self.screen_address {
            Some(address) => address,
            None => {
                let address = self
                    .runtime
                    .machine
                    .allocate_guest_mapping(wire::MAX_CELLS * 4 + 8)
                    .map_err(|error| Error::GuestMemory(error.to_string()))?;
                self.screen_address = Some(address);
                address
            }
        };
        let mut bytes = Vec::with_capacity(count * 4);
        for cell in cells {
            bytes.extend_from_slice(&cell.to_le_bytes());
        }
        let rect_address = address + (wire::MAX_CELLS * 4) as u32;
        let mut rect = [0; 8];
        rect[4..6].copy_from_slice(&(columns - 1).to_le_bytes());
        rect[6..8].copy_from_slice(&(rows - 1).to_le_bytes());
        self.runtime
            .machine
            .write_guest_bytes(address, &bytes)
            .and_then(|()| self.runtime.machine.write_guest_bytes(rect_address, &rect))
            .map_err(|error| Error::GuestMemory(error.to_string()))?;
        let outcome = (|| {
            self.runtime
                .machine
                .start_guest_stdcall(
                    hook,
                    vec![
                        0xF11E_0101, // retrowin32's standard output handle
                        address,
                        u32::from(columns) | (u32::from(rows) << 16),
                        0,
                        rect_address,
                    ],
                )
                .map_err(|error| Error::Lifecycle(error.to_string()))?;
            if self.runtime.drive()? == 0 {
                return Ok(Vec::new());
            }
            let edited = self
                .runtime
                .machine
                .read_guest_bytes(address, bytes.len())
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
            Ok(edited
                .as_chunks::<4>()
                .0
                .iter()
                .map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
                .collect())
        })();
        if outcome.is_err() {
            self.state = LoadedState::Retired;
        }
        outcome
    }

    /// The size of guest memory: the allocation budget, or the end of the
    /// highest image that loaded at its preferred base above the budget.
    #[must_use]
    pub fn guest_bytes(&self) -> u32 {
        self.runtime.machine.mem().len()
    }

    /// Whether the module registered only a Hem2Hem gate: it serves other
    /// modules and has no entry point to invoke.
    #[must_use]
    pub fn peer_only(&self) -> bool {
        self.registration.entry == 0
    }

    /// The module's SDK memory calls so far. These count only the blocks
    /// the gateway handed out, not the guest heap or the process.
    #[must_use]
    pub fn memory_stats(&self) -> MemoryStats {
        self.runtime.gateway.borrow().ledgers.stats(MODULE_HANDLE)
    }

    #[must_use]
    pub fn metrics(&self) -> RuntimeMetrics {
        let gateway = self.runtime.gateway.borrow();
        RuntimeMetrics {
            instructions: self.runtime.machine.instruction_count(),
            host_calls: self.runtime.machine.host_call_count(),
            gateway_calls: gateway.calls,
            guest_callback_calls: gateway.callback_calls,
            gateway_io_bytes: gateway.io_bytes,
        }
    }

    /// Takes writes to explicitly granted external files since the previous
    /// successful publication. The portable runtime itself never persists
    /// them to the host filesystem.
    #[must_use]
    pub fn take_file_outputs(&self) -> Vec<FileOutput> {
        self.runtime.files.take_outputs()
    }

    #[must_use]
    pub fn take_file_time_outputs(&self) -> Vec<FileTimeOutput> {
        self.runtime.files.take_time_outputs()
    }

    pub fn discard_file_time_outputs(&self) {
        self.runtime.files.discard_time_outputs();
    }

    pub fn invoke(&mut self, invocation: abi::Invocation) -> Result<InvocationResult, Error> {
        match self.state {
            LoadedState::Active => {}
            LoadedState::Retired => return Err(Error::Retired),
            LoadedState::Unloaded => return Err(Error::Unloaded),
        }
        if self.peer_only() {
            return Err(Error::Registration(status::NO_ENTRY_POINT));
        }
        let result = (|| {
            self.runtime
                .machine
                .write_guest_bytes(self.call_address, &invocation.bytes())
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
            self.runtime
                .machine
                .start_guest_call(self.registration.entry, vec![self.call_address])
                .map_err(|error| Error::Lifecycle(error.to_string()))?;
            let result = self.runtime.drive()? as i32;
            self.runtime
                .machine
                .run_background(BACKGROUND_STEPS)
                .map_err(|detail| Error::Engine {
                    module: self.runtime.module_name.clone(),
                    phase: "background execution",
                    detail,
                })?;
            if let Some(operation) = self.runtime.host.denied.borrow().clone() {
                return Err(Error::DeniedHostOperation {
                    module: self.runtime.module_name.clone(),
                    phase: "background execution",
                    operation,
                });
            }
            if let Some(failure) = self.runtime.gateway.borrow().call_failure {
                return Err(match failure {
                    GatewayCallFailure::Count { used, limit } => {
                        Error::GatewayCallLimit { used, limit }
                    }
                    GatewayCallFailure::Reentrant => Error::GatewayReentry,
                });
            }
            if let Some(failure) = self.runtime.gateway.borrow().io_failure {
                return Err(Error::GatewayIoLimit {
                    used: failure.used,
                    requested: failure.requested,
                    limit: failure.limit,
                });
            }
            let bytes = self
                .runtime
                .machine
                .read_guest_bytes(self.call_address, abi::CALL_SIZE)
                .map_err(|error| Error::GuestMemory(error.to_string()))?;
            let bytes: [u8; abi::CALL_SIZE] = bytes
                .try_into()
                .map_err(|_| Error::GuestMemory("truncated invocation result".into()))?;
            Ok(InvocationResult {
                result,
                returned: abi::Return::parse(&bytes),
                clipboard: self.runtime.clipboard_data()?,
                console_input: std::mem::take(&mut *self.runtime.host.console_input.borrow_mut()),
            })
        })();
        if result.is_err() {
            self.state = LoadedState::Retired;
        }
        result
    }

    /// Runs each module's optional `_cdecl` unload callback and its Windows
    /// process-detach entry point exactly once, in reverse load order.
    ///
    /// The runtime remains queryable for diagnostics after unloading, but it
    /// refuses later invocations. Dropping a loaded runtime also makes one
    /// bounded best-effort unload attempt.
    pub fn unload(&mut self) -> Result<i32, Error> {
        match self.state {
            LoadedState::Active => {}
            LoadedState::Retired => return Err(Error::Retired),
            LoadedState::Unloaded => return Err(Error::Unloaded),
        }
        self.state = LoadedState::Unloaded;
        if self.peers.len() != self.runtime.peer_names.len() {
            return Err(Error::Lifecycle(
                "portable HEM peer registration count changed during teardown".into(),
            ));
        }
        let mut modules = self
            .peers
            .iter()
            .zip(&self.runtime.peer_names)
            .rev()
            .map(|(peer, name)| (peer.unload, name.clone()))
            .collect::<Vec<_>>();
        modules.push((self.registration.unload, self.runtime.module_name.clone()));

        let mut result = status::OK;
        for (unload, name) in modules {
            if unload != 0 {
                self.runtime
                    .machine
                    .start_guest_call(unload, Vec::new())
                    .map_err(|error| Error::Lifecycle(error.to_string()))?;
                let current = self.runtime.drive_teardown()? as i32;
                if result == status::OK && current != status::OK {
                    result = current;
                }
            }
            self.runtime
                .machine
                .start_unload_dll(name)
                .map_err(|error| Error::Lifecycle(error.to_string()))?;
            self.runtime.drive_teardown()?;
        }
        Ok(result)
    }

    #[must_use]
    pub fn denied_gateway_services(&self) -> Vec<String> {
        self.runtime.gateway.borrow().denied.clone()
    }

    #[must_use]
    pub fn gateway_notes(&self) -> Vec<String> {
        self.runtime.gateway.borrow().notes.clone()
    }

    /// Returns every reached HEM service in execution order.
    #[must_use]
    pub fn gateway_trace(&self) -> Vec<GatewayTraceEvent> {
        self.runtime.gateway.borrow().trace.clone()
    }
}

impl Drop for Loaded {
    fn drop(&mut self) {
        if self.state == LoadedState::Active {
            let _ = self.unload();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use retrowin32::host::FileSystem;

    #[test]
    fn console_input_is_bounded_and_finite_wait_advances_guest_time() {
        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            Vec::new(),
            Vec::new(),
            FileAuthority::default(),
            Rc::clone(&state),
        );
        let key = [
            1, 0, 0, 0, 1, 0, 0, 0, 1, 0, 8, 0, 14, 0, 127, 0, 8, 0, 0, 0,
        ];
        assert_eq!(host::Host::write_console_input(&host, &[key]).unwrap(), 1);
        assert_eq!(
            state.console_input.borrow().as_slice(),
            &[KeyRecord {
                pressed: true,
                repeat: 1,
                virtual_key: 8,
                scan_code: 14,
                unit: 127,
                control: 8,
            }]
        );
        let mut mouse = key;
        mouse[0] = 2;
        assert_eq!(
            u32::from(host::Host::write_console_input(&host, &[key, mouse]).unwrap_err()),
            u32::from(host::ERROR::NOT_SUPPORTED)
        );
        assert_eq!(state.console_input.borrow().len(), 1);
        let mut non_ascii = key;
        non_ascii[14] = 0x80;
        assert_eq!(
            u32::from(host::Host::write_console_input(&host, &[non_ascii]).unwrap_err()),
            u32::from(host::ERROR::NOT_SUPPORTED)
        );
        assert_eq!(
            u32::from(
                host::Host::write_console_input(&host, &vec![key; MAX_CONSOLE_KEYS]).unwrap_err()
            ),
            u32::from(host::ERROR::NOT_ENOUGH_MEMORY)
        );
        assert!(!host::Host::block(&host, None));
        assert_eq!(host::Host::ticks(&host), 0);
        assert!(host::Host::block(&host, Some(64)));
        assert_eq!(host::Host::ticks(&host), 64);
    }

    fn assert_engine_failure(error: &Error, phase: &str, reason: &str) {
        let text = error.to_string();
        assert!(
            text.starts_with(&format!(
                "portable HEM module kernel32.dll stopped during {phase}: {reason}; eip="
            )),
            "{text}"
        );
        for field in ["eax=", "esp=", "instructions=", "host_calls="] {
            assert!(text.contains(field), "missing {field} in {text}");
        }
    }

    #[derive(Default)]
    struct ExchangeRecord {
        requests: Vec<Request>,
        notes: Vec<String>,
    }

    struct FixtureExchange {
        record: Rc<RefCell<ExchangeRecord>>,
        menu_choice: Rc<Cell<i32>>,
        document_length: u64,
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    enum OriginalPolicy {
        Accept,
        Cancel,
        ReadOnly,
    }

    struct OriginalRecord {
        document: Vec<u8>,
        requests: Vec<Request>,
        notes: Vec<String>,
        writable: bool,
        policy: OriginalPolicy,
        xor: bool,
    }

    struct OriginalExchange {
        record: Rc<RefCell<OriginalRecord>>,
    }

    impl GatewayExchange for FixtureExchange {
        fn service_allowed(&mut self, service: Service) -> bool {
            matches!(
                service,
                Service::GetData
                    | Service::Menu
                    | Service::GetString
                    | Service::Find
                    | Service::MarkBlock
                    | Service::Message
            )
        }

        fn request(&mut self, request: Request) -> Reply {
            let reply = match &request {
                Request::GetData => Reply::Data {
                    path: "fixture.bin".into(),
                    length: self.document_length,
                    cursor: 0x20,
                    block: None,
                },
                Request::Menu { .. } => Reply::Choice {
                    status: self.menu_choice.get(),
                    key: 0,
                },
                Request::GetString { .. } => Reply::Text {
                    status: status::INPUT_ENTER,
                    text: "AA".into(),
                },
                Request::Find { flags: 0, .. } => Reply::Offset {
                    status: status::OK,
                    offset: 0x40,
                },
                Request::Find { .. } => Reply::Offset {
                    status: status::ERROR,
                    offset: abi::OFFSET_NOT_FOUND,
                },
                Request::MarkBlock { .. } | Request::Message { .. } => Reply::Status(status::OK),
                _ => Reply::Status(status::SERVICE_INVALID),
            };
            self.record.borrow_mut().requests.push(request);
            reply
        }

        fn note(&mut self, text: String) {
            self.record.borrow_mut().notes.push(text);
        }

        fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
            text.as_bytes().to_vec()
        }
    }

    impl GatewayExchange for OriginalExchange {
        fn service_allowed(&mut self, _service: Service) -> bool {
            true
        }

        fn request(&mut self, request: Request) -> Reply {
            let mut record = self.record.borrow_mut();
            record.requests.push(request.clone());
            match request {
                Request::GetData => Reply::Data {
                    path: "fixture.exe".into(),
                    length: record.document.len() as u64,
                    cursor: 0x210,
                    block: record.xor.then_some((0x210, 0x213)),
                },
                Request::OpenForWrite if record.policy == OriginalPolicy::ReadOnly => {
                    Reply::Status(status::READ_ONLY)
                }
                Request::OpenForWrite => {
                    record.writable = true;
                    Reply::Status(status::OK)
                }
                Request::Read { offset, length } => {
                    let start = usize::try_from(offset).unwrap_or(usize::MAX);
                    let length = usize::try_from(length).unwrap_or(usize::MAX);
                    let bytes = start
                        .checked_add(length)
                        .and_then(|end| record.document.get(start..end))
                        .map(<[u8]>::to_vec);
                    match bytes {
                        Some(bytes) => Reply::Read {
                            status: bytes.len() as i32,
                            bytes,
                        },
                        None => Reply::Status(status::ERROR),
                    }
                }
                Request::Write { offset, bytes } if record.writable => {
                    let start = usize::try_from(offset).unwrap_or(usize::MAX);
                    let target = start
                        .checked_add(bytes.len())
                        .and_then(|end| record.document.get_mut(start..end));
                    match target {
                        Some(target) => {
                            target.copy_from_slice(&bytes);
                            Reply::Status(status::OK)
                        }
                        None => Reply::Status(status::ERROR),
                    }
                }
                Request::Write { .. } => Reply::Status(status::READ_ONLY),
                Request::Message { .. } => {
                    Reply::Status(if record.policy == OriginalPolicy::Cancel {
                        i32::from(b'N')
                    } else {
                        i32::from(b'Y')
                    })
                }
                Request::GetStringDual { initial, hex, .. }
                    if record.policy == OriginalPolicy::Cancel =>
                {
                    Reply::Dual {
                        status: status::INPUT_ESC,
                        bytes: initial,
                        hex,
                    }
                }
                Request::GetStringDual { .. } => Reply::Dual {
                    status: 1,
                    bytes: vec![b'A'],
                    hex: false,
                },
                Request::WaitOpen { .. } | Request::WaitClose | Request::KeyBreak => {
                    Reply::Status(status::OK)
                }
                Request::GlobalToLocal { offset } if (0x200..0x400).contains(&offset) => {
                    Reply::Offset {
                        status: status::OK,
                        offset: 0x401000 + offset - 0x200,
                    }
                }
                Request::GlobalToLocal { .. } => Reply::Offset {
                    status: status::ERROR,
                    offset: abi::OFFSET_NOT_FOUND,
                },
                _ => Reply::Status(status::SERVICE_INVALID),
            }
        }

        fn note(&mut self, text: String) {
            self.record.borrow_mut().notes.push(text);
        }

        fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
            text.as_bytes().to_vec()
        }
    }

    fn original_document() -> Vec<u8> {
        let mut bytes = vec![0; 1024];
        let mut field = |offset: usize, value: u32, width: usize| {
            bytes[offset..offset + width].copy_from_slice(&value.to_le_bytes()[..width]);
        };
        field(0, 0x5A4D, 2);
        field(0x3C, 0x80, 4);
        field(0x80, 0x4550, 4);
        field(0x84, 0x14C, 2);
        field(0x86, 1, 2);
        field(0x94, 0xE0, 2);
        field(0x96, 0x0102, 2);
        field(0x98, 0x10B, 2);
        field(0x9C, 0x200, 4);
        field(0xA8, 0x1000, 4);
        field(0xAC, 0x1000, 4);
        field(0xB4, 0x400000, 4);
        field(0xB8, 0x1000, 4);
        field(0xBC, 0x200, 4);
        field(0xC0, 4, 2);
        field(0xC8, 4, 2);
        field(0xD0, 0x2000, 4);
        field(0xD4, 0x200, 4);
        field(0xDC, 3, 2);
        field(0xE0, 0x100000, 4);
        field(0xE4, 0x1000, 4);
        field(0xE8, 0x100000, 4);
        field(0xEC, 0x1000, 4);
        field(0xF4, 16, 4);
        field(0x178, 0x7865742E, 4);
        field(0x17C, 0x74, 1);
        field(0x180, 0x200, 4);
        field(0x184, 0x1000, 4);
        field(0x188, 0x200, 4);
        field(0x18C, 0x200, 4);
        field(0x19C, 0x60000020, 4);
        field(0x200, 0xC3, 1);
        field(0x210, 0xDDCCBBAA, 4);
        bytes
    }

    fn run_original_module(
        module: &[u8],
        xor: bool,
        policy: OriginalPolicy,
    ) -> (InvocationResult, Rc<RefCell<OriginalRecord>>, Loaded) {
        let (result, record, loaded) = try_original_module(module, xor, policy, Limits::default());
        (
            result.expect("invoke an original HEM module"),
            record,
            loaded,
        )
    }

    fn try_original_module(
        module: &[u8],
        xor: bool,
        policy: OriginalPolicy,
        limits: Limits,
    ) -> (
        Result<InvocationResult, Error>,
        Rc<RefCell<OriginalRecord>>,
        Loaded,
    ) {
        let record = Rc::new(RefCell::new(OriginalRecord {
            document: original_document(),
            requests: Vec::new(),
            notes: Vec::new(),
            writable: false,
            policy,
            xor,
        }));
        let exchange = OriginalExchange {
            record: Rc::clone(&record),
        };
        let profile = if xor {
            OriginalModule::XorBlock100
        } else {
            OriginalModule::PeEntryPointHere105
        };
        let mut loaded = Runtime::with_original_module(profile, module.to_vec(), limits, exchange)
            .expect("create an original-module runtime")
            .initialize()
            .expect("load and register an original HEM module");
        let flags = if xor {
            abi::flag::HEX | abi::flag::PE | abi::flag::MARKED_BLOCK
        } else {
            abi::flag::CODE | abi::flag::PE
        };
        assert!(abi::active(loaded.registration.flags, flags));
        let result = loaded.invoke(abi::Invocation {
            flags,
            columns: 80,
            rows: 25,
            file_hash: 1,
        });
        (result, record, loaded)
    }

    #[test]
    fn restricted_host_exposes_only_the_selected_module_read_only() {
        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![1, 2, 3],
            Vec::new(),
            FileAuthority::default(),
            Rc::clone(&state),
        );
        let mut file = host
            .open(
                host::WindowsPath::new("C:\\hiewbie\\PROBE.HEM"),
                host::FileOptions::read(),
            )
            .unwrap();
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3]);
        assert_eq!(file.stat().unwrap().size, 3);
        assert!(matches!(
            host.open(
                host::WindowsPath::new("another.hem"),
                host::FileOptions::read()
            ),
            Err(host::ERROR::FILE_NOT_FOUND)
        ));
        assert_eq!(state.denied.borrow().as_deref(), None);

        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![1, 2, 3],
            Vec::new(),
            FileAuthority::default(),
            Rc::clone(&state),
        );
        let mut write = host::FileOptions::read();
        write.write = true;
        assert!(
            host.open(host::WindowsPath::new("probe.hem"), write)
                .is_err()
        );
        assert_eq!(state.denied.borrow().as_deref(), Some("filesystem write"));

        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![1, 2, 3],
            Vec::new(),
            FileAuthority::default(),
            Rc::clone(&state),
        );
        assert!(matches!(
            host.stat(host::WindowsPath::new("another.hem")),
            Err(host::ERROR::FILE_NOT_FOUND)
        ));
        assert_eq!(state.denied.borrow().as_deref(), None);
    }

    #[test]
    fn external_files_require_explicit_bounded_grants() {
        let files = FileAuthority::default();
        files
            .grant("C:\\work\\input.bin".into(), vec![1, 2, 3], false, true)
            .unwrap();
        files
            .grant("C:\\work\\report.txt".into(), Vec::new(), true, false)
            .unwrap();
        files
            .grant("C:\\other\\report.txt".into(), Vec::new(), true, false)
            .unwrap();
        assert!(
            files
                .grant(
                    "too-large.bin".into(),
                    vec![0; MAX_EXTERNAL_FILE_BYTES + 1],
                    false,
                    true,
                )
                .is_err()
        );

        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![0x4D, 0x5A],
            Vec::new(),
            files.clone(),
            Rc::clone(&state),
        );
        let mut input = host
            .open(
                host::WindowsPath::new("C:\\work\\input.bin"),
                host::FileOptions::read(),
            )
            .unwrap();
        let mut bytes = Vec::new();
        input.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [1, 2, 3]);

        let mut write_input = host::FileOptions::read();
        write_input.write = true;
        let mut input = host
            .open(host::WindowsPath::new("C:\\work\\input.bin"), write_input)
            .unwrap();
        assert_eq!(
            input.write(b"mutate").unwrap_err().kind(),
            std::io::ErrorKind::PermissionDenied
        );
        let mut truncate_input = host::FileOptions::read();
        truncate_input.write = true;
        truncate_input.truncate = true;
        assert!(matches!(
            host.open(
                host::WindowsPath::new("C:\\work\\input.bin"),
                truncate_input
            ),
            Err(host::ERROR::ACCESS_DENIED)
        ));
        assert!(matches!(
            host.open(
                host::WindowsPath::new("C:\\work\\ungranted.bin"),
                host::FileOptions::read(),
            ),
            Err(host::ERROR::FILE_NOT_FOUND)
        ));

        let output_options = host::FileOptions {
            write: true,
            truncate: true,
            create: true,
            ..host::FileOptions::default()
        };
        let mut output = host
            .open(
                host::WindowsPath::new("C:\\work\\report.txt"),
                output_options,
            )
            .unwrap();
        output.write_all(b"three differences\r\n").unwrap();
        output.flush().unwrap();
        drop(output);
        assert!(
            host.open(
                host::WindowsPath::new("C:\\missing\\report.txt"),
                host::FileOptions::read(),
            )
            .is_err()
        );
        assert_eq!(
            files.take_outputs(),
            [FileOutput {
                path: "C:\\work\\report.txt".into(),
                bytes: b"three differences\r\n".to_vec(),
            }]
        );
        assert!(files.take_outputs().is_empty());
        assert_eq!(state.denied.borrow().as_deref(), Some(READ_ONLY_CHANGE));
    }

    #[test]
    fn a_read_only_change_names_the_module_and_the_refusal() {
        let error = Error::DeniedHostOperation {
            module: "CheckSumAdjust.hem".into(),
            phase: "execution",
            operation: READ_ONLY_CHANGE.into(),
        };
        assert_eq!(
            error.to_string(),
            "CheckSumAdjust.hem tried to change a read-only file; the change was refused"
        );
        let error = Error::DeniedHostOperation {
            module: "Sample.hem".into(),
            phase: "execution",
            operation: "GUI window".into(),
        };
        assert_eq!(
            error.to_string(),
            "portable HEM module Sample.hem stopped during execution: denied host operation GUI window"
        );
    }

    #[test]
    fn mapped_files_require_both_a_grant_and_a_compatible_open_handle() {
        let files = FileAuthority::default();
        let path = r"C:\work\snapshot.bin";
        files
            .grant(path.into(), vec![1, 2, 3, 4], true, true)
            .unwrap();
        let state = Rc::new(HostState::default());
        let open = |options| files.open(host::WindowsPath::new(path), options, Rc::clone(&state));
        let read = host::FileOptions::read();
        let mut both = read.clone();
        both.write = true;
        let mut input = open(read).unwrap();
        assert!(input.mapping(true).is_err());
        let view = input.mapping(false).unwrap();
        let mut bytes = [0; 2];
        view.read_at(1, &mut bytes).unwrap();
        assert_eq!(bytes, [2, 3]);
        assert_eq!(input.stream_position().unwrap(), 0);
        assert!(view.read_at(3, &mut bytes).is_err());
        assert!(view.write_at(0, &[9]).is_err());
        assert!(files.take_outputs().is_empty());
        // A writable grant opened only for reading is the module's own error.
        assert_eq!(
            state.denied.borrow().as_deref(),
            Some("file mapping access")
        );

        let writer = open(both.clone()).unwrap();
        let view = writer.mapping(true).unwrap();
        drop(writer);
        view.write_at(1, &[2, 3]).unwrap();
        assert!(view.write_at(3, &[5, 6]).is_err());
        assert!(view.write_at(u64::MAX, &[9]).is_err());
        assert!(files.take_outputs().is_empty());
        view.write_at(2, &[8, 7]).unwrap();
        assert_eq!(
            files.take_outputs(),
            [FileOutput {
                path: path.into(),
                bytes: vec![1, 2, 8, 7]
            }]
        );
        assert!(files.take_outputs().is_empty());

        let readonly = FileAuthority::default();
        readonly.grant(path.into(), vec![1], false, true).unwrap();
        let state = Rc::new(HostState::default());
        let granted = readonly
            .open(host::WindowsPath::new(path), both, Rc::clone(&state))
            .unwrap();
        assert!(granted.mapping(false).is_ok());
        assert!(granted.mapping(true).is_err());
        assert_eq!(state.denied.borrow().as_deref(), Some(READ_ONLY_CHANGE));
        assert!(readonly.take_outputs().is_empty());
    }

    #[test]
    fn granted_file_time_is_reported_without_publishing_bytes() {
        let files = FileAuthority::default();
        files
            .grant("C:\\work\\editable.exe".into(), vec![1, 2, 3], true, true)
            .unwrap();
        files
            .grant("C:\\work\\readonly.exe".into(), vec![4], false, true)
            .unwrap();
        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![0x4D, 0x5A],
            Vec::new(),
            files.clone(),
            state,
        );
        let editable = host
            .open(
                host::WindowsPath::new("C:\\work\\editable.exe"),
                host::FileOptions::read(),
            )
            .unwrap();
        editable
            .set_times(host::FileTimeChanges {
                created: None,
                accessed: None,
                modified: Some(1_700_000_000_000_000_000),
            })
            .unwrap();
        assert_eq!(editable.stat().unwrap().mtime, 1_700_000_000_000_000_000);
        assert_eq!(
            files.take_time_outputs(),
            [FileTimeOutput {
                path: "C:\\work\\editable.exe".into(),
                modified_unix_nanos: 1_700_000_000_000_000_000,
            }]
        );
        assert!(files.take_time_outputs().is_empty());
        assert!(files.take_outputs().is_empty());
        editable
            .set_times(host::FileTimeChanges {
                created: None,
                accessed: None,
                modified: Some(1_600_000_000_000_000_000),
            })
            .unwrap();
        files.discard_time_outputs();
        assert_eq!(editable.stat().unwrap().mtime, 1_700_000_000_000_000_000);
        assert!(files.take_time_outputs().is_empty());

        let readonly = host
            .open(
                host::WindowsPath::new("C:\\work\\readonly.exe"),
                host::FileOptions::read(),
            )
            .unwrap();
        assert!(matches!(
            readonly.set_times(host::FileTimeChanges {
                created: None,
                accessed: None,
                modified: Some(1_700_000_000_000_000_000),
            }),
            Err(host::ERROR::ACCESS_DENIED)
        ));
    }

    #[test]
    fn derived_sibling_outputs_stay_virtual_and_bounded() {
        let files = FileAuthority::default();
        files
            .grant("/tmp/pe.exe".into(), vec![0x4D, 0x5A], false, true)
            .unwrap();
        let state = Rc::new(HostState::default());
        let host = RestrictedHost::new(
            "probe.hem",
            vec![0x4D, 0x5A],
            Vec::new(),
            files.clone(),
            Rc::clone(&state),
        );
        let name = host::WindowsPath::new("C:\\hiewbie\\dosstub.bin");
        assert!(matches!(
            host.remove_file(name),
            Err(host::ERROR::FILE_NOT_FOUND)
        ));
        assert_eq!(state.denied.borrow().as_deref(), None);

        let options = host::FileOptions {
            write: true,
            create: true,
            ..host::FileOptions::default()
        };
        let mut output = host.open(name, options.clone()).unwrap();
        output.write_all(&[0x4D, 0x5A]).unwrap();
        drop(output);
        assert_eq!(
            files.take_outputs(),
            [FileOutput {
                path: "dosstub.bin".into(),
                bytes: vec![0x4D, 0x5A],
            }]
        );
        assert_eq!(state.denied.borrow().as_deref(), None);

        let absolute = host::WindowsPath::new("/tmp/pe.exe.pe");
        let mut map = host.open(absolute, options.clone()).unwrap();
        map.write_all(b"map").unwrap();
        drop(map);
        assert_eq!(
            files.take_outputs(),
            [FileOutput {
                path: "/tmp/pe.exe.pe".into(),
                bytes: b"map".to_vec(),
            }]
        );

        for unsafe_path in [
            "C:\\other\\escape.bin",
            "..\\escape.bin",
            "C:\\hiewbie\\CON.txt",
        ] {
            assert!(matches!(
                host.open(host::WindowsPath::new(unsafe_path), options.clone()),
                Err(host::ERROR::ACCESS_DENIED)
            ));
        }
        assert_eq!(state.denied.borrow().as_deref(), Some("filesystem write"));
    }

    #[test]
    fn qualifications_bind_identity_without_changing_the_runtime_ceiling() {
        assert!(
            OriginalModule::PeEntryPointHere105
                .services()
                .contains(&Service::Message)
        );
        assert!(
            !OriginalModule::PeEntryPointHere105
                .services()
                .contains(&Service::GetStringDual)
        );
        assert!(
            OriginalModule::XorBlock100
                .services()
                .contains(&Service::GetStringDual)
        );
        assert!(
            !OriginalModule::XorBlock100
                .services()
                .contains(&Service::Message)
        );
        assert_eq!(
            OriginalModule::PeEntryPointHere105.win32_profile(),
            Win32Profile::NoServices
        );
        assert_eq!(
            OriginalModule::XorBlock100.win32_profile(),
            Win32Profile::RecordedOriginalModules
        );
        assert_eq!(
            OriginalModule::DosprogGoto001a.win32_profile(),
            Win32Profile::DosprogRuntime
        );
        let dosprog_win32 = Win32Profile::DosprogRuntime.additional_services();
        assert!(dosprog_win32.contains(&"LoadLibraryExA"));
        assert!(dosprog_win32.contains(&"UnlockFile"));
        assert!(!dosprog_win32.contains(&"MessageBoxA"));
        assert!(
            OriginalModule::DosprogGoto001a
                .services()
                .contains(&Service::Menu)
        );
        assert!(
            OriginalModule::DosprogBlock100
                .services()
                .contains(&Service::Write)
        );
        assert!(
            OriginalModule::DosprogBlockMd5100
                .services()
                .contains(&Service::GetString)
        );
        let generic_limits = Limits::for_portable_module();
        assert_eq!(
            Limits::for_original_module(OriginalModule::PeEntryPointHere105),
            generic_limits
        );
        assert_eq!(
            Limits::for_original_module(OriginalModule::Kiewtai050),
            generic_limits
        );
        assert_eq!(generic_limits.instructions, KIEWTAI_INSTRUCTION_LIMIT);
        assert_eq!(generic_limits.host_calls, KIEWTAI_HOST_CALL_LIMIT);
        assert_eq!(generic_limits.execution_steps, MAX_PHASE_STEPS);
        assert_eq!(generic_limits.initialization_steps, DEFAULT_PHASE_STEPS);

        let default_module_count = portable::DEFAULT_MODULE_COUNT as usize;
        let too_many_peers = (0..default_module_count)
            .map(|_| (OriginalModule::SdkSample201, Vec::new()))
            .collect();
        let error = Runtime::with_original_peers(
            OriginalModule::SdkSample1120,
            Vec::new(),
            too_many_peers,
            Limits::default(),
            RejectAll,
        )
        .err()
        .expect("an oversized module set must fail before identity checks");
        assert_eq!(
            error.to_string(),
            format!(
                "cannot create portable HEM runtime: portable HEM instance has {} modules; effective hem.portable.module_count limit is {default_module_count}; supported maximum is {}",
                default_module_count + 1,
                portable::MAX_MODULE_COUNT
            )
        );

        for profile in OriginalModule::ALL {
            let error = Runtime::with_original_module(
                profile,
                vec![0x4D, 0x5A],
                Limits::default(),
                RejectAll,
            )
            .err()
            .expect("an unqualified artifact must fail before machine creation");
            assert_eq!(
                error.to_string(),
                format!(
                    "portable HEM module does not match the qualified {} artifact",
                    profile.name()
                )
            );
        }

        let mut best_effort = Runtime::with_restricted_peers(
            "kernel32.dll",
            Vec::new(),
            Vec::new(),
            Limits::for_portable_module(),
            RejectAll,
        )
        .expect("an unqualified image may enter the generic restricted runtime");
        assert_ne!(best_effort.load_image("kernel32.dll").unwrap(), 0);
    }

    #[test]
    fn scheduler_loads_a_builtin_without_host_authority() {
        let mut runtime =
            Runtime::new("retrowin32_test.dll", Vec::new(), Limits::default()).unwrap();
        let module = runtime.load_image("retrowin32_test.dll").unwrap();
        assert_ne!(module, 0);
        assert!(runtime.host.denied.borrow().is_none());
        assert!(
            runtime
                .machine
                .export_address("retrowin32_test.dll", "retrowin32_test_callback1")
                .is_some()
        );
    }

    #[test]
    fn win32_profile_allows_measured_services_and_rejects_the_rest() {
        let mut runtime = Runtime::with_gateway_profile(
            "kernel32.dll",
            Vec::new(),
            Limits::default(),
            Win32Profile::RecordedOriginalModules,
            RejectAll,
        )
        .unwrap();
        runtime.load_image("kernel32.dll").unwrap();

        let get_acp = runtime
            .machine
            .export_address("kernel32.dll", "GetACP")
            .expect("the builtin kernel32 must export GetACP");
        runtime
            .machine
            .start_guest_call(get_acp, Vec::new())
            .unwrap();
        assert_eq!(runtime.drive().unwrap(), 1252);

        let get_oem_cp = runtime
            .machine
            .export_address("kernel32.dll", "GetOEMCP")
            .expect("the builtin kernel32 must export GetOEMCP");
        runtime
            .machine
            .start_guest_call(get_oem_cp, Vec::new())
            .unwrap();
        assert_engine_failure(
            &runtime.drive().unwrap_err(),
            "execution",
            "unsupported Win32 service: GetOEMCP",
        );
    }

    fn loaded_builtin(entry: &str) -> Loaded {
        let mut runtime = Runtime::with_gateway_profile(
            "kernel32.dll",
            Vec::new(),
            Limits::default(),
            Win32Profile::RecordedOriginalModules,
            RejectAll,
        )
        .unwrap();
        runtime.load_image("kernel32.dll").unwrap();
        runtime.program = Some(program::Program::install(&mut runtime.machine).unwrap());
        let entry = runtime
            .machine
            .export_address("kernel32.dll", entry)
            .expect("the builtin kernel32 must export the test entry");
        let call_address = runtime
            .machine
            .allocate_guest_bytes(&abi::Invocation::default().bytes())
            .unwrap();
        let key_address = runtime.machine.allocate_guest_bytes(&[0; 24]).unwrap();
        Loaded {
            runtime,
            registration: Registration {
                sdk: abi::SDK_VERSION,
                version: (1, 0),
                flags: 0,
                entry,
                unload: 0,
                hem2hem: 0,
                short_name: b"test".to_vec(),
                name: b"test".to_vec(),
                about: std::array::from_fn(|_| Vec::new()),
            },
            peers: Vec::new(),
            load_address: 0,
            peer_load_addresses: Vec::new(),
            call_address,
            key_address,
            screen_address: None,
            stdin_handle: GUEST_STDIN_HANDLE,
            state: LoadedState::Active,
        }
    }

    fn assert_clean_successor() {
        let mut successor = loaded_builtin("GetACP");
        assert_eq!(
            successor.invoke(abi::Invocation::default()).unwrap().result,
            1252
        );
        assert_eq!(successor.unload().unwrap(), status::OK);
        assert!(
            successor
                .runtime
                .machine
                .module_image_range("kernel32.dll")
                .is_none()
        );
    }

    #[test]
    fn a_failed_guest_call_retires_the_instance_and_a_successor_starts_clean() {
        let mut loaded = loaded_builtin("GetACP");
        assert_eq!(
            loaded.invoke(abi::Invocation::default()).unwrap().result,
            1252
        );
        loaded.registration.entry = loaded
            .runtime
            .machine
            .export_address("kernel32.dll", "GetOEMCP")
            .unwrap();
        assert_engine_failure(
            &loaded.invoke(abi::Invocation::default()).unwrap_err(),
            "execution",
            "unsupported Win32 service: GetOEMCP",
        );
        loaded.registration.entry = loaded
            .runtime
            .machine
            .export_address("kernel32.dll", "GetACP")
            .unwrap();
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Retired)
        ));
        assert!(matches!(loaded.unload(), Err(Error::Retired)));
        drop(loaded);

        assert_clean_successor();
    }

    #[test]
    fn every_runtime_failure_class_retires_the_instance_and_leaves_a_clean_successor() {
        enum Failure {
            GuestMemory,
            DeniedHostOperation,
            GatewayIo,
            GatewayCalls,
            GatewayReentry,
            Scheduler,
        }

        let cases = [
            (
                Failure::GuestMemory,
                "invalid guest memory: guest address overflow",
            ),
            (
                Failure::DeniedHostOperation,
                "portable HEM module kernel32.dll stopped during execution: denied host operation filesystem write",
            ),
            (
                Failure::GatewayIo,
                "portable HEM cumulative gateway I/O limit reached: used 0, requested 2, limit 1 bytes",
            ),
            (
                Failure::GatewayCalls,
                "portable HEM gateway call limit reached: used 1, limit 1",
            ),
            (
                Failure::GatewayReentry,
                "portable HEM gateway callback depth limit reached: limit 2",
            ),
            (
                Failure::Scheduler,
                "portable HEM execution scheduler limit reached at 0 steps",
            ),
        ];

        for (failure, expected) in cases {
            let mut loaded = loaded_builtin("GetACP");
            match failure {
                Failure::GuestMemory => loaded.call_address = u32::MAX,
                Failure::DeniedHostOperation => loaded.runtime.host.deny("filesystem write"),
                Failure::GatewayIo => {
                    let mut gateway = loaded.runtime.gateway.borrow_mut();
                    gateway.io_limit = 1;
                    gateway.fail_io(2);
                }
                Failure::GatewayCalls => {
                    loaded.runtime.gateway.borrow_mut().call_failure =
                        Some(GatewayCallFailure::Count { used: 1, limit: 1 });
                }
                Failure::GatewayReentry => {
                    loaded.runtime.gateway.borrow_mut().call_failure =
                        Some(GatewayCallFailure::Reentrant);
                }
                Failure::Scheduler => loaded.runtime.execution_steps = 0,
            }

            assert_eq!(
                loaded
                    .invoke(abi::Invocation::default())
                    .unwrap_err()
                    .to_string(),
                expected
            );
            assert!(matches!(
                loaded.invoke(abi::Invocation::default()),
                Err(Error::Retired)
            ));
            assert!(matches!(loaded.unload(), Err(Error::Retired)));
            drop(loaded);
            assert_clean_successor();
        }
    }

    #[test]
    fn teardown_failures_end_the_instance_and_leave_a_clean_successor() {
        let mut loaded = loaded_builtin("GetACP");
        loaded.registration.unload = loaded
            .runtime
            .machine
            .export_address("kernel32.dll", "GetOEMCP")
            .unwrap();
        assert_engine_failure(
            &loaded.unload().unwrap_err(),
            "teardown",
            "unsupported Win32 service: GetOEMCP",
        );
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Unloaded)
        ));
        assert!(matches!(loaded.unload(), Err(Error::Unloaded)));
        drop(loaded);
        assert_clean_successor();

        let mut loaded = loaded_builtin("GetACP");
        loaded.registration.unload = loaded.registration.entry;
        loaded.runtime.teardown_steps = 0;
        assert_eq!(
            loaded.unload().unwrap_err().to_string(),
            "portable HEM teardown scheduler limit reached at 0 steps"
        );
        assert!(matches!(loaded.unload(), Err(Error::Unloaded)));
        drop(loaded);
        assert_clean_successor();
    }

    #[test]
    fn malformed_modules_fail_before_guest_entry_and_leave_a_clean_successor() {
        let mut bad_lfanew = vec![0; 0x40];
        bad_lfanew[..2].copy_from_slice(b"MZ");
        bad_lfanew[0x3c..0x40].copy_from_slice(&u32::MAX.to_le_bytes());
        let cases = [Vec::new(), b"MZ".to_vec(), bad_lfanew];

        for module in cases {
            let error = match Runtime::new("malformed.hem", module, Limits::default())
                .unwrap()
                .initialize()
            {
                Ok(_) => panic!("a malformed module reached guest entry"),
                Err(error) => error,
            };
            assert!(matches!(error, Error::Load(_)), "{error}");
            assert_clean_successor();
        }
    }

    #[test]
    fn module_pointer_validation_rejects_boundaries_and_overflow() {
        let image = 0x1000..0x2000;
        assert!(validate_guest_span(&image, "test", 0x1000, 1).is_ok());
        assert!(validate_guest_span(&image, "test", 0x1FF0, 16).is_ok());
        assert!(validate_guest_span(&image, "test", 0x0FFF, 1).is_err());
        assert!(validate_guest_span(&image, "test", 0x2000, 1).is_err());
        assert!(validate_guest_span(&image, "test", u32::MAX, 2).is_err());
    }

    #[test]
    fn module_size_is_bounded_before_machine_creation() {
        let limits = Limits {
            module_bytes: 2,
            ..Limits::default()
        };
        let error = Runtime::new("probe.hem", vec![1, 2, 3], limits)
            .err()
            .expect("an oversized module must fail");
        assert_eq!(
            error.to_string(),
            "cannot create portable HEM runtime: module is 3 bytes; limit is 2"
        );

        for module_bytes in [0, MAX_SUPPORTED_MODULE_BYTES + 1] {
            let error = Runtime::new(
                "probe.hem",
                Vec::new(),
                Limits {
                    module_bytes,
                    ..Limits::default()
                },
            )
            .err()
            .expect("an invalid per-module limit must fail");
            assert!(
                error.to_string().contains("per-module image limit is"),
                "{error}"
            );
        }
    }

    /// The PE32 headers of a DLL with no sections: enough for the guest
    /// layout, which reads `ImageBase` and `SizeOfImage` only.
    fn header_only_dll(image_base: u32, size_of_image: u32) -> Vec<u8> {
        let mut image = vec![0; 0x200];
        image[..2].copy_from_slice(b"MZ");
        image[0x3C..0x40].copy_from_slice(&0x40u32.to_le_bytes());
        image[0x40..0x44].copy_from_slice(b"PE\0\0");
        image[0x44..0x46].copy_from_slice(&0x014Cu16.to_le_bytes());
        image[0x54..0x56].copy_from_slice(&0xE0u16.to_le_bytes());
        image[0x56..0x58].copy_from_slice(&0x2102u16.to_le_bytes());
        image[0x58..0x5A].copy_from_slice(&0x010Bu16.to_le_bytes());
        image[0x58 + 28..0x58 + 32].copy_from_slice(&image_base.to_le_bytes());
        image[0x58 + 56..0x58 + 60].copy_from_slice(&size_of_image.to_le_bytes());
        image
    }

    /// The guest grows past its allocation budget only to hold the module
    /// and its peers at their preferred bases within the address-space
    /// ceiling. Everything else above the budget is reserved, so the guest's
    /// own allocations stay below it. The policy is explicit, so the test
    /// does not depend on the default ceiling.
    #[test]
    fn guest_memory_holds_preferred_images_above_the_budget() {
        let budget = 64 << 20;
        let create = |ceiling: usize| {
            Runtime::with_restricted_peers(
                "XorBlock.hem",
                header_only_dll(0x2600_0000, 0xD000),
                vec![
                    ("Sample2.hem".into(), header_only_dll(0x2200_0000, 0x6000)),
                    ("Past.hem".into(), header_only_dll(0x7000_0000, 0x1000)),
                ],
                Limits {
                    memory_bytes: budget,
                    address_space_bytes: ceiling,
                    ..Limits::default()
                },
                RejectAll,
            )
            .expect("create the runtime")
        };
        let mut runtime = create(1 << 30);
        assert_eq!(runtime.machine.mem().len(), 0x2600_D000);
        let machine = &mut runtime.machine;
        for reserved in [budget as u32, 0x2200_6000, 0x25FF_F000] {
            assert!(
                matches!(
                    machine.reserve_guest_range(reserved, 0x1000),
                    Err(retrowin32::GuestMemoryError::RangeUnavailable { .. })
                ),
                "{reserved:#x} is reserved"
            );
        }
        for hole in [0x2200_0000, 0x2600_0000] {
            machine
                .reserve_guest_range(hole, 0x1000)
                .expect("the hole is free");
        }
        let buffer = machine.allocate_guest_mapping(8 << 20).unwrap();
        assert!(buffer as usize + (8 << 20) <= budget, "{buffer:#x}");

        // A ceiling at the budget keeps the guest at its budget.
        let runtime = create(budget);
        assert_eq!(runtime.machine.mem().len() as usize, budget);
    }

    #[test]
    fn configured_input_budgets_check_below_at_and_above_small_boundaries() {
        let policy = ResourcePolicy {
            module_bytes: 2,
            total_module_bytes: 3,
            module_count: 2,
            memory_bytes: portable::MIN_MEMORY_BYTES,
            address_space_bytes: portable::MIN_MEMORY_BYTES,
            overrides: Vec::new(),
        };
        let create = |module: Vec<u8>, peers: Vec<(OriginalModule, Vec<u8>)>| {
            Runtime::with_original_peers_policy(
                OriginalModule::PeEntryPointHere105,
                module,
                peers,
                Limits::default(),
                policy.clone(),
                RejectAll,
            )
            .err()
            .expect("the synthetic bytes do not match a qualified identity")
            .to_string()
        };

        for bytes in [vec![0], vec![0, 1]] {
            assert!(
                create(bytes, Vec::new()).contains("does not match the qualified"),
                "an image at or below the configured limit must reach identity validation"
            );
        }
        let over = create(vec![0, 1, 2], Vec::new());
        assert!(
            over.contains("hem.portable.module_bytes limit is 2"),
            "{over}"
        );

        let at_total = create(vec![0, 1], vec![(OriginalModule::SdkSample201, vec![2])]);
        assert!(
            at_total.contains("does not match the qualified"),
            "an aggregate exactly at the configured limit must reach identity validation"
        );
        let over_total = create(vec![0, 1], vec![(OriginalModule::SdkSample201, vec![2, 3])]);
        assert!(
            over_total.contains("hem.portable.total_module_bytes limit is 3"),
            "{over_total}"
        );

        let over_count = create(
            vec![0],
            vec![
                (OriginalModule::SdkSample201, vec![1]),
                (OriginalModule::SdkSample201, vec![2]),
            ],
        );
        assert!(
            over_count.contains("hem.portable.module_count limit is 2"),
            "{over_count}"
        );
    }

    #[test]
    fn machine_limits_are_checked_before_machine_creation() {
        let cases = [
            (
                Limits {
                    memory_bytes: 0,
                    ..Limits::default()
                },
                "guest memory from hem.portable.memory_bytes",
            ),
            (
                Limits {
                    memory_bytes: usize::try_from(portable::MAX_MEMORY_BYTES).unwrap() + 1,
                    ..Limits::default()
                },
                "guest memory from hem.portable.memory_bytes",
            ),
            (
                Limits {
                    instructions: 0,
                    ..Limits::default()
                },
                "guest instruction",
            ),
            (
                Limits {
                    instructions: KIEWTAI_INSTRUCTION_LIMIT + 1,
                    ..Limits::default()
                },
                "guest instruction",
            ),
            (
                Limits {
                    host_calls: 0,
                    ..Limits::default()
                },
                "guest host-call",
            ),
            (
                Limits {
                    host_calls: KIEWTAI_HOST_CALL_LIMIT + 1,
                    ..Limits::default()
                },
                "guest host-call",
            ),
        ];
        for (limits, resource) in cases {
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid machine limit must fail");
            assert!(
                error.to_string().contains(&format!("{resource} limit is")),
                "{error}"
            );
        }
    }

    #[test]
    fn gateway_heap_tracks_ownership_reuses_space_and_coalesces_blocks() {
        let mut heap = GuestHeap::new(0x1000, 0x20);
        assert_eq!(heap.allocate(3), Some((0x1000, 4)));
        assert_eq!(heap.allocate(5), Some((0x1004, 8)));
        assert_eq!(heap.live_bytes(0x1000), Some(4));
        assert_eq!(heap.release(0x1000), Some(4));
        assert_eq!(heap.release(0x1000), None);
        assert_eq!(heap.allocate(4), Some((0x1000, 4)));
        assert_eq!(heap.release(0x1004), Some(8));
        assert_eq!(heap.release(0x1000), Some(4));
        assert_eq!(heap.free, BTreeMap::from([(0x1000, 0x20)]));
        assert!(heap.live.is_empty());
    }

    #[test]
    fn gateway_heap_grows_shrinks_and_moves_without_losing_the_old_block() {
        let mut heap = GuestHeap::new(0x2000, 0x20);
        let (first, _) = heap.allocate(4).unwrap();
        assert_eq!(heap.resize_in_place(first, 9), Some((4, 12)));
        assert_eq!(heap.live_bytes(first), Some(12));
        assert_eq!(heap.resize_in_place(first, 3), Some((12, 4)));
        assert_eq!(heap.live_bytes(first), Some(4));

        let (second, _) = heap.allocate(4).unwrap();
        let (_third, _) = heap.allocate(0x18).unwrap();
        assert_eq!(heap.resize_in_place(second, 8), None);
        assert_eq!(heap.live_bytes(second), Some(4));
    }

    #[test]
    fn gateway_heap_limit_is_checked_before_machine_creation() {
        for gateway_heap_bytes in [0, MAX_GATEWAY_HEAP_BYTES + 1] {
            let limits = Limits {
                gateway_heap_bytes,
                ..Limits::default()
            };
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid gateway heap must fail");
            assert!(error.to_string().contains("gateway heap is"), "{error}");
        }
    }

    #[test]
    fn default_gateway_heap_accepts_four_megabyte_hash_chunk() {
        // Hashes 1.02 asks GetMemory for a 4 MiB file-processing chunk.
        // The gateway storage must live outside retrowin32's 1 MiB process heap.
        let runtime = Runtime::new("probe.hem", Vec::new(), Limits::default()).unwrap();
        let (address, length) = runtime
            .gateway
            .borrow_mut()
            .heap
            .allocate(4 << 20)
            .expect("the default gateway heap must fit the hash chunk");
        assert_eq!(length, 4 << 20);
        assert_eq!(
            runtime.machine.read_guest_bytes(address, 16).unwrap(),
            [0; 16]
        );
        assert!(
            runtime
                .gateway
                .borrow_mut()
                .heap
                .allocate(5 << 20)
                .is_none()
        );
    }

    #[test]
    fn small_guest_budget_scales_gateway_mapping_down() {
        let limits = Limits {
            memory_bytes: 2 << 20,
            ..Limits::default()
        };
        let runtime = Runtime::new("probe.hem", Vec::new(), limits).unwrap();
        assert!(
            runtime
                .gateway
                .borrow_mut()
                .heap
                .allocate(512 << 10)
                .is_some()
        );
        assert!(runtime.gateway.borrow_mut().heap.allocate(1).is_none());
    }

    #[test]
    fn cumulative_gateway_io_is_bounded_and_reports_the_first_excess() {
        let mut state = GatewayState::new(
            Box::new(RejectAll),
            None,
            "probe.hem".into(),
            GuestHeap::new(0x1000, 0x20),
            7,
            1,
            1,
        );
        assert!(state.charge_io(3));
        assert!(state.charge_io(4));
        assert!(!state.charge_io(1));
        assert_eq!(
            state.io_failure,
            Some(GatewayIoFailure {
                used: 7,
                requested: 1,
                limit: 7,
            })
        );
        assert_eq!(
            state.notes,
            ["cumulative gateway I/O limit reached: used 7, requested 1, limit 7 bytes"]
        );
        assert!(!state.charge_io(u64::MAX));
        assert_eq!(state.notes.len(), 1);

        for gateway_io_bytes in [0, MAX_GATEWAY_IO_BYTES + 1] {
            let limits = Limits {
                gateway_io_bytes,
                ..Limits::default()
            };
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid cumulative I/O limit must fail");
            assert!(
                error
                    .to_string()
                    .contains("cumulative gateway I/O limit is"),
                "{error}"
            );
        }
    }

    #[test]
    fn gateway_call_count_and_reentry_are_bounded_before_packet_decoding() {
        let mut state = GatewayState::new(
            Box::new(RejectAll),
            None,
            "probe.hem".into(),
            GuestHeap::new(0x1000, 0x20),
            1,
            4,
            1,
        );
        assert!(state.begin_call());
        assert!(!state.begin_call());
        assert_eq!(state.call_failure, Some(GatewayCallFailure::Reentrant));
        state.end_call();

        let mut state = GatewayState::new(
            Box::new(RejectAll),
            None,
            "probe.hem".into(),
            GuestHeap::new(0x1000, 0x20),
            1,
            4,
            1,
        );
        assert!(state.begin_call());
        state.callback_ranges.push(0x1000..0x1100);
        assert!(state.begin_guest_callback(0x1000));
        assert!(state.begin_call());
        assert!(!state.begin_call());
        assert_eq!(state.call_failure, Some(GatewayCallFailure::Reentrant));
        state.end_call();
        state.end_guest_callback();
        state.end_call();

        let mut state = GatewayState::new(
            Box::new(RejectAll),
            None,
            "probe.hem".into(),
            GuestHeap::new(0x1000, 0x20),
            1,
            1,
            1,
        );
        assert!(state.begin_call());
        state.end_call();
        assert!(!state.begin_call());
        assert_eq!(
            state.call_failure,
            Some(GatewayCallFailure::Count { used: 1, limit: 1 })
        );

        for gateway_calls in [0, MAX_GATEWAY_CALLS + 1] {
            let limits = Limits {
                gateway_calls,
                ..Limits::default()
            };
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid gateway call limit must fail");
            assert!(
                error.to_string().contains("gateway call limit is"),
                "{error}"
            );
        }
    }

    #[test]
    fn guest_callback_address_count_and_depth_are_bounded() {
        let mut state = GatewayState::new(
            Box::new(RejectAll),
            None,
            "probe.hem".into(),
            GuestHeap::new(0x1000, 0x20),
            1,
            1,
            1,
        );
        state.callback_ranges.push(0x2000..0x2100);

        assert!(!state.begin_guest_callback(0x1fff));
        assert!(state.begin_guest_callback(0x2000));
        assert!(!state.begin_guest_callback(0x2001));
        state.end_guest_callback();
        assert!(!state.begin_guest_callback(0x20ff));
        assert_eq!(state.callback_calls, 1);
        assert_eq!(
            state.notes,
            [
                "portable HEM guest callback address 0x00001fff is outside every registered module image",
                "portable HEM guest callback depth limit reached: limit 1",
                "portable HEM guest callback call limit reached: used 1, limit 1",
            ]
        );

        for guest_callback_calls in [0, MAX_GUEST_CALLBACK_CALLS + 1] {
            let limits = Limits {
                guest_callback_calls,
                ..Limits::default()
            };
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid guest callback call limit must fail");
            assert!(
                error.to_string().contains("guest callback call limit is"),
                "{error}"
            );
        }
    }

    #[test]
    fn bulk_memory_work_limit_is_bounded_before_machine_creation() {
        for bulk_memory_bytes in [0, MAX_BULK_MEMORY_BYTES + 1] {
            let limits = Limits {
                bulk_memory_bytes,
                ..Limits::default()
            };
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid bulk-memory work limit must fail");
            assert!(
                error.to_string().contains("bulk-memory work limit is"),
                "{error}"
            );
        }
    }

    #[test]
    fn scheduler_budgets_are_validated_and_name_the_stopped_phase() {
        for (phase, limits) in [
            (
                "initialization",
                Limits {
                    initialization_steps: 0,
                    ..Limits::default()
                },
            ),
            (
                "execution",
                Limits {
                    execution_steps: MAX_PHASE_STEPS + 1,
                    ..Limits::default()
                },
            ),
            (
                "teardown",
                Limits {
                    teardown_steps: 0,
                    ..Limits::default()
                },
            ),
        ] {
            let error = Runtime::new("probe.hem", Vec::new(), limits)
                .err()
                .expect("an invalid phase budget must fail");
            assert!(
                error
                    .to_string()
                    .contains(&format!("{phase} scheduler limit is")),
                "{error}"
            );
        }

        let mut runtime = Runtime::with_gateway_profile(
            "kernel32.dll",
            Vec::new(),
            Limits::default(),
            Win32Profile::RecordedOriginalModules,
            RejectAll,
        )
        .unwrap();
        runtime.load_image("kernel32.dll").unwrap();
        let get_acp = runtime
            .machine
            .export_address("kernel32.dll", "GetACP")
            .unwrap();
        runtime
            .machine
            .start_guest_call(get_acp, Vec::new())
            .unwrap();
        assert_eq!(
            runtime
                .drive_with_limit("execution", 0, 7)
                .unwrap_err()
                .to_string(),
            "portable HEM execution scheduler limit reached at 7 steps"
        );
    }

    /// A copy of the fixture whose marker asks for it registers only its
    /// Hem2Hem gate: it loads as a peer-only module, and nothing invokes it.
    #[test]
    #[ignore = "requires HIEWBIE_PORTABLE_HEM_FIXTURE built for i686-pc-windows-msvc"]
    fn a_hem2hem_only_fixture_loads_as_a_peer_and_is_not_invoked() {
        let path = std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
            .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must name the generated DLL");
        let mut bytes = std::fs::read(path).expect("read the generated HEM fixture");
        let marker = bytes
            .windows(14)
            .position(|window| window == b"hiewbie-peer-0")
            .expect("the fixture's peer marker");
        bytes[marker + 13] = b'1';
        let mut loaded = Runtime::with_gateway_profile(
            "hiewbie_hem_fixture.hem",
            bytes,
            Limits::default(),
            Win32Profile::GeneratedFixture,
            RejectAll,
        )
        .expect("create the portable runtime")
        .initialize()
        .expect("load and register the peer-only fixture");
        assert!(loaded.peer_only());
        assert_eq!(loaded.registration.short_name, b"hiewbie peer");
        assert_eq!(loaded.registration.entry, 0);
        assert_ne!(loaded.registration.hem2hem, 0);
        assert_ne!(loaded.load_address, 0);
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Registration(status::NO_ENTRY_POINT))
        ));
        loaded.unload().expect("unload the peer-only fixture");
    }

    /// The compiled fixture loads at its preferred base when the address
    /// space reaches it, and relocated below the budget when it does not,
    /// whatever the default ceiling is.
    #[test]
    #[ignore = "requires HIEWBIE_PORTABLE_HEM_FIXTURE built for i686-pc-windows-msvc"]
    fn generated_fixture_loads_at_its_preferred_base_only_within_the_ceiling() {
        let path = std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
            .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must name the generated DLL");
        let bytes = std::fs::read(path).expect("read the generated HEM fixture");
        let image = hiewbie_hem::imports::header(&bytes).expect("the fixture is PE32");
        let budget = 64 << 20;
        assert!(
            image.image_base as usize >= budget,
            "the fixture prefers {:#x}, inside the budget",
            image.image_base
        );
        let load = |ceiling: usize| {
            let loaded = Runtime::with_gateway_profile(
                "hiewbie_hem_fixture.hem",
                bytes.clone(),
                Limits {
                    memory_bytes: budget,
                    address_space_bytes: ceiling,
                    ..Limits::default()
                },
                Win32Profile::GeneratedFixture,
                RejectAll,
            )
            .expect("create the portable runtime")
            .initialize()
            .expect("load and register the HEM fixture");
            (loaded.load_address, loaded.runtime.machine.mem().len())
        };
        let (preferred, guest) = load(portable::MAX_MEMORY_BYTES as usize);
        assert_eq!(preferred, image.image_base);
        assert!(guest as usize > budget);
        let (relocated, guest) = load(budget);
        assert!(relocated as usize + image.size_of_image as usize <= budget);
        assert_eq!(guest as usize, budget);
    }

    #[test]
    #[ignore = "requires HIEWBIE_PORTABLE_HEM_FIXTURE built for i686-pc-windows-msvc"]
    fn generated_fixture_registers_through_the_portable_runtime() {
        const MENU_LINES: usize = 27;
        let path = std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
            .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must name the generated DLL");
        let bytes = std::fs::read(path).expect("read the generated HEM fixture");
        let mut loaded = Runtime::with_gateway_profile(
            "hiewbie_hem_fixture.hem",
            bytes.clone(),
            Limits::default(),
            Win32Profile::GeneratedFixture,
            RejectAll,
        )
        .expect("create the portable runtime")
        .initialize()
        .expect("load and register the HEM fixture");

        assert_eq!(loaded.registration.sdk, abi::SDK_VERSION);
        assert_eq!(loaded.registration.version, (1, 0));
        assert_eq!(loaded.registration.short_name, b"hiewbie fixture");
        assert_eq!(loaded.registration.name, b"hiewbie test module");
        assert_ne!(loaded.registration.entry, 0);
        assert_ne!(loaded.registration.unload, 0);
        assert_ne!(loaded.registration.hem2hem, 0);
        assert!(loaded.denied_gateway_services().is_empty());
        // F6 Info names where the runtime mapped the image, and the counters
        // stay at zero until the module calls the SDK memory services.
        assert!(!loaded.peer_only());
        assert_eq!(
            Some(loaded.load_address),
            loaded
                .runtime
                .machine
                .module_image_range("hiewbie_hem_fixture.hem")
                .map(|range| range.start)
        );
        assert_eq!(
            loaded.memory_stats(),
            hiewbie_hem::wire::MemoryStats::default()
        );

        let invoked = loaded
            .invoke(abi::Invocation::default())
            .expect("invoke the registered entry point");
        assert_eq!(invoked.result, status::SERVICE_INVALID);
        assert_eq!(invoked.returned, abi::Return::default());
        assert_eq!(loaded.denied_gateway_services(), ["GetData"]);

        let record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let menu_choice = Rc::new(Cell::new(2));
        let exchange = FixtureExchange {
            record: Rc::clone(&record),
            menu_choice: Rc::clone(&menu_choice),
            document_length: 0x100,
        };
        let mut loaded = Runtime::with_gateway_profile(
            "hiewbie_hem_fixture.hem",
            bytes.clone(),
            Limits::default(),
            Win32Profile::GeneratedFixture,
            exchange,
        )
        .expect("create a portable runtime with a typed gateway")
        .initialize()
        .expect("load and register the fixture with a typed gateway");
        let invoked = loaded
            .invoke(abi::Invocation::default())
            .expect("run the fixture report through owned requests and replies");
        assert_eq!(invoked.result, status::OK);
        assert_eq!(
            invoked.returned,
            abi::Return {
                actions: abi::action::SET_OFFSET,
                offset: 0x40,
                mode: 0,
            }
        );
        assert!(loaded.denied_gateway_services().is_empty());
        assert!(loaded.gateway_notes().is_empty());

        {
            let record = record.borrow();
            assert_eq!(record.requests.len(), 8, "{:?}", record.requests);
            assert!(matches!(record.requests[0], Request::GetData));
            assert!(matches!(record.requests[1], Request::GetData));
            let Request::Menu { lines, .. } = &record.requests[2] else {
                panic!("expected a callback-backed fixture menu");
            };
            assert_eq!(lines.len(), MENU_LINES);
            assert_eq!(lines.first().map(String::as_str), Some("XOR the block"));
            assert_eq!(lines.get(24).map(String::as_str), Some("Ask twice"));
            assert_eq!(
                lines.get(25).map(String::as_str),
                Some("Create a report file")
            );
            assert_eq!(
                lines.last().map(String::as_str),
                Some("Probe an ungranted file")
            );
            assert!(matches!(
                record.requests[3],
                Request::GetString { ref title, .. } if title == " Find "
            ));
            assert!(matches!(
                record.requests[4],
                Request::Find {
                    flags: 0,
                    offset: 0x20,
                    ref data,
                    mask: None,
                } if data == b"AA"
            ));
            assert!(matches!(
                record.requests[5],
                Request::MarkBlock {
                    start: 0x40,
                    end: 0x41,
                }
            ));
            assert!(matches!(
                record.requests[6],
                Request::Find { flags: 1, ref data, .. } if data.is_empty()
            ));
            let Request::Message { text, .. } = &record.requests[7] else {
                panic!(
                    "expected a completion message, got {:?}",
                    record.requests[7]
                );
            };
            assert_eq!(text, "Found 1 times, first at 00000040");
            assert!(record.notes.is_empty());
        }

        let repeated = loaded
            .invoke(abi::Invocation::default())
            .expect("invoke the same initialized module a second time");
        assert_eq!(repeated, invoked);
        assert_eq!(record.borrow().requests.len(), 16);
        assert_eq!(loaded.metrics().guest_callback_calls, 2 * MENU_LINES);

        menu_choice.set(25);
        let prompted = loaded
            .invoke(abi::Invocation::default())
            .expect("issue two prompts in one initialized invocation");
        assert_eq!(prompted.result, status::OK);
        assert_eq!(prompted.returned, abi::Return::default());
        let record = record.borrow();
        assert_eq!(record.requests.len(), 21);
        assert!(matches!(record.requests[16], Request::GetData));
        assert!(matches!(record.requests[17], Request::GetData));
        assert!(matches!(record.requests[18], Request::Menu { .. }));
        assert!(matches!(
            record.requests[19],
            Request::Message { ref title, ref text, .. }
                if title == " First prompt " && text == "First prompt in one invocation"
        ));
        assert!(matches!(
            record.requests[20],
            Request::Message { ref title, ref text, .. }
                if title == " Second prompt " && text == "Second prompt in one invocation"
        ));
        drop(record);
        assert_eq!(loaded.metrics().guest_callback_calls, 3 * MENU_LINES);

        let lifecycle = loaded
            .runtime
            .machine
            .export_address("hiewbie_hem_fixture.hem", "Hem_Lifecycle_State")
            .expect("the generated fixture must export its DLL lifecycle state");
        loaded
            .runtime
            .machine
            .start_guest_call(lifecycle, Vec::new())
            .expect("start the DLL lifecycle-state call");
        let lifecycle = loaded
            .runtime
            .drive()
            .expect("read the DLL lifecycle-state address");
        assert_eq!(
            loaded
                .runtime
                .machine
                .read_guest_bytes(lifecycle, 8)
                .expect("read the pre-detach lifecycle state"),
            [1, 0, 0, 0, 0, 0, 0, 0]
        );
        assert_eq!(
            loaded.unload().expect("run the unload callback"),
            status::OK
        );
        assert_eq!(
            loaded
                .runtime
                .machine
                .read_guest_bytes(lifecycle, 8)
                .expect("read the post-detach lifecycle state"),
            [1, 0, 0, 0, 1, 0, 0, 0]
        );
        assert!(
            loaded
                .runtime
                .machine
                .module_image_range("hiewbie_hem_fixture.hem")
                .is_none(),
            "DLL_PROCESS_DETACH must unregister the generated fixture"
        );
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Unloaded)
        ));
        assert!(matches!(loaded.unload(), Err(Error::Unloaded)));

        let successor_record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let successor_exchange = FixtureExchange {
            record: Rc::clone(&successor_record),
            menu_choice: Rc::new(Cell::new(2)),
            document_length: 0x100,
        };
        let mut successor = Runtime::with_gateway_profile(
            "hiewbie_hem_fixture.hem",
            bytes,
            Limits::default(),
            Win32Profile::GeneratedFixture,
            successor_exchange,
        )
        .expect("create a successor portable runtime")
        .initialize()
        .expect("initialize a successor after unloading the first runtime");
        let successor_result = successor
            .invoke(abi::Invocation::default())
            .expect("invoke the clean successor runtime");
        assert_eq!(successor_result, invoked);
        assert_eq!(successor_record.borrow().requests.len(), 8);
        assert_eq!(
            successor.unload().expect("unload the successor runtime"),
            status::OK
        );

        let limited_record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let limited_exchange = FixtureExchange {
            record: Rc::clone(&limited_record),
            menu_choice: Rc::new(Cell::new(2)),
            document_length: 0x100,
        };
        let mut limited = Runtime::with_gateway_profile(
            "hiewbie_hem_fixture.hem",
            std::fs::read(
                std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
                    .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must remain set"),
            )
            .expect("read the fixture for the callback-limit scenario"),
            Limits {
                guest_callback_calls: 1,
                ..Limits::default()
            },
            Win32Profile::GeneratedFixture,
            limited_exchange,
        )
        .expect("create a callback-limited portable runtime")
        .initialize()
        .expect("initialize the callback-limited portable runtime");
        let limited_result = limited
            .invoke(abi::Invocation::default())
            .expect("return the bounded service error to the fixture");
        assert_eq!(limited_result.result, status::OK);
        assert_eq!(limited.metrics().guest_callback_calls, 1);
        assert_eq!(limited_record.borrow().requests.len(), 2);
        assert_eq!(
            limited.gateway_notes(),
            ["portable HEM guest callback call limit reached: used 1, limit 1"]
        );
        assert_eq!(
            limited.unload().expect("unload the limited runtime"),
            status::OK
        );

        // A redistributable fixture with a legitimate PE overlay exercises
        // configured input budgets beyond both former production ceilings.
        // The overlay changes raw input/RSS without inflating SizeOfImage.
        let mut large = std::fs::read(
            std::env::var_os("HIEWBIE_PORTABLE_HEM_FIXTURE")
                .expect("HIEWBIE_PORTABLE_HEM_FIXTURE must remain set"),
        )
        .expect("read the fixture for the resource-policy scenario");
        large.resize((17 << 20) + 1, 0xA5);
        let peers = vec![
            ("fixture-peer-1.hem".into(), large.clone()),
            ("fixture-peer-2.hem".into(), large.clone()),
            ("fixture-peer-3.hem".into(), large.clone()),
        ];
        let refused = Runtime::with_generated_fixture_policy(
            large.clone(),
            Vec::new(),
            Limits::default(),
            ResourcePolicy::default(),
            RejectAll,
        )
        .err()
        .expect("the default per-module budget must refuse the larger fixture");
        assert!(
            refused
                .to_string()
                .contains("hem.portable.module_bytes limit is 16777216"),
            "{refused}"
        );
        let aggregate_refused = Runtime::with_generated_fixture_policy(
            large.clone(),
            peers.clone(),
            Limits::default(),
            ResourcePolicy {
                module_bytes: 20 << 20,
                ..ResourcePolicy::default()
            },
            RejectAll,
        )
        .err()
        .expect("the default aggregate budget must refuse four larger fixtures");
        assert!(
            aggregate_refused
                .to_string()
                .contains("hem.portable.total_module_bytes limit is 67108864"),
            "{aggregate_refused}"
        );

        let large_record = Rc::new(RefCell::new(ExchangeRecord::default()));
        let large_exchange = FixtureExchange {
            record: Rc::clone(&large_record),
            menu_choice: Rc::new(Cell::new(2)),
            document_length: (8_u64 << 30) + 17,
        };
        let mut large_loaded = Runtime::with_generated_fixture_policy(
            large,
            peers,
            Limits::default(),
            ResourcePolicy {
                module_bytes: 20 << 20,
                total_module_bytes: 80 << 20,
                module_count: 4,
                memory_bytes: 128 << 20,
                address_space_bytes: 128 << 20,
                overrides: Vec::new(),
            },
            large_exchange,
        )
        .expect("raised settings must admit the generated multi-module workload")
        .initialize()
        .expect("initialize four generated modules above the old aggregate ceiling");
        assert_eq!(large_loaded.peers.len(), 3);
        let large_result = large_loaded
            .invoke(abi::Invocation::default())
            .expect("invoke the large-fixture workflow over a large document");
        assert_eq!(large_result.result, status::OK);
        assert!(matches!(
            large_record.borrow().requests.first(),
            Some(Request::GetData)
        ));
        assert_eq!(
            large_loaded
                .unload()
                .expect("unload the large multi-module runtime"),
            status::OK
        );
    }

    #[test]
    #[ignore = "requires original HEM modules named by HIEWBIE_PORTABLE_HEM_PE_ENTRY and HIEWBIE_PORTABLE_HEM_XOR_BLOCK"]
    fn original_modules_match_the_restricted_gateway_scenarios() {
        let pe = std::fs::read(
            std::env::var_os("HIEWBIE_PORTABLE_HEM_PE_ENTRY")
                .expect("HIEWBIE_PORTABLE_HEM_PE_ENTRY must name PeEntryPointHere.hem"),
        )
        .expect("read PeEntryPointHere.hem");
        let xor = std::fs::read(
            std::env::var_os("HIEWBIE_PORTABLE_HEM_XOR_BLOCK")
                .expect("HIEWBIE_PORTABLE_HEM_XOR_BLOCK must name XorBlock.hem"),
        )
        .expect("read XorBlock.hem");

        for policy in [
            OriginalPolicy::Accept,
            OriginalPolicy::Cancel,
            OriginalPolicy::ReadOnly,
        ] {
            let (result, record, mut loaded) = run_original_module(&pe, false, policy);
            let record = record.borrow();
            assert!(loaded.denied_gateway_services().is_empty());
            assert!(record.notes.is_empty(), "{:?}", record.notes);
            match policy {
                OriginalPolicy::Accept => {
                    assert_eq!(result.result, status::OK);
                    assert_eq!(result.returned.actions, abi::action::RELOAD);
                    let mut expected = original_document();
                    expected[0xA8] = 0x10;
                    assert_eq!(record.document, expected);
                }
                OriginalPolicy::Cancel => {
                    assert_eq!(result.result, status::OK);
                    assert_eq!(result.returned, abi::Return::default());
                    assert_eq!(record.document, original_document());
                }
                OriginalPolicy::ReadOnly => {
                    assert_eq!(result.result, 302);
                    assert_eq!(result.returned, abi::Return::default());
                    assert_eq!(record.document, original_document());
                }
            }
            drop(record);
            assert_eq!(
                loaded
                    .unload()
                    .expect("unload the original PeEntryPointHere module"),
                status::OK
            );
        }

        for policy in [
            OriginalPolicy::Accept,
            OriginalPolicy::Cancel,
            OriginalPolicy::ReadOnly,
        ] {
            let (result, record, mut loaded) = run_original_module(&xor, true, policy);
            let record = record.borrow();
            assert!(loaded.denied_gateway_services().is_empty());
            assert!(record.notes.is_empty(), "{:?}", record.notes);
            match policy {
                OriginalPolicy::Accept => {
                    assert_eq!(result.result, status::OK);
                    assert_eq!(result.returned.actions, abi::action::RELOAD);
                    let mut expected = original_document();
                    expected[0x210..0x214].copy_from_slice(&[0xEB, 0xFA, 0x8D, 0x9C]);
                    assert_eq!(record.document, expected);
                }
                OriginalPolicy::Cancel => {
                    assert_eq!(result.result, status::OK);
                    assert_eq!(result.returned.actions, abi::action::RELOAD);
                    assert_eq!(record.document, original_document());
                }
                OriginalPolicy::ReadOnly => {
                    assert_eq!(result.result, status::READ_ONLY);
                    assert_eq!(result.returned, abi::Return::default());
                    assert_eq!(record.document, original_document());
                }
            }
            drop(record);
            assert_eq!(
                loaded
                    .unload()
                    .expect("unload the original XorBlock module"),
                status::OK
            );
        }

        let limits = Limits {
            gateway_io_bytes: 3,
            ..Limits::default()
        };
        let (limited, record, mut loaded) =
            try_original_module(&xor, true, OriginalPolicy::Accept, limits);
        assert_eq!(
            limited.unwrap_err().to_string(),
            "portable HEM cumulative gateway I/O limit reached: used 0, requested 4, limit 3 bytes"
        );
        assert_eq!(record.borrow().document, original_document());
        assert!(matches!(
            loaded.invoke(abi::Invocation::default()),
            Err(Error::Retired)
        ));
        drop(loaded);

        let limits = Limits {
            gateway_calls: 1,
            ..Limits::default()
        };
        let (limited, record, loaded) =
            try_original_module(&xor, true, OriginalPolicy::Accept, limits);
        assert_eq!(
            limited.unwrap_err().to_string(),
            "portable HEM gateway call limit reached: used 1, limit 1"
        );
        assert_eq!(record.borrow().document, original_document());
        drop(loaded);

        let (result, record, _successor) = run_original_module(&xor, true, OriginalPolicy::Accept);
        assert_eq!(result.result, status::OK);
        let mut expected = original_document();
        expected[0x210..0x214].copy_from_slice(&[0xEB, 0xFA, 0x8D, 0x9C]);
        assert_eq!(record.borrow().document, expected);
    }
}
