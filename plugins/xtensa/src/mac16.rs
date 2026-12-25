//! The MAC16 Option: products of 16 bits that an accumulator of 40 bits takes.

use super::{Feature, Known, Row, name};

impl Row<'_> {
    /// `op0` 4: the MAC16 Option. `op2` says where the factors are: `d` in the
    /// registers `m0` to `m3`, `a` in an address register. `op1` names the
    /// operation and the halves of the factors.
    pub(super) fn mac16(&mut self) -> Known {
        const HALVES: [&str; 4] = ["ll", "hl", "lh", "hh"];
        const OPERATIONS: [&str; 4] = ["umul.", "mul.", "mula.", "muls."];
        let (op1, op2) = (self.op1(), self.op2());
        let (r, s, t) = (self.r(), self.s(), self.t());
        // The first factor is m0 or m1 and the second one m2 or m3.
        let (x, y) = (r >> 2 & 1, 2 + (t >> 2 & 1));
        let (operation, half) = (op1 >> 2, name(&HALVES, op1 & 3));
        // The fields that have no register are 0.
        let (no_w, no_x, no_y) = (r & 3 == 0, r & 12 == 0, t & 11 == 0);
        let load = match op2 {
            0 | 4 | 8 => "ldinc",
            _ => "lddec",
        };
        let factors = match op2 {
            0 | 1 if operation == 2 && r & 8 == 0 && no_y => "dd.",
            4 | 5 if operation == 2 && r & 8 == 0 => "da.",
            8 | 9 if op1 == 0 && no_x && t == 0 => {
                self.needs(Feature::Mac16)?;
                self.start(load);
                self.m(r);
                self.a(s);
                return Some(());
            }
            2 if operation > 0 && no_w && r & 8 == 0 && s == 0 && no_y => "dd.",
            3 if operation > 0 && r == 0 && no_y => "ad.",
            6 if operation > 0 && no_w && r & 8 == 0 && s == 0 => "da.",
            7 if r == 0 => "aa.",
            _ => return None,
        };
        self.needs(Feature::Mac16)?;
        let operation = name(&OPERATIONS, operation);
        if matches!(op2, 0 | 1 | 4 | 5) {
            // The product is added, and a register loaded in the same step.
            self.out
                .start_with(self.length, &[operation, factors, half, ".", load]);
            self.m(r & 3);
            self.a(s);
        } else {
            self.out
                .start_with(self.length, &[operation, factors, half]);
        }
        match factors {
            "dd." => {
                self.m(x);
                self.m(y);
            }
            "ad." => {
                self.a(s);
                self.m(y);
            }
            "da." => {
                self.m(x);
                self.a(t);
            }
            _ => {
                self.a(s);
                self.a(t);
            }
        }
        Some(())
    }
}
