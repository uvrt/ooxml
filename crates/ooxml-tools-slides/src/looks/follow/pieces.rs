//! Owns: what a shape has of each piece of its look ([`Following`]): whether that is still what the look
//! gave it, and the piece as the look says it now ([`Step`]).
//!
//! Must not: choose which pieces follow, or write a record ([`super`]).

use super::{preset_of, Under};
use crate::looks::facts::{fixed, run_colours, run_says, shadow_of, shadow_says, Line, Paint, OF_RUNS, SOLID};
use crate::looks::wear::{corner_of, fill, listed, outline, rounded, shadow, shown_size, LEVELS, ROUNDED, SQUARE};
use crate::looks::words::{LineWords, LookWords, Said, TextWords};
use crate::shapes::look::{effects_of, written, Look, Style};
use crate::shapes::outlined;
use ooxml_drawingml::shape_effects::{EffectsChange, ShadowChange};
use ooxml_drawingml::shape_props::{fill_of, line_fill, put_fill, put_line_fill, set_fill, set_preset, Fill};
use ooxml_schema::orders::local::{LINE, RUN_PROPERTIES};
use ooxml_slides::default_text::Made;
use ooxml_slides::looks::Worn;
use ooxml_xml::owned::Owned;
use ooxml_xml::view::{attr, child};
use ooxml_xml::{Element, Name};

/// What PowerPoint rounds a rectangle's corners by where nothing says, 100,000ths of its shorter side.
pub(in crate::looks) const ROUND: i64 = 16_667;

/// What became of a piece.
pub(super) enum Step {
    Followed,
    /// It is the shape's own.
    Own,
    /// A shape of its kind has none.
    NotHere,
}

/// A shape's properties as they were, and all its look comes to.
pub(super) struct Following<'a> {
    pub shape: &'a Element,
    /// A new shape's, in the template's default.
    pub base: &'a Element,
    /// One's in the default it was made in.
    pub from: &'a Element,
    pub a: &'a Name,
    pub gave: &'a LookWords,
    pub is: &'a LookWords,
    pub under: &'a Under<'a>,
    /// Whether it was drawn as SVG, which has no line and a black fill where nothing says one.
    pub drawn: bool,
}

