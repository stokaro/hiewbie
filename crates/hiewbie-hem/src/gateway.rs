//! Backend-neutral HEM gateway packet handling.
//!
//! Native Windows and a portable interpreter have different guest-memory and
//! callback mechanisms. This module owns the common packet-to-request and
//! reply-to-packet behavior while accessing those mechanisms only through
//! bounded traits.

use crate::abi::{
    self, DUAL_INPUT_MAX, FILENAME_SIZE, HEADER, Header, Packet, Service, find, names, status,
};
use crate::wire::{CHUNK, Keys, MAX_LINES, MAX_LIST_TEXT, MAX_TEXT, MemoryStats, Reply, Request};
use std::collections::BTreeMap;

const MAX_ALLOCATION: u32 = 1 << 30;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TextEncoding {
    Ansi,
    Oem,
}

/// Checked access to the address space owned by a HEM backend.
pub trait GuestMemory {
    fn readable(&mut self, address: u32, length: usize) -> bool;
    fn writable(&mut self, address: u32, length: usize) -> bool;
    fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>>;
    fn write(&mut self, address: u32, bytes: &[u8]) -> bool;
    fn read_c_string(&mut self, address: u32, maximum: usize) -> Option<Vec<u8>>;
}

/// One SDK memory call that succeeded, as the gateway saw it.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum MemoryEvent {
    /// GetMemory, or ReallocMemory without a block.
    Allocated { address: u32, bytes: u32 },
    /// FreeMemory.
    Released { address: u32 },
    /// ReallocMemory on a block, which may move.
    Reallocated { from: u32, to: u32, bytes: u32 },
}

/// Counters of the SDK memory calls of each module, by its handle, as HIEW
/// keeps a memory statistic for each module. Only blocks that the gateway
/// handed out count, never the memory of the process or of a guest heap.
#[derive(Clone, Debug, Default)]
pub struct MemoryLedgers {
    modules: BTreeMap<i32, Ledger>,
}

#[derive(Clone, Debug, Default)]
struct Ledger {
    stats: MemoryStats,
    /// The size each live block was asked for, by address.
    live: BTreeMap<u32, u32>,
}

impl Ledger {
    fn take(&mut self, address: u32) {
        if let Some(bytes) = self.live.remove(&address) {
            self.stats.live_bytes = self.stats.live_bytes.saturating_sub(u64::from(bytes));
        }
    }

    fn put(&mut self, address: u32, bytes: u32) {
        self.take(address);
        self.live.insert(address, bytes);
        self.stats.live_bytes = self.stats.live_bytes.saturating_add(u64::from(bytes));
        self.stats.peak_bytes = self.stats.peak_bytes.max(self.stats.live_bytes);
    }
}

impl MemoryLedgers {
    pub fn record(&mut self, handle: i32, event: MemoryEvent) {
        let ledger = self.modules.entry(handle).or_default();
        match event {
            MemoryEvent::Allocated { address, bytes } => {
                ledger.stats.allocations = ledger.stats.allocations.saturating_add(1);
                ledger.put(address, bytes);
            }
            MemoryEvent::Released { address } => {
                ledger.stats.frees = ledger.stats.frees.saturating_add(1);
                ledger.take(address);
            }
            MemoryEvent::Reallocated { from, to, bytes } => {
                ledger.stats.reallocations = ledger.stats.reallocations.saturating_add(1);
                ledger.take(from);
                ledger.put(to, bytes);
            }
        }
        ledger.stats.live_blocks = ledger.live.len() as u64;
    }

    /// The counters of one module; zero for a module that called nothing.
    #[must_use]
    pub fn stats(&self, handle: i32) -> MemoryStats {
        self.modules
            .get(&handle)
            .map(|ledger| ledger.stats)
            .unwrap_or_default()
    }
}

/// Host operations needed to translate one checked gateway packet.
pub trait GatewayHost: GuestMemory {
    fn known_handle(&mut self, handle: i32) -> bool;
    /// Decide whether this backend exposes a checked SDK service.
    ///
    /// Restricted portable profiles use this hook to reject a service before
    /// any service-specific guest pointer is followed. Native Windows accepts
    /// every service and therefore uses the default.
    fn service_allowed(&mut self, _service: Service) -> bool {
        true
    }
    fn request(&mut self, request: Request) -> Reply;
    fn note(&mut self, text: String);
    fn decode(&mut self, bytes: &[u8], encoding: TextEncoding) -> String;
    fn encode(&mut self, text: &str, encoding: TextEncoding) -> Vec<u8>;
    fn allocate(&mut self, bytes: u32) -> u32;
    fn release(&mut self, pointer: u32) -> i32;
    fn reallocate(&mut self, pointer: u32, bytes: u32) -> u32;
    /// Counts a successful SDK memory call of the module with `handle`, for
    /// the memory statistic that F6 Info shows.
    fn record_memory(&mut self, handle: i32, event: MemoryEvent);
    fn hem2hem_gate(&mut self, short_name: &[u8]) -> (u32, i32);
    fn call_line(&mut self, callback: u32, index: i32, data: u32) -> Result<u32, i32>;
}

