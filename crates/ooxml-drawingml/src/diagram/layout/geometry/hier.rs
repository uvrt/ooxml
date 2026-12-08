//! Owns: the hierarchy algorithms: `hierRoot` (a node's shape centred above the block of its
//! children, `sp` between them), `hierChild` (the child trees side by side along `linDir`,
//! top aligned, each as near the last as its rows allow: `sibSp` between the shapes of a
//! row), and `conn` (the line from a parent's shape to its child's, bent half way down).
//!
//! Measured from PowerPoint 16.106's saves of hierarchy6 (pptarena-019, the repository's
//! six-level fixture and R3c-4c's probe rows, observation smartart-layouts-4c-2026-12-08):
//! - a tree's shapes keep the sizes their constraints give; a stack that overruns scales the
//!   whole tree, both ways, by a whole number of 1/4096 parts ([`super::lin`]): 019's
//!   693/4096, its spacing with it;
//! - trees pack by their outlines, not their boxes: the six-level fixture's leaf beside a
//!   branch stands over the branch's lower rows; a parent is centred between its first and
//!   last child;
//! - a connector runs from the bottom centre of its parent's shape to the top centre of its
//!   child's, turning at half the height between them; a straight one takes a box 91440 EMU
//!   (0.1 inch) wide around its line.
//!
//! Must not: measure text ([`super::fit`]).

use super::{Engine, Mm};

/// A straight connector's box width, millimetres (91440 EMU).
const STRAIGHT_WIDTH: f64 = 2.54;

/// A hierarchy node arranged: the outline of its rows of shapes (`(left, right)` from its
/// centre, the first row its own shape's), its height, and its trees by their centres.
struct Arranged {
    outline: Vec<(f64, f64)>,
    height: f64,
    trees: Vec<(usize, f64)>,
}

impl Arranged {
    fn left(&self) -> f64 {
        self.outline.iter().map(|o| o.0).fold(f64::INFINITY, f64::min).min(0.0)
    }

    fn right(&self) -> f64 {
        self.outline
            .iter()
            .map(|o| o.1)
            .fold(f64::NEG_INFINITY, f64::max)
            .max(0.0)
    }
}