impl Following<'_> {
    /// A shape's properties as `write` makes them on one that states nothing but its geometry and size.
    fn stating(&self, write: impl FnOnce(&mut Owned)) -> Element {
        let mut properties = Owned::like(self.a, "spPr");
        for name in ["xfrm", "prstGeom"] {
            if let Some(of) = child(self.shape, name) {
                properties.push(Owned::open(of));
            }
        }
        write(&mut properties);
        properties.close()
    }

    fn effects(words: &LookWords) -> Option<EffectsChange> {
        effects_of(words.shadow.as_ref().map(shadow).as_ref(), None).ok()
    }

    /// The fill, line and shadow the look gave, on properties that state nothing else.
    fn given(&self) -> Option<Element> {
        let effects = Following::effects(self.gave)?;
        Some(self.stating(|properties| {
            if let Some(words) = &self.gave.line {
                outlined(properties, self.a, &outline(words));
            }
            let look = Look {
                fill: self.gave.fill.as_ref().map(fill),
                effects,
            };
            // (a list of effects is never a graph here)
            let _ = written(properties, self.a, &look, None);
        }))
    }

    /// Whether `shape` was pasted with its source's formatting: every theme colour the look gave, of the
    /// pieces it still has, is a fixed colour in it, and it has no style, which PowerPoint takes away
    /// then (measured; its text's colour it puts on the runs). A person's or a call's fixed colour leaves
    /// the style there, and as a rule other theme colours.
    pub(super) fn pasted(&self, shape: &Element) -> bool {
        if child(shape, "style").is_some() {
            return false;
        }
        let Some(given) = self.given() else { return false };
        let paint =
            |of: &Element| [Paint::filling(of), Line::of(of).paint].map(|p| p.map(Paint::colours).unwrap_or_default());
        let shadow = |of: &Element| -> Vec<String> {
            let shadow = shadow_of(of).flatten();
            shadow.map(|shadow| shadow_says(shadow).1).into_iter().collect()
        };
        let [_, _, _, text] = self.says(&self.gave.text);
        let runs = match (&text, child(shape, "txBody")) {
            (Some(text), Some(body)) => run_colours(body, text),
            _ => Vec::new(),
        };
        let text: Vec<String> = text.into_iter().cycle().take(runs.len()).collect();
        let ([fill, line], [fill_now, line_now]) = (paint(&given), paint(self.shape));
        let told = [
            fixed(&fill, &fill_now),
            fixed(&line, &line_now),
            fixed(&shadow(&given), &shadow(self.shape)),
            fixed(&text, &runs),
        ];
        told.contains(&Some(true)) && !told.contains(&Some(false))
    }

    /// Whether the shape's fill is what the look gave, or, where it gave none, not its own.
    pub(super) fn has_its_fill(&self) -> bool {
        let now = Paint::filling(self.shape);
        match &self.gave.fill {
            Some(gave) => now == Paint::filling(&self.stating(|p| set_fill(p, self.a, &fill(gave)))),
            None => now.is_none() || now == Paint::filling(self.from) || self.drawn && Self::as_svg(now.as_ref()),
        }
    }

    /// Whether `fill` is what an SVG has where nothing says one: black, which is the text's colour where
    /// that is black, and none behind a group.
    fn as_svg(fill: Option<&Paint>) -> bool {
        let black = |fill: &Paint| ["#000000", "theme tx1"].iter().any(|c| fill.is(c));
        fill.is_some_and(|fill| fill.way == "none" || black(fill))
    }

    pub(super) fn fill(&self, out: &mut Owned) -> Step {
        if !self.has_its_fill() {
            return Step::Own;
        }
        match (&self.is.fill, fill_of(self.base)) {
            (Some(is), _) => set_fill(out, self.a, &fill(is)),
            (None, Some(base)) => put_fill(out, Owned::open(base)),
            (None, None) => set_fill(out, self.a, &Fill::Inherit),
        }
        Step::Followed
    }

    /// The line: what the look says of its colour, width and dash, each by itself; what it does not say
    /// of them stays as it is, also where a person made it so.
    pub(super) fn line(&self, out: &mut Owned) -> Step {
        let says = |words: &Option<Said<_>>| match words {
            None => [false; 3],
            Some(Said::None) => [true, false, false],
            Some(Said::Is(line)) => {
                let line: &LineWords = line;
                [line.colour.is_some(), line.width.is_some(), line.dash.is_some()]
            }
        };
        let (had, has) = (says(&self.gave.line), says(&self.is.line));
        let gave = match &self.gave.line {
            Some(words) => Line::of(&self.stating(|p| outlined(p, self.a, &outline(words)))),
            None => Line::default(),
        };
        let (now, from) = (Line::of(self.shape), Line::of(self.from));
        // (a gradient along a line turns with its size)
        let along = self.under.made == Made::Line;
        let painted = |one: &Option<Paint>, other: &Option<Paint>| match (one, other) {
            (Some(one), Some(other)) if along => {
                one.stops == other.stops && (one.way == "none") == (other.way == "none")
            }
            _ => one == other,
        };
        let dashed = |dash: &Option<String>| dash.clone().unwrap_or_else(|| SOLID.to_owned());
        let kept = [
            painted(&now.paint, &gave.paint),
            now.width == gave.width,
            dashed(&now.dash) == dashed(&gave.dash),
        ];
        let hidden = now.paint.as_ref().is_some_and(|paint| paint.way == "none");
        let free = [
            now.paint.is_none() || painted(&now.paint, &from.paint) || self.drawn && hidden,
            now.width.is_none() || now.width == from.width,
            now.dash.is_none() || dashed(&now.dash) == dashed(&from.dash),
        ];
        for ((had, has), (kept, free)) in had.into_iter().zip(has).zip(kept.into_iter().zip(free)) {
            if had && !kept || !had && has && !free {
                return Step::Own;
            }
        }
        let gone: Vec<bool> = had.into_iter().zip(has).map(|(had, has)| had && !has).collect();
        if let (Some(line), true) = (out.child("ln"), gone.contains(&true)) {
            unlined(line, child(self.base, "ln"), &gone);
        }
        if let Some(words) = &self.is.line {
            outlined(out, self.a, &outline(words));
        }
        let empty = |line: &Element| line.attributes().is_empty() && line.children().is_empty();
        if let Some(at) = out
            .place("ln")
            .filter(|at| out.read(*at).is_some_and(|line| empty(&line)))
        {
            out.remove(at);
        }
        Step::Followed
    }

    /// `None` where the shadow's words cannot be written.
    pub(super) fn shadow(&self, out: &mut Owned) -> Option<Step> {
        if child(self.shape, "effectDag").is_some() {
            return Some(Step::Own);
        }
        let given = self.given()?;
        let value = |of: Option<Option<&Element>>| of.map(|shadow| shadow.map(shadow_says));
        let (now, gave) = (value(shadow_of(self.shape)), value(shadow_of(&given)));
        let (base, from) = (shadow_of(self.base), shadow_of(self.from));
        let same = match &self.gave.shadow {
            Some(Said::Is(_)) => now == gave,
            Some(Said::None) => matches!(now, None | Some(None)),
            // (effects without a shadow hide its style's, where that has one)
            None if now == Some(None) => from == Some(None) || !self.hides_one(),
            None => now.is_none() || now == value(from),
        };
        if !same {
            return Some(Step::Own);
        }
        let effects = match (&self.is.shadow, base) {
            (Some(_), _) => Following::effects(self.is)?,
            (None, base) => EffectsChange {
                shadow: Some(match base {
                    Some(Some(shadow)) => ShadowChange::Stated(shadow.clone()),
                    Some(None) => ShadowChange::None,
                    None => ShadowChange::Inherit,
                }),
                soft_edge: None,
            },
        };
        let look = Look { fill: None, effects };
        written(out, self.a, &look, self.under.style).ok()?;
        Some(Step::Followed)
    }

    fn hides_one(&self) -> bool {
        self.under.style.is_some_and(Style::drops_shadow)
    }

    pub(super) fn corner(&self, shape: &Element, out: &mut Owned, worn: &Worn, corner: &mut Option<i64>) -> Step {
        let preset = preset_of(self.shape);
        let now = corner_of(shape);
        let same = match self.gave.corner {
            Some(_) => now.is_some() && now == *corner,
            None if preset == Some(ROUNDED) => now.is_none_or(|now| now == ROUND),
            None if preset == Some(SQUARE) => true,
            None => return Step::NotHere,
        };
        if !same {
            return Step::Own;
        }
        let Some(points) = self.is.corner else {
            if let Some(properties) = out.child("spPr") {
                // (by way of the other: its adjustment goes)
                set_preset(properties, self.a, SQUARE);
                if worn.round {
                    set_preset(properties, self.a, ROUNDED);
                }
            }
            return Step::Followed;
        };
        let Some(size) = shown_size(self.shape, self.under.scale) else {
            return Step::NotHere;
        };
        *corner = rounded(out, self.a, points, size);
        Step::Followed
    }

    /// The text, in the shape's list style. A run keeps what it states, but for what the template's
    /// default put there and the look now says; what the look no longer says it has of that again.
    pub(super) fn text(&self, body: Option<&Element>, out: &mut Owned) -> Step {
        let Some(body) = body else { return Step::NotHere };
        let (had, has) = (self.says(&self.gave.text), self.says(&self.is.text));
        let styles = child(body, "lstStyle");
        for level in LEVELS {
            let run = styles
                .and_then(|s| child(s, level))
                .and_then(|level| child(level, "defRPr"));
            for (name, (had, has)) in OF_RUNS.into_iter().zip(had.iter().zip(&has)) {
                let now = run.and_then(|run| run_says(run, name));
                if had.is_some() && now != *had || had.is_none() && has.is_some() && now.is_some() {
                    return Step::Own;
                }
            }
        }
        let run = |of: &'_ Element| child(child(child(of, "txBody")?, "p")?, "endParaRPr").cloned();
        let defaults = (run(self.under.base), run(self.under.from));
        let Some(body) = out.child("txBody") else {
            return Step::NotHere;
        };
        let change = |on: fn(&Option<String>, &Option<String>) -> bool| -> Vec<&'static str> {
            let pieces = OF_RUNS.into_iter().zip(had.iter().zip(&has));
            pieces
                .filter_map(|(name, (had, has))| on(had, has).then_some(name))
                .collect()
        };
        let gone = change(|had, has| had.is_some() && has.is_none());
        let new = change(|had, has| had.is_none() && has.is_some());
        if let Some(styles) = body.child("lstStyle").filter(|_| !gone.is_empty()) {
            unlisted(styles, &gone);
        }
        if let Some(words) = &self.is.text {
            listed(body, self.a, words);
        }
        if let (Some(default), Some(from)) = &defaults {
            for place in body.places("p") {
                if let Some(paragraph) = body.at(place) {
                    runs(paragraph, self.a, (default, from), (&gone, &new));
                }
            }
        }
        Step::Followed
    }

    /// What `text` says, as [`run_says`] reads it.
    fn says(&self, text: &Option<TextWords>) -> [Option<String>; 4] {
        let Some(text) = text else { return [const { None }; 4] };
        let mut body = Owned::like(self.a, "txBody");
        listed(&mut body, self.a, text);
        let body = body.close();
        let level = child(&body, "lstStyle").and_then(|styles| styles.child_elements().next().cloned());
        let run = level.as_ref().and_then(|level| child(level, "defRPr"));
        OF_RUNS.map(|name| run_says(run?, name))
    }
}

