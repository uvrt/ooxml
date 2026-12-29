//! Owns: one entry of a contrast answer ([`Contrast`]): a text, or symbols, drawn in low contrast,
//! when two are the same or alike, and its JSON.
//!
//! Must not: weigh a text, or tell a symbol from a text ([`super::symbols`]).

use super::symbols::Symbol;
use super::{Scope, UNKNOWN};
use serde_json::{Map, Value};

/// Words of the text an entry quotes.
const WORDS: usize = 8;

/// One shape's or cell's text at its least contrast.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Contrast {
    pub shape: String,
    /// The words drawn so: all its words, or those of its runs in this colour; a symbol's: the
    /// words beside it (none: it stands alone in its shape or cell).
    pub text: String,
    /// What it shows, where it is no text but symbols: a graphic.
    pub symbol: Option<Symbol>,
    pub colour: String,
    /// How many more colours of its words are below the ratio, this one being the worst.
    pub other_colours: usize,
    pub behind: String,
    pub ratio: Option<f64>,
    pub source: String,
    pub over: String,
    pub large: bool,
    /// The cells below the threshold and the cells there are, for text over a picture.
    pub sampled: Option<(usize, usize)>,
    /// A chart's text: which it is (`label:0/2`).
    pub part: String,
    /// A chart's or a diagram's text: what it is alike others by.
    pub scope: Option<Scope>,
    /// How many alike ones it stands for (a chart's, a diagram's, a symbol's), and how many texts
    /// their part has.
    pub count: usize,
    pub of: usize,
    /// The call that makes it read.
    pub fix: Option<Value>,
    /// Whether it stands for all the text of a chart or a diagram that is not measured.
    pub whole: bool,
}

impl Contrast {
    /// The text of the chart or diagram (`what`) at `address`, none of it measured.
    pub fn unmeasured(address: String, what: &str) -> Contrast {
        Contrast {
            shape: address,
            text: format!("the {what}'s own text"),
            behind: UNKNOWN.to_owned(),
            over: what.to_owned(),
            whole: true,
            ..Contrast::default()
        }
    }

    /// Whether `other`, of the same chart or diagram, is as hard to read for the same reason.
    pub fn alike(&self, other: &Contrast) -> bool {
        self.scope == other.scope
            && self.symbol == other.symbol
            && self.colour == other.colour
            && self.behind == other.behind
            && self.over == other.over
            && self.large == other.large
            && self.ratio == other.ratio
    }

    /// Whether `other` is this text, as hard to read for the same reason (of a chart's or a
    /// diagram's, whatever it says now; a symbol's, whatever stands beside it), whatever other
    /// colours it has: one that is new to it is told when it is the worst.
    pub fn same(&self, other: &Contrast) -> bool {
        if self.scope.is_some() || other.scope.is_some() {
            return self.shape == other.shape && self.alike(other);
        }
        let what = |c: &Contrast| (c.ratio, c.large, c.ratio.is_none().then(|| c.over.clone()));
        self.shape == other.shape
            && self.symbol == other.symbol
            && (self.symbol.is_some() || self.text == other.text)
            && self.colour == other.colour
            && self.behind == other.behind
            && what(self) == what(other)
    }

    pub fn to_json(&self) -> Map<String, Value> {
        let mut out = Map::new();
        out.insert("shape".into(), Value::from(self.shape.clone()));
        if !self.part.is_empty() {
            out.insert("part".into(), Value::from(self.part.clone()));
        }
        if self.of > 1 {
            out.insert("count".into(), Value::from(self.count));
        }
        if self.of > self.count {
            out.insert("of".into(), Value::from(self.of));
        }
        match &self.symbol {
            None => {
                out.insert("text".into(), Value::from(quoted(&self.text)));
            }
            Some(symbol) => {
                symbol.tell(&mut out);
                if !self.text.is_empty() {
                    out.insert("beside".into(), Value::from(quoted(&self.text)));
                }
            }
        }
        // (a chart or diagram that is not measured has no one colour)
        if !self.colour.is_empty() {
            out.insert("color".into(), Value::from(self.colour.clone()));
        }
        if self.other_colours > 0 {
            out.insert("other_colors".into(), Value::from(self.other_colours));
        }
        out.insert("behind".into(), Value::from(self.behind.clone()));
        if let Some(ratio) = self.ratio {
            out.insert("ratio".into(), Value::from(ratio));
        }
        if !self.source.is_empty() {
            out.insert("source".into(), Value::from(self.source.clone()));
        }
        out.insert("over".into(), Value::from(self.over.clone()));
        if self.large {
            out.insert("large".into(), Value::from(true));
        }
        if let Some((below, all)) = self.sampled {
            out.insert("sampled".into(), Value::from(format!("{below} of {all} cells below")));
        }
        if let Some(fix) = &self.fix {
            out.insert("fix".into(), fix.clone());
        }
        // (a chart's or a diagram's alike ones are `count`)
        if self.symbol.is_some() && self.scope.is_none() && self.count > 1 {
            out.insert("more".into(), Value::from(self.count - 1));
        }
        out
    }
}

/// What a note says where one of the `listed` entries has other colours; nothing where none has.
pub(crate) fn others_note<'c>(listed: impl IntoIterator<Item = &'c Contrast>) -> &'static str {
    if listed.into_iter().any(|c| c.other_colours > 0) {
        "; other_colors: so many more colors of the same text's words are too low: change those too"
    } else {
        ""
    }
}

/// The first [`WORDS`] words of `text`.
pub(crate) fn quoted(text: &str) -> String {
    let mut words = text.split_whitespace();
    let first = words.by_ref().take(WORDS).collect::<Vec<_>>().join(" ");
    first + if words.next().is_some() { "…" } else { "" }
}
