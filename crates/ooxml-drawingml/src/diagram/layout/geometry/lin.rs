//! Owns: the `lin` algorithm: children stacked along `linDir`, sized by their constraints,
//! text grown along the stack before an overrun scales it and across it after, the block and
//! each node aligned.
//!
//! Must not: measure text ([`super::fit`]).

use super::fit::grow;
use super::{Engine, Mm, Relation, SCALE_STEPS};

impl<'d> Engine<'_, 'd, '_, '_> {
    pub(super) fn lin(&mut self, node: usize, frame: Mm) {
        let direction = self.param(node, "linDir").unwrap_or("fromL");
        let vertical = matches!(direction, "fromT" | "fromB");
        let reversed = matches!(direction, "fromR" | "fromB");
        let children = self.children(node).to_vec();
        // Along the stacking direction a text node grows before the stack is scaled; across
        // it, after (loki3's widths grow to the scaled heights).
        let along_only = if vertical { (false, true) } else { (true, false) };
        let mut sizes: Vec<(f64, f64)> = children
            .iter()
            .map(|&c| self.size(c, (frame.w, frame.h), along_only))
            .collect();
        self.equalise(&children, &mut sizes);
        let (main_room, cross_room) = if vertical {
            (frame.h, frame.w)
        } else {
            (frame.w, frame.h)
        };
        let main = |s: &(f64, f64)| if vertical { s.1 } else { s.0 };
        self.fit_stack(&children, &mut sizes, vertical, (main_room, cross_room));
        let total: f64 = sizes.iter().map(main).sum();
        let block = if vertical {
            align(self.param(node, "vertAlign").unwrap_or("mid"), main_room - total)
        } else {
            align(self.param(node, "horzAlign").unwrap_or("ctr"), main_room - total)
        };
        let node_align = if vertical {
            self.param(node, "nodeHorzAlign").unwrap_or("ctr")
        } else {
            self.param(node, "nodeVertAlign").unwrap_or("mid")
        };
        let mut at = block;
        let order: Vec<usize> = if reversed {
            (0..children.len()).rev().collect()
        } else {
            (0..children.len()).collect()
        };
        for n in order {
            let (Some(&c), Some(&(w, h))) = (children.get(n), sizes.get(n)) else {
                continue;
            };
            let cross = if vertical { w } else { h };
            let offset = align(node_align, cross_room - cross);
            let placed = if vertical {
                Mm {
                    x: frame.x + offset,
                    y: frame.y + at,
                    w,
                    h,
                }
            } else {
                Mm {
                    x: frame.x + at,
                    y: frame.y + offset,
                    w,
                    h,
                }
            };
            at += if vertical { h } else { w };
            self.lay(c, placed);
        }
        if children
            .iter()
            .any(|&c| self.scales.contains_key(&c) && self.algorithm(c) != "composite")
        {
            self.restate_equal(node);
        }
    }

    /// The stack's sizes fitted to its room `(along, across)`: where it overruns along the
    /// stack, its text counts as not fitting where the overrun follows the text, and it is
    /// scaled along the stack by a multiple of 1/4096 (a size stated from the scaled one
    /// follows it: equation1's `h = w`); then text grows across.
    fn fit_stack(&mut self, children: &[usize], sizes: &mut [(f64, f64)], vertical: bool, room: (f64, f64)) {
        let (main_room, cross_room) = room;
        let main = |s: &(f64, f64)| if vertical { s.1 } else { s.0 };
        let total: f64 = sizes.iter().map(main).sum();
        if total > main_room * (1.0 + 1e-9) {
            // Where the overrun follows the text, the text is what does not fit.
            let along = if vertical { "h" } else { "w" };
            for &c in children {
                if self.driven.contains(&(c, along)) {
                    self.overflow_below(c);
                }
            }
        }
        // A hierarchy wider than the stack scales whole to its width too, by the lesser scale
        // (probe hier-5-wide: 660/4096; pptarena-019: 693/4096 by its height).
        let too_wide = children.iter().zip(sizes.iter()).any(|(&c, s)| {
            let cross = if vertical { s.0 } else { s.1 };
            matches!(self.algorithm(c), "hierChild" | "hierRoot") && cross > cross_room
        });
        if (total > main_room || too_wide) && total > 0.0 {
            let fit = (main_room / total).min(1.0);
            let steps = |v: f64| (v * SCALE_STEPS).floor() / SCALE_STEPS;
            let scale = steps(fit);
            let (along, across) = if vertical { ("h", "w") } else { ("w", "h") };
            for (s, &c) in sizes.iter_mut().zip(children) {
                let (main, cross) = if vertical {
                    (&mut s.1, &mut s.0)
                } else {
                    (&mut s.0, &mut s.1)
                };
                // A hierarchy scales whole (hierarchy6: 693/4096 both ways).
                if matches!(self.algorithm(c), "hierChild" | "hierRoot") {
                    let wide = if *cross > cross_room { cross_room / *cross } else { 1.0 };
                    let own = steps(fit.min(wide));
                    *main *= own;
                    *cross *= own;
                    self.scales.insert(c, own);
                    continue;
                }
                *main *= scale;
                // A composite's content follows it ([`Self::composite`]).
                if self.algorithm(c) == "composite" && scale < 1.0 {
                    self.scales.insert(c, scale);
                }
                // A size the node states from the one scaled follows it (equation1's
                // `h = w`).
                if let Some(v) = self.follows(c, across, along, *main) {
                    *cross = v;
                }
            }
        }
        let across = if vertical { "w" } else { "h" };
        for (s, &c) in sizes.iter_mut().zip(children) {
            if self.algorithm(c) != "tx" || !self.grows(c, across) {
                continue;
            }
            let (w, h) = *s;
            let grown = if vertical {
                grow(w, cross_room.max(w), |w| self.fits(c, w, h))
            } else {
                grow(h, cross_room.max(h), |h| self.fits(c, w, h))
            };
            if vertical {
                s.0 = grown;
            } else {
                s.1 = grown;
            }
        }
    }

    /// The height of a `lin` node with no height of its own: its children's, stacked or side
    /// by side.
    pub(super) fn natural_height(&mut self, node: usize, width: f64) -> f64 {
        let vertical = matches!(self.param(node, "linDir"), Some("fromT" | "fromB"));
        let boxed = Mm {
            x: 0.0,
            y: 0.0,
            w: width,
            h: f64::INFINITY,
        };
        if let Some(b) = self.boxes.get_mut(node) {
            *b = Some(boxed);
        }
        self.apply(node, false);
        let mut total: f64 = 0.0;
        for c in self.children(node).to_vec() {
            let (_, h) = self.size(c, (width, 0.0), (true, true));
            total = if vertical { total + h } else { total.max(h) };
        }
        total
    }

    /// `node`'s `kind` where one of its own constraints sets it from its own `from`, with
    /// `from` at `value`.
    pub(super) fn follows(&self, node: usize, kind: &str, from: &str, value: f64) -> Option<f64> {
        self.p.resolved.get(node)?.constraints.iter().find_map(|c| {
            let (ref_kind, source) = c.reference.as_ref()?;
            (c.kind == kind
                && c.target.relation == Relation::Itself
                && source.relation == Relation::Itself
                && ref_kind == from)
                .then_some(value * c.factor)
        })
    }

    /// Every text node at or below `node` counts as not fitting, text sized by hand too: a
    /// stack's overrun lowers the size its rule names (pptarena-085's first vList2, its
    /// `custT` parent text holding 28 pt while the child text is lowered to 27 pt).
    pub(super) fn overflow_below(&mut self, node: usize) {
        let mut stack = vec![node];
        while let Some(n) = stack.pop() {
            if self.algorithm(n) == "tx" {
                self.overflow.push(n);
            }
            stack.extend(self.children(n).iter().copied());
        }
    }

    /// Children an `equ` constraint names take the largest size of them.
    pub(super) fn equalise(&self, children: &[usize], sizes: &mut [(f64, f64)]) {
        for (kind, group) in &self.equal {
            let index = match *kind {
                "w" => 0,
                "h" => 1,
                _ => continue,
            };
            let members: Vec<usize> = children
                .iter()
                .enumerate()
                .filter(|(_, c)| group.contains(c))
                .map(|(n, _)| n)
                .collect();
            let largest = members
                .iter()
                .filter_map(|&n| sizes.get(n))
                .map(|s| if index == 0 { s.0 } else { s.1 })
                .fold(0.0_f64, f64::max);
            for n in members {
                if let Some(s) = sizes.get_mut(n) {
                    if index == 0 {
                        s.0 = largest;
                    } else {
                        s.1 = largest;
                    }
                }
            }
        }
    }
}

/// Where a block of `extent` short of its room by `slack` starts.
fn align(how: &str, slack: f64) -> f64 {
    match how {
        "l" | "t" => 0.0,
        "r" | "b" => slack,
        _ => slack / 2.0,
    }
}
