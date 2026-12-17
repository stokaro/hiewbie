//! The decoder point of ADR 0015 over the plugin runtime.
//!
//! The host writes the bytes of one batch with `hiewbie_input`, calls
//! `hiewbie_decode(length, address, count, decoder, profile)` and reads the
//! reply with `hiewbie_output`. The reply has one `I` record for each
//! instruction, each followed by its `O` and `T` records:
//!
//! ```text
//! I <length> <status>[ <text>]
//! O <start> <end> <role>
//! T <kind> <address>
//! ```
//!
//! Numbers are decimal. A batch runs in a fresh instance with
//! [`MAX_DECODE_FUEL`] and [`MAX_DECODE_TIME`], and cannot call the host.

use std::sync::Arc;
use std::time::Duration;

use hiewbie_core::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedStatus, DecodeRequest, Decoders,
    MAX_BATCH_INSTRUCTIONS, MAX_INSTRUCTION_BYTES, MAX_OPERAND_SPANS, MAX_STATIC_TARGETS,
    OperandRole, OperandSpan, StaticTarget, TargetKind, check_batch,
};

use hiewbie_core::formats::VirtualAddress;

use crate::{
    Access, DecodeCall, DocumentInfo, MAX_DECODE_FUEL, MAX_DECODE_TIME, Plugin, Rejection,
    no_document,
};

/// The most bytes of one batch: the most instructions of the longest
/// length.
pub const MAX_DECODE_WINDOW: usize = MAX_BATCH_INSTRUCTIONS * MAX_INSTRUCTION_BYTES;

impl Plugin {
    /// The architectures that the `decoder=` lines of this plugin declare.
    #[must_use]
    pub fn architectures(&self) -> &[ContributedArchitecture] {
        &self.decoders
    }

    /// Decode one batch on this thread. `clock` gives a monotonic time; the
    /// batch fails when it passes [`MAX_DECODE_TIME`] between fuel slices.
    pub fn decode(
        &self,
        request: &DecodeRequest<'_>,
        clock: fn() -> Duration,
    ) -> Result<Vec<ContributedInstruction>, Rejection> {
        let declared = self
            .decoders
            .get(request.architecture.index)
            .filter(|declared| declared.name == request.architecture.name)
            .ok_or(Rejection::Manifest(
                "the plugin does not declare this decoder",
            ))?;
        if request.bytes.is_empty()
            || request.bytes.len() > MAX_DECODE_WINDOW
            || !(1..=MAX_BATCH_INSTRUCTIONS).contains(&request.count)
            || request
                .profile
                .is_some_and(|profile| profile >= declared.profiles.len())
        {
            return Err(Rejection::InputSize);
        }
        let call = DecodeCall {
            // The guest reads the address bits back as an unsigned number.
            address: request.address.get() as i64,
            // Both are bounded by small limits above.
            count: request.count as i32,
            decoder: request.architecture.index as i32,
            profile: request.profile.map_or(-1, |profile| profile as i32),
        };
        let started = clock();
        let none = DocumentInfo { len: 0, cursor: 0 };
        let mut run = self.begin(
            request.bytes.to_vec(),
            none,
            Access::Read,
            MAX_DECODE_FUEL,
            true,
        )?;
        run.run_time = MAX_DECODE_TIME;
        run.long = false;
        run.decode = Some((call, declared.clone()));
        loop {
            let elapsed = clock().saturating_sub(started);
            match run.step(elapsed, &mut no_document) {
                None => {}
                Some(Ok(_)) => return run.decoded.take().ok_or(Rejection::Trap),
                Some(Err(rejection)) => return Err(rejection),
            }
        }
    }
}