/// `line` with each part that is `gone` (its colour, width, dash) as `base` states it.
fn unlined(line: &mut Owned, base: Option<&Element>, gone: &[bool]) {
    let out = |line: &mut Owned, names: &[&str]| {
        for name in names {
            if let Some(at) = line.place(name) {
                line.remove(at);
            }
        }
    };
    if gone.first() == Some(&true) {
        match base.and_then(line_fill) {
            Some(fill) => put_line_fill(line, Owned::open(fill)),
            None => out(line, &["noFill", "solidFill", "gradFill", "pattFill"]),
        }
    }
    if gone.get(1) == Some(&true) {
        match base.and_then(|base| attr(base, "w")) {
            Some(width) => line.set_attr("w", width),
            None => line.remove_attr("w"),
        }
    }
    if gone.get(2) == Some(&true) {
        out(line, &["prstDash", "custDash"]);
        let dash = base.and_then(|base| child(base, "prstDash").or_else(|| child(base, "custDash")));
        if let Some(dash) = dash {
            line.insert_ordered(Some(LINE), Owned::open(dash));
        }
    }
}

/// `styles` (a list style) without what the look no longer says, and the levels that then say nothing.
fn unlisted(styles: &mut Owned, gone: &[&str]) {
    let empty = |element: &Element| element.attributes().is_empty() && element.children().is_empty();
    for level in LEVELS {
        let Some(at) = styles.place(level) else { continue };
        let Some(paragraph) = styles.at(at) else { continue };
        if let Some(run) = paragraph.child("defRPr") {
            for name in gone {
                without(run, name);
            }
        }
        if let Some(run) = paragraph.place("defRPr") {
            if paragraph.read(run).is_some_and(|run| empty(&run)) {
                paragraph.remove(run);
            }
        }
        if styles.read(at).is_some_and(|level| empty(&level)) {
            styles.remove(at);
        }
    }
}

