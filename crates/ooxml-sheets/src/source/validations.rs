//! Owns: a sheet's data-validation rules, inspected (xlsx-agent 0.1.43's `validations.py`,
//! `inspect`): what each rule allows and where a list takes its values from, without
//! evaluating the rule ([`ValidationRule`], [`TableReading::validations`]).
//!
//! A rule's type, operator (`between` when the file gives none, for a type that compares),
//! `allowBlank` and cells; the standard rules first, then the `x14` ones. A list's source is
//! read from its first formula's tokens ([`crate::formula`]): `inline` (one string literal,
//! its items split at the commas), `range` (one reference), `name` (one defined name, the
//! sheet's own first, followed through a name that is another name), `table` (one structured
//! reference to a table's column), `indirect`, `offset` or `formula` (never resolved, with
//! the references and names the formula `uses`), `external` (never followed). A resolved
//! list counts its values (blanks aside, at most [`ALLOWED_CAP`] read; `cut` past it); a
//! range over cells hidden from the model, or on a withheld sheet, is not read. A formula
//! among its cells gives the value every read gives ([`Serving`]).
//!
//! Must not: evaluate a rule's formula, or give a rule's formulas or values anywhere but a result
//! that asked for them.

use super::{Regions, SourceError, TableReading, Uncalculable, Uncalculated};
use crate::address::{quote_sheet, RangeAddress, SheetRef, Span};
use crate::book::{DefinedName, SheetEntry};
use crate::calculated::Serving;
use crate::cells::{read_area, CellData, Validation, ValueType};
use crate::{Area, Cell, Workbook};
use ooxml_base::pystr::casefold;
use ooxml_formula::{tokens, Token, TokenKind};
use std::cell::RefCell;
use std::collections::HashMap;

/// The types that compare a value with one or two bounds (and so have an operator).
const COMPARING: [&str; 5] = ["whole", "decimal", "date", "time", "textLength"];
/// How many names a list's source is followed through.
const NAME_DEPTH: usize = 8;
/// The most values of a list read (0.1's `profile.ALLOWED_CAP`).
pub const ALLOWED_CAP: usize = 1000;

/// Where a list takes its values from, as inspected.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct ListSource {
    /// `inline`, `range`, `name`, `table`, `indirect`, `offset`, `formula` or `external`.
    pub source: &'static str,
    /// Whether its values are known without evaluating anything.
    pub resolved: bool,
    /// Why not, when not.
    pub reason: Option<String>,
    /// Where its values are, an address.
    pub range: Option<String>,
    /// The defined name it went through.
    pub name: Option<String>,
    /// How many values it allows, when resolved.
    pub count: Option<usize>,
    /// Whether more than [`ALLOWED_CAP`] were there.
    pub cut: bool,
    /// The references and names a formula holds, as written.
    pub uses: Vec<String>,
    /// Its values, for a program only.
    pub values: Vec<CellData>,
    /// Why formula cells among them are not calculated.
    pub uncalculated: Uncalculated,
}

/// One data-validation rule, inspected (see the module's notes).
#[derive(Debug, Clone, PartialEq)]
pub struct ValidationRule {
    /// The sheet as an address writes it.
    pub sheet: String,
    /// Its place among the sheet's rules (from 0, standard rules first).
    pub index: usize,
    /// As the sheet writes it.
    pub rule: Validation,
    /// The operator (`between` when the file gives none) for a type that compares.
    pub operator: Option<String>,
    /// The ranges it covers, as written.
    pub cells: Vec<String>,
    /// A list's source.
    pub list: Option<ListSource>,
}

