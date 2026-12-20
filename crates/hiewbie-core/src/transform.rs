use std::fmt;

use crate::document::MAX_EDIT_BYTES;

pub const MAX_TRANSFORM_BYTES: usize = MAX_EDIT_BYTES;
pub const MAX_TRANSFORM_SOURCE: usize = 16 * 1024;
pub const MAX_TRANSFORM_LINES: usize = 256;

/// Register order in the Crypt window, paired with the interpreter's x86 indices.
pub const TRANSFORM_REGISTERS: [(&str, usize); 16] = [
    ("rax", 0),
    ("rbx", 3),
    ("rcx", 1),
    ("rdx", 2),
    ("rsi", 6),
    ("rdi", 7),
    ("rbp", 5),
    ("rsp", 4),
    ("r8", 8),
    ("r9", 9),
    ("r10", 10),
    ("r11", 11),
    ("r12", 12),
    ("r13", 13),
    ("r14", 14),
    ("r15", 15),
];
pub const MAX_TRANSFORM_STEPS: usize = 1_048_576;
const STEPS_PER_SLICE: usize = 1024;
pub const TRANSFORM_FILE_HEADER: &str = "[HiewCrypt 7.40]";
const LEGACY_FILE_HEADER: &str = "[HiewCrypt 6.70]";

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransformWidth {
    #[default]
    Byte,
    Word,
    Dword,
    Qword,
}

impl TransformWidth {
    fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|width| width.label().eq_ignore_ascii_case(name))
    }

    pub const ALL: [Self; 4] = [Self::Byte, Self::Word, Self::Dword, Self::Qword];

    #[must_use]
    pub const fn bytes(self) -> usize {
        match self {
            Self::Byte => 1,
            Self::Word => 2,
            Self::Dword => 4,
            Self::Qword => 8,
        }
    }

    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Byte => "Byte",
            Self::Word => "Word",
            Self::Dword => "Dword",
            Self::Qword => "Qword",
        }
    }

    const fn mask(self) -> u64 {
        u64::MAX >> (64 - self.bytes() * 8)
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TransformDirection {
    #[default]
    Forward,
    Backward,
}

impl TransformDirection {
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Forward => "Forward",
            Self::Backward => "Backward",
        }
    }

    #[must_use]
    pub const fn reversed(self) -> Self {
        match self {
            Self::Forward => Self::Backward,
            Self::Backward => Self::Forward,
        }
    }
}

/// The HIEW 8.63 program file stores width and direction before the source.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TransformSource {
    pub source: String,
    pub width: TransformWidth,
    pub direction: TransformDirection,
}

impl TransformSource {
    pub fn load(text: &str) -> Result<Self, TransformError> {
        if text.len() > MAX_TRANSFORM_SOURCE {
            return Err(TransformError::new("Crypt file exceeds 16 KiB"));
        }
        let mut lines = text.lines();
        let Some(header) = lines.next() else {
            return Err(TransformError::new("The Crypt file is empty"));
        };
        let mut settings = Self::default();
        if matches!(header.trim(), TRANSFORM_FILE_HEADER | LEGACY_FILE_HEADER) {
            let mut width = false;
            let mut direction = false;
            for line in lines.by_ref() {
                let Some(directive) = line.trim().strip_prefix('.') else {
                    settings.source.push_str(line);
                    settings.source.push('\n');
                    break;
                };
                if !width && let Some(size) = TransformWidth::parse(directive) {
                    settings.width = size;
                    width = true;
                } else if !direction && directive.eq_ignore_ascii_case("Forward") {
                    direction = true;
                } else if !direction && directive.eq_ignore_ascii_case("Backward") {
                    settings.direction = TransformDirection::Backward;
                    direction = true;
                } else {
                    return Err(TransformError::new(
                        "Unsupported or duplicate Crypt directive",
                    ));
                }
            }
            for line in lines {
                settings.source.push_str(line);
                settings.source.push('\n');
            }
            settings
                .source
                .truncate(settings.source.trim_end_matches('\n').len());
        } else {
            settings.source = text.trim_end_matches(['\r', '\n']).replace("\r\n", "\n");
        }
        if settings
            .source
            .chars()
            .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\t'))
        {
            return Err(TransformError::new(
                "Crypt source contains a control character",
            ));
        }
        TransformProgram::parse(&settings.source)?;
        Ok(settings)
    }

