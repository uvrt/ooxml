//! Owns: the workbook's sheets as its part lists them ([`SheetEntry`]): name, `sheetId`,
//! state, type (from the relationship) and part, in the order of the tabs.
//!
//! Must not: read a sheet's cells.

use crate::address::quote_sheet;
use crate::items::local;
use crate::redact::Redaction;
use ooxml_base::pystr::casefold;
use ooxml_base::pystr::py_int;
use ooxml_opc::Package;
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
    /// Its name as the file stores it, where a redaction changed the name shown
    /// ([`shown_names`]); `None` otherwise.
    pub stored: Option<String>,
}

impl SheetEntry {
    /// Its name as the file stores it (`name`, unless a redaction changed it): what the
    /// application's declarations and the workbook's formulas name it by.
    #[must_use]
    pub fn stored_name(&self) -> &str {
        self.stored.as_deref().unwrap_or(&self.name)
    }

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

/// `name` as Excel compares sheet names, as far as measured (0.1's `fold_name`: Excel for
/// Mac 16.106, 2026-10-27/28): case aside, compatibility forms as their plain ones (NFKC),
/// a soft hyphen, a byte-order mark and a zero-width space left out.
#[must_use]
pub fn fold_name(name: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let kept: String = name
        .chars()
        .filter(|c| !matches!(c, '\u{ad}' | '\u{feff}' | '\u{200b}'))
        .collect();
    ooxml_base::pystr::casefold(&kept.nfkc().collect::<String>())
}

/// The sheet names `text` may mean as a call gives a sheet, the likeliest first (0.1's
/// `written_names`): the text itself (a name's spaces are its own), then the name an address
/// writes (`'Q3 sales'`, `'Stock '!`, `Bob''s`), or a bare name with its `!`.
fn written_names(text: &str) -> Vec<String> {
    let mut out = vec![text.to_owned()];
    let mut body = text.trim_matches(crate::config::is_space);
    if let Some(cut) = body.strip_suffix('!') {
        body = cut;
    }
    if body.chars().count() >= 2 && body.starts_with('\'') && body.ends_with('\'') {
        out.push(body[1..body.len() - 1].replace("''", "'"));
    } else if text.chars().count() > 1 {
        if let Some(cut) = text.strip_suffix('!') {
            out.push(cut.to_owned());
        }
    }
    out
}

/// Which of the sheets `names` (in the workbook's order) `text` names (0.1's `pick_sheet`):
/// one, as Excel compares names ([`fold_name`]) with spaces kept; when none is so named, those
/// equal to it with outer spaces aside (several when more than one is).
#[must_use]
pub fn pick_sheet(names: &[&str], text: &str) -> Vec<usize> {
    let folded: Vec<String> = names.iter().map(|n| fold_name(n)).collect();
    let wanted = written_names(text);
    for name in &wanted {
        let key = fold_name(name);
        if let Some(index) = folded.iter().position(|have| *have == key) {
            return vec![index];
        }
    }
    let strip = |n: &str| fold_name(n.trim_matches(crate::config::is_space));
    let loose: Vec<String> = wanted.iter().map(|n| strip(n)).collect();
    names
        .iter()
        .enumerate()
        .filter(|(_, n)| loose.contains(&strip(n)))
        .map(|(i, _)| i)
        .collect()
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
            stored: None,
        });
    }
    Ok(out)
}

/// `sheets` with each name `redaction` changes shown redacted, made unique (case aside) among
/// every sheet's name, shown or stored, by ` (2)`, ` (3)`... (0.1's `_shown_names`).
pub(crate) fn shown_names(sheets: &mut [SheetEntry], redaction: &Redaction) {
    let mut taken: std::collections::HashSet<String> = sheets.iter().map(|s| casefold(&s.name)).collect();
    for sheet in sheets.iter_mut() {
        let shown = redaction.text(&sheet.name);
        if shown == sheet.name.as_str() {
            continue;
        }
        let shown = shown.into_owned();
        let (mut name, mut n) = (shown.clone(), 1);
        while taken.contains(&casefold(&name)) {
            n += 1;
            name = format!("{shown} ({n})");
        }
        taken.insert(casefold(&name));
        sheet.stored = Some(std::mem::replace(&mut sheet.name, name));
    }
}