impl TableReading<'_> {
    /// The data-validation rules of `sheet`, inspected (see the module's notes), each list's
    /// values read once.
    ///
    /// # Errors
    /// A sheet's or a part's XML error; the call was cancelled.
    pub fn validations(&self, sheet: &SheetEntry) -> Result<Vec<ValidationRule>, SourceError> {
        let (workbook, cache) = (self.reading.workbook, self.reading.cache);
        if sheet.part.is_none() || !matches!(sheet.kind.as_deref(), Some("worksheet" | "macrosheet" | "dialogsheet")) {
            return Ok(Vec::new());
        }
        // the rules sit outside `sheetData`: no cell read for them where the sheet is held as rows
        let facts = cache.facts_outside(workbook, sheet, self.settings)?;
        let ordered = facts
            .validations
            .iter()
            .filter(|r| !r.x14)
            .chain(facts.validations.iter().filter(|r| r.x14));
        let names = self.reading.regions.names(workbook)?;
        let inspect = Inspect {
            on: *self,
            serving: RefCell::new(self.serving()),
            regions: self.reading.regions,
            workbook,
            names: &names,
        };
        let mut out = Vec::new();
        for (index, rule) in ordered.enumerate() {
            let kind = rule.kind.as_str();
            let operator = COMPARING
                .contains(&kind)
                .then(|| rule.operator.clone().unwrap_or_else(|| "between".to_owned()));
            let cells = if rule.sqref.is_empty() {
                rule.areas.iter().map(|a| reference(*a)).collect()
            } else {
                rule.sqref.split_whitespace().map(str::to_owned).collect()
            };
            let list = if kind == "list" {
                Some(inspect.source(&sheet.name, rule.formula1.as_deref())?)
            } else {
                None
            };
            out.push(ValidationRule {
                sheet: sheet.written(),
                index,
                rule: rule.clone(),
                operator,
                cells,
                list,
            });
        }
        Ok(out)
    }
}

/// An area as a rule's cells write it: `C10`, `C10:C200`.
fn reference(area: Area) -> String {
    crate::address::format_range("x", Some(area), Span::Cells)
        .split_once('!')
        .map_or_else(String::new, |(_, cells)| cells.to_owned())
}

/// What a list's source is read with.
struct Inspect<'a> {
    regions: &'a Regions,
    workbook: &'a Workbook,
    on: TableReading<'a>,
    /// The lists' calculation, within one read's limits.
    serving: RefCell<Serving<'a>>,
    /// The defined names the workbook shows.
    names: &'a [DefinedName],
}

/// An unresolved list's source.
fn unresolved(source: &'static str, reason: &str) -> ListSource {
    ListSource {
        source,
        resolved: false,
        reason: Some(reason.to_owned()),
        ..ListSource::default()
    }
}

/// A formula's tokens, its whitespace left out; `None` when it cannot be read.
fn meaningful(text: &str) -> Option<Vec<Token>> {
    tokens(text).ok().map(|found| {
        found
            .into_iter()
            .filter(|t| !(t.kind == TokenKind::Other && t.text.trim().is_empty()))
            .collect()
    })
}

/// `text` without its `=` and the spaces around.
fn body(text: &str) -> &str {
    let text = text.trim();
    text.strip_prefix('=').map_or(text, str::trim_start)
}