    pub fn store(&self) -> Result<String, TransformError> {
        TransformProgram::parse(&self.source)?;
        let mut text = format!(
            "{TRANSFORM_FILE_HEADER}\r\n.{}\r\n.{}\r\n",
            self.width.label(),
            self.direction.label()
        );
        for line in self.source.lines() {
            if line.len() + 2 > MAX_TRANSFORM_SOURCE.saturating_sub(text.len()) {
                return Err(TransformError::new("Crypt file exceeds 16 KiB"));
            }
            text.push_str(line);
            text.push_str("\r\n");
        }
        Ok(text)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransformError {
    line: Option<usize>,
    byte: Option<usize>,
    reason: &'static str,
}

impl TransformError {
    pub(crate) const fn new(reason: &'static str) -> Self {
        Self {
            line: None,
            byte: None,
            reason,
        }
    }

    /// Return the zero-based source line for this diagnostic in the original program.
    #[must_use]
    pub fn source_line(&self, source: &str) -> Option<usize> {
        instruction_line(source, self.line?.checked_sub(1)?)
    }

    /// The message without the line and input position, as HIEW 8.63 shows
    /// it in its alert.
    #[must_use]
    pub const fn reason(&self) -> &'static str {
        self.reason
    }

    fn at_line(mut self, line: usize) -> Self {
        self.line = Some(line);
        self
    }

    fn in_unit(mut self, byte: usize) -> Self {
        self.byte = Some(byte);
        self
    }
}

impl fmt::Display for TransformError {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        if let Some(line) = self.line {
            write!(out, "Line {line}: ")?;
        }
        if let Some(byte) = self.byte {
            write!(out, "Input +0x{byte:X}: ")?;
        }
        out.write_str(self.reason)
    }
}

impl std::error::Error for TransformError {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct Register {
    index: usize,
    shift: usize,
    width: TransformWidth,
}

impl Register {
    const fn low(index: usize, width: TransformWidth) -> Self {
        Self {
            index,
            shift: 0,
            width,
        }
    }

    fn parse(name: &str) -> Option<Self> {
        use TransformWidth::{Byte, Dword, Qword, Word};
        for (aliases, width, shift) in [
            (
                &["AL", "CL", "DL", "BL", "SPL", "BPL", "SIL", "DIL"][..],
                Byte,
                0,
            ),
            (&["AH", "CH", "DH", "BH"][..], Byte, 8),
            (
                &["AX", "CX", "DX", "BX", "SP", "BP", "SI", "DI"][..],
                Word,
                0,
            ),
            (
                &["EAX", "ECX", "EDX", "EBX", "ESP", "EBP", "ESI", "EDI"][..],
                Dword,
                0,
            ),
            (
                &["RAX", "RCX", "RDX", "RBX", "RSP", "RBP", "RSI", "RDI"][..],
                Qword,
                0,
            ),
        ] {
            if let Some(index) = aliases.iter().position(|alias| *alias == name) {
                return Some(Self {
                    index,
                    width,
                    shift,
                });
            }
        }
        let name = name.strip_prefix('R')?;
        let (digits, width) = if let Some(digits) = name.strip_suffix('B') {
            (digits, Byte)
        } else if let Some(digits) = name.strip_suffix('W') {
            (digits, Word)
        } else if let Some(digits) = name.strip_suffix('D') {
            (digits, Dword)
        } else {
            (name, Qword)
        };
        let index = digits.parse().ok()?;
        (8..16).contains(&index).then(|| Self::low(index, width))
    }

    const fn read(self, registers: &[u64; 16]) -> u64 {
        (registers[self.index] >> self.shift) & self.width.mask()
    }