/// Serve one gateway packet at `address`.
pub fn serve(host: &mut impl GatewayHost, address: u32) -> i32 {
    if address == 0 {
        return status::POINTER_NULL;
    }
    let Some(header) = host.read(address, HEADER) else {
        host.note("the gateway packet is not readable".into());
        return status::PARAMETER_INVALID;
    };
    let Ok(start) = <[u8; HEADER]>::try_from(header) else {
        host.note("the gateway packet header is truncated".into());
        return status::PARAMETER_INVALID;
    };
    let header = Header::parse(&start);
    let (service, length) = match header.check_with(|handle| host.known_handle(handle)) {
        Ok(checked) => checked,
        Err(code) => return code,
    };
    let reachable = if writes_back(service) {
        host.writable(address, length)
    } else {
        host.readable(address, length)
    };
    let Some(mut bytes) = reachable.then(|| host.read(address, length)).flatten() else {
        host.note(format!("{}: the packet is not accessible", service.name()));
        return status::PARAMETER_INVALID;
    };
    if !host.service_allowed(service) {
        return status::SERVICE_INVALID;
    }
    let packet = Packet::parse(service, &bytes);
    let (result, changed) = serve_packet(host, header.handle, service, packet, &mut bytes);
    if changed && !host.write(address, &bytes) {
        return status::PARAMETER_INVALID;
    }
    result
}

fn status_of(reply: &Reply) -> i32 {
    match reply {
        Reply::Status(status)
        | Reply::Read { status, .. }
        | Reply::Choice { status, .. }
        | Reply::Text { status, .. }
        | Reply::Dual { status, .. }
        | Reply::Offset { status, .. }
        | Reply::Name { status, .. } => *status,
        Reply::Data { .. } => status::OK,
    }
}

fn shown(
    host: &mut impl GatewayHost,
    address: u32,
    what: &str,
    service: Service,
) -> Result<String, i32> {
    match host.read_c_string(address, MAX_TEXT) {
        Some(bytes) => Ok(host.decode(&bytes, TextEncoding::Oem)),
        None => {
            host.note(format!("{}: the {what} is not readable", service.name()));
            Err(status::PARAMETER_INVALID)
        }
    }
}

fn preset(
    host: &mut impl GatewayHost,
    address: u32,
    capacity: usize,
    encoding: TextEncoding,
) -> String {
    match host.read_c_string(address, capacity) {
        Some(bytes) if bytes.len() < capacity && bytes.iter().all(|&byte| byte >= 0x20) => {
            host.decode(&bytes, encoding)
        }
        _ => String::new(),
    }
}

fn lines(
    host: &mut impl GatewayHost,
    service: Service,
    table: u32,
    count: i32,
    callback: u32,
    data: u32,
) -> Result<Vec<String>, i32> {
    let count = usize::try_from(count).map_err(|_| status::PARAMETER_INVALID)?;
    if count > MAX_LINES {
        host.note(format!("{}: {count} lines is too many", service.name()));
        return Err(status::PARAMETER_INVALID);
    }
    let read = if table == 0 {
        if count == 0 {
            return Ok(Vec::new());
        }
        if callback == 0 {
            return Err(status::POINTER_NULL);
        }
        let mut lines = Vec::with_capacity(count);
        for index in 0..count {
            let address = host.call_line(callback, index as i32, data)?;
            lines.push(shown(host, address, "line", service)?);
        }
        lines
    } else {
        let Some(pointers) = host.read(table, count * 4) else {
            host.note(format!(
                "{}: the line table is not readable",
                service.name()
            ));
            return Err(status::PARAMETER_INVALID);
        };
        let mut lines = Vec::with_capacity(count);
        for pointer in pointers.as_chunks::<4>().0 {
            let address = u32::from_le_bytes(*pointer);
            lines.push(shown(host, address, "line", service)?);
        }
        lines
    };
    let text = read.iter().try_fold(0usize, |total, line| {
        total
            .checked_add(line.len())
            .ok_or(status::PARAMETER_INVALID)
    })?;
    if text > MAX_LIST_TEXT {
        host.note(format!(
            "{}: the lines hold more than {} MiB of text",
            service.name(),
            MAX_LIST_TEXT >> 20
        ));
        return Err(status::PARAMETER_INVALID);
    }
    Ok(read)
}

fn keys(
    host: &mut impl GatewayHost,
    service: Service,
    pointers: Option<abi::KeyPointers>,
) -> Result<Keys, i32> {
    let mut keys = Keys::default();
    let Some(pointers) = pointers else {
        return Ok(keys);
    };
    for (row, address) in keys.iter_mut().zip(pointers) {
        if address == 0 {
            continue;
        }
        let Some(text) = host.read_c_string(address, 128) else {
            host.note(format!(
                "{}: function key labels are not readable",
                service.name()
            ));
            return Err(status::PARAMETER_INVALID);
        };
        *row = abi::key_row(&text)?;
    }
    Ok(keys)
}

