//! Owns: how a shape's text is formatted, as a record of its sample keeps it ([`Texts`], beside
//! [`crate::sample_colours`]'s colours): per body ([`Body`]) its frame's settings, and per
//! paragraph its own, its runs' and its end's; a table's per cell, with the cell's margins and
//! anchor. By it `ppt_follow_sample` tells a size the sample's revision changed from one the
//! copy set itself.
//!
//! **A format** ([`Format`]) is what is stated, by name: an attribute's (`sz`, `b`, `algn`,
//! `lIns`) or a child's ([`slot`]: `latin`, `lnSpc`, `bu`, `fit`, `fill`), the children that
//! stand for each other under one name. A value is short words, or a digest of anything else,
//! taken whole. A run's language and links are its text's, not its format's: left out. So are
//! an autofit's scale, and what a typeface's name already says (its panose, pitch and charset).
//!
//! **As kept**: each format once per record, the bodies as their numbers. Never a text.
//!
//! Must not: decide what follows (the tool does).

use crate::sample_colours::{colour, digest, resolved, table_in, FILLS};
use crate::touched::canonical;
use ooxml_opc::Package;
use ooxml_xml::view::{attr, child, children, local};
use ooxml_xml::Element;
use serde_json::Value;
use std::collections::BTreeMap;

/// What a paragraph holds as its text: runs, breaks and fields.
pub const TEXT_ITEMS: [&str; 3] = ["r", "br", "fld"];
/// A run's attributes that belong to its text, not to the design.
pub const OWN_ATTRIBUTES: [&str; 7] = ["lang", "altLang", "dirty", "err", "smtClean", "smtId", "noProof"];
/// A run's children that belong to its text.
pub const OWN_CHILDREN: [&str; 2] = ["hlinkClick", "hlinkMouseOver"];
/// A cell's own settings that lay out its text.
const CELL: [&str; 7] = ["marL", "marR", "marT", "marB", "anchor", "anchorCtr", "vert"];
/// The longest value kept as words.
const WORDS: usize = 32;

/// The name a child `name` of a run's, a paragraph's or a frame's properties is weighed under:
/// one for the children that stand for each other.
#[must_use]
pub fn slot(name: &str) -> &str {
    match name {
        "noAutofit" | "normAutofit" | "spAutoFit" => "fit",
        "buNone" | "buAutoNum" | "buChar" | "buBlip" | "buFont" | "buFontTx" => "bu",
        "buClr" | "buClrTx" => "buClr",
        "buSzTx" | "buSzPct" | "buSzPts" => "buSz",
        "uLn" | "uLnTx" => "uLn",
        "uFill" | "uFillTx" => "uFill",
        "effectLst" | "effectDag" => "effects",
        "sp3d" | "flatTx" => "sp3d",
        name if FILLS.contains(&name) => "fill",
        name => name,
    }
}

/// What a run, a paragraph or a frame states of its format (the module's names).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Format(BTreeMap<String, String>);

/// An element without a grandchild in words: `spcPct 150000`.
fn words(element: &Element) -> String {
    let mut out = local(element).to_owned();
    for a in element.attributes() {
        out.push(' ');
        out.push_str(&a.value);
    }
    out
}

/// What the child `element` states.
fn stated(element: &Element, at: (&Package, &str)) -> String {
    let name = local(element);
    let mut inner = element.child_elements();
    match (slot(name), inner.next(), inner.next()) {
        ("fit", ..) => name.to_owned(),
        ("latin" | "ea" | "cs" | "sym", ..) => attr(element, "typeface").unwrap_or_default().to_owned(),
        ("lnSpc" | "spcBef" | "spcAft", Some(only), None) => words(only),
        (_, None, _) => words(element),
        _ => format!("~{}", digest(canonical(&resolved(element, at)).as_bytes())),
    }
}

impl Format {
    /// What `holder` (`a:rPr`, `a:pPr`, `a:bodyPr`, ...) of the part `at` states.
    fn of(holder: Option<&Element>, at: (&Package, &str)) -> Format {
        let mut out = Format::default();
        let Some(holder) = holder else { return out };
        for a in holder.attributes().iter().filter(|a| a.name.namespace().is_none()) {
            let name = a.name.local();
            if !OWN_ATTRIBUTES.contains(&name) {
                let value = match (name, &*a.value) {
                    ("b" | "i", "true") => "1",
                    ("b" | "i", "false") => "0",
                    (_, value) => value,
                };
                out.put(name, value);
            }
        }
        let mut found: BTreeMap<&str, String> = BTreeMap::new();
        for element in holder.child_elements().filter(|c| !OWN_CHILDREN.contains(&local(c))) {
            let slot = slot(local(element));
            let held = found.entry(slot).or_default();
            if !held.is_empty() {
                held.push(' ');
            }
            match slot {
                "fill" => held.push_str(&colour(Some(holder), at)),
                _ => held.push_str(&stated(element, at)),
            }
        }
        for (name, value) in found {
            out.put(name, &value);
        }
        out
    }

