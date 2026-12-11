//! Owns: the writer's AutoFilter calls, each on a sheet found by name or a table part: a
//! sheet's `autoFilter` and `filterMode` ([`super::sheet`]), a table's own `autoFilter`, and
//! the hidden name `_xlnm._FilterDatabase` local to the sheet that Excel writes for a sheet's
//! filter (excel/observations/filter-excel.json); and whether any formula of the workbook
//! reads which rows are hidden (`SUBTOTAL`, `AGGREGATE`, a table's totals row), so a filter
//! hiding rows asks for a calculation on open.
//!
//! Must not: decide which rows a filter keeps ([`crate::filter`] does).

use super::calc::WORKBOOK_ORDER;
use super::nodes::{element, insert_child, places, replace_child, text_nodes};
use super::{WorkbookWriter, REL_TABLE};
use crate::address::{column_letters, quote_sheet};
use crate::filter::Criterion;
use crate::items::{descendants, is, leading_text, local};
use crate::{Area, SheetsError, SML_NS};
use ooxml_base::pystr::casefold;
use ooxml_xml::{Children, Element, Node};
use std::sync::Arc;

/// The hidden name Excel gives a sheet's filter range (ECMA-376 Part 1, 18.2.6).
pub const FILTER_DATABASE: &str = "_xlnm._FilterDatabase";
/// A table's children before which its `autoFilter` goes (ECMA-376 Part 1, 18.5.1.2).
const TABLE_AFTER: [&str; 4] = ["sortState", "tableColumns", "tableStyleInfo", "extLst"];

impl WorkbookWriter {
    /// The sheet `name`'s own `autoFilter`, if any.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`].
    pub fn auto_filter(&mut self, name: &str) -> Result<Option<Arc<Element>>, SheetsError> {
        Ok(self.opened(name)?.auto_filter())
    }

    /// The sheet `name`'s `autoFilter` set over `area` with `columns` (each column's place in
    /// the area, from 0, and its criteria), or taken out for `None`; `sheetPr filterMode` set
    /// while it has criteria, as Excel writes it. What else the filter held (`sortState`,
    /// `extLst`) is kept while the area is the same. Whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; an area off the grid.
    pub fn put_auto_filter(
        &mut self,
        name: &str,
        filter: Option<(Area, &[(u32, Criterion)])>,
    ) -> Result<bool, SheetsError> {
        let sheet = self.opened(name)?;
        let node = match filter {
            None => None,
            Some((area, columns)) => {
                let root = Arc::clone(sheet.root()?);
                Some(auto_filter_element(
                    &root,
                    sheet.auto_filter().as_deref(),
                    area,
                    columns,
                )?)
            }
        };
        let filtering = filter.is_some_and(|(_, c)| !c.is_empty());
        let put = sheet.put_auto_filter(node);
        let mode = sheet.set_filter_mode(filtering);
        Ok(put || mode)
    }

    /// The table part `part`'s `autoFilter`, if any.
    ///
    /// # Errors
    /// [`SheetsError::InvalidWrite`] where there is no such part; its XML error.
    pub fn table_auto_filter(&self, part: &str) -> Result<Option<Arc<Element>>, SheetsError> {
        let root = self.table_root(part)?.ok_or_else(|| no_table(part))?;
        let found = root.child_elements().find(|c| is(c, "autoFilter")).map(Arc::clone);
        Ok(found)
    }

    /// The table part `part`'s `autoFilter` set over `area` with `columns` (as
    /// [`WorkbookWriter::put_auto_filter`]), put before the table's columns where it has
    /// none; whether anything changed. A table keeps its filter buttons: they go only with
    /// the table's own setting, not here.
    ///
    /// # Errors
    /// [`SheetsError::InvalidWrite`] where there is no such part; its XML error.
    pub fn put_table_auto_filter(
        &mut self,
        part: &str,
        area: Area,
        columns: &[(u32, Criterion)],
    ) -> Result<bool, SheetsError> {
        let root = self.table_root(part)?.ok_or_else(|| no_table(part))?;
        let existing = places(&root, "autoFilter").next().map(|(i, e)| (i, Arc::clone(e)));
        let new = auto_filter_element(&root, existing.as_ref().map(|(_, e)| e.as_ref()), area, columns)?;
        let changed = match existing {
            Some((_, old)) if *old == new => return Ok(false),
            Some((at, _)) => replace_child(&root, at, Node::Element(Arc::new(new))),
            None => {
                let at = root
                    .children()
                    .iter()
                    .position(|n| n.as_element().is_some_and(|e| TABLE_AFTER.contains(&local(e))))
                    .unwrap_or(root.children().len());
                insert_child(&root, at, Node::Element(Arc::new(new)))
            }
        };
        self.tables.insert(part.to_owned(), Arc::new(changed));
        Ok(true)
    }