fn without(run: &mut Owned, name: &str) {
    run.remove_attr(name);
    if let Some(at) = run.place(name) {
        run.remove(at);
    }
}

/// The runs of `paragraph` without what of `new` they have as `from` states it, which would hide
/// the look's, and with `default`'s of `gone`, which the look no longer says, where they state none.
fn runs(paragraph: &mut Owned, a: &Name, (default, from): (&Element, &Element), (gone, new): (&[&str], &[&str])) {
    for (place, name) in paragraph.elements() {
        let Some(piece) = paragraph.at(place) else { continue };
        let run = match name.as_str() {
            "endParaRPr" => piece,
            "r" | "br" | "fld" if !gone.is_empty() => piece.child_or_put("rPr", || Owned::like(a, "rPr"), |_| 0),
            "r" | "br" | "fld" => match piece.child("rPr") {
                Some(run) => run,
                None => continue,
            },
            _ => continue,
        };
        let now = run.clone().close();
        for name in new {
            let stated = run_says(&now, name);
            if stated.is_some() && stated == run_says(from, name) {
                without(run, name);
            }
        }
        for name in gone.iter().filter(|name| run_says(&now, name).is_none()) {
            if let Some(value) = attr(default, name) {
                run.set_attr(name, value);
            }
            if let Some(fill) = child(default, name) {
                run.insert_ordered(Some(RUN_PROPERTIES), Owned::open(fill));
            }
        }
    }
}