    fn put(&mut self, name: &str, value: &str) {
        let plain = value.len() <= WORDS && !value.contains([';', '=']);
        let value = match plain {
            true => value.to_owned(),
            false => format!("~{}", digest(value.as_bytes())),
        };
        if !value.is_empty() {
            self.0.insert(name.to_owned(), value);
        }
    }

    /// What is stated as `name`, empty where nothing.
    #[must_use]
    pub fn get(&self, name: &str) -> &str {
        self.0.get(name).map_or("", String::as_str)
    }

    /// The names something is stated of.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.0.keys().map(String::as_str)
    }

    fn kept(&self) -> String {
        let each: Vec<String> = self.0.iter().map(|(n, v)| format!("{n}={v}")).collect();
        each.join(";")
    }

    fn parse(text: &str) -> Option<Format> {
        let pairs = text.split(';').filter(|p| !p.is_empty());
        let pairs = pairs.map(|p| p.split_once('=').map(|(n, v)| (n.to_owned(), v.to_owned())));
        pairs.collect::<Option<_>>().map(Format)
    }
}

/// A paragraph's formats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Paragraph {
    /// Its own.
    pub format: Format,
    /// Its runs', breaks' and fields'.
    pub runs: Vec<Format>,
    /// Its end's.
    pub end: Format,
}

impl Paragraph {
    /// Its level, as stated.
    #[must_use]
    pub fn level(&self) -> &str {
        match self.format.get("lvl") {
            "" => "0",
            level => level,
        }
    }
}

/// A text body's formats.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Body {
    /// A table cell's margins and anchor.
    pub cell: Format,
    /// Its frame's settings, its list style as `list`, whole.
    pub frame: Format,
    /// Its paragraphs.
    pub paragraphs: Vec<Paragraph>,
}

impl Body {
    fn of(body: &Element, cell: Option<&Element>, at: (&Package, &str)) -> Body {
        let mut frame = Format::of(child(body, "bodyPr"), at);
        if let Some(list) = child(body, "lstStyle").filter(|l| l.child_elements().next().is_some()) {
            let whole = digest(canonical(&resolved(list, at)).as_bytes());
            frame.put("list", &format!("~{whole}"));
        }
        let mut cell = Format::of(cell, at);
        cell.0.retain(|name, _| CELL.contains(&name.as_str()));
        let paragraph = |p: &Element| Paragraph {
            format: Format::of(child(p, "pPr"), at),
            runs: p
                .child_elements()
                .filter(|c| TEXT_ITEMS.contains(&local(c)))
                .map(|run| Format::of(child(run, "rPr"), at))
                .collect(),
            end: Format::of(child(p, "endParaRPr"), at),
        };
        Body {
            cell,
            frame,
            paragraphs: children(body, "p").map(paragraph).collect(),
        }
    }

    /// Whether `other` has as many paragraphs, each of as many runs and at the same level.
    #[must_use]
    pub fn is_laid_out_as(&self, other: &Body) -> bool {
        let grid = |b: &Body| -> Vec<(String, usize)> {
            b.paragraphs
                .iter()
                .map(|p| (p.level().to_owned(), p.runs.len()))
                .collect()
        };
        grid(self) == grid(other)
    }

    fn formats(&self) -> impl Iterator<Item = &Format> {
        let inner = self.paragraphs.iter();
        let inner = inner.flat_map(|p| std::iter::once(&p.format).chain(&p.runs).chain([&p.end]));
        [&self.cell, &self.frame].into_iter().chain(inner)
    }

    /// As kept: `cell|frame|paragraph:run.run/end,...`, each a number in `formats`, nothing for
    /// a format that states nothing.
    fn kept(&self, formats: &mut Vec<String>) -> Value {
        let mut number = |format: &Format| {
            let text = format.kept();
            if text.is_empty() {
                return text;
            }
            let at = formats.iter().position(|f| *f == text).unwrap_or_else(|| {
                formats.push(text);
                formats.len() - 1
            });
            at.to_string()
        };
        let head = format!("{}|{}|", number(&self.cell), number(&self.frame));
        let paragraphs = self.paragraphs.iter().map(|p| {
            let format = number(&p.format);
            let runs: Vec<String> = p.runs.iter().map(&mut number).collect();
            // (no run is not one run that states nothing)
            let runs = if runs.is_empty() {
                "-".to_owned()
            } else {
                runs.join(".")
            };
            format!("{format}:{runs}/{}", number(&p.end))
        });
        let paragraphs: Vec<String> = paragraphs.collect();
        Value::from(head + &paragraphs.join(","))
    }

