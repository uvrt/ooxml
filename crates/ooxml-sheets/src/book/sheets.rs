//! Owns: the workbook's sheets as its part lists them ([`SheetEntry`]): name, `sheetId`,
//! state, type (from the relationship) and part, in the order of the tabs.
//!
//! Must not: read a sheet's cells.

use crate::address::quote_sheet;
use crate::items::local;
use ooxml_opc::Package;
use ooxml_xml::view::py_int;
use ooxml_xml::Element;

/// The relationships namespace of `r:id`, transitional and strict.
const NS_R: [&str; 2] = [
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships",
    "http://purl.oclc.org/ooxml/officeDocument/relationships",
];

/// One sheet, as the workbook part lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetEntry {
    /// Its name, as written.
    pub name: String,
    /// Its `sheetId`, when that is a number.
    pub id: Option<i64>,
    /// `visible`, `hidden` or `veryHidden` (as written, when the file says something else).
    pub state: String,
    /// `worksheet`, `chartsheet`, `dialogsheet` or `macrosheet` (from its relationship's
    /// type; the type's last segment otherwise); `None` without a relationship.
    pub kind: Option<String>,
    /// Its part; `None` when the relationship leads nowhere.
    pub part: Option<String>,
}

impl SheetEntry {
    /// Shown in Excel's tabs.
    #[must_use]
    pub fn visible(&self) -> bool {
        self.state == "visible"
    }

    /// Whether it holds cells (a worksheet or a macro sheet).
    #[must_use]
    pub fn holds_cells(&self) -> bool {
        matches!(self.kind.as_deref(), Some("worksheet" | "macrosheet"))
    }

    /// The sheet as an address writes it: its name, quoted when it must be, or `#` and its
    /// id when it has no name.
    #[must_use]
    pub fn written(&self) -> String {
        match (quote_sheet(&self.name), self.id) {
            (Ok(name), _) => name,
            (Err(_), Some(id)) => format!("#{id}"),
            (Err(_), None) => String::new(),
        }
    }
}

/// The sheets of the workbook part's root, read with the part's relationships.
pub(crate) fn read_sheets(
    package: &Package,
    part: &str,
    root: &Element,
) -> Result<Vec<SheetEntry>, crate::SheetsError> {
    let Some(holder) = root.child_elements().find(|e| crate::items::is_main(e, "sheets")) else {
        return Ok(Vec::new());
    };
    let rels = package.relationships(part)?;
    let mut out = Vec::new();
    for node in holder.child_elements().filter(|e| local(e) == "sheet") {
        let rel_id = NS_R
            .iter()
            .find_map(|ns| node.attribute(Some(ns), "id").filter(|id| !id.is_empty()));
        let rel = rel_id.and_then(|id| rels.get(id));
        let part = rel
            .filter(|r| !r.external)
            .and_then(|r| r.target_part.clone())
            .filter(|p| package.has_part(p));
        let kind = rel.map(|r| {
            let last = r.rel_type.rsplit('/').next().unwrap_or_default();
            match last {
                "xlMacrosheet" | "xlIntlMacrosheet" => "macrosheet".to_owned(),
                other => other.to_owned(),
            }
        });
        let state = node
            .attribute(None, "state")
            .filter(|s| !s.is_empty())
            .unwrap_or("visible");
        out.push(SheetEntry {
            name: node.attribute(None, "name").unwrap_or_default().to_owned(),
            id: node.attribute(None, "sheetId").and_then(py_int),
            state: state.to_owned(),
            kind,
            part,
        });
    }
    Ok(out)
}