impl Inspect<'_> {
    /// The source of a list on `sheet` whose first formula is `formula`.
    fn source(&self, sheet: &str, formula: Option<&str>) -> Result<ListSource, SourceError> {
        let text = body(formula.unwrap_or_default());
        if text.is_empty() {
            return Ok(unresolved("formula", "formula"));
        }
        let Some(found) = meaningful(text) else {
            return Ok(unresolved("formula", "formula"));
        };
        if let [token] = found.as_slice() {
            match token.kind {
                TokenKind::String => {
                    if let Some(items) = literal(&token.text) {
                        let values: Vec<CellData> = self
                            .workbook
                            .redacted(&items)
                            .split(',')
                            .map(|v| CellData::Text(v.to_owned()))
                            .collect();
                        return Ok(ListSource {
                            source: "inline",
                            resolved: true,
                            count: Some(values.len()),
                            values,
                            ..ListSource::default()
                        });
                    }
                }
                TokenKind::Ref if token.book => return Ok(unresolved("external", "external")),
                TokenKind::Ref => return self.range(sheet, &token.text, "range", None),
                TokenKind::Name => return self.name(sheet, &token.text),
                TokenKind::Structured => return self.table(&token.text),
                _ => {}
            }
        }
        Ok(dynamic(&found))
    }

    /// A list's range given as `text` on `sheet`.
    fn range(
        &self,
        sheet: &str,
        text: &str,
        source: &'static str,
        name: Option<&str>,
    ) -> Result<ListSource, SourceError> {
        let written = if text.contains('!') {
            text.to_owned()
        } else {
            format!("{}!{text}", quote_sheet(sheet).unwrap_or_else(|_| sheet.to_owned()))
        };
        let mut found = crate::book::range_of(&written, &sheet_names(self.workbook.sheets())).map_err(|r| r.as_str());
        if let Ok(target) = &found {
            if matches!(target.sheet(), SheetRef::Name(on) if self.regions.sheet_withheld(on)) {
                found = Err("withheld");
            }
        }
        match found {
            Ok(target) => self.read(&target, source, name),
            Err(reason) => Ok(ListSource {
                name: name.map(str::to_owned),
                ..unresolved(source, reason)
            }),
        }
    }

    /// The values of `target`, blanks aside, at most [`ALLOWED_CAP`].
    fn read(&self, target: &RangeAddress, source: &'static str, name: Option<&str>) -> Result<ListSource, SourceError> {
        let mut out = ListSource {
            source,
            range: Some(target.to_string()),
            name: name.map(str::to_owned),
            ..ListSource::default()
        };
        let Ok(sheet) = self.regions.sheet_of(self.workbook, target.sheet()) else {
            return self.values(out, None);
        };
        let area = target.area();
        if self
            .regions
            .withheld(&sheet.name)
            .iter()
            .any(|a| super::regions::meet(*a, area))
        {
            out.reason = Some("withheld".to_owned());
            return Ok(out);
        }
        self.values(out, Some((sheet, area)))
    }

    /// `out` resolved, with the values of `area` on `sheet` (none without a sheet).
    fn values(&self, mut out: ListSource, place: Option<(&SheetEntry, Area)>) -> Result<ListSource, SourceError> {
        out.resolved = true;
        if let Some((sheet, area)) = place {
            let listed = list_values(&self.on, &mut self.serving.borrow_mut(), sheet, area)?;
            (out.values, out.cut, out.uncalculated) = (listed.values, listed.cut, listed.uncalculated);
        }
        out.count = Some(out.values.len());
        Ok(out)
    }

    /// A list's source given as a defined name, followed.
    fn name(&self, sheet: &str, text: &str) -> Result<ListSource, SourceError> {
        let (mut sheet, mut text) = (sheet.to_owned(), text.to_owned());
        let mut first: Option<String> = None;
        for _ in 0..NAME_DEPTH {
            let Some(defined) = self.lookup(&sheet, &text) else {
                return Ok(ListSource {
                    name: first,
                    ..unresolved("name", "unknown_name")
                });
            };
            let first = first.get_or_insert_with(|| defined.name.clone()).clone();
            let named = |out: ListSource| ListSource {
                name: Some(first.clone()),
                ..out
            };
            match &defined.range {
                Ok(range) => {
                    if matches!(range.sheet(), SheetRef::Name(on) if self.regions.sheet_withheld(on)) {
                        return Ok(named(unresolved("name", "withheld")));
                    }
                    return self.read(range, "name", Some(&first));
                }
                Err(reason) => {
                    let found = meaningful(body(&defined.formula)).unwrap_or_default();
                    match found.as_slice() {
                        [one] if one.kind == TokenKind::Name => {
                            text.clone_from(&one.text);
                            if let Some(scope) = &defined.scope {
                                sheet.clone_from(scope);
                            }
                            continue;
                        }
                        [one] if one.kind == TokenKind::Structured => {
                            let table = self.table(&one.text)?;
                            return Ok(named(ListSource {
                                source: "name",
                                ..table
                            }));
                        }
                        _ => {}
                    }
                    let mut why = reason.as_str().to_owned();
                    if why == "formula" && !found.is_empty() {
                        why = dynamic(&found).reason.unwrap_or(why);
                    }
                    return Ok(named(unresolved("name", &why)));
                }
            }
        }
        Ok(ListSource {
            name: first,
            ..unresolved("name", "formula")
        })
    }

    /// The defined name a list on `sheet` means by `text`: the sheet's own, else the
    /// workbook-wide one; `None` when none, or more than one, is.
    fn lookup(&self, sheet: &str, text: &str) -> Option<&DefinedName> {
        let folded = casefold(text);
        let sheet = casefold(sheet);
        let local: Vec<&DefinedName> = self
            .names
            .iter()
            .filter(|n| n.scope.as_deref().is_some_and(|s| casefold(s) == sheet) && casefold(&n.name) == folded)
            .collect();
        let wide: Vec<&DefinedName> = self
            .names
            .iter()
            .filter(|n| n.scope.is_none() && n.bad_scope.is_none() && casefold(&n.name) == folded)
            .collect();
        let found = if local.is_empty() { wide } else { local };
        match found.as_slice() {
            [one] => Some(one),
            _ => None,
        }
    }

    /// A structured reference to one table column's data cells, `Rates[Category]`.
    fn table(&self, text: &str) -> Result<ListSource, SourceError> {
        let (table, rest) = text.split_once('[').unwrap_or((text, ""));
        let column = rest.strip_suffix(']');
        let Some(column) = column.filter(|c| !table.is_empty() && !c.contains(['[', ']', '#', ',', ':', '\''])) else {
            return Ok(unresolved("table", "formula"));
        };
        let wanted = casefold(table.trim());
        let Some(region) = self
            .regions
            .tables()
            .find(|r| !r.name.is_empty() && casefold(&r.name) == wanted)
        else {
            return Ok(unresolved("table", "unknown_table"));
        };
        let column = casefold(column.trim());
        let offset = region
            .columns
            .iter()
            .position(|c| casefold(c) == column)
            .or_else(|| region.headers.iter().position(|h| casefold(h) == column));
        let Some(offset) = offset.and_then(|o| u32::try_from(o).ok()) else {
            return Ok(unresolved("table", "unknown_table"));
        };
        let Some(data) = region.data() else {
            return Ok(ListSource {
                source: "table",
                resolved: true,
                count: Some(0),
                ..ListSource::default()
            });
        };
        let left = region.area.first.column + offset;
        let area = Area {
            first: Cell {
                row: data.first.row,
                column: left,
            },
            last: Cell {
                row: data.last.row,
                column: left,
            },
        };
        let target = RangeAddress::new(SheetRef::Name(region.sheet.clone()), area, Span::Cells);
        match target {
            Ok(target) => self.read(&target, "table", None),
            Err(_) => Ok(unresolved("table", "formula")),
        }
    }
}

