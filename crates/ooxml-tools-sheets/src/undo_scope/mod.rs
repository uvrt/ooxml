//! Owns: `undo`'s scope on a workbook, as xlsx-agent 0.1.43 reads it (`edit.undo_scope` and
//! `edit.undo_shared`): a sheet (its name, matched as Excel matches names or as an address
//! writes it; a sheet withheld from the model is none) names its part and its relationships
//! part; the workbook part and its
//! relationships, the content types, the shared strings, the styles and the calculation
//! chain are what every sheet's changes share.
//!
//! Must not: read a step, or change the workbook.

use ooxml_base::pyfmt::repr_str;
use ooxml_opc::name::rels_for;
use ooxml_sheets::book::{pick_sheet, SheetEntry};
use ooxml_sheets::source::Regions;
use ooxml_sheets::Workbook;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::Value;

/// The relationship types (their last segment) of the workbook's parts every sheet shares.
const SHARED: [&str; 3] = ["sharedStrings", "styles", "calcChain"];

/// The parts the sheet `scope` names owns: its part and its relationships part (0.1's
/// `undo_scope`); `regions` say which sheets are withheld, which no scope names.
///
/// # Errors
/// `not_found` at `scope`, listing the sheets shown, where no one sheet shown is so named or
/// its part is missing.
pub fn sheet_scope(book: &Workbook, regions: &Regions, scope: &str) -> Result<Vec<String>, ToolError> {
    let sheets: Vec<&SheetEntry> = book
        .sheets()
        .iter()
        .filter(|s| !regions.sheet_withheld(&s.name))
        .collect();
    let names: Vec<&str> = sheets.iter().map(|s| s.name.as_str()).collect();
    let found = pick_sheet(&names, scope);
    let part = match found.as_slice() {
        [one] => sheets.get(*one).and_then(|s| s.part.clone()),
        _ => None,
    };
    if let Some(part) = part {
        let rels = rels_for(&part);
        return Ok(vec![part, rels]);
    }
    let options: Vec<Value> = names.iter().take(50).map(|n| Value::from(*n)).collect();
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    Err(ToolError::refusal(
        Refusal::NotFound,
        format!("no sheet {} to undo in", repr_str(scope)),
        way_out,
    )
    .at("scope"))
}

/// The parts every sheet's changes share (0.1's `undo_shared`): the workbook part and its
/// relationships, the content types, and the shared strings, styles and calculation chain
/// the workbook relates to.
#[must_use]
pub fn shared_parts(book: &Workbook) -> Vec<String> {
    let part = book.part();
    let mut out = vec![part.to_owned(), rels_for(part), "[Content_Types].xml".to_owned()];
    if let Ok(relationships) = book.package().relationships(part) {
        for relationship in relationships.iter() {
            let kind = relationship.rel_type.rsplit('/').next().unwrap_or_default();
            if let (false, Some(target), true) =
                (relationship.external, &relationship.target_part, SHARED.contains(&kind))
            {
                out.push(target.clone());
            }
        }
    }
    out
}

#[cfg(test)]
mod tests;