impl<'d> Engine<'_, 'd, '_, '_> {
    /// The children of hierarchy node `node` that are trees (`hierRoot`).
    fn roots(&self, node: usize) -> Vec<usize> {
        self.children(node)
            .iter()
            .copied()
            .filter(|&c| self.algorithm(c) == "hierRoot")
            .collect()
    }

    /// The shape a tree (`hierRoot`) shows its node in, and its block of children: its first
    /// child that is not a `hierChild`, and its `hierChild`.
    fn root_parts(&self, node: usize) -> (Option<usize>, Option<usize>) {
        let children = self.children(node);
        let shape = children.iter().copied().find(|&c| self.algorithm(c) != "hierChild");
        let block = children.iter().copied().find(|&c| self.algorithm(c) == "hierChild");
        (shape, block)
    }

    /// The size of `node`'s shape before scaling, from its constraints.
    fn shape_size(&mut self, node: usize) -> (f64, f64) {
        self.apply(node, true);
        let w = self.value_set(node, "w").unwrap_or(0.0);
        let h = self.value_set(node, "h").unwrap_or(0.0);
        (w, h)
    }

    /// The arrangement of hierarchy node `node` (`hierRoot` or `hierChild`) at `scale`: its
    /// trees packed by their outlines, each row of shapes `sibSp` from the next.
    fn arrange(&mut self, node: usize, scale: f64) -> Arranged {
        if self.algorithm(node) == "hierChild" {
            let space = self.value_set(node, "sibSp").unwrap_or(0.0) * scale;
            let mut roots = self.roots(node);
            if matches!(self.param(node, "linDir"), Some("fromR")) {
                roots.reverse();
            }
            let mut outline: Vec<(f64, f64)> = Vec::new();
            let (mut placed, mut height) = (Vec::new(), 0.0_f64);
            for r in roots {
                let tree = self.arrange(r, scale);
                // as near as every row allows
                let at = if placed.is_empty() {
                    0.0
                } else {
                    outline
                        .iter()
                        .zip(&tree.outline)
                        .map(|(prior, next)| prior.1 + space - next.0)
                        .fold(f64::NEG_INFINITY, f64::max)
                };
                for (row, &(l, r)) in tree.outline.iter().enumerate() {
                    match outline.get_mut(row) {
                        Some(o) => *o = (o.0.min(l + at), o.1.max(r + at)),
                        None => outline.push((l + at, r + at)),
                    }
                }
                height = height.max(tree.height);
                placed.push((r, at));
            }
            // the block's centre: half way between its first and last tree
            let mid = match (placed.first(), placed.last()) {
                (Some(first), Some(last)) => (first.1 + last.1) / 2.0,
                _ => 0.0,
            };
            return Arranged {
                outline: outline.into_iter().map(|(l, r)| (l - mid, r - mid)).collect(),
                height,
                trees: placed.into_iter().map(|(r, at)| (r, at - mid)).collect(),
            };
        }
        let (shape, block) = self.root_parts(node);
        let (sw, sh) = shape.map_or((0.0, 0.0), |s| self.shape_size(s));
        let (sw, sh) = (sw * scale, sh * scale);
        let below = block.map(|b| self.arrange(b, scale)).filter(|a| !a.trees.is_empty());
        let mut outline = vec![(-sw / 2.0, sw / 2.0)];
        let Some(below) = below else {
            return Arranged {
                outline,
                height: sh,
                trees: Vec::new(),
            };
        };
        let space = self.value_set(node, "sp").unwrap_or(0.0) * scale;
        outline.extend(below.outline);
        Arranged {
            outline,
            height: sh + space + below.height,
            trees: below.trees,
        }
    }

    /// The extent of a hierarchy node (`hierRoot` or `hierChild`) before scaling.
    pub(super) fn hier_extent(&mut self, node: usize) -> (f64, f64) {
        let a = self.arrange(node, 1.0);
        (a.right() - a.left(), a.height)
    }

    /// Lay hierarchy node `node` out in `frame`, its extent, at the scale its stack gave it.
    pub(super) fn hier(&mut self, node: usize, frame: Mm) {
        let scale = self.scales.get(&node).copied().unwrap_or(1.0);
        let a = self.arrange(node, scale);
        // the centre the outline is measured from
        let centre = frame.x - a.left();
        let mut top = frame.y;
        if self.algorithm(node) == "hierRoot" {
            let (shape, block) = self.root_parts(node);
            let (sw, sh) = shape.map_or((0.0, 0.0), |s| self.shape_size(s));
            let (sw, sh) = (sw * scale, sh * scale);
            if let Some(s) = shape {
                self.lay(
                    s,
                    Mm {
                        x: centre - sw / 2.0,
                        y: top,
                        w: sw,
                        h: sh,
                    },
                );
            }
            let Some(b) = block.filter(|_| !a.trees.is_empty()) else {
                return;
            };
            top += sh + self.value_set(node, "sp").unwrap_or(0.0) * scale;
            let (left, right) = a
                .outline
                .iter()
                .skip(1)
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(l, r), o| (l.min(o.0), r.max(o.1)));
            self.scales.insert(b, scale);
            self.lay(
                b,
                Mm {
                    x: centre + left,
                    y: top,
                    w: right - left,
                    h: a.height - (top - frame.y),
                },
            );
            return;
        }
        for (r, at) in a.trees {
            let tree = self.arrange(r, scale);
            self.scales.insert(r, scale);
            let x = centre + at + tree.left();
            self.lay(
                r,
                Mm {
                    x,
                    y: top,
                    w: tree.right() - tree.left(),
                    h: tree.height,
                },
            );
        }
        // Each connector joins the parent's shape to the tree after it.
        let children = self.children(node).to_vec();
        let parent = self.parent.get(node).copied().flatten();
        let from = parent.and_then(|p| self.root_parts(p).0);
        for (k, &c) in children.iter().enumerate() {
            if self.algorithm(c) != "conn" {
                continue;
            }
            let to = children
                .get(k + 1..)
                .and_then(|rest| rest.iter().copied().find(|&r| self.algorithm(r) == "hierRoot"))
                .and_then(|r| self.root_parts(r).0);
            let (Some(from), Some(to)) = (from, to) else { continue };
            self.connect(c, from, to);
        }
    }

    /// Lay connector `node` from the bottom centre of `from`'s box to the top centre of
    /// `to`'s, bent half way down.
    fn connect(&mut self, node: usize, from: usize, to: usize) {
        let (Some(a), Some(b)) = (
            self.boxes.get(from).copied().flatten(),
            self.boxes.get(to).copied().flatten(),
        ) else {
            return;
        };
        let (x1, y1) = (a.x + a.w / 2.0, a.y + a.h);
        let (x2, y2) = (b.x + b.w / 2.0, b.y);
        let height = y2 - y1;
        let straight = (x2 - x1).abs() < 1e-9;
        let (left, width) = if straight {
            (x1 - STRAIGHT_WIDTH / 2.0, STRAIGHT_WIDTH)
        } else {
            (x1.min(x2), (x2 - x1).abs())
        };
        let frame = Mm {
            x: left,
            y: y1,
            w: width,
            h: height,
        };
        self.lay(node, frame);
        let (u1, u2) = (x1 - left, x2 - left);
        let path = if straight {
            vec![(u1, 0.0), (u1, height)]
        } else {
            vec![(u1, 0.0), (u1, height / 2.0), (u2, height / 2.0), (u2, height)]
        };
        if let Some(slot) = self.paths.get_mut(node) {
            *slot = Some(path);
        }
    }
}