/// What a list's cells give.
#[derive(Default)]
pub(super) struct Listed {
    pub(super) values: Vec<CellData>,
    /// There were more than [`ALLOWED_CAP`].
    pub(super) cut: bool,
    pub(super) uncalculated: Uncalculated,
}

/// The values of `area` on `sheet`, in reading order, blanks aside: at most
/// [`ALLOWED_CAP`] (none on a sheet that holds no cells), a formula's the one every read gives,
/// calculated by `serving` no further than the values go.
///
/// # Errors
/// The sheet's XML error; the call was cancelled.
pub(super) fn list_values(
    on: &TableReading<'_>,
    serving: &mut Serving<'_>,
    sheet: &SheetEntry,
    area: Area,
) -> Result<Listed, SourceError> {
    let (mut out, workbook) = (Listed::default(), on.reading.workbook);
    if !sheet.holds_cells() {
        return Ok(out);
    }
    let used = on.reading.cache.facts(workbook, sheet, on.settings)?.used;
    let Some(read) = used.and_then(|u| intersect(area, u)) else {
        return Ok(out);
    };
    let cells = read_area(workbook, sheet, read, on.settings)?
        .rows
        .into_iter()
        .flatten()
        .flatten();
    let mut cells = cells.filter(|c| c.t != ValueType::Blank || Serving::wants(c));
    loop {
        let mut batch: Vec<_> = cells.by_ref().take(ALLOWED_CAP + 1).collect();
        if batch.is_empty() {
            return Ok(out);
        }
        let mut why = serving.serve(&mut batch)?.into_iter().peekable();
        for (place, cell) in batch.into_iter().enumerate() {
            let valued = cell.t != ValueType::Blank;
            if valued && out.values.len() >= ALLOWED_CAP {
                out.cut = true;
                return Ok(out);
            }
            if let Some((_, why)) = why.next_if(|(at, _)| *at == place) {
                out.uncalculated.count(Uncalculable::of(&why, &cell.address, valued));
            }
            out.values.extend(valued.then_some(cell.v));
        }
    }
}

