//! Owns: a workbook's cell formats as a writer changes them (ooxml-edit's
//! `sheets/styles.py`, `Styles`): a cell format's font, whether it wraps its text, and the
//! format that is one with only its number format or its wrapping changed
//! ([`StyleSheet::with_number_format`], [`StyleSheet::with_wrap_text`]) -- an identical
//! existing `xf` (and `numFmt`) reused, else one appended to `cellXfs` (a code to
//! `numFmts`, from id 164), the lists' `count` kept true. Nothing that exists is changed or
//! reordered.
//!
//! Must not: read a format's code as a date or a number (the reader's `Styles` does).

use super::nodes::{append_child, element, insert_child, places, with_attr};
use crate::SheetsError;
use ooxml_xml::{Element, Node};
use std::collections::HashMap;
use std::sync::Arc;

/// Ids from here on are free for a workbook's own formats, clear of every built-in id.
const FIRST_CUSTOM_ID: i64 = 164;

/// A number format to give a cell format: a built-in id, or a format code.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum NumberFormatRef {
    /// A built-in `numFmtId` (ECMA-376 Part 1, 18.8.30).
    Id(u32),
    /// A format code, found among the workbook's own formats or added.
    Code(String),
}

/// The cell formats of one `styles.xml`, as written so far.
#[derive(Debug, Clone)]
pub(crate) struct StyleSheet {
    pub(crate) part: String,
    pub(crate) root: Arc<Element>,
    pub(crate) changed: bool,
    /// Each distinct `xf`'s first index, built at the first lookup.
    index: Option<HashMap<Vec<u8>, u32>>,
    /// Each format derived so far from a cell format ([`StyleSheet::with_number_format`],
    /// [`StyleSheet::with_wrap_text`]): valid while the root is [`StyleSheet::derived_on`],
    /// as this sheet's own derivations only append (a write of the same date into every row
    /// of a block derives its format once).
    derivations: HashMap<(u32, Derivation), u32>,
    /// The root as the last derivation left it.
    derived_on: Option<Arc<Element>>,
}

/// What a cell format is derived with.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
enum Derivation {
    NumberFormat(NumberFormatRef),
    Wrap,
}

impl StyleSheet {
    pub(crate) fn new(part: String, root: Arc<Element>) -> StyleSheet {
        StyleSheet {
            part,
            root,
            changed: false,
            index: None,
            derivations: HashMap::new(),
            derived_on: None,
        }
    }