fn read_document(host: &mut impl GatewayHost, offset: u64, buffer: u32, bytes: u32) -> i32 {
    let total = bytes as usize;
    if i32::try_from(bytes).is_err() || !host.writable(buffer, total) {
        host.note("FileRead: the buffer is not writable".into());
        return status::PARAMETER_INVALID;
    }
    let mut done = 0usize;
    while done < total {
        let wanted = (total - done).min(CHUNK);
        let Some(at) = offset.checked_add(done as u64) else {
            break;
        };
        let chunk = match host.request(Request::Read {
            offset: at,
            length: wanted as u32,
        }) {
            Reply::Read { status, bytes } if status >= 0 => bytes,
            other => return status_of(&other).min(status::ERROR),
        };
        let chunk = &chunk[..chunk.len().min(wanted)];
        let Some(destination) = buffer.checked_add(done as u32) else {
            return status::PARAMETER_INVALID;
        };
        if !host.write(destination, chunk) {
            return status::PARAMETER_INVALID;
        }
        done += chunk.len();
        if chunk.len() < wanted {
            break;
        }
    }
    done as i32
}

fn write_document(host: &mut impl GatewayHost, offset: u64, buffer: u32, bytes: u32) -> i32 {
    let total = bytes as usize;
    if !host.readable(buffer, total) {
        host.note("FileWrite: the buffer is not readable".into());
        return status::PARAMETER_INVALID;
    }
    let mut done = 0usize;
    while done < total {
        let length = (total - done).min(CHUNK);
        let Some(source) = buffer.checked_add(done as u32) else {
            return status::PARAMETER_INVALID;
        };
        let Some(chunk) = host.read(source, length) else {
            return status::PARAMETER_INVALID;
        };
        let Some(at) = offset.checked_add(done as u64) else {
            return status::ARGUMENT_INVALID;
        };
        let result = status_of(&host.request(Request::Write {
            offset: at,
            bytes: chunk,
        }));
        if result < 0 {
            return result;
        }
        done += length;
    }
    status::OK
}