    fn write(self, registers: &mut [u64; 16], value: u64) {
        let mask = self.width.mask();
        let value = value & mask;
        registers[self.index] =
            (registers[self.index] & !(mask << self.shift)) | (value << self.shift);
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Operand {
    Register(Register),
    Immediate(u64),
}

impl Operand {
    fn parse(text: &str) -> Option<Self> {
        Register::parse(text)
            .map(Self::Register)
            .or_else(|| number(text).map(Self::Immediate))
    }

    const fn read(self, registers: &[u64; 16]) -> u64 {
        match self {
            Self::Register(register) => register.read(registers),
            Self::Immediate(value) => value,
        }
    }
}

fn number(text: &str) -> Option<u64> {
    let (text, negative) = text
        .strip_prefix('-')
        .map_or((text, false), |text| (text, true));
    let value = crate::offset::parse_number(text.strip_suffix('H').unwrap_or(text)).ok()?;
    Some(if negative {
        value.wrapping_neg()
    } else {
        value
    })
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Binary {
    Mov,
    Xor,
    Add,
    Sub,
    Rol,
    Ror,
    And,
    Or,
}

impl Binary {
    fn execute(self, width: TransformWidth, value: u64, operand: u64) -> u64 {
        match self {
            Self::Mov => operand,
            Self::Xor => value ^ operand,
            Self::Add => value.wrapping_add(operand),
            Self::Sub => value.wrapping_sub(operand),
            Self::Rol | Self::Ror => {
                let bits = width.bytes() * 8;
                let count = (operand % bits as u64) as u32;
                if count == 0 {
                    return value;
                }
                let reverse = bits as u32 - count;
                if matches!(self, Self::Rol) {
                    (value << count) | (value >> reverse)
                } else {
                    (value >> count) | (value << reverse)
                }
            }
            Self::And => value & operand,
            Self::Or => value | operand,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Instruction {
    Binary(Binary, Register, Operand),
    Xchg(Register, Register),
    Neg(Register),
    Mul(Operand),
    Div(Operand),
    Loop(usize),
}

impl Instruction {
    fn parse(source: &str) -> Result<Self, TransformError> {
        let source = source.to_ascii_uppercase();
        let end = source.find(char::is_whitespace).unwrap_or(source.len());
        let (opcode, operands) = source.split_at(end);
        let operands = operands.trim();
        let register =
            |text| Register::parse(text).ok_or(TransformError::new("Expected a Crypt register"));
        let operand = |text| {
            Operand::parse(text).ok_or(TransformError::new(
                "Expected a register or integer. Memory operands are unavailable",
            ))
        };
        let binary = match opcode {
            "NEG" => return register(operands).map(Self::Neg),
            "MUL" => return operand(operands).map(Self::Mul),
            "DIV" => return operand(operands).map(Self::Div),
            "LOOP" => {
                let target = operands
                    .parse::<usize>()
                    .ok()
                    .and_then(|line| line.checked_sub(1))
                    .ok_or(TransformError::new(
                        "LOOP needs a positive decimal line number",
                    ))?;
                return Ok(Self::Loop(target));
            }
            "MOV" => Binary::Mov,
            "XOR" => Binary::Xor,
            "ADD" => Binary::Add,
            "SUB" => Binary::Sub,
            "ROL" => Binary::Rol,
            "ROR" => Binary::Ror,
            "AND" => Binary::And,
            "OR" => Binary::Or,
            "XCHG" => Binary::Mov,
            _ => return Err(TransformError::new("Unsupported Crypt opcode")),
        };
        let (left, right) = operands
            .split_once(',')
            .ok_or(TransformError::new("Expected two comma-separated operands"))?;
        let left = register(left.trim())?;
        let right = operand(right.trim())?;
        if let Operand::Register(right) = right {
            if left.width != right.width {
                return Err(TransformError::new("Register widths must match"));
            }
            if opcode == "XCHG" {
                return Ok(Self::Xchg(left, right));
            }
        } else if opcode == "XCHG" {
            return Err(TransformError::new("XCHG requires two registers"));
        }
        Ok(Self::Binary(binary, left, right))
    }

    /// Run the instruction on the registers. Return the target of a LOOP.
    fn execute(self, registers: &mut [u64; 16]) -> Result<Option<usize>, TransformError> {
        match self {
            Self::Binary(op, left, right) => {
                let value = op.execute(left.width, left.read(registers), right.read(registers));
                left.write(registers, value);
            }
            Self::Xchg(left, right) => {
                let (old_left, old_right) = (left.read(registers), right.read(registers));
                left.write(registers, old_right);
                right.write(registers, old_left);
            }
            Self::Neg(register) => {
                register.write(registers, register.read(registers).wrapping_neg());
            }
            Self::Mul(operand) => registers[0] = registers[0].wrapping_mul(operand.read(registers)),
            Self::Div(operand) => {
                let divisor = operand.read(registers);
                let quotient = registers[0]
                    .checked_div(divisor)
                    .ok_or(TransformError::new("Division by 0"))?;
                registers[2] = registers[0] % divisor;
                registers[0] = quotient;
            }
            Self::Loop(target) => return Ok(Some(target)),
        }
        Ok(None)
    }
}

/// Return the zero-based source line of the zero-based instruction `index`.
/// Blank lines and comments hold no instruction.
#[must_use]
pub fn instruction_line(source: &str, index: usize) -> Option<usize> {
    instruction_lines(source).nth(index)
}

/// Source lines in the order used by LOOP and the instruction gutter.
/// An unfinished instruction keeps its number while the user types.
pub fn instruction_lines(source: &str) -> impl Iterator<Item = usize> + '_ {
    source
        .lines()
        .enumerate()
        .filter(|(_, line)| !instruction_text(line).is_empty())
        .map(|(line, _)| line)
}

/// The number of instruction lines in `source`, without checking them.
#[must_use]
pub fn instruction_count(source: &str) -> usize {
    instruction_lines(source).count()
}

/// Check one program line as HIEW 8.63 does when Enter stores it. Blank and
/// comment lines hold no instruction and are valid. A LOOP target is checked
/// against the whole program only when it runs.
pub fn check_line(line: &str) -> Result<(), TransformError> {
    if line.len() > MAX_TRANSFORM_SOURCE {
        return Err(TransformError::new("Crypt source exceeds 16 KiB"));
    }
    match instruction_text(line) {
        "" => Ok(()),
        text => Instruction::parse(text).map(|_| ()),
    }
}

/// The zero-based source line that shows the zero-based instruction `index`
/// where the next run starts. Past the last instruction it is the line after
/// the source, where HIEW 8.63 draws the start arrow after a deletion.
#[must_use]
pub fn start_line(source: &str, index: usize) -> usize {
    instruction_line(source, index).unwrap_or_else(|| {
        let lines = if source.is_empty() {
            0
        } else {
            source.split('\n').count()
        };
        lines.saturating_add(index.saturating_sub(instruction_count(source)))
    })
}

/// Parsed Crypt code. Instruction operands can only access the virtual register file.
fn instruction_text(line: &str) -> &str {
    line.split_once(';').map_or(line, |(code, _)| code).trim()
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct TransformProgram {
    code: Vec<Instruction>,
}

impl TransformProgram {
    pub fn parse(source: &str) -> Result<Self, TransformError> {
        if source.len() > MAX_TRANSFORM_SOURCE {
            return Err(TransformError::new("Crypt source exceeds 16 KiB"));
        }
        let mut code = Vec::new();
        for line in source.lines() {
            let line = instruction_text(line);
            if line.is_empty() {
                continue;
            }
            let number = code.len() + 1;
            if number > MAX_TRANSFORM_LINES {
                return Err(TransformError::new(
                    "Crypt program exceeds 256 instructions",
                ));
            }
            code.push(Instruction::parse(line).map_err(|error| error.at_line(number))?);
        }
        if code.is_empty() {
            return Err(TransformError::new("Enter at least one Crypt instruction"));
        }
        for (index, instruction) in code.iter().enumerate() {
            if let Instruction::Loop(target) = instruction
                && *target >= code.len()
            {
                return Err(
                    TransformError::new("LOOP target is outside the program").at_line(index + 1)
                );
            }
        }
        Ok(Self { code })
    }

    /// Run instruction `index` on `registers`, as HIEW's F11 Trace does: no
    /// unit is loaded or stored. Return the instruction that runs next: the
    /// LOOP target, the following instruction, or `index` itself after the
    /// last one. `None` when `index` is past the program. On an error the
    /// registers are unchanged.
    pub fn trace(
        &self,
        index: usize,
        registers: &mut [u64; 16],
    ) -> Result<Option<usize>, TransformError> {
        let Some(instruction) = self.code.get(index) else {
            return Ok(None);
        };
        let mut traced = *registers;
        let target = instruction
            .execute(&mut traced)
            .map_err(|error| error.at_line(index + 1))?;
        *registers = traced;
        Ok(Some(target.unwrap_or(if index + 1 < self.code.len() {
            index + 1
        } else {
            index
        })))
    }
}

/// An owned, bounded preview job over a captured byte range. Dropping it cancels
/// the job. The output is inaccessible until every unit has completed.
#[derive(Debug)]
pub struct TransformExecution {
    program: TransformProgram,
    width: TransformWidth,
    direction: TransformDirection,
    buffer: Vec<u8>,
    registers: [u64; 16],
    start: usize,
    line: usize,
    done: usize,
    steps: usize,
    failure: Option<TransformError>,
}

impl TransformExecution {
    pub fn new(
        program: TransformProgram,
        width: TransformWidth,
        direction: TransformDirection,
        buffer: Vec<u8>,
    ) -> Result<Self, TransformError> {
        if buffer.is_empty() || buffer.len() > MAX_TRANSFORM_BYTES {
            return Err(TransformError::new(
                "Crypt requires an input range from 1 byte to 64 KiB",
            ));
        }
        if !buffer.len().is_multiple_of(width.bytes()) {
            return Err(TransformError::new(
                "Input range ends with an incomplete value for the selected width",
            ));
        }
        Ok(Self {
            program,
            width,
            direction,
            buffer,
            registers: [0; 16],
            start: 0,
            line: 0,
            done: 0,
            steps: 0,
            failure: None,
        })
    }

    /// Continue from `registers` at the zero-based instruction `start`. A
    /// start past the last instruction runs the first unit as at the end.
    pub(crate) const fn resume(&mut self, registers: [u64; 16], start: usize) {
        self.registers = registers;
        self.start = start;
        self.line = start;
    }

    /// The registers and the instruction where the next run starts.
    pub(crate) const fn completed_state(&self) -> ([u64; 16], usize) {
        (self.registers, self.line)
    }

    #[must_use]
    pub const fn progress(&self) -> (usize, usize) {
        (self.done, self.buffer.len())
    }

    #[must_use]
    pub fn output(&self) -> Option<&[u8]> {
        (self.done == self.buffer.len()).then_some(self.buffer.as_slice())
    }

    pub fn advance(&mut self) -> Result<bool, TransformError> {
        if let Some(error) = &self.failure {
            return Err(error.clone());
        }
        for _ in 0..STEPS_PER_SLICE {
            if self.done == self.buffer.len() {
                return Ok(true);
            }
            if let Err(error) = self.step() {
                let error = error.at_line(self.line + 1).in_unit(self.unit_offset());
                self.failure = Some(error.clone());
                return Err(error);
            }
        }
        Ok(self.done == self.buffer.len())
    }

    fn unit_offset(&self) -> usize {
        match self.direction {
            TransformDirection::Forward => self.done,
            TransformDirection::Backward => self.buffer.len() - self.done - self.width.bytes(),
        }
    }

    fn step(&mut self) -> Result<(), TransformError> {
        if self.steps == MAX_TRANSFORM_STEPS {
            return Err(TransformError::new("Crypt exceeded the instruction budget"));
        }
        self.steps += 1;
        let size = self.width.bytes();
        let offset = self.unit_offset();
        let accumulator = Register::low(0, self.width);
        if self.line == self.start {
            let mut value = [0; 8];
            value[..size].copy_from_slice(&self.buffer[offset..offset + size]);
            accumulator.write(&mut self.registers, u64::from_le_bytes(value));
        }
        let count = self.program.code.len();
        let next = match self.program.code.get(self.line) {
            Some(instruction) => {
                let target = instruction.execute(&mut self.registers)?;
                self.line += 1;
                target
            }
            // HIEW 8.63 starts a run past the last instruction as if the run
            // had reached the end: the unit goes back unchanged.
            None => {
                self.line = count;
                None
            }
        };
        if let Some(target) = next.or_else(|| (self.line == count).then_some(0)) {
            let value = accumulator.read(&self.registers).to_le_bytes();
            self.buffer[offset..offset + size].copy_from_slice(&value[..size]);
            self.done += size;
            self.line = target;
            self.start = target;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
