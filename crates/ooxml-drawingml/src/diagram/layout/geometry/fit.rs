//! Owns: a `tx` node's text against its box: its style, margins and text room (the shape's
//! text rectangle less the margins), whether its text fits, a size a rule lets grow (doubled,
//! then halved five times), and the size it is set in.
//!
//! Must not: place a node ([`super::lin`], [`super::composite`]).

use super::super::text::{needed, TextStyle};
use super::{Engine, Mm, DEFAULT_MARGIN, DOUBLINGS, HALVINGS, MARGINS, MM_PER_PT};
use crate::presets::text_rect;

impl<'d> Engine<'_, 'd, '_, '_> {
    /// A child's size before its parent places it: its constraints' `w` and `h` (else
    /// `default`), and a text node grown by its `w` rule (up to `default`'s width) and its `h`
    /// rule.
    pub(super) fn size(&mut self, node: usize, default: (f64, f64), grows: (bool, bool)) -> (f64, f64) {
        self.apply(node, true);
        let mut w = self.value_set(node, "w").unwrap_or(default.0);
        let mut h = self.value_set(node, "h").unwrap_or(default.1);
        if !h.is_finite() || h <= 0.0 && self.algorithm(node) == "lin" {
            h = self.natural_height(node, w);
        }
        match self.algorithm(node) {
            // a hierarchy takes the extent of its trees
            "hierChild" | "hierRoot" => (w, h) = self.hier_extent(node),
            // a composite takes its content's extent along the stack
            "composite" => {
                let (cw, ch) = self.content_size(node, w, h);
                if grows.0 {
                    w = cw;
                }
                if grows.1 {
                    h = ch;
                }
            }
            _ => {}
        }
        if grows.0 && self.algorithm(node) == "tx" && self.grows(node, "w") {
            let height = h;
            let grown = grow(w, default.0.max(w), |w| self.fits(node, w, height));
            if grown > w {
                self.driven.insert((node, "w"));
            }
            w = grown;
        }
        if grows.1 && self.algorithm(node) == "tx" && self.grows(node, "h") {
            let grown = grow(h, f64::INFINITY, |h| self.fits(node, w, h));
            if grown > h {
                self.driven.insert((node, "h"));
            }
            h = grown;
        }
        (w, h)
    }

    /// Whether a rule lets `node`'s `kind` (`w`, `h`) grow.
    pub(super) fn grows(&self, node: usize, kind: &str) -> bool {
        self.rules_for(node)
            .iter()
            .any(|(_, r)| r.kind == kind && r.value.is_infinite())
    }

    /// The text style of a `tx` node.
    pub(super) fn style(&self, node: usize) -> TextStyle {
        let number = |name| self.param(node, name).and_then(|v| v.trim().parse::<f64>().ok());
        TextStyle {
            primary: self.value_set(node, "primFontSz").unwrap_or(65.0),
            secondary: self.value_set(node, "secFontSz"),
            bullet_level: number("stBulletLvl").map(|v| v.max(0.0) as usize),
            space_after_child: number("lnSpAfChP"),
        }
    }

    /// The margins of a `tx` node, points `[l, t, r, b]`. Those that follow its size (set
    /// from its own `primFontSz`, or the default) follow its hand-set size where it has one
    /// ([`Self::hand_size`]).
    pub(super) fn margins(&self, node: usize) -> [f64; 4] {
        let hand = self.hand_size(node);
        let default = hand.unwrap_or_else(|| self.style(node).primary) * DEFAULT_MARGIN;
        MARGINS.map(|k| match (hand, self.font_margins.get(&(node, k))) {
            (Some(size), Some(factor)) => size * factor,
            _ => self.value_set(node, k).unwrap_or(default),
        })
    }

    /// The size a `tx` node's size-driven fields follow where its text is sized by hand: the
    /// first paragraph of a `custT` point, its first run's `sz` (`None`: no `custT` point, or
    /// that run states none, and the fitted `primFontSz` stands). Measured by the probe
    /// `smartart_sized_probe.py` (decision `custT-sized-fields-2026-12-08`): runs of 10 then
    /// 24 pt give 10 and 24 then 10 give 24; paragraphs of 12 then 28 give 12 and 28 then 12
    /// give 28; text not sized by hand before a `custT` point at 12 gives 12; a first run
    /// without `sz` gives the fitted size; 72 pt, past the rule's 65, gives 72.
    pub(super) fn hand_size(&self, node: usize) -> Option<f64> {
        self.texts
            .get(node)?
            .as_ref()?
            .paragraphs
            .iter()
            .find(|p| p.by_hand)?
            .size
    }

    /// The text room of `node` in a `w` x `h` box: the shape's text rectangle less the
    /// margins, millimetres.
    pub(super) fn room(&self, node: usize, w: f64, h: f64) -> (f64, f64) {
        let (l, t, r, b) = self.text_box(node, w, h);
        let [ml, mt, mr, mb] = self.margins(node).map(|v| v * MM_PER_PT);
        // A quarter-turned shape's text stands upright: across its frame's height (vList5's
        // `descendantText`).
        let turned = self
            .p
            .resolved
            .get(node)
            .and_then(|r| r.shape)
            .is_some_and(|s| quarter_turned(s.rotation));
        let (across, down) = if turned { (b - t, r - l) } else { (r - l, b - t) };
        ((across - ml - mr).max(0.0), (down - mt - mb).max(0.0))
    }

    /// The shape's text rectangle in a `w` x `h` box, as `(l, t, r, b)` from its corner, in
    /// the shape's own (unrotated) frame.
    pub(super) fn text_box(&self, node: usize, w: f64, h: f64) -> (f64, f64, f64, f64) {
        let shape = self.p.resolved.get(node).and_then(|r| r.shape);
        let (sw, sh) = if shape.is_some_and(|s| quarter_turned(s.rotation)) {
            (h, w)
        } else {
            (w, h)
        };
        let rect = shape.and_then(|s| {
            let kind = s.kind.as_deref()?;
            let given = adjustments(kind, &s.adjustments);
            text_rect(kind, sw, sh, &given)
        });
        let [l, t, r, b] = rect.unwrap_or([0.0, 0.0, sw, sh]);
        (l, t, r, b)
    }

    /// Whether the text of `node` fits a `w` x `h` box.
    pub(super) fn fits(&self, node: usize, w: f64, h: f64) -> bool {
        let Some(text) = self.texts.get(node).and_then(Option::as_ref) else {
            return true;
        };
        if text.paragraphs.is_empty() {
            return true;
        }
        let (room_w, room_h) = self.room(node, w, h);
        let style = self.style(node);
        let (needed_h, fits_w) = needed(
            &text.paragraphs,
            &style,
            room_w / MM_PER_PT,
            self.m.faces,
            self.m.measure,
        );
        fits_w && needed_h * MM_PER_PT <= room_h + 1e-9
    }

    /// Whether `node`'s own box, overrun, lowers a font rule: some of its text is not sized
    /// by hand (`custT`; text sized by hand overruns its box: pptarena-009's lProcess2, P1's
    /// `wrap-custom-14`).
    pub(super) fn fitted(&self, node: usize) -> bool {
        self.texts
            .get(node)
            .and_then(Option::as_ref)
            .is_some_and(|t| t.paragraphs.iter().any(|p| p.size.is_none()))
    }

    pub(super) fn check_text(&mut self, node: usize, frame: Mm) {
        if self.fitted(node) && !self.fits(node, frame.w, frame.h) {
            self.overflow.push(node);
        }
        for c in self.children(node).to_vec() {
            self.lay(c, frame);
        }
    }

    /// The largest size the text of a `tx` node is set in, points: of text sized by hand,
    /// the largest size its runs state (a run stating none is written without one).
    pub(super) fn largest_size(&self, node: usize) -> f64 {
        let style = self.style(node);
        self.texts
            .get(node)
            .and_then(Option::as_ref)
            .and_then(|t| {
                t.paragraphs
                    .iter()
                    .filter_map(|p| if p.by_hand { p.largest } else { Some(style.size_of(p)) })
                    .reduce(f64::max)
            })
            .unwrap_or(style.primary)
    }
}

