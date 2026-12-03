//! Owns: a sheet's hyperlinks as a read gives them (xlsx-agent 0.1.43's
//! `Workbook.hyperlinks`): each with the cells it covers and its `url` (its relationship's
//! target) or `location` (a place in the workbook), redacted; a link to a place on a sheet
//! withheld from the model left out, since it would say the sheet's name.
//!
//! Must not: follow a link, or give one anywhere but a result that asked for it.

use super::{Regions, SourceError};
use crate::book::SheetEntry;
use crate::cells::{Hyperlink, SheetFacts};
use crate::Workbook;

/// One hyperlink, its target found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Link {
    /// As the sheet writes it.
    pub link: Hyperlink,
    /// Its relationship's target, when it has one.
    pub url: Option<String>,
}

impl Regions {
    /// The hyperlinks of `sheet` (whose pass found `facts`), in the file's order (see the
    /// module's notes).
    ///
    /// # Errors
    /// The sheet's relationships.
    pub fn hyperlinks(
        &self,
        workbook: &Workbook,
        sheet: &SheetEntry,
        facts: &SheetFacts,
    ) -> Result<Vec<Link>, SourceError> {
        let mut links: Vec<&Hyperlink> = facts.hyperlinks.iter().collect();
        if !links.is_empty() && !self.withheld_sheets().is_empty() {
            links.retain(|link| {
                link.location
                    .as_deref()
                    .is_none_or(|place| !self.names_withheld_sheet(workbook, place, Some(&sheet.name)))
            });
        }
        let Some(part) = sheet.part.as_deref().filter(|_| !links.is_empty()) else {
            return Ok(Vec::new());
        };
        let rels = workbook
            .package()
            .relationships(part)
            .map_err(crate::SheetsError::from)?;
        let redact = |text: &str| workbook.redacted(text).into_owned();
        Ok(links
            .into_iter()
            .map(|link| {
                let url = link
                    .rel_id
                    .as_deref()
                    .and_then(|id| rels.get(id))
                    .map(|r| r.target.clone());
                Link {
                    link: Hyperlink {
                        location: link.location.as_deref().map(redact),
                        ..link.clone()
                    },
                    url: url.as_deref().map(redact),
                }
            })
            .collect())
    }
}
