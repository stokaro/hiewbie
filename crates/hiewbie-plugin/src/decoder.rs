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
//! With `decoder@2` the call has two more arguments, `before` and `order`.
//! The first `before` bytes of the window precede `address`: the guest reads
//! them to recognize a delay slot and does not decode them. `order` is 0 for
//! little-endian and 1 for big-endian data. `,slot` after the status `ok`,
//! `undefined` or `unknown` marks an instruction in the delay slot of a branch,
//! and `,conditional-slot` one that runs only when the branch is taken.
//!
//! `hiewbie_profile(decoder, format, machine, subtype, flags, layout)`, which
//! is optional, chooses the CPU profile of a file that a `machine=` line
//! claims. It returns the index of a `cpu=` line, -1 for the profile of the
//! `machine=` line, or -2 when the file has no code of the decoder.
//!
//! Numbers are decimal. A call runs in a fresh instance with
//! [`MAX_DECODE_FUEL`] and [`MAX_DECODE_TIME`], and cannot call the host.

use std::sync::Arc;
use std::time::Duration;

use hiewbie_core::instructions::{
    ContributedArchitecture, ContributedInstruction, ContributedStatus, DecodeRequest, Decoders,
    DelaySlot, MAX_BATCH_INSTRUCTIONS, MAX_CONTRIBUTED_INSTRUCTION_BYTES, MAX_OPERAND_SPANS,
    MAX_STATIC_TARGETS, MachineFacts, OperandRole, OperandSpan, ProfileChoice, StaticTarget,
    TargetKind, check_batch,
};

use hiewbie_core::formats::Endian;

use crate::{
    Access, DecodeCall, DecoderCall, DocumentInfo, MAX_DECODE_FUEL, MAX_DECODE_TIME, Plugin,
    ProfileCall, Rejection, no_document, within_deadline,
};

/// The most bytes that one batch decodes: the most instructions of the
/// longest length.
pub const MAX_DECODE_WINDOW: usize = MAX_BATCH_INSTRUCTIONS * MAX_CONTRIBUTED_INSTRUCTION_BYTES;

impl Plugin {
    /// The architectures that the `decoder=` lines of this plugin declare.
    #[must_use]
    pub fn architectures(&self) -> &[ContributedArchitecture] {
        &self.decoders
    }

    /// Decode one batch on this thread. `clock` gives a monotonic time; the
    /// batch fails when each of [`DEADLINE_ATTEMPTS`](crate::DEADLINE_ATTEMPTS)
    /// runs passes [`MAX_DECODE_TIME`] between fuel slices.
    pub fn decode(
        &self,
        request: &DecodeRequest<'_>,
        clock: fn() -> Duration,
    ) -> Result<Vec<ContributedInstruction>, Rejection> {
        within_deadline(|| self.decode_once(request, clock))
    }

    fn decode_once(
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
            || request.before.len() > declared.context_bytes()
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
            before: request.before.len(),
            endian: request.endian,
        };
        self.run_decoder(
            [request.before, request.bytes].concat(),
            DecoderCall::Decode(call, Box::new(declared.clone())),
            clock,
        )?
        .decoded
        .take()
        .ok_or(Rejection::Trap)
    }

    /// Ask the plugin for the CPU profile of a file that a `machine=` line
    /// claims, for its decoder or for one that an `odd=` line names.
    pub fn choose_profile(
        &self,
        architecture: &ContributedArchitecture,
        facts: &MachineFacts,
        clock: fn() -> Duration,
    ) -> Result<ProfileChoice, Rejection> {
        within_deadline(|| self.choose_profile_once(architecture, facts, clock))
    }

    fn choose_profile_once(
        &self,
        architecture: &ContributedArchitecture,
        facts: &MachineFacts,
        clock: fn() -> Duration,
    ) -> Result<ProfileChoice, Rejection> {
        let declared = self
            .decoders
            .get(architecture.index)
            .filter(|declared| declared.name == architecture.name)
            .ok_or(Rejection::Manifest(
                "the plugin does not declare this decoder",
            ))?;
        if !self.chooses_profile {
            return Ok(ProfileChoice::Declared);
        }
        let call = ProfileCall {
            decoder: architecture.index as i32,
            facts: *facts,
        };
        let answer = self
            .run_decoder(Vec::new(), DecoderCall::Profile(call), clock)?
            .chosen
            .ok_or(Rejection::Trap)?;
        match usize::try_from(answer) {
            Ok(index) if index < declared.profiles.len() => Ok(ProfileChoice::Profile(index)),
            Err(_) if answer == -1 => Ok(ProfileChoice::Declared),
            Err(_) if answer == -2 => Ok(ProfileChoice::Absent),
            _ => Err(Rejection::Decoded(
                "hiewbie_profile returned neither -2, -1 nor the index of a cpu= line",
            )),
        }
    }

    /// Run one call of the decoder point in a fresh instance.
    fn run_decoder(
        &self,
        input: Vec<u8>,
        call: DecoderCall,
        clock: fn() -> Duration,
    ) -> Result<crate::Analysis, Rejection> {
        let started = clock();
        let none = DocumentInfo { len: 0, cursor: 0 };
        let mut run = self.begin(input, none, Access::Read, MAX_DECODE_FUEL, true)?;
        run.run_time = MAX_DECODE_TIME;
        run.long = false;
        run.decode = Some(call);
        loop {
            let elapsed = clock().saturating_sub(started);
            match run.step(elapsed, &mut no_document) {
                None => {}
                Some(Ok(_)) => return Ok(run),
                Some(Err(rejection)) => return Err(rejection),
            }
        }
    }
}