fn serve_packet(
    host: &mut impl GatewayHost,
    handle: i32,
    service: Service,
    packet: Packet,
    bytes: &mut [u8],
) -> (i32, bool) {
    let unchanged = |result| (result, false);
    match packet {
        Packet::Null => unchanged(status::OK),
        Packet::GetData { .. } => match host.request(Request::GetData) {
            Reply::Data {
                path,
                length,
                cursor,
                block,
            } => {
                let state = abi::DocumentState {
                    file: host.encode(&path, TextEncoding::Ansi),
                    wide_file: path.encode_utf16().collect(),
                    length,
                    cursor,
                    block,
                };
                abi::write_document_state(bytes, &state);
                (status::OK, true)
            }
            other => unchanged(status_of(&other).min(status::ERROR)),
        },
        Packet::Hem2HemGate { short_name } => {
            let (gate, result) = host.hem2hem_gate(&short_name);
            abi::write_hem2hem_gate(bytes, gate);
            (result, true)
        }
        Packet::GetMemory { bytes: size } => {
            let address = if size > MAX_ALLOCATION {
                0
            } else {
                host.allocate(size)
            };
            if address != 0 {
                host.record_memory(
                    handle,
                    MemoryEvent::Allocated {
                        address,
                        bytes: size,
                    },
                );
            }
            abi::write_memory_address(bytes, service, address);
            (
                if address == 0 {
                    status::ERROR
                } else {
                    status::OK
                },
                true,
            )
        }
        Packet::FreeMemory { pointer } => {
            let result = host.release(pointer);
            if result == status::OK {
                host.record_memory(handle, MemoryEvent::Released { address: pointer });
            }
            if result == status::PARAMETER_INVALID {
                host.note("FreeMemory: the block did not come from GetMemory".into());
            }
            unchanged(result)
        }
        Packet::ReallocMemory {
            pointer,
            bytes: size,
        } => {
            let address = if size > MAX_ALLOCATION {
                0
            } else {
                host.reallocate(pointer, size)
            };
            if address != 0 {
                let event = if pointer == 0 {
                    MemoryEvent::Allocated {
                        address,
                        bytes: size,
                    }
                } else {
                    MemoryEvent::Reallocated {
                        from: pointer,
                        to: address,
                        bytes: size,
                    }
                };
                host.record_memory(handle, event);
            }
            abi::write_memory_address(bytes, service, address);
            (
                if address == 0 {
                    status::ERROR
                } else {
                    status::OK
                },
                true,
            )
        }
        Packet::OpenForWrite => unchanged(status_of(&host.request(Request::OpenForWrite))),
        Packet::Read {
            offset,
            buffer,
            bytes: size,
        } => unchanged(read_document(host, offset, buffer, size)),
        Packet::Write {
            offset,
            buffer,
            bytes: size,
        } => unchanged(write_document(host, offset, buffer, size)),
        Packet::Message { title, text } => {
            let request = shown(host, title, "title", service).and_then(|title| {
                Ok(Request::Message {
                    title,
                    text: shown(host, text, "message", service)?,
                })
            });
            unchanged(request.map_or_else(|code| code, |request| status_of(&host.request(request))))
        }
        Packet::Window {
            title,
            lines: table,
            count,
            width,
            keys: pointers,
        } => {
            let request = (|| {
                Ok(Request::Window {
                    title: shown(host, title, "title", service)?,
                    lines: lines(host, service, table, count, 0, 0)?,
                    width,
                    keys: Box::new(keys(host, service, pointers)?),
                })
            })();
            choose(host, request, bytes)
        }
        Packet::Menu {
            title,
            lines: table,
            count,
            width,
            start,
            keys: pointers,
            callback,
            data,
        } => {
            let request = (|| {
                Ok(Request::Menu {
                    title: shown(host, title, "title", service)?,
                    lines: lines(host, service, table, count, callback, data)?,
                    width,
                    start,
                    keys: Box::new(keys(host, service, pointers)?),
                })
            })();
            choose(host, request, bytes)
        }
        Packet::GetString {
            title,
            buffer,
            capacity,
        } => unchanged(input_text(
            host,
            service,
            title,
            buffer,
            capacity,
            TextEncoding::Oem,
        )),
        Packet::GetFilename { title, buffer } => unchanged(input_text(
            host,
            service,
            title,
            buffer,
            FILENAME_SIZE as i32,
            TextEncoding::Ansi,
        )),
        Packet::WaitOpen { text: 0 } => unchanged(status_of(&host.request(Request::WaitOpen {
            text: "Processing...".into(),
        }))),
        Packet::WaitOpen { text } => match shown(host, text, "message", service) {
            Ok(text) => unchanged(status_of(&host.request(Request::WaitOpen { text }))),
            Err(code) => unchanged(code),
        },
        Packet::WaitClose => unchanged(status_of(&host.request(Request::WaitClose))),
        Packet::KeyBreak => unchanged(status_of(&host.request(Request::KeyBreak))),
        Packet::SetError { text } => match shown(host, text, "message", service) {
            Ok(text) => unchanged(status_of(&host.request(Request::SetError { text }))),
            Err(code) => unchanged(code),
        },
        Packet::GetStringDual {
            title,
            buffer,
            capacity,
            length,
            hex,
        } => dual_input(host, title, buffer, capacity, length, hex, bytes),
        Packet::MarkBlock { start, end } => {
            unchanged(status_of(&host.request(Request::MarkBlock { start, end })))
        }
        Packet::Names {
            function,
            offset,
            local,
            comment,
            name,
            capacity,
        } => names_service(
            host, function, offset, local, comment, name, capacity, bytes,
        ),
        Packet::GlobalToLocal { offset } => address_service(
            host.request(Request::GlobalToLocal { offset }),
            service,
            bytes,
        ),
        Packet::LocalToGlobal { offset } => address_service(
            host.request(Request::LocalToGlobal { offset }),
            service,
            bytes,
        ),
        Packet::Find {
            flags,
            offset,
            data,
            length,
            mask,
        } => find_service(host, flags, offset, data, length, mask, bytes),
        Packet::ColorMarker {
            offset,
            length,
            color,
        } => unchanged(status_of(&host.request(Request::ColorMarker {
            offset,
            length,
            color,
        }))),
    }
}

fn choose(
    host: &mut impl GatewayHost,
    request: Result<Request, i32>,
    bytes: &mut [u8],
) -> (i32, bool) {
    let request = match request {
        Ok(request) => request,
        Err(code) => return (code, false),
    };
    match host.request(request) {
        Reply::Choice { status, key } => {
            abi::write_function_key(bytes, key);
            (status, true)
        }
        other => (status_of(&other).min(status::ERROR), false),
    }
}

fn input_text(
    host: &mut impl GatewayHost,
    service: Service,
    title: u32,
    buffer: u32,
    capacity: i32,
    encoding: TextEncoding,
) -> i32 {
    let Ok(capacity) = usize::try_from(capacity) else {
        return status::PARAMETER_INVALID;
    };
    if capacity == 0 || capacity > MAX_TEXT || !host.writable(buffer, capacity) {
        host.note(format!(
            "{}: the input buffer is not writable",
            service.name()
        ));
        return status::PARAMETER_INVALID;
    }
    let title = match shown(host, title, "title", service) {
        Ok(title) => title,
        Err(code) => return code,
    };
    let initial = preset(host, buffer, capacity, encoding);
    let request = if service == Service::GetFilename {
        Request::GetFilename { title, initial }
    } else {
        Request::GetString {
            title,
            initial,
            capacity: capacity as u32,
        }
    };
    match host.request(request) {
        Reply::Text { status, text } => {
            if status == status::INPUT_ENTER {
                let mut encoded = host.encode(&text, encoding);
                encoded.truncate(capacity - 1);
                encoded.push(0);
                if !host.write(buffer, &encoded) {
                    return status::PARAMETER_INVALID;
                }
            }
            status
        }
        other => status_of(&other).min(status::ERROR),
    }
}