    fn parse(value: &Value, formats: &[Format]) -> Option<Body> {
        let format = |text: &str| match text {
            "" => Some(Format::default()),
            text => formats.get(text.parse::<usize>().ok()?).cloned(),
        };
        let mut parts = value.as_str()?.splitn(3, '|');
        let (cell, frame) = (format(parts.next()?)?, format(parts.next()?)?);
        let paragraph = |text: &str| {
            let (own, rest) = text.split_once(':')?;
            let (runs, end) = rest.split_once('/')?;
            let runs = runs.split('.').filter(|r| *r != "-");
            Some(Paragraph {
                format: format(own)?,
                runs: runs.map(format).collect::<Option<_>>()?,
                end: format(end)?,
            })
        };
        let paragraphs = parts.next()?.split(',').filter(|p| !p.is_empty());
        Some(Body {
            cell,
            frame,
            paragraphs: paragraphs.map(paragraph).collect::<Option<_>>()?,
        })
    }
}

/// A shape's text, or a table's, cell by cell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Texts {
    /// A shape's.
    Shape(Body),
    /// A table's rows of cells.
    Table(Vec<Vec<Body>>),
}

impl Texts {
    /// How the text of `shape`, `part` of `package` the part it is in, is formatted; `None`
    /// where it has no text body.
    #[must_use]
    pub fn of(shape: &Element, package: &Package, part: &str) -> Option<Texts> {
        let at = (package, part);
        if let Some(table) = table_in(shape) {
            let cell = |cell: &Element| match child(cell, "txBody") {
                Some(body) => Body::of(body, child(cell, "tcPr"), at),
                None => Body::default(),
            };
            let rows = children(table, "tr").map(|row| children(row, "tc").map(cell).collect());
            return Some(Texts::Table(rows.collect()));
        }
        child(shape, "txBody").map(|body| Texts::Shape(Body::of(body, None, at)))
    }

    /// The body of the cell at `place` (row and column), or the shape's.
    #[must_use]
    pub fn body(&self, place: Option<(usize, usize)>) -> Option<&Body> {
        match (self, place) {
            (Texts::Shape(body), None) => Some(body),
            (Texts::Table(rows), Some((row, column))) => rows.get(row)?.get(column),
            _ => None,
        }
    }

    /// Whether two tables have as many rows and columns (two other shapes always do).
    #[must_use]
    pub fn has_grid_of(&self, other: &Texts) -> bool {
        let grid = |t: &Texts| match t {
            Texts::Table(rows) => Some(rows.iter().map(Vec::len).collect::<Vec<_>>()),
            Texts::Shape(_) => None,
        };
        grid(self) == grid(other)
    }

    /// Whether it states a format of its text's or its frame's.
    pub(crate) fn states(&self) -> bool {
        let states = |body: &Body| body.formats().any(|f| !f.0.is_empty());
        match self {
            Texts::Shape(body) => states(body),
            Texts::Table(rows) => rows.iter().flatten().any(states),
        }
    }

    /// As kept, its formats among `formats`.
    pub(crate) fn kept(&self, formats: &mut Vec<String>) -> Value {
        match self {
            Texts::Shape(body) => body.kept(formats),
            Texts::Table(rows) => rows
                .iter()
                .map(|row| row.iter().map(|body| body.kept(formats)).collect::<Value>())
                .collect(),
        }
    }

    /// What `value` keeps, its formats those of `formats` ([`formats_of`]).
    pub(crate) fn parse(value: &Value, formats: &[Format]) -> Option<Texts> {
        let Some(rows) = value.as_array() else {
            return Body::parse(value, formats).map(Texts::Shape);
        };
        let row = |row: &Value| row.as_array()?.iter().map(|b| Body::parse(b, formats)).collect();
        rows.iter().map(row).collect::<Option<_>>().map(Texts::Table)
    }
}

/// The formats a record keeps as `value`.
pub(crate) fn formats_of(value: &Value) -> Option<Vec<Format>> {
    value.as_array()?.iter().map(|f| Format::parse(f.as_str()?)).collect()
}
