//! Owns: the table styles a deck offers by name and id, as pptx-agent 0.1's `tablestyles`
//! lists them ([`Deck::table_style_entries`]: the deck's own `ppt/tableStyles.xml` styles
//! first, then PowerPoint's built-in ones it does not define, its `def` marked); a style id
//! named back ([`Deck::table_style_of`]); and a style a call gives, by id or name, found
//! ([`Deck::find_table_style`]: case, runs of spaces and the dash's kind not mattering, the
//! deck's own style winning over a built-in of the same name); and how the table of an id is
//! drawn ([`Deck::table_style_drawn`]).
//!
//! A table has the style its `a:tableStyleId` names and no other: the deck's default (`def`) is a
//! new table's alone (measured in PowerPoint for Windows, `table-plain.json`).
//!
//! Must not: draw a style (`ooxml_drawingml::table_styles`' catalogue), word a refusal (the
//! tool's), or change a part (`table_style_change`).

use crate::deck::{Deck, SlidesError};
use ooxml_drawingml::table_styles::{builtin, builtin_name, plain, TableStyle, BUILTIN};
use ooxml_xml::view::{attr, elements, local};
use std::collections::HashSet;
use std::sync::Arc;

const REL_TABLE_STYLES: &str = "/tableStyles";

/// How the built-in names go, for a reader who wants one without the list of 74 (0.1's
/// `BUILTIN_NAMES`).
pub const BUILTIN_NAMES: &str = "No Style, No Grid; No Style, Table Grid; Themed Style 1|2 - Accent 1-6; \
     Light Style 1|2|3, Medium Style 1|2|3|4 and Dark Style 1, each plain or - Accent 1-6; Dark Style 2, \
     plain or - Accent 1/Accent 2, 3/4, 5/6";

/// One table style a deck offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TableStyleEntry {
    /// Its GUID, as the deck (or PowerPoint) writes it.
    pub id: String,
    /// Its name: `styleName`, or a built-in style's; empty where it has none.
    pub name: String,
    /// Whether PowerPoint has it built in.
    pub builtin: bool,
    /// Whether it is the deck's default (`def`), the style PowerPoint gives a new table.
    pub default: bool,
}

/// Why a style a call gives is not one the deck offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TableStyleMissing {
    /// Nothing but white space.
    Blank,
    /// A GUID neither the deck nor PowerPoint has.
    Id(String),
    /// A name no style has.
    Name {
        /// The name, as given (trimmed).
        given: String,
        /// The deck's own styles' names, in order.
        own: Vec<String>,
    },
}