    /// The hidden name `_xlnm._FilterDatabase` local to the sheet `name` naming `area`
    /// anchored (`Stock!$A$1:$F$9`), as Excel writes it with a sheet's filter: made, or its
    /// text set; whether anything changed.
    ///
    /// # Errors
    /// [`SheetsError::NoSheet`]; an area off the grid.
    pub fn put_filter_database(&mut self, name: &str, area: Area) -> Result<bool, SheetsError> {
        let sheets: Vec<&Element> = descendants(&self.main_root, "sheet");
        let index = sheets
            .iter()
            .position(|s| s.attribute(None, "name") == Some(name))
            .ok_or_else(|| SheetsError::NoSheet(name.to_owned()))?;
        let text = format!(
            "{}!${}${}:${}${}",
            quote_sheet(name).map_err(|e| SheetsError::InvalidWrite(e.0))?,
            column_letters(area.first.column)?,
            area.first.row,
            column_letters(area.last.column)?,
            area.last.row
        );
        let index_text = index.to_string();
        let root = Arc::clone(&self.main_root);
        let holder = places(&root, "definedNames").next().map(|(i, e)| (i, Arc::clone(e)));
        let made = element(
            &root,
            "definedName",
            &[
                ("name", FILTER_DATABASE),
                ("localSheetId", &index_text),
                ("hidden", "1"),
            ],
            text_nodes(&text),
        );
        let changed = match holder {
            None => {
                let names = element(&root, "definedNames", &[], vec![Node::Element(Arc::new(made))]);
                let rank = |l: &str| WORKBOOK_ORDER.iter().position(|n| *n == l);
                let mine = rank("definedNames").unwrap_or(0);
                let at = root
                    .children()
                    .iter()
                    .position(|n| {
                        n.as_element()
                            .filter(|e| e.name().namespace() == Some(SML_NS))
                            .and_then(|e| rank(e.name().local()))
                            .is_some_and(|r| r > mine)
                    })
                    .unwrap_or(root.children().len());
                insert_child(&root, at, Node::Element(Arc::new(names)))
            }
            Some((at, names)) => {
                let found = places(&names, "definedName").find(|(_, n)| {
                    n.attribute(None, "name")
                        .is_some_and(|v| v.eq_ignore_ascii_case(FILTER_DATABASE))
                        && n.attribute(None, "localSheetId") == Some(index_text.as_str())
                });
                let names = match found {
                    Some((_, node)) if leading_text(node).as_deref() == Some(text.as_str()) => return Ok(false),
                    Some((place, node)) => {
                        let kept = node.with_children(Children::from_vec(text_nodes(&text)));
                        replace_child(&names, place, Node::Element(Arc::new(kept)))
                    }
                    None => super::nodes::append_child(&names, made),
                };
                replace_child(&root, at, Node::Element(Arc::new(names)))
            }
        };
        self.main_root = Arc::new(changed);
        self.main_changed = true;
        Ok(true)
    }