/// A formula that is not one reference, name, literal or table column: `indirect`,
/// `offset`, `external` or `formula`, with the references and names it uses.
fn dynamic(found: &[Token]) -> ListSource {
    let calls: Vec<String> = found
        .iter()
        .filter(|t| t.kind == TokenKind::Function)
        .map(|t| {
            let upper = t.text.to_uppercase();
            upper.strip_prefix("_XLFN.").map_or(upper.clone(), str::to_owned)
        })
        .collect();
    let mut source = if calls.iter().any(|c| c == "INDIRECT") {
        "indirect"
    } else if calls.iter().any(|c| c == "OFFSET") {
        "offset"
    } else {
        "formula"
    };
    if found.iter().any(|t| t.kind == TokenKind::Ref && t.book) {
        source = "external";
    }
    let mut uses: Vec<String> = Vec::new();
    for token in found {
        if matches!(token.kind, TokenKind::Ref | TokenKind::Name | TokenKind::Structured) && !uses.contains(&token.text)
        {
            uses.push(token.text.clone());
        }
    }
    ListSource {
        uses,
        ..unresolved(source, source)
    }
}

/// A string literal's text (`""` a quote inside); `None` when it is not one.
pub(super) fn literal(text: &str) -> Option<String> {
    let inner = text.strip_prefix('"')?.strip_suffix('"')?;
    Some(inner.replace("\"\"", "\""))
}

/// Each sheet's name, folded, to its name; a sheet whose name a redaction changed by its
/// stored name too (0.1's `sheet_names`).
pub(super) fn sheet_names(sheets: &[SheetEntry]) -> HashMap<String, &str> {
    let mut out: HashMap<String, &str> = HashMap::new();
    for sheet in sheets {
        out.insert(casefold(&sheet.name), &sheet.name);
        if let Some(stored) = sheet.stored.as_deref().filter(|s| !s.is_empty()) {
            out.entry(casefold(stored)).or_insert(&sheet.name);
        }
    }
    out
}

fn intersect(one: Area, two: Area) -> Option<Area> {
    let first = Cell {
        row: one.first.row.max(two.first.row),
        column: one.first.column.max(two.first.column),
    };
    let last = Cell {
        row: one.last.row.min(two.last.row),
        column: one.last.column.min(two.last.column),
    };
    (first.row <= last.row && first.column <= last.column).then_some(Area { first, last })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cells::validations_in;

    #[test]
    fn rules_standard_and_x14_read_as_written() {
        let xml = r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:x14="http://schemas.microsoft.com/office/spreadsheetml/2009/9/main" xmlns:xm="http://schemas.microsoft.com/office/excel/2006/main"><dataValidations count="1"><dataValidation type="whole" allowBlank="1" sqref="C10:C20  E5"><formula1>1</formula1><formula2>9</formula2></dataValidation></dataValidations><extLst><ext><x14:dataValidations><x14:dataValidation type="list"><x14:formula1><xm:f>Lists!$A$2:$A$5</xm:f></x14:formula1><xm:sqref>D2:D9</xm:sqref></x14:dataValidation></x14:dataValidations></ext></extLst></worksheet>"#;
        let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).expect("well formed");
        let mut found = Vec::new();
        for child in tree.root().child_elements() {
            validations_in(child, &mut found);
        }
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].kind, "whole");
        assert_eq!(found[0].sqref, "C10:C20 E5");
        assert_eq!(found[0].areas.len(), 2);
        assert!(found[0].allow_blank && !found[0].x14);
        assert_eq!(found[0].formula2.as_deref(), Some("9"));
        assert!(found[1].x14);
        assert_eq!(found[1].formula1.as_deref(), Some("Lists!$A$2:$A$5"));
        assert_eq!(found[1].sqref, "D2:D9");
    }

    #[test]
    fn a_dynamic_list_names_what_it_uses() {
        let found = meaningful("INDIRECT($C10)&_xlfn.OFFSET(Base,1,0)").expect("reads");
        let source = dynamic(&found);
        assert_eq!(source.source, "indirect");
        assert_eq!(source.uses, vec!["$C10".to_owned(), "Base".to_owned()]);
        assert_eq!(literal("\"S,\"\"M\"\",L\""), Some("S,\"M\",L".to_owned()));
        assert_eq!(
            reference(Area {
                first: Cell { row: 2, column: 3 },
                last: Cell { row: 2, column: 3 }
            }),
            "C2"
        );
    }
}