/// A length a rule lets grow, from `start` up to `limit`, where `fits` says whether the text
/// fits (see the module): doubled until it fits, then narrowed by five halvings.
pub(super) fn grow(start: f64, limit: f64, fits: impl Fn(f64) -> bool) -> f64 {
    if start <= 0.0 || fits(start) {
        return start;
    }
    let mut low = start;
    let mut high = (start * 2.0).min(limit);
    let mut doubled = 0;
    while !fits(high) {
        if high >= limit || doubled > DOUBLINGS {
            return high.max(low);
        }
        low = high;
        high = (high * 2.0).min(limit);
        doubled += 1;
    }
    for _ in 0..HALVINGS {
        let mid = (low + high) / 2.0;
        if fits(mid) {
            high = mid;
        } else {
            low = mid;
        }
    }
    high
}

/// Whether a rotation turns a shape a quarter (its box then stands across).
pub(super) fn quarter_turned(rotation: f64) -> bool {
    let r = rotation.rem_euclid(180.0);
    (r - 90.0).abs() < 1e-6
}

/// `(x, y)` turned by `degrees` clockwise (y down).
pub(super) fn turn(x: f64, y: f64, degrees: f64) -> (f64, f64) {
    let (s, c) = degrees.to_radians().sin_cos();
    (x * c - y * s, x * s + y * c)
}

/// A layout shape's adjustments (`idx` from 1, the value a fraction) as the preset's
/// adjustment names and values (1/1000 percent).
fn adjustments(kind: &str, given: &[(i64, f64)]) -> Vec<(String, f64)> {
    let Some(preset) = crate::presets::preset(kind) else {
        return Vec::new();
    };
    given
        .iter()
        .filter_map(|&(idx, value)| {
            let at = usize::try_from(idx.checked_sub(1)?).ok()?;
            let (name, _) = preset.adjustments.get(at)?;
            Some((name.clone(), value * 100_000.0))
        })
        .collect()
}