    /// Whether a formula of the workbook reads which rows are hidden: `SUBTOTAL` or
    /// `AGGREGATE` in a worksheet or a table part, or a table's totals row function (written
    /// as `SUBTOTAL`).
    ///
    /// # Errors
    /// A part's errors.
    pub fn reads_hidden_rows(&self) -> Result<bool, SheetsError> {
        let rels = self.package.relationships(&self.main)?;
        for sheet in rels.targets_of_type(super::REL_WORKSHEET) {
            if let Some(bytes) = self.package.read(sheet)? {
                if hidden_aware(&bytes) {
                    return Ok(true);
                }
            }
            for table in self.package.relationships(sheet)?.targets_of_type(REL_TABLE) {
                if let Some(bytes) = self.package.read(table)? {
                    if hidden_aware(&bytes) || totals_function(&bytes) {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }
}

fn no_table(part: &str) -> SheetsError {
    SheetsError::InvalidWrite(format!("no table part {part}"))
}

/// Whether `bytes` name `SUBTOTAL(` or `AGGREGATE(`, case aside.
fn hidden_aware(bytes: &[u8]) -> bool {
    ["SUBTOTAL", "AGGREGATE"].iter().any(|word| {
        bytes.windows(word.len()).enumerate().any(|(at, w)| {
            w.eq_ignore_ascii_case(word.as_bytes())
                && bytes.iter().skip(at + word.len()).find(|b| !b.is_ascii_whitespace()) == Some(&b'(')
        })
    })
}

/// Whether a table part gives a column a totals row function other than `custom` or `none`.
fn totals_function(bytes: &[u8]) -> bool {
    let key = b"totalsRowFunction=";
    bytes.windows(key.len()).enumerate().any(|(at, w)| {
        w == key && {
            let rest = bytes.get(at + key.len() + 1..).unwrap_or_default();
            !(rest.starts_with(b"custom") || rest.starts_with(b"none"))
        }
    })
}

/// The `autoFilter` Excel writes over `area` with `columns`, in `parent`'s namespace: a
/// `filterColumn` per column in column order, then what `old` held besides its columns
/// (`sortState`, `extLst`) where its `ref` is the same.
fn auto_filter_element(
    parent: &Element,
    old: Option<&Element>,
    area: Area,
    columns: &[(u32, Criterion)],
) -> Result<Element, SheetsError> {
    let reference = area.reference()?;
    let mut sorted: Vec<&(u32, Criterion)> = columns.iter().collect();
    sorted.sort_by_key(|(at, _)| *at);
    let mut children: Vec<Node> = sorted
        .into_iter()
        .map(|(at, criterion)| Node::Element(Arc::new(column_element(parent, *at, criterion))))
        .collect();
    if let Some(old) = old.filter(|o| o.attribute(None, "ref") == Some(reference.as_str())) {
        children.extend(
            old.children()
                .iter()
                .filter(|n| n.as_element().is_some_and(|e| !is(e, "filterColumn")))
                .cloned(),
        );
    }
    Ok(element(parent, "autoFilter", &[("ref", &reference)], children))
}

/// One column's `filterColumn` (`colId` its place from 0): a value list as `filters` (the
/// texts sorted as text, `blank="1"`, the days as `dateGroupItem`), a comparison as
/// `customFilters` (`and="1"` for both).
fn column_element(parent: &Element, at: u32, criterion: &Criterion) -> Element {
    let inner = match criterion {
        Criterion::Values { texts, blanks, days } => {
            let mut texts = texts.clone();
            texts.sort_by(|a, b| casefold(a).cmp(&casefold(b)).then_with(|| a.cmp(b)));
            let mut nodes: Vec<Node> = texts
                .iter()
                .map(|t| Node::Element(Arc::new(element(parent, "filter", &[("val", t)], Vec::new()))))
                .collect();
            let mut days = days.clone();
            days.sort();
            for day in days {
                let (y, m, d) = (day.year.to_string(), day.month.to_string(), day.day.to_string());
                nodes.push(Node::Element(Arc::new(element(
                    parent,
                    "dateGroupItem",
                    &[("year", &y), ("month", &m), ("day", &d), ("dateTimeGrouping", "day")],
                    Vec::new(),
                ))));
            }
            let attrs: &[(&str, &str)] = if *blanks { &[("blank", "1")] } else { &[] };
            element(parent, "filters", attrs, nodes)
        }
        Criterion::Custom { first, second, or } => {
            let one = |c: &crate::filter::Condition| {
                let (operator, val) = c.written();
                let mut attrs: Vec<(&str, &str)> = Vec::new();
                if let Some(op) = operator {
                    attrs.push(("operator", op));
                }
                attrs.push(("val", &val));
                Node::Element(Arc::new(element(parent, "customFilter", &attrs, Vec::new())))
            };
            let mut nodes = vec![one(first)];
            if let Some(second) = second {
                nodes.push(one(second));
            }
            let attrs: &[(&str, &str)] = if second.is_some() && !*or { &[("and", "1")] } else { &[] };
            element(parent, "customFilters", attrs, nodes)
        }
    };
    let id = at.to_string();
    element(
        parent,
        "filterColumn",
        &[("colId", &id)],
        vec![Node::Element(Arc::new(inner))],
    )
}
