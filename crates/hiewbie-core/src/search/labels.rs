//! Stable Decode target numbers during an instruction mask scan.

use std::fmt::Write;

use crate::analysis::{LabelKey, ObjectLink, label_number};
use crate::formats::VirtualAddress;
use crate::instructions::{BranchTarget, DecodeMode, DecodedInstruction};
use crate::{CodeRow, JumpTable};

/// Start with the visible keys, then allocate keys for new destinations in
/// scan order. The table has at most 35 targets, including in a long scan.
#[derive(Clone, Debug, Default)]
pub(crate) struct MaskLabels {
    table: JumpTable,
    keys: Vec<LabelKey>,
}

/// The keys of a row with what they lead to, in the order Decode gave them.
fn row_keys(row: &CodeRow) -> impl Iterator<Item = (usize, LabelKey)> {
    let x86 = row.mode.filter(|mode| mode.is_x86());
    let main = row.branch_number.map(|number| {
        let through_slot = x86
            .zip(row.indirect_target)
            .map(|(mode, address)| BranchTarget { address, mode });
        let key = row
            .instruction
            .direct_branch
            .or(through_slot)
            .map(|branch| LabelKey::Branch(branch, None))
            .or_else(|| row.operand.map(|operand| LabelKey::Data(operand.address())))
            .unwrap_or(LabelKey::Own);
        (number, key)
    });
    let second = row.pointer.map(|pointer| {
        let address = pointer.target.address;
        // The second key of an ARM row is a stored address; the others are data.
        let key = if x86.is_some() || matches!(row.mode, Some(DecodeMode::Contributed(_))) {
            LabelKey::Data(address)
        } else {
            LabelKey::Pointer(address)
        };
        (pointer.number, key)
    });
    main.into_iter().chain(second)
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
        for (number, key) in rows.iter().flat_map(row_keys) {
            if number == self.keys.len() + 1 && number <= table.target_keys().len() {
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
        link: Option<&ObjectLink>,
    ) {
        let Some(target) = instruction.direct_branch else {
            return;
        };
        match link {
            // The row has the name alone.
            Some(ObjectLink::External(_)) => return,
            Some(ObjectLink::Unknown) => {
                text.push_str(" --X");
                return;
            }
            Some(ObjectLink::Target(_)) | None => {}
        }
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