impl Deck {
    /// Every table style the deck offers (0.1's `table_styles`): the deck's own, in order (an
    /// id met again left out), then each built-in style it does not define.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub fn table_style_entries(&self) -> Result<Vec<TableStyleEntry>, SlidesError> {
        let (default, mut out) = self.stated_table_styles()?;
        let stated = out.len();
        for (id, name) in BUILTIN {
            let defined = out.iter().take(stated).any(|e| e.id.eq_ignore_ascii_case(id));
            if !defined {
                out.push(TableStyleEntry {
                    id: id.to_owned(),
                    name: name.to_owned(),
                    builtin: true,
                    default: default.as_deref().is_some_and(|d| d.eq_ignore_ascii_case(id)),
                });
            }
        }
        Ok(out)
    }

    /// The styles `ppt/tableStyles.xml` defines, in order (an id met again left out), those under
    /// a built-in style's id among them; before them its `def`.
    ///
    /// # Errors
    /// The package's error for a part it cannot read.
    pub(crate) fn stated_table_styles(&self) -> Result<(Option<String>, Vec<TableStyleEntry>), SlidesError> {
        let tree = match self.table_styles_part()? {
            Some(part) => self.package().tree(&part)?,
            None => None,
        };
        let Some(root) = tree.as_ref().map(ooxml_xml::Tree::root) else {
            return Ok((None, Vec::new()));
        };
        let default = attr(root, "def").filter(|d| !d.is_empty());
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for style in elements(root).filter(|e| local(e) == "tblStyle") {
            let Some(id) = attr(style, "styleId").filter(|i| !i.is_empty()) else {
                continue;
            };
            if !seen.insert(id.to_uppercase()) {
                continue;
            }
            let builtin = builtin_name(id);
            let name = attr(style, "styleName")
                .filter(|n| !n.is_empty())
                .or(builtin)
                .unwrap_or("");
            out.push(TableStyleEntry {
                id: id.to_owned(),
                name: name.to_owned(),
                builtin: builtin.is_some(),
                default: default.is_some_and(|d| d.eq_ignore_ascii_case(id)),
            });
        }
        Ok((default.map(str::to_owned), out))
    }

    /// The deck's table styles part (`ppt/tableStyles.xml`), as its presentation relates it;
    /// `None` where it relates none.
    ///
    /// # Errors
    /// The package's error where the presentation's relationships cannot be read.
    pub fn table_styles_part(&self) -> Result<Option<String>, SlidesError> {
        Ok(self
            .package()
            .relationships(self.presentation())?
            .iter()
            .filter(|r| !r.external && r.rel_type.ends_with(REL_TABLE_STYLES))
            .find_map(|r| r.target_part.clone()))
    }

    /// The style a new table takes where none is named: the one `ppt/tableStyles.xml`'s
    /// `def` names, where the deck or PowerPoint has it, as PowerPoint gives a new table
    /// (measured 2026-12-04, `table-insert.json`); `None` where it names none (PowerPoint's
    /// own default then, Medium Style 2 - Accent 1).
    ///
    /// # Errors
    /// As [`Deck::table_style_entries`].
    pub fn default_table_style(&self) -> Result<Option<String>, SlidesError> {
        Ok(self
            .table_style_entries()?
            .into_iter()
            .find(|e| e.default)
            .map(|e| e.id))
    }

    /// The style `id` names (0.1's `describe`): the deck's or PowerPoint's entry; `None` for
    /// an id neither has (PowerPoint draws such a table with no style).
    ///
    /// # Errors
    /// As [`Deck::table_style_entries`].
    pub fn table_style_of(&self, id: &str) -> Result<Option<TableStyleEntry>, SlidesError> {
        Ok(self
            .table_style_entries()?
            .into_iter()
            .find(|e| e.id.eq_ignore_ascii_case(id)))
    }

    /// The style a table that names `id` is drawn in: the deck's own of that id, else
    /// PowerPoint's; [`plain`] for none, for one neither has, and where the deck's cannot be read.
    #[must_use]
    pub fn table_style_drawn(&self, id: Option<&str>) -> Arc<TableStyle> {
        let named = |id: &str| {
            let list = self.table_style_list().ok().flatten();
            let own = list.and_then(|list| list.get(id).map(Arc::clone));
            own.or_else(|| builtin(id))
        };
        id.and_then(named).unwrap_or_else(plain)
    }

    /// Every style `style` names, to change one: the one of that id, or the deck's own ones of that
    /// name, else PowerPoint's; empty where it names none.
    ///
    /// # Errors
    /// As [`Deck::table_style_entries`].
    pub fn table_styles_called(&self, style: &str) -> Result<Vec<TableStyleEntry>, SlidesError> {
        let text = style.trim();
        let (by_id, key) = (is_guid(text), name_key(text));
        let called = |e: &TableStyleEntry| match by_id {
            true => e.id.eq_ignore_ascii_case(text),
            false => !key.is_empty() && name_key(&e.name) == key,
        };
        let mut found: Vec<TableStyleEntry> = self.table_style_entries()?.into_iter().filter(called).collect();
        if found.iter().any(|e| !e.builtin) {
            found.retain(|e| !e.builtin);
        }
        Ok(found)
    }

    /// The id of the style `style` names (0.1's `resolve`): a GUID the deck or PowerPoint has,
    /// or a name (case, runs of spaces and the dash's kind not mattering; the deck's own style
    /// first).
    ///
    /// # Errors
    /// As [`Deck::table_style_entries`]; the inner error says why `style` names none.
    pub fn find_table_style(&self, style: &str) -> Result<Result<String, TableStyleMissing>, SlidesError> {
        let text = style.trim();
        if text.is_empty() {
            return Ok(Err(TableStyleMissing::Blank));
        }
        let styles = self.table_style_entries()?;
        if is_guid(text) {
            return Ok(styles
                .into_iter()
                .find(|e| e.id.eq_ignore_ascii_case(text))
                .map(|e| e.id)
                .ok_or_else(|| TableStyleMissing::Id(text.to_owned())));
        }
        let key = name_key(text);
        if let Some(found) = styles.iter().find(|e| !e.name.is_empty() && name_key(&e.name) == key) {
            return Ok(Ok(found.id.clone()));
        }
        let own = styles
            .into_iter()
            .filter(|e| !e.builtin && !e.name.is_empty())
            .map(|e| e.name)
            .collect();
        Ok(Err(TableStyleMissing::Name {
            given: text.to_owned(),
            own,
        }))
    }
}

/// Whether `text` is a whole `{GUID}` (0.1's `GUID.fullmatch`).
#[must_use]
pub fn is_guid(text: &str) -> bool {
    let Some(inner) = text.strip_prefix('{').and_then(|t| t.strip_suffix('}')) else {
        return false;
    };
    let groups: Vec<&str> = inner.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8, 4, 4, 4, 12])
            .all(|(g, n)| g.len() == n && g.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A style name as compared (0.1's `_name_key`): a dash of any kind with the spaces around
/// it one ` - `, runs of white space one space, case folded.
fn name_key(name: &str) -> String {
    let mut dashed = String::new();
    let chars: Vec<char> = name.trim().chars().collect();
    let mut i = 0;
    while let Some(&c) = chars.get(i) {
        if c.is_whitespace() || matches!(c, '-' | '\u{2013}' | '\u{2014}') {
            // a run of spaces, with at most one dash among them, around which the spaces go
            let start = i;
            while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                i += 1;
            }
            if chars.get(i).is_some_and(|c| matches!(c, '-' | '\u{2013}' | '\u{2014}')) {
                i += 1;
                while chars.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
                dashed.push_str(" - ");
            } else {
                dashed.extend(chars.get(start..i).unwrap_or_default());
            }
            continue;
        }
        dashed.push(c);
        i += 1;
    }
    let spaced = dashed.split_whitespace().collect::<Vec<_>>().join(" ");
    ooxml_base::pystr::casefold(&spaced)
}

#[cfg(test)]
mod tests;