/// Check the exports of the decoder point against its declaration.
pub(crate) fn check_exports(
    module: &wasmi::Module,
    decoders: &[ContributedArchitecture],
) -> Result<(), Rejection> {
    use wasmi::ValType::{I32, I64};

    let function = |name: &str| {
        module
            .exports()
            .find(|export| export.name() == name)
            .map(|export| match export.ty() {
                wasmi::ExternType::Func(ty) => Some(ty.clone()),
                _ => None,
            })
    };
    let matches = |ty: Option<&wasmi::FuncType>, params: &[wasmi::ValType]| {
        ty.is_some_and(|ty| ty.params() == params && ty.results() == [I32])
    };
    let two = decoders.iter().any(|decoder| decoder.version >= 2);
    match function("hiewbie_decode") {
        Some(_) if decoders.is_empty() => {
            return Err(Rejection::Manifest(
                "hiewbie_decode needs contributes=decoder@1 or decoder@2 and a decoder= line",
            ));
        }
        Some(ty) => {
            let (params, problem): (&[wasmi::ValType], _) = if two {
                (
                    &[I32, I64, I32, I32, I32, I32, I32],
                    "hiewbie_decode of decoder@2 takes (i32, i64, i32, i32, i32, i32, i32) and returns i32",
                )
            } else {
                (
                    &[I32, I64, I32, I32, I32],
                    "hiewbie_decode takes (i32, i64, i32, i32, i32) and returns i32",
                )
            };
            if !matches(ty.as_ref(), params) {
                return Err(Rejection::Manifest(problem));
            }
        }
        None if !decoders.is_empty() => {
            return Err(Rejection::Manifest(
                "a decoder= line needs a module that exports hiewbie_decode",
            ));
        }
        None => {}
    }
    match function("hiewbie_profile") {
        Some(_)
            if decoders
                .iter()
                .all(|decoder| decoder.machines.is_empty() || decoder.profiles.is_empty()) =>
        {
            Err(Rejection::Manifest(
                "hiewbie_profile needs a decoder with a cpu= line and a machine= line",
            ))
        }
        Some(ty) if !matches(ty.as_ref(), &[I32; 6]) => Err(Rejection::Manifest(
            "hiewbie_profile takes (i32, i32, i32, i32, i32, i32) and returns i32",
        )),
        _ => Ok(()),
    }
}

impl DecodeCall {
    /// The last argument of `hiewbie_decode` in version 2.
    pub(crate) fn order(self) -> i32 {
        i32::from(self.endian == Endian::Big)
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
                let status = fields.next().unwrap_or_default();
                let (status, delay_slot) = match status.split_once(',') {
                    Some((status, "slot")) if request.architecture.version >= 2 => {
                        (status, Some(DelaySlot::Always))
                    }
                    Some((status, "conditional-slot")) if request.architecture.version >= 2 => {
                        (status, Some(DelaySlot::Conditional))
                    }
                    _ => (status, None),
                };
                let status = status.parse::<ContributedStatus>().map_err(|()| {
                    Rejection::Decoded(
                        "an instruction status is not ok, undefined, unknown, truncated or data",
                    )
                })?;
                instructions.push(ContributedInstruction {
                    length,
                    status,
                    text: fields.next().unwrap_or_default().to_owned(),
                    delay_slot,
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
                instruction
                    .targets
                    .push(StaticTarget::new(request.architecture, kind, address));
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

    /// The plugin that declares `architecture`.
    fn plugin(&self, architecture: &ContributedArchitecture) -> Result<&Plugin, String> {
        self.plugins
            .iter()
            .find(|plugin| {
                plugin
                    .decoders
                    .iter()
                    .any(|declared| declared.name == architecture.name)
            })
            .map(Arc::as_ref)
            .ok_or_else(|| "the extension is not loaded".to_owned())
    }
}

impl Decoders for PluginDecoders {
    fn architectures(&self) -> &[ContributedArchitecture] {
        &self.architectures
    }

    fn decode(&self, request: &DecodeRequest<'_>) -> Result<Vec<ContributedInstruction>, String> {
        let plugin = self.plugin(request.architecture)?;
        plugin
            .decode(request, self.clock)
            .map_err(|rejection| rejection.to_string())
    }

    fn profile(
        &self,
        architecture: &ContributedArchitecture,
        facts: &MachineFacts,
    ) -> Result<ProfileChoice, String> {
        let plugin = self.plugin(architecture)?;
        plugin
            .choose_profile(architecture, facts, self.clock)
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