/// A decimal number without a sign or leading zeros.
fn number(text: &str) -> Option<u64> {
    let canonical = text == "0" || (!text.starts_with('0') && !text.is_empty());
    (canonical && text.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn index(text: &str) -> Result<usize, Rejection> {
    number(text)
        .and_then(|value| usize::try_from(value).ok())
        .ok_or(Rejection::Decoded("a number in a record is not decimal"))
}

/// Read and check a decoder's reply to `request`.
pub(crate) fn parse_reply(
    reply: &[u8],
    request: &DecodeRequest<'_>,
) -> Result<Vec<ContributedInstruction>, Rejection> {
    let text =
        std::str::from_utf8(reply).map_err(|_| Rejection::Decoded("the reply is not UTF-8"))?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    let limit = request.count.min(MAX_BATCH_INSTRUCTIONS);
    let mut instructions: Vec<ContributedInstruction> = Vec::new();
    for line in text.split('\n') {
        let (kind, rest) = line.split_once(' ').ok_or(Rejection::Decoded(
            "a record is not I, O or T with its fields",
        ))?;
        match kind {
            "I" => {
                if instructions.len() == limit {
                    return Err(Rejection::Decoded(
                        "the reply has more instructions than the host asked for",
                    ));
                }
                let mut fields = rest.splitn(3, ' ');
                let length = index(fields.next().unwrap_or_default())?;
                let status = fields
                    .next()
                    .and_then(|status| status.parse::<ContributedStatus>().ok())
                    .ok_or(Rejection::Decoded(
                        "an instruction status is not ok, unknown, truncated or data",
                    ))?;
                instructions.push(ContributedInstruction {
                    length,
                    status,
                    text: fields.next().unwrap_or_default().to_owned(),
                    operands: Vec::new(),
                    targets: Vec::new(),
                });
            }
            "O" => {
                let instruction = instructions
                    .last_mut()
                    .ok_or(Rejection::Decoded("an O record comes before any I record"))?;
                if instruction.operands.len() == MAX_OPERAND_SPANS {
                    return Err(Rejection::Decoded(
                        "an instruction has more than 16 operand spans",
                    ));
                }
                let fields: Vec<&str> = rest.splitn(3, ' ').collect();
                let [start, end, role] = fields[..] else {
                    return Err(Rejection::Decoded("expected O <start> <end> <role>"));
                };
                let role = role.parse::<OperandRole>().map_err(|()| {
                    Rejection::Decoded(
                        "an operand role is not mnemonic, register, immediate or address",
                    )
                })?;
                instruction.operands.push(OperandSpan {
                    start: index(start)?,
                    end: index(end)?,
                    role,
                });
            }
            "T" => {
                let instruction = instructions
                    .last_mut()
                    .ok_or(Rejection::Decoded("a T record comes before any I record"))?;
                if instruction.targets.len() == MAX_STATIC_TARGETS {
                    return Err(Rejection::Decoded("an instruction has more than 8 targets"));
                }
                let Some((kind, address)) = rest.split_once(' ') else {
                    return Err(Rejection::Decoded("expected T <kind> <address>"));
                };
                let kind = kind.parse::<TargetKind>().map_err(|()| {
                    Rejection::Decoded(
                        "a target kind is not jump, branch, call, read, write or vector",
                    )
                })?;
                let address =
                    number(address).ok_or(Rejection::Decoded("a target address is not decimal"))?;
                instruction.targets.push(StaticTarget {
                    kind,
                    address: VirtualAddress::new(address),
                });
            }
            _ => {
                return Err(Rejection::Decoded(
                    "a record is not I, O or T with its fields",
                ));
            }
        }
    }
    check_batch(request, &instructions).map_err(Rejection::Decoded)?;
    Ok(instructions)
}

/// The decoders of the loaded plugins, for [`hiewbie_core::Editor::set_decoders`].
pub struct PluginDecoders {
    plugins: Vec<Arc<Plugin>>,
    architectures: Vec<ContributedArchitecture>,
    clock: fn() -> Duration,
}

impl PluginDecoders {
    /// `None` when no plugin declares a decoder. `clock` is monotonic.
    pub fn new(
        plugins: impl IntoIterator<Item = Arc<Plugin>>,
        clock: fn() -> Duration,
    ) -> Option<Self> {
        let plugins: Vec<Arc<Plugin>> = plugins
            .into_iter()
            .filter(|plugin| !plugin.decoders.is_empty())
            .collect();
        let architectures = plugins
            .iter()
            .flat_map(|plugin| plugin.decoders.iter().cloned())
            .collect();
        (!plugins.is_empty()).then_some(Self {
            plugins,
            architectures,
            clock,
        })
    }
}

impl Decoders for PluginDecoders {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let plugin = self
            .plugins
            .iter()
            .find(|plugin| {
                plugin
                    .decoders
                    .iter()
                    .any(|declared| declared.name == request.architecture.name)
            })
            .ok_or_else(|| "the extension is not loaded".to_owned())?;
        plugin
            .decode(request, self.clock)
            .map_err(|rejection| rejection.to_string())
    }
}

/// Time since the first call, for [`PluginDecoders::new`].
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
#[must_use]
pub fn monotonic() -> Duration {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now).elapsed()
}