fn dual_input(
    host: &mut impl GatewayHost,
    title: u32,
    buffer: u32,
    capacity: i32,
    length: i32,
    hex: bool,
    bytes: &mut [u8],
) -> (i32, bool) {
    let service = Service::GetStringDual;
    let Ok(capacity) = usize::try_from(capacity) else {
        return (status::PARAMETER_INVALID, false);
    };
    if capacity == 0 || capacity > DUAL_INPUT_MAX || !host.writable(buffer, capacity) {
        host.note("GetStringDual: the input buffer is not writable or longer than 20 bytes".into());
        return (status::PARAMETER_INVALID, false);
    }
    let title = match shown(host, title, "title", service) {
        Ok(title) => title,
        Err(code) => return (code, false),
    };
    let length = usize::try_from(length).unwrap_or(0).min(capacity);
    let initial = host.read(buffer, length).unwrap_or_default();
    match host.request(Request::GetStringDual {
        title,
        initial,
        capacity: capacity as u32,
        hex,
    }) {
        Reply::Dual {
            status,
            bytes: entered,
            hex,
        } => {
            if status > 0 {
                let entered = &entered[..entered.len().min(capacity)];
                if !host.write(buffer, entered) {
                    return (status::PARAMETER_INVALID, false);
                }
            }
            abi::write_dual_line(bytes, hex);
            (status, true)
        }
        other => (status_of(&other).min(status::ERROR), false),
    }
}

#[allow(clippy::too_many_arguments)]
fn names_service(
    host: &mut impl GatewayHost,
    function: i32,
    offset: u64,
    local: bool,
    comment: bool,
    name: u32,
    capacity: i32,
    bytes: &mut [u8],
) -> (i32, bool) {
    let service = Service::Names;
    let output = matches!(function, names::GET_LOCAL | names::GET_GLOBAL);
    let capacity = usize::try_from(capacity).unwrap_or(0);
    let input = match function {
        names::ADD_GLOBAL | names::ADD_LOCAL | names::DELETE_NAME | names::FIND_NAME => {
            match host.read_c_string(name, MAX_TEXT) {
                Some(text) => host.decode(&text, TextEncoding::Oem),
                None => {
                    host.note("Names: the name is not readable".into());
                    return (status::PARAMETER_INVALID, false);
                }
            }
        }
        _ => String::new(),
    };
    if output && (capacity == 0 || capacity > MAX_TEXT || !host.writable(name, capacity)) {
        host.note("Names: the name buffer is not writable".into());
        return (status::PARAMETER_INVALID, false);
    }
    match host.request(Request::Names {
        function,
        offset,
        local,
        comment,
        name: input,
        capacity: capacity as u32,
    }) {
        Reply::Name {
            status,
            name: found,
            offset: at,
            local,
        } => {
            if status >= 0 && output {
                let mut encoded = host.encode(&found, TextEncoding::Oem);
                encoded.truncate(capacity - 1);
                encoded.push(0);
                if !host.write(name, &encoded) {
                    return (status::PARAMETER_INVALID, false);
                }
            }
            if function == names::FIND_NAME {
                abi::write_offset(bytes, service, at);
                abi::write_name_scope(bytes, local);
                return (status, true);
            }
            (status, false)
        }
        other => (status_of(&other), false),
    }
}

fn address_service(reply: Reply, service: Service, bytes: &mut [u8]) -> (i32, bool) {
    match reply {
        Reply::Offset { status, offset } => {
            abi::write_offset(bytes, service, offset);
            (status, true)
        }
        other => {
            abi::write_offset(bytes, service, abi::OFFSET_NOT_FOUND);
            (status_of(&other).min(status::ERROR), true)
        }
    }
}

fn find_service(
    host: &mut impl GatewayHost,
    flags: i32,
    offset: u64,
    data: u32,
    length: i32,
    mask: u32,
    bytes: &mut [u8],
) -> (i32, bool) {
    let service = Service::Find;
    let Ok(length) = usize::try_from(length) else {
        return (status::PARAMETER_INVALID, false);
    };
    if length > find::MAX_PATTERN {
        host.note(format!(
            "Find: a {length}-byte pattern is longer than 512 bytes"
        ));
        return (status::PARAMETER_INVALID, false);
    }
    let next = flags & find::NEXT != 0;
    let pattern = if next && length == 0 {
        Vec::new()
    } else {
        match host.read(data, length) {
            Some(pattern) if !pattern.is_empty() => pattern,
            _ => {
                host.note("Find: the pattern is not readable".into());
                return (status::PARAMETER_INVALID, false);
            }
        }
    };
    let mask = if flags & find::USE_MASK != 0 && !pattern.is_empty() {
        match host.read(mask, length) {
            Some(mask) => Some(mask),
            None => {
                host.note("Find: the mask is not readable".into());
                return (status::PARAMETER_INVALID, false);
            }
        }
    } else {
        None
    };
    address_service(
        host.request(Request::Find {
            flags,
            offset,
            data: pattern,
            mask,
        }),
        service,
        bytes,
    )
}

