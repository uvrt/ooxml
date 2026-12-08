//! Owns: the `composite` algorithm: each child placed by its `l`, `t`, `r`, `b`, `ctrX`,
//! `ctrY`, `w` and `h` (its `wOff` and `hOff` added) inside the node's box, the box first
//! narrowed to the aspect ratio `ar`, and the children's content aligned in it as a block
//! (`horzAlign`, `vertAlign`).
//!
//! Measured from PowerPoint 16.106's saves: target1's `ar` 1.25 box is centred in a wider
//! frame; pyramid2's triangle and list, 3875470 EMU wide, are centred in its 8280920 EMU
//! frame (`ctr`, the default); hierarchy6's content, 3619479 EMU tall, in its 3621584 EMU
//! frame (`mid`); hierarchy6's `spComp` is as tall as its spacer, `userB` less 0.2 `userA`.
//!
//! Must not: stack or scale children ([`super::lin`]).

use super::fit::grow;
use super::{Engine, Mm};

impl<'d> Engine<'_, 'd, '_, '_> {
    pub(super) fn composite(&mut self, node: usize, frame: Mm) {
        // A stack that scaled the composite scales its content to its box where the content
        // is larger (hierarchy6's `rectComp`, its `bgRect` stated from `userA`).
        let squeeze = if self.scales.contains_key(&node) {
            let (w, h) = self.content_size(node, frame.w, frame.h);
            self.restore(node, frame);
            (fraction(frame.w, w), fraction(frame.h, h))
        } else {
            (1.0, 1.0)
        };
        for c in self.children(node).to_vec() {
            let b = self.child_box(c, frame);
            let placed = Mm {
                x: frame.x + (b.x - frame.x) * squeeze.0,
                y: frame.y + (b.y - frame.y) * squeeze.1,
                w: b.w * squeeze.0,
                h: b.h * squeeze.1,
            };
            self.lay(c, placed);
        }
        self.align_content(node, frame);
    }

    /// The node's box and size set back to `frame` (after [`Self::content_size`]).
    fn restore(&mut self, node: usize, frame: Mm) {
        if let Some(b) = self.boxes.get_mut(node) {
            *b = Some(frame);
        }
        if let Some(values) = self.values.get_mut(node) {
            values.insert("w", frame.w);
            values.insert("h", frame.h);
        }
        self.apply(node, false);
    }

    /// Child `c`'s box in its composite's `frame`, from its constraints.
    fn child_box(&mut self, c: usize, frame: Mm) -> Mm {
        self.apply(c, true);
        let v = |k| self.value_set(c, k);
        let w = v("w").or_else(|| Some(v("r")? - v("l")?)).unwrap_or(frame.w) + v("wOff").unwrap_or(0.0);
        let h = v("h").or_else(|| Some(v("b")? - v("t")?)).unwrap_or(frame.h) + v("hOff").unwrap_or(0.0);
        let h = if self.algorithm(c) == "tx" && self.grows(c, "h") {
            grow(h, f64::INFINITY, |h| self.fits(c, w, h))
        } else {
            h
        };
        let v = |k| self.value_set(c, k);
        let x = v("l")
            .or_else(|| Some(v("r")? - w))
            .or_else(|| Some(v("ctrX")? - w / 2.0))
            .unwrap_or(0.0);
        let y = v("t")
            .or_else(|| Some(v("b")? - h))
            .or_else(|| Some(v("ctrY")? - h / 2.0))
            .unwrap_or(0.0);
        Mm {
            x: frame.x + x,
            y: frame.y + y,
            w,
            h,
        }
    }

    /// The size of a composite's content in a `w` x `h` box: its children's boxes together
    /// (a composite in a stack takes it: hierarchy6's `rectComp` and `spComp`).
    pub(super) fn content_size(&mut self, node: usize, w: f64, h: f64) -> (f64, f64) {
        let frame = self.aspect(node, Mm { x: 0.0, y: 0.0, w, h });
        if let Some(b) = self.boxes.get_mut(node) {
            *b = Some(frame);
        }
        if let Some(values) = self.values.get_mut(node) {
            values.insert("w", frame.w);
            values.insert("h", frame.h);
        }
        self.apply(node, false);
        let mut union: Option<Mm> = None;
        for c in self.children(node).to_vec() {
            let b = self.child_box(c, frame);
            union = Some(union.map_or(b, |u| joined(u, b)));
        }
        union.map_or((w, h), |u| (u.x.max(0.0) + u.w, u.y.max(0.0) + u.h))
    }

    /// `frame` narrowed to the node's aspect ratio (`ar`, width over height), centred.
    pub(super) fn aspect(&self, node: usize, frame: Mm) -> Mm {
        let Some(ratio) = self
            .param(node, "ar")
            .and_then(|v| v.trim().parse::<f64>().ok())
            .filter(|r| *r > 0.0)
        else {
            return frame;
        };
        if frame.h <= 0.0 || frame.w <= 0.0 {
            return frame;
        }
        if frame.w / frame.h > ratio {
            let w = frame.h * ratio;
            Mm {
                x: frame.x + (frame.w - w) / 2.0,
                w,
                ..frame
            }
        } else {
            let h = frame.w / ratio;
            Mm {
                y: frame.y + (frame.h - h) / 2.0,
                h,
                ..frame
            }
        }
    }

    /// The composite's content (the boxes of the shapes and text below it that hold no
    /// others; spaces and empty stacks left out: hierarchy6's `firstBuf` above its tree) moved
    /// as a block to its alignment in `frame`.
    fn align_content(&mut self, node: usize, frame: Mm) {
        let mut union: Option<Mm> = None;
        let mut below = Vec::new();
        let mut stack = self.children(node).to_vec();
        while let Some(n) = stack.pop() {
            below.push(n);
            let children = self.children(n);
            let shown = self.algorithm(n) == "tx"
                || self
                    .p
                    .resolved
                    .get(n)
                    .and_then(|r| r.shape)
                    .and_then(|s| s.kind.as_deref())
                    .is_some_and(|k| k != "none");
            if children.is_empty() && shown {
                if let Some(b) = self.boxes.get(n).copied().flatten().filter(|b| b.w * b.h > 0.0) {
                    union = Some(union.map_or(b, |u| joined(u, b)));
                }
            }
            stack.extend(children.iter().copied());
        }
        let Some(u) = union else { return };
        let shift = |how: &str, start: f64, room: f64, at: f64, extent: f64| match how {
            "l" | "t" => start - at,
            "r" | "b" => start + room - extent - at,
            "none" => 0.0,
            _ => start + (room - extent) / 2.0 - at,
        };
        let dx = shift(
            self.param(node, "horzAlign").unwrap_or("ctr"),
            frame.x,
            frame.w,
            u.x,
            u.w,
        );
        let dy = shift(
            self.param(node, "vertAlign").unwrap_or("mid"),
            frame.y,
            frame.h,
            u.y,
            u.h,
        );
        if dx.abs() < 1e-9 && dy.abs() < 1e-9 {
            return;
        }
        for n in below {
            if let Some(Some(b)) = self.boxes.get_mut(n) {
                b.x += dx;
                b.y += dy;
            }
        }
    }
}

/// The part of `content` that `room` holds, at most 1.
fn fraction(room: f64, content: f64) -> f64 {
    if content > room && content > 0.0 {
        room / content
    } else {
        1.0
    }
}

/// The box holding both `a` and `b`.
fn joined(a: Mm, b: Mm) -> Mm {
    let (x, y) = (a.x.min(b.x), a.y.min(b.y));
    Mm {
        x,
        y,
        w: (a.x + a.w).max(b.x + b.w) - x,
        h: (a.y + a.h).max(b.y + b.h) - y,
    }
}
