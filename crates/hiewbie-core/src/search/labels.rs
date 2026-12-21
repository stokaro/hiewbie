//! Stable Decode target numbers during an instruction mask scan.

use std::fmt::Write;

use crate::analysis::{LabelKey, label_number};
use crate::formats::VirtualAddress;
use crate::instructions::DecodedInstruction;
use crate::{CodeRow, JumpTable};

/// Start with the visible keys, then allocate keys for new destinations in
/// scan order. The table has at most 35 targets, including in a long scan.
#[derive(Clone, Debug, Default)]
pub(crate) struct MaskLabels {
    table: JumpTable,
    keys: Vec<LabelKey>,
}

impl MaskLabels {
    pub fn new(table: JumpTable) -> Self {
        Self {
            table,
            keys: Vec::new(),
        }
    }

    pub fn capture(&mut self, table: JumpTable, rows: &[CodeRow]) {
        self.table = table;
        self.keys.clear();
        for row in rows {
            let Some(number) = row.branch_number else {
                continue;
            };
            if number == self.keys.len() + 1 && number <= table.target_keys().len() {
                let key = row
                    .instruction
                    .direct_branch
                    .map(|branch| LabelKey::Branch(branch, None))
                    .or_else(|| row.operand.map(|operand| LabelKey::Data(operand.address())))
                    .unwrap_or(LabelKey::Own);
                self.keys.push(key);
            }
        }
    }

    pub fn append(
        &mut self,
        text: &mut String,
        instruction: &DecodedInstruction,
        raw_base: Option<VirtualAddress>,
        document_len: u64,
    ) {
        let Some(target) = instruction.direct_branch else {
            return;
        };
        if let Some(base) = raw_base
            && target
                .address
                .get()
                .checked_sub(base.get())
                .is_none_or(|offset| offset >= document_len)
        {
            text.push_str(" --X");
            return;
        }
        let number = label_number(
            &mut self.keys,
            LabelKey::Branch(target, None),
            self.table.target_keys().len(),
        );
        if let Some(label) = number.and_then(|number| self.table.label(number)) {
            let arrow = if target.address <= instruction.address {
                '↑'
            } else {
                '↓'
            };
            let _ = write!(text, " --{arrow}{label}");
        }
    }
}