const fn writes_back(service: Service) -> bool {
    matches!(
        service,
        Service::GetData
            | Service::Hem2HemGate
            | Service::GetMemory
            | Service::ReallocMemory
            | Service::Window
            | Service::Menu
            | Service::GetStringDual
            | Service::Names
            | Service::GlobalToLocal
            | Service::LocalToGlobal
            | Service::Find
    )
}

#[cfg(test)]
mod tests {
    use std::collections::VecDeque;

    use super::*;

    struct FakeHost {
        memory: Vec<u8>,
        replies: VecDeque<Reply>,
        requests: Vec<Request>,
        notes: Vec<String>,
        allow_services: bool,
        ledgers: MemoryLedgers,
        /// The address the next block gets; zero refuses it.
        next_block: u32,
    }

    impl FakeHost {
        fn new() -> Self {
            Self {
                memory: vec![0; 4096],
                replies: VecDeque::new(),
                requests: Vec::new(),
                notes: Vec::new(),
                allow_services: true,
                ledgers: MemoryLedgers::default(),
                next_block: 3000,
            }
        }

        fn range(&self, address: u32, length: usize) -> Option<std::ops::Range<usize>> {
            let start = address as usize;
            let end = start.checked_add(length)?;
            (end <= self.memory.len()).then_some(start..end)
        }

        fn packet(&mut self, address: u32, service: Service, handle: i32) -> usize {
            let size = service.sizes().1;
            let range = self.range(address, size).expect("packet range");
            self.memory[range.clone()].fill(0);
            self.memory[range.start..range.start + 4].copy_from_slice(&(size as u32).to_le_bytes());
            self.memory[range.start + 4..range.start + 8]
                .copy_from_slice(&(service as u32).to_le_bytes());
            self.memory[range.start + 8..range.start + 12].copy_from_slice(&handle.to_le_bytes());
            size
        }

        fn put_u32(&mut self, address: u32, value: u32) {
            let range = self.range(address, 4).expect("u32 range");
            self.memory[range].copy_from_slice(&value.to_le_bytes());
        }

        fn put_u64(&mut self, address: u32, value: u64) {
            let range = self.range(address, 8).expect("u64 range");
            self.memory[range].copy_from_slice(&value.to_le_bytes());
        }

        fn put_c_string(&mut self, address: u32, value: &[u8]) {
            let range = self.range(address, value.len() + 1).expect("string range");
            self.memory[range.start..range.start + value.len()].copy_from_slice(value);
            self.memory[range.start + value.len()] = 0;
        }
    }

    impl GuestMemory for FakeHost {
        fn readable(&mut self, address: u32, length: usize) -> bool {
            self.range(address, length).is_some()
        }

        fn writable(&mut self, address: u32, length: usize) -> bool {
            self.range(address, length).is_some()
        }

        fn read(&mut self, address: u32, length: usize) -> Option<Vec<u8>> {
            self.range(address, length)
                .map(|range| self.memory[range].to_vec())
        }

        fn write(&mut self, address: u32, bytes: &[u8]) -> bool {
            let Some(range) = self.range(address, bytes.len()) else {
                return false;
            };
            self.memory[range].copy_from_slice(bytes);
            true
        }

        fn read_c_string(&mut self, address: u32, maximum: usize) -> Option<Vec<u8>> {
            if address == 0 {
                return Some(Vec::new());
            }
            let start = address as usize;
            let available = self.memory.len().checked_sub(start)?;
            let range = self.range(address, maximum.min(available))?;
            let bytes = &self.memory[range];
            let end = bytes
                .iter()
                .position(|&byte| byte == 0)
                .unwrap_or(bytes.len());
            Some(bytes[..end].to_vec())
        }
    }

    impl GatewayHost for FakeHost {
        fn known_handle(&mut self, handle: i32) -> bool {
            handle == 1
        }

        fn service_allowed(&mut self, _service: Service) -> bool {
            self.allow_services
        }

        fn request(&mut self, request: Request) -> Reply {
            self.requests.push(request);
            self.replies
                .pop_front()
                .unwrap_or(Reply::Status(status::ERROR))
        }

        fn note(&mut self, text: String) {
            self.notes.push(text);
        }

        fn decode(&mut self, bytes: &[u8], _encoding: TextEncoding) -> String {
            String::from_utf8_lossy(bytes).into_owned()
        }

        fn encode(&mut self, text: &str, _encoding: TextEncoding) -> Vec<u8> {
            text.as_bytes().to_vec()
        }

