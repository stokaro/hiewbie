//! A32 memory hints, with checked operands and explicit revision boundaries.

use std::fmt::Write;

use super::{AddressOperand, ArmRevision, DecodeStatus, VirtualAddress, armv6_media::REGISTERS};

#[derive(Clone, Copy, Eq, PartialEq)]
enum Kind {
    Data,
    Write,
    Instruction,
    Reserved,
}

pub(super) struct Preload {
    word: u32,
    kind: Kind,
    register: bool,
}

impl Preload {
    pub(super) fn decode(
        word: u32,
        revision: Option<ArmRevision>,
    ) -> Option<Result<Self, (DecodeStatus, &'static str)>> {
        // DDI 0406C.d, table A5-24. Bit 25 selects the offset form.
        // Bit 4 distinguishes the register forms from their neighbors.
        let register = word & 0x0200_0000 != 0;
        if word & 0xfc30_0000 != 0xf410_0000 || register && word & 16 != 0 {
            return None;
        }
        let kind = match (word & 0x0100_0000 != 0, word & 0x0040_0000 != 0) {
            (true, true) => Kind::Data,
            (true, false) => Kind::Write,
            (false, true) => Kind::Instruction,
            (false, false) => Kind::Reserved,
        };
        let preload = Self {
            word,
            kind,
            register,
        };
        Some(preload.validate(revision).map(|()| preload))
    }

    fn validate(&self, revision: Option<ArmRevision>) -> Result<(), (DecodeStatus, &'static str)> {
        let invalid = DecodeStatus::InvalidEncoding;
        if self.word & 0xf000 != 0xf000 {
            return Err((invalid, "invalid A32 preload fixed bits"));
        }
        if self.kind == Kind::Write && self.base() == 15 {
            return Err((invalid, "PC is not an A32 PLDW base register"));
        }
        if self.kind != Kind::Reserved && self.register && self.word & 15 == 15 {
            return Err((invalid, "PC is not an A32 preload index register"));
        }
        let (since, reason) = match self.kind {
            Kind::Data => (ArmRevision::V5TE, "requires ARMv5TE"),
            Kind::Instruction => (ArmRevision::V7, "requires ARMv7"),
            Kind::Write | Kind::Reserved => (ArmRevision::V7, "requires ARMv7"),
        };
        if ArmRevision::lacks(revision, since) {
            return Err((DecodeStatus::Unsupported, reason));
        }
        Ok(())
    }

    fn base(&self) -> usize {
        ((self.word >> 16) & 15) as usize
    }

    fn subtracts(&self) -> bool {
        self.word & 0x0080_0000 == 0
    }

    pub(super) fn text(&self) -> String {
        let mnemonic = match self.kind {
            Kind::Data => "pld",
            Kind::Write => "pldw",
            Kind::Instruction => "pli",
            Kind::Reserved => return "nop".to_owned(),
        };
        let sign = if self.subtracts() { "-" } else { "" };
        let base = REGISTERS.get(self.base()).copied().unwrap_or("pc");
        if !self.register {
            let displacement = self.word & 0xfff;
            return if displacement != 0 || self.subtracts() {
                format!("{mnemonic} [{base}, {sign}0x{displacement:x}]")
            } else {
                format!("{mnemonic} [{base}]")
            };
        }

        // Validation excludes PC as an index in every named register form.
        let index = REGISTERS[(self.word & 15) as usize];
        let amount = (self.word >> 7) & 31;
        let mut text = format!("{mnemonic} [{base}, {sign}{index}");
        let _ = match ((self.word >> 5) & 3, amount) {
            (0, 0) => Ok(()),
            (0, amount) => write!(text, ", lsl 0x{amount:x}"),
            (1, 0) => write!(text, ", lsr 0x20"),
            (1, amount) => write!(text, ", lsr 0x{amount:x}"),
            (2, 0) => write!(text, ", asr 0x20"),
            (2, amount) => write!(text, ", asr 0x{amount:x}"),
            (_, 0) => write!(text, ", rrx"),
            (_, amount) => write!(text, ", ror 0x{amount:x}"),
        };
        text.push(']');
        text
    }

    pub(super) fn operand(&self, address: VirtualAddress) -> Option<AddressOperand> {
        let ip = u32::try_from(address.get()).ok()?;
        if !ip.is_multiple_of(4)
            || self.register
            || self.base() != 15
            || !matches!(self.kind, Kind::Data | Kind::Instruction)
        {
            return None;
        }
        // For an aligned A32 instruction, Align(PC, 4) is the wrapped IP plus 8.
        let pc = ip.wrapping_add(8);
        let offset = self.word & 0xfff;
        let target = if self.subtracts() {
            pc.wrapping_sub(offset)
        } else {
            pc.wrapping_add(offset)
        };
        Some(AddressOperand::Memory(VirtualAddress::new(u64::from(
            target,
        ))))
    }
}