    pub(super) fn container<'a>(&'a self, local: &'a str) -> Option<(usize, &'a Arc<Element>)> {
        places(&self.root, local).next()
    }

    pub(super) fn xfs(&self) -> Vec<&Arc<Element>> {
        self.container("cellXfs")
            .map(|(_, c)| places(c, "xf").map(|(_, x)| x).collect())
            .unwrap_or_default()
    }

    /// Whether each cell format locks its cells (on a protected sheet).
    pub(crate) fn locked(&self) -> super::Locked {
        super::Locked::of(self.xfs().into_iter().map(AsRef::as_ref))
    }

    /// How many cell formats there are.
    pub(crate) fn count(&self) -> usize {
        self.xfs().len()
    }

    /// Cell format `index`'s font (format 0's past the end); `None` when there is none.
    pub(crate) fn font(&self, index: u32) -> Option<Arc<Element>> {
        let xfs = self.xfs();
        let xf = xfs.get(index as usize).or_else(|| xfs.first())?;
        let id: usize = xf.attribute(None, "fontId").unwrap_or("0").parse().ok()?;
        let (_, fonts) = self.container("fonts")?;
        places(fonts, "font").nth(id).map(|(_, f)| Arc::clone(f))
    }

    /// Whether cell format `index` wraps its text (`alignment wrapText`).
    pub(crate) fn wraps_text(&self, index: u32) -> bool {
        self.xfs().get(index as usize).is_some_and(|xf| {
            places(xf, "alignment").next().is_some_and(|(_, a)| {
                matches!(
                    a.attribute(None, "wrapText")
                        .map(|v| v.trim().to_lowercase())
                        .as_deref(),
                    Some("1" | "true")
                )
            })
        })
    }

    /// The cell format that is `index` with its text wrapped (`alignment wrapText="1"`,
    /// `applyAlignment="1"`): `index` itself when it wraps already, an identical one, or one
    /// appended. Measured: a line break shows only in a cell whose format wraps its text.
    pub(crate) fn with_wrap_text(&mut self, index: u32) -> Result<u32, SheetsError> {
        self.derive(index, Derivation::Wrap, Self::wrapped)
    }

    fn wrapped(&mut self, index: u32) -> Result<u32, SheetsError> {
        let base = self.base(index)?;
        if self.wraps_text(index) {
            return Ok(index);
        }
        let wanted = match places(&base, "alignment").next() {
            Some((at, alignment)) => super::nodes::replace_child(
                &base,
                at,
                Node::Element(Arc::new(with_attr(alignment, "wrapText", "1"))),
            ),
            // alignment is the first child of xf (18.8.45)
            None => insert_child(
                &base,
                0,
                Node::Element(Arc::new(element(&base, "alignment", &[("wrapText", "1")], Vec::new()))),
            ),
        };
        Ok(self.derived(with_attr(&wanted, "applyAlignment", "1")))
    }

    /// The cell format that is `index` with the number format `format` and everything else
    /// the same: `index` itself when it has it, an identical one, or one appended.
    pub(crate) fn with_number_format(&mut self, index: u32, format: &NumberFormatRef) -> Result<u32, SheetsError> {
        let derivation = Derivation::NumberFormat(format.clone());
        self.derive(index, derivation, |sheet, index| sheet.numbered(index, format))
    }

    /// The format `index` derived with `derivation` by `make`, made once while the root is
    /// the one it was made on (or one this sheet's own derivations grew from it).
    fn derive(
        &mut self,
        index: u32,
        derivation: Derivation,
        make: impl FnOnce(&mut Self, u32) -> Result<u32, SheetsError>,
    ) -> Result<u32, SheetsError> {
        if !self.derived_on.as_ref().is_some_and(|r| Arc::ptr_eq(r, &self.root)) {
            self.derivations.clear();
        }
        if let Some(&found) = self.derivations.get(&(index, derivation.clone())) {
            return Ok(found);
        }
        let found = make(self, index)?;
        self.derived_on = Some(Arc::clone(&self.root));
        self.derivations.insert((index, derivation), found);
        Ok(found)
    }

    fn numbered(&mut self, index: u32, format: &NumberFormatRef) -> Result<u32, SheetsError> {
        let base = self.base(index)?;
        let number = match format {
            NumberFormatRef::Id(id) => i64::from(*id),
            NumberFormatRef::Code(code) => self.code_id(code)?,
        };
        if base.attribute(None, "numFmtId").unwrap_or("0") == number.to_string() {
            return Ok(index);
        }
        let mut wanted = with_attr(&base, "numFmtId", &number.to_string());
        if number != 0 {
            wanted = with_attr(&wanted, "applyNumberFormat", "1");
        }
        Ok(self.derived(wanted))
    }

    fn base(&self, index: u32) -> Result<Element, SheetsError> {
        let xfs = self.xfs();
        xfs.get(index as usize)
            .map(|x| (***x).clone())
            .ok_or(SheetsError::NoCellFormat {
                index,
                count: xfs.len(),
            })
    }

    /// `wanted`'s index: an identical format's, or its own once appended to `cellXfs`.
    pub(super) fn derived(&mut self, wanted: Element) -> u32 {
        let wanted_key = key(&wanted);
        if self.index.is_none() {
            let mut index = HashMap::new();
            for (at, xf) in self.xfs().into_iter().enumerate() {
                index.entry(key(xf)).or_insert(u32::try_from(at).unwrap_or(u32::MAX));
            }
            self.index = Some(index);
        }
        if let Some(&found) = self.index.as_ref().and_then(|i| i.get(&wanted_key)) {
            return found;
        }
        let Some((at, container)) = self.container("cellXfs") else {
            return 0; // base() found a cellXfs
        };
        let last = places(container, "xf").last().map(|(at, _)| at);
        let place = last.map_or(container.children().len(), |l| l + 1);
        let grown = insert_child(container, place, Node::Element(Arc::new(wanted)));
        let grown = counted(&grown, "xf", false);
        let position = u32::try_from(places(&grown, "xf").count() - 1).unwrap_or(u32::MAX);
        self.root = Arc::new(super::nodes::replace_child(
            &self.root,
            at,
            Node::Element(Arc::new(grown)),
        ));
        self.changed = true;
        if let Some(index) = self.index.as_mut() {
            index.insert(wanted_key, position);
        }
        position
    }

    /// The id of the workbook's own format `code`, added when it has none.
    fn code_id(&mut self, code: &str) -> Result<i64, SheetsError> {
        if code.is_empty() {
            return Err(SheetsError::InvalidWrite("a format code needs text".to_owned()));
        }
        let found = self.container("numFmts");
        let mut highest = FIRST_CUSTOM_ID - 1;
        if let Some((_, container)) = found {
            // each id's first code, in the order of the file (0.1's `_codes`)
            let mut first: Vec<(i64, &str)> = Vec::new();
            for (_, node) in places(container, "numFmt") {
                let id = node
                    .attribute(None, "numFmtId")
                    .filter(|v| v.bytes().all(|b| b.is_ascii_digit()));
                if let Some(id) = id.and_then(|v| v.parse::<i64>().ok()) {
                    if !first.iter().any(|(k, _)| *k == id) {
                        first.push((id, node.attribute(None, "formatCode").unwrap_or_default()));
                    }
                    highest = highest.max(id);
                }
            }
            if let Some((id, _)) = first.iter().find(|(_, c)| *c == code) {
                return Ok(*id);
            }
        }
        let number = highest + 1;
        let node = element(
            &self.root,
            "numFmt",
            &[("numFmtId", &number.to_string()), ("formatCode", code)],
            Vec::new(),
        );
        self.root = Arc::new(match found {
            Some((at, container)) => {
                let grown = counted(&append_child(container, node), "numFmt", false);
                super::nodes::replace_child(&self.root, at, Node::Element(Arc::new(grown)))
            }
            None => {
                // numFmts is the first child of styleSheet (18.8.39)
                let container = element(&self.root, "numFmts", &[], vec![Node::Element(Arc::new(node))]);
                insert_child(
                    &self.root,
                    0,
                    Node::Element(Arc::new(counted(&container, "numFmt", true))),
                )
            }
        });
        self.changed = true;
        Ok(number)
    }
}

/// `container` with its `count` true where it states one, or where it was made here.
fn counted(container: &Element, local: &str, made: bool) -> Element {
    if container.attribute(None, "count").is_none() && !made {
        return container.clone();
    }
    with_attr(container, "count", &places(container, local).count().to_string())
}

/// A cell format's identity: its attributes in any order, and its children.
fn key(xf: &Element) -> Vec<u8> {
    let mut attributes: Vec<(String, String)> = xf
        .attributes()
        .iter()
        .map(|a| (format!("{:?}", a.name), a.value.to_string()))
        .collect();
    attributes.sort();
    let mut out = format!("{attributes:?}").into_bytes();
    for child in xf.children().iter() {
        match child.as_element() {
            Some(e) => out.extend(e.write()),
            None => out.extend(format!("{child:?}").into_bytes()),
        }
    }
    out
}