        fn allocate(&mut self, _bytes: u32) -> u32 {
            let block = self.next_block;
            self.next_block = self.next_block.saturating_add(16 * u32::from(block != 0));
            block
        }

        fn release(&mut self, pointer: u32) -> i32 {
            if pointer == 0 {
                status::PARAMETER_INVALID
            } else {
                status::OK
            }
        }

        fn reallocate(&mut self, pointer: u32, bytes: u32) -> u32 {
            if pointer == 0 {
                return self.allocate(bytes);
            }
            self.allocate(bytes)
        }

        fn record_memory(&mut self, handle: i32, event: MemoryEvent) {
            self.ledgers.record(handle, event);
        }

        fn hem2hem_gate(&mut self, _short_name: &[u8]) -> (u32, i32) {
            (0, status::MODULE_NOT_FOUND)
        }

        fn call_line(&mut self, _callback: u32, index: i32, _data: u32) -> Result<u32, i32> {
            Ok(2000 + index as u32 * 16)
        }
    }

    fn u64_at(bytes: &[u8], offset: usize) -> u64 {
        u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("eight bytes"))
    }

    /// GetMemory, FreeMemory and ReallocMemory count for the module that
    /// called them, as HIEW's memory statistic does; failed calls do not.
    #[test]
    fn memory_calls_count_for_the_calling_module() {
        let mut host = FakeHost::new();
        let packet = 64;
        let call = |host: &mut FakeHost, service: Service, first: u32, second: u32| {
            host.packet(packet, service, 1);
            host.put_u32(packet + 12, first);
            host.put_u32(packet + 16, second);
            let result = serve(host, packet);
            let address = match service {
                Service::GetMemory => {
                    host.memory[packet as usize + 16..packet as usize + 20].to_vec()
                }
                Service::ReallocMemory => {
                    host.memory[packet as usize + 20..packet as usize + 24].to_vec()
                }
                _ => vec![0; 4],
            };
            (result, u32::from_le_bytes(address.try_into().unwrap()))
        };
        assert_eq!(
            call(&mut host, Service::GetMemory, 100, 0),
            (status::OK, 3000)
        );
        assert_eq!(
            call(&mut host, Service::GetMemory, 50, 0),
            (status::OK, 3016)
        );
        assert_eq!(
            call(&mut host, Service::ReallocMemory, 3000, 400),
            (status::OK, 3032)
        );
        assert_eq!(
            call(&mut host, Service::ReallocMemory, 0, 8),
            (status::OK, 3048)
        );
        assert_eq!(call(&mut host, Service::FreeMemory, 3016, 0).0, status::OK);
        assert_eq!(
            host.ledgers.stats(1),
            MemoryStats {
                allocations: 3,
                frees: 1,
                reallocations: 1,
                live_blocks: 2,
                live_bytes: 408,
                peak_bytes: 458,
            }
        );
        assert_eq!(host.ledgers.stats(1).balance(), 2);

        // A refused block, a free of nothing and an oversized request leave
        // the counters alone.
        host.next_block = 0;
        assert_eq!(
            call(&mut host, Service::GetMemory, 10, 0),
            (status::ERROR, 0)
        );
        assert_eq!(
            call(&mut host, Service::FreeMemory, 0, 0).0,
            status::PARAMETER_INVALID
        );
        assert_eq!(
            call(&mut host, Service::GetMemory, MAX_ALLOCATION + 1, 0),
            (status::ERROR, 0)
        );
        assert_eq!(host.ledgers.stats(1).allocations, 3);
        assert_eq!(host.ledgers.stats(1).frees, 1);
        assert_eq!(host.ledgers.stats(2), MemoryStats::default());
    }

    /// A free of a block the ledger does not know still counts as a free
    /// but leaves the live bytes as they are.
    #[test]
    fn a_ledger_counts_a_foreign_free_without_going_negative() {
        let mut ledgers = MemoryLedgers::default();
        ledgers.record(5, MemoryEvent::Released { address: 99 });
        ledgers.record(
            5,
            MemoryEvent::Allocated {
                address: 10,
                bytes: 7,
            },
        );
        let stats = ledgers.stats(5);
        assert_eq!((stats.allocations, stats.frees, stats.balance()), (1, 1, 0));
        assert_eq!(
            (stats.live_blocks, stats.live_bytes, stats.peak_bytes),
            (1, 7, 7)
        );
    }

    #[test]
    fn get_data_copies_one_typed_reply_into_the_guest_packet() {
        let mut host = FakeHost::new();
        let packet = 64;
        let size = host.packet(packet, Service::GetData, 1);
        host.replies.push_back(Reply::Data {
            path: "C:\\sample.bin".into(),
            length: 19,
            cursor: 7,
            block: Some((3, 5)),
        });

        assert_eq!(serve(&mut host, packet), status::OK);
        assert_eq!(host.requests, [Request::GetData]);
        let bytes = &host.memory[packet as usize..packet as usize + size];
        assert_eq!(
            abi::c_string(&bytes[12..12 + FILENAME_SIZE]),
            b"C:\\sample.bin"
        );
        let state = 12 + FILENAME_SIZE;
        assert_eq!(u64_at(bytes, state), 19);
        assert_eq!(u64_at(bytes, state + 8), 7);
        assert_eq!(u64_at(bytes, state + 16), 3);
        assert_eq!(u64_at(bytes, state + 24), 5);
        assert_eq!(u64_at(bytes, state + 32), 3);
    }

    #[test]
    fn get_data_reports_the_published_size_and_preserves_newer_packet_tail() {
        for requested in [312_usize, 832, 900] {
            let mut host = FakeHost::new();
            let packet = 64_usize;
            host.memory[packet..packet + 900].fill(0xa5);
            host.put_u32(packet as u32, requested as u32);
            host.put_u32(packet as u32 + 4, Service::GetData as u32);
            host.put_u32(packet as u32 + 8, 1);
            host.replies.push_back(Reply::Data {
                path: "C:\\é😀.bin".into(),
                length: 0x1_0000_0007,
                cursor: 9,
                block: Some((3, 5)),
            });

            assert_eq!(serve(&mut host, packet as u32), status::OK);
            assert_eq!(host.requests, [Request::GetData]);
            let bytes = &host.memory[packet..packet + 900];
            let published = requested.min(832);
            assert_eq!(
                u32::from_le_bytes(bytes[..4].try_into().unwrap()),
                published as u32
            );
            assert_eq!(abi::c_string(&bytes[12..272]), "C:\\é😀.bin".as_bytes());
            assert_eq!(u64_at(bytes, 272), 0x1_0000_0007);
            assert_eq!(u64_at(bytes, 280), 9);
            assert_eq!((u64_at(bytes, 288), u64_at(bytes, 296)), (3, 5));
            assert_eq!(u64_at(bytes, 304), 3);
            if published == 832 {
                let expected: Vec<u16> = "C:\\é😀.bin".encode_utf16().collect();
                let actual: Vec<u16> = bytes[312..312 + expected.len() * 2]
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|pair| u16::from_le_bytes(*pair))
                    .collect();
                assert_eq!(actual, expected);
                assert_eq!(
                    &bytes[312 + expected.len() * 2..314 + expected.len() * 2],
                    &[0, 0]
                );
            }
            assert!(bytes[published..].iter().all(|&byte| byte == 0xa5));
        }
    }

    #[test]
    fn message_reads_only_checked_guest_strings_and_forwards_the_status() {
        let mut host = FakeHost::new();
        let packet = 64;
        host.packet(packet, Service::Message, 1);
        host.put_u32(packet + 12, 1000);
        host.put_u32(packet + 16, 1100);
        host.put_c_string(1000, b"Title");
        host.put_c_string(1100, b"Body");
        host.replies.push_back(Reply::Status(4));

        assert_eq!(serve(&mut host, packet), 4);
        assert_eq!(
            host.requests,
            [Request::Message {
                title: "Title".into(),
                text: "Body".into(),
            }]
        );
        assert!(host.notes.is_empty());
    }

    #[test]
    fn file_read_keeps_offsets_and_writes_only_the_returned_bytes() {
        let mut host = FakeHost::new();
        let packet = 64;
        host.packet(packet, Service::Read, 1);
        host.put_u64(packet + 12, 0x1_0000_0042);
        host.put_u32(packet + 20, 1500);
        host.put_u32(packet + 24, 4);
        host.replies.push_back(Reply::Read {
            status: status::OK,
            bytes: vec![1, 2, 3],
        });

        assert_eq!(serve(&mut host, packet), 3);
        assert_eq!(
            host.requests,
            [Request::Read {
                offset: 0x1_0000_0042,
                length: 4,
            }]
        );
        assert_eq!(&host.memory[1500..1504], &[1, 2, 3, 0]);
    }

    #[test]
    fn bad_handle_and_unreadable_packets_fail_before_a_request() {
        let mut host = FakeHost::new();
        host.packet(64, Service::OpenForWrite, 9);
        assert_eq!(serve(&mut host, 64), status::HANDLE_INVALID);
        assert_eq!(serve(&mut host, 5000), status::PARAMETER_INVALID);
        assert!(host.requests.is_empty());
        assert_eq!(host.notes, ["the gateway packet is not readable"]);
    }

    #[test]
    fn a_restricted_backend_denies_a_checked_service_before_following_its_pointers() {
        let mut host = FakeHost::new();
        host.allow_services = false;
        let packet = 64;
        host.packet(packet, Service::Message, 1);
        host.put_u32(packet + 12, u32::MAX);
        host.put_u32(packet + 16, u32::MAX);

        assert_eq!(serve(&mut host, packet), status::SERVICE_INVALID);
        assert!(host.requests.is_empty());
        assert!(host.notes.is_empty());
    }
}
