//! Owns: the `composite` algorithm: each child placed by its `l`, `t`, `r`, `b`, `ctrX`,
//! `ctrY`, `w` and `h` inside the node's box.
//!
//! Must not: stack or scale children ([`super::lin`]).

use super::fit::grow;
use super::{Engine, Mm};

impl<'d> Engine<'_, 'd, '_, '_> {
    pub(super) fn composite(&mut self, node: usize, frame: Mm) {
        for c in self.children(node).to_vec() {
            self.apply(c, true);
            let v = |k| self.value_set(c, k);
            let w = v("w").or_else(|| Some(v("r")? - v("l")?)).unwrap_or(frame.w);
            let h = v("h").or_else(|| Some(v("b")? - v("t")?)).unwrap_or(frame.h);
            let h = if self.algorithm(c) == "tx" && self.grows(c, "h") {
                grow(h, f64::INFINITY, |h| self.fits(c, w, h))
            } else {
                h
            };
            let x = v("l")
                .or_else(|| Some(v("r")? - w))
                .or_else(|| Some(v("ctrX")? - w / 2.0))
                .unwrap_or(0.0);
            let y = v("t")
                .or_else(|| Some(v("b")? - h))
                .or_else(|| Some(v("ctrY")? - h / 2.0))
                .unwrap_or(0.0);
            self.lay(
                c,
                Mm {
                    x: frame.x + x,
                    y: frame.y + y,
                    w,
                    h,
                },
            );
        }
    }
}
