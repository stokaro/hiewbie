//! Single precision, and the helpers for double precision that only the ESP32
//! has.

use super::{Feature, Known, Row, name, named};

impl Row<'_> {
    /// `op1` 10: arithmetic in single precision and conversions.
    pub(super) fn float(&mut self) -> Known {
        const NAMES: [&str; 8] = [
            "add.s", "sub.s", "mul.s", "", "madd.s", "msub.s", "maddn.s", "divn.s",
        ];
        const ROUND: [&str; 4] = ["round.s", "trunc.s", "floor.s", "ceil.s"];
        const UNARY: [&str; 16] = [
            "mov.s",
            "abs.s",
            "",
            "const.s",
            "rfr",
            "wfr",
            "neg.s",
            "div0.s",
            "recip0.s",
            "sqrt0.s",
            "rsqrt0.s",
            "nexp01.s",
            "mksadj.s",
            "mkdadj.s",
            "addexp.s",
            "addexpm.s",
        ];
        let (r, s, t) = (self.r(), self.s(), self.t());
        let op2 = self.op2();
        let mnemonic = match op2 {
            0..=7 => named(&NAMES, op2)?,
            8..=11 => name(&ROUND, op2 - 8),
            12 => "float.s",
            13 => "ufloat.s",
            14 => "utrunc.s",
            _ => named(&UNARY, t)?,
        };
        self.needs(Feature::Float)?;
        self.start(mnemonic);
        match (op2, t) {
            (0..=7, _) => {
                self.f(r);
                self.f(s);
                self.f(t);
            }
            (8..=11 | 14, _) => {
                self.a(r);
                self.f(s);
                self.field(t);
            }
            (12 | 13, _) => {
                self.f(r);
                self.a(s);
                self.field(t);
            }
            (_, 3) => {
                self.f(r);
                self.field(s);
            }
            (_, 4) => {
                self.a(r);
                self.f(s);
            }
            (_, 5) => {
                self.f(r);
                self.a(s);
            }
            _ => {
                self.f(r);
                self.f(s);
            }
        }
        Some(())
    }

    /// `op1` 11: comparisons and conditional moves in single precision, and
    /// helpers for double precision.
    pub(super) fn float_compare(&mut self) -> Known {
        const COMPARE: [&str; 8] = [
            "", "un.s", "oeq.s", "ueq.s", "olt.s", "ult.s", "ole.s", "ule.s",
        ];
        const MOVES: [&str; 6] = [
            "moveqz.s", "movnez.s", "movltz.s", "movgez.s", "movf.s", "movt.s",
        ];
        let (r, s, t) = (self.r(), self.s(), self.t());
        match self.op2() {
            0 => {
                let read = r == 12 && s >= 14;
                if !read && r < 14 {
                    return None;
                }
                self.needs(Feature::Esp32)?;
                if read {
                    self.start("rf64r");
                    self.a(t);
                    self.field(s & 1);
                } else {
                    self.start("wf64r");
                    self.a(s);
                    self.a(t);
                    self.field(r & 1);
                }
            }
            op2 @ 1..=7 => {
                self.needs(Feature::Float)?;
                self.start(name(&COMPARE, op2));
                self.b(r);
                self.f(s);
                self.f(t);
            }
            op2 @ 8..=13 => {
                self.needs(Feature::Float)?;
                self.start(name(&MOVES, op2 - 8));
                self.f(r);
                self.f(s);
                if op2 < 12 {
                    self.a(t);
                } else {
                    self.b(t);
                }
            }
            14 => {
                self.needs(Feature::Esp32)?;
                return self.aaa("f64cmpl");
            }
            _ => {
                self.needs(Feature::Esp32)?;
                self.ts(if r & 8 == 0 { "f64addc" } else { "f64subc" })?;
                self.field(r >> 1 & 3);
                self.field(r & 1);
            }
        }
        Some(())
    }

    /// `op1` 14 of the ESP32: more helpers for double precision, and the
    /// signals that a program sets and reads.
    pub(super) fn double_helpers(&mut self) -> Known {
        let (r, s, t) = (self.r(), self.s(), self.t());
        let op2 = self.op2();
        if op2 == 0 && !matches!((r, s), (0, 0) | (1, 0..=3) | (2 | 13, _)) {
            return None;
        }
        self.needs(Feature::Esp32)?;
        match (op2, r) {
            (0, 0) => {
                self.start("read_impwire");
                self.a(t);
            }
            (0, 1) => {
                self.start(if s & 2 == 0 {
                    "setb_expstate"
                } else {
                    "clrb_expstate"
                });
                self.field((s & 1) << 4 | t);
            }
            (0, 2) => return self.ts("wrmsk_expstate"),
            (0, _) => return self.ts("f64sig"),
            (1, _) => return self.aaa("f64sexp"),
            (2 | 3, _) => {
                self.aaa("f64norm")?;
                self.field(op2 & 1);
            }
            (4..=7, _) => {
                self.aaa("f64rnd")?;
                self.field(op2 & 3);
            }
            _ => {
                self.aaa("f64iter")?;
                self.field(op2 & 3);
                self.field(op2 >> 2 & 1);
            }
        }
        Some(())
    }
}
