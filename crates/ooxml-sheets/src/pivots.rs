//! Owns: a workbook's pivot caches with the pivot tables built on each ([`pivot_caches`]), and
//! their `refreshOnLoad` set or taken away ([`with_refresh_on_load`]; round 61, #12;
//! xlsx-agent 0.1.26's `edit/pivots.py`).
//!
//! `refreshOnLoad` on a pivot cache definition (ECMA-376 Part 1, 18.10.1.67) asks the
//! application to refresh the cache, and the pivot tables built on it, when it opens the file.
//! The definition (its records, the pivot tables) is kept as the file has it: the call edits
//! the one attribute in the definition's start tag, as text -- `refreshOnLoad="1"` added
//! before the tag's end or its value set, or taken away, as Excel writes a cache that does not
//! refresh (no attribute) -- and every other byte stays.
//!
//! What Excel does with it (decision xlsx-pivot-refresh-on-load-2026-12-11): Excel for Windows
//! refreshes on open, as Microsoft documents `refreshOnLoad`; Excel for Mac 16.106 keeps the
//! flag and shows it in its object model but does not refresh on open (measured,
//! `excel/observations/sheetops-excel.json`).
//!
//! Must not: change a pivot table or a cache's records.

use crate::{SheetsError, Workbook};
use ooxml_opc::Package;
use std::sync::Arc;

const NS_R: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

/// One pivot cache.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PivotCache {
    /// Its `cacheId` in the workbook.
    pub cache_id: String,
    /// Its definition part.
    pub part: String,
    /// The pivot tables built on it: name and sheet.
    pub pivots: Vec<(String, String)>,
    /// Whether it refreshes on load now.
    pub on: bool,
}

/// The workbook's pivot caches (`pivotCaches`), with the pivot tables of its sheets built on
/// each.
///
/// # Errors
/// A part that cannot be read.
pub fn pivot_caches(book: &Workbook) -> Result<Vec<PivotCache>, SheetsError> {
    let package = book.package();
    let Some(tree) = package.tree(book.part())? else {
        return Ok(Vec::new());
    };
    let rels = package.relationships(book.part())?;
    let mut out: Vec<PivotCache> = Vec::new();
    for holder in tree
        .root()
        .child_elements()
        .filter(|e| e.name().local() == "pivotCaches")
    {
        for node in holder.child_elements().filter(|e| e.name().local() == "pivotCache") {
            let Some(part) = node
                .attribute(Some(NS_R), "id")
                .and_then(|id| rels.get(id))
                .and_then(|r| r.target_part.clone())
                .filter(|p| package.has_part(p))
            else {
                continue;
            };
            let data = package.read(&part)?.unwrap_or_else(|| Arc::from(Vec::new()));
            out.push(PivotCache {
                cache_id: node.attribute(None, "cacheId").unwrap_or_default().to_owned(),
                on: start_tag(&data).is_some_and(|(s, e)| is_on(data.get(s..e).unwrap_or_default())),
                part,
                pivots: Vec::new(),
            });
        }
    }
    for sheet in book.sheets() {
        let Some(sheet_part) = sheet.part.as_deref() else {
            continue;
        };
        for rel in package.relationships(sheet_part)?.iter() {
            if rel.external || rel.rel_type.rsplit('/').next() != Some("pivotTable") {
                continue;
            }
            let Some(table) = rel.target_part.as_deref().filter(|p| package.has_part(p)) else {
                continue;
            };
            let name = package
                .tree(table)?
                .and_then(|t| t.root().attribute(None, "name").map(str::to_owned))
                .unwrap_or_default();
            for inner in package.relationships(table)?.iter() {
                if inner.rel_type.rsplit('/').next() != Some("pivotCacheDefinition") {
                    continue;
                }
                if let Some(cache) = out.iter_mut().find(|c| Some(&c.part) == inner.target_part.as_ref()) {
                    cache.pivots.push((name.clone(), sheet.name.clone()));
                }
            }
        }
    }
    Ok(out)
}

/// `package` with `refreshOnLoad` set (`on`) or taken away on the cache definition `part`;
/// `None` where its start tag cannot be found as text (not UTF-8 XML as Excel writes it).
///
/// # Errors
/// A part that cannot be read.
pub fn with_refresh_on_load(package: &Package, part: &str, on: bool) -> Result<Option<Package>, SheetsError> {
    let Some(data) = package.read(part)? else {
        return Ok(None);
    };
    let Some((start, end)) = start_tag(&data) else {
        return Ok(None);
    };
    let close = if end > start && data.get(end - 1) == Some(&b'/') {
        end - 1
    } else {
        end
    };
    let (Some(head), Some(tag), Some(tail)) = (data.get(..start), data.get(start..close), data.get(close..)) else {
        return Ok(None);
    };
    let new_tag: Vec<u8> = match (on, flag(tag)) {
        (true, Some((s, e))) => [before(tag, s), b" refreshOnLoad=\"1\"", after(tag, e)].concat(),
        (true, None) => [tag, b" refreshOnLoad=\"1\""].concat(),
        (false, Some((s, e))) => [before(tag, s), after(tag, e)].concat(),
        (false, None) => return Ok(Some(package.clone())),
    };
    let bytes = [head, &new_tag[..], tail].concat();
    Ok(Some(package.with_bytes(part, Arc::from(bytes))))
}

fn before(bytes: &[u8], at: usize) -> &[u8] {
    bytes.get(..at).unwrap_or_default()
}

fn after(bytes: &[u8], at: usize) -> &[u8] {
    bytes.get(at..).unwrap_or_default()
}

const DEFINITION: &[u8] = b"pivotCacheDefinition";
const FLAG: &[u8] = b"refreshOnLoad";

/// The definition's start tag (`<pivotCacheDefinition` with any prefix) as `start..end`, `end`
/// the place of its `>`.
fn start_tag(data: &[u8]) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(at) = find(after(data, from), DEFINITION).map(|a| a + from) {
        let opened = before(data, at).iter().rposition(|b| *b == b'<')?;
        let name = data.get(opened + 1..at).unwrap_or_default();
        let next = data.get(at + DEFINITION.len()).copied();
        let prefix = name.strip_suffix(b":");
        let prefixed = name.is_empty()
            || prefix.is_some_and(|p| p.iter().all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(b)));
        if prefixed && next.is_some_and(|b| b.is_ascii_whitespace() || b == b'>' || b == b'/') {
            let end = after(data, at).iter().position(|b| *b == b'>')? + at;
            return Some((opened, end));
        }
        from = at + 1;
    }
    None
}

/// The `refreshOnLoad="..."` attribute of a start tag, with its leading space, as a range.
fn flag(tag: &[u8]) -> Option<(usize, usize)> {
    let space = |i: usize| tag.get(i).is_some_and(u8::is_ascii_whitespace);
    let mut from = 0;
    while let Some(at) = find(after(tag, from), FLAG).map(|a| a + from) {
        let spaced = at > 0 && space(at - 1);
        let mut i = at + FLAG.len();
        while space(i) {
            i += 1;
        }
        if spaced && tag.get(i) == Some(&b'=') {
            i += 1;
            while space(i) {
                i += 1;
            }
            let quote = *tag.get(i)?;
            let close = after(tag, i + 1).iter().position(|b| *b == quote)? + i + 1;
            let mut start = at;
            while start > 0 && space(start - 1) {
                start -= 1;
            }
            return Some((start, close + 1));
        }
        from = at + 1;
    }
    None
}

fn is_on(tag: &[u8]) -> bool {
    flag(tag).is_some_and(|(s, e)| {
        let text = String::from_utf8_lossy(tag.get(s..e).unwrap_or_default());
        let value = text.split('=').nth(1).unwrap_or_default();
        let value = value.trim().trim_matches(['"', '\'']).trim().to_lowercase();
        matches!(value.as_str(), "1" | "true")
    })
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_flag_is_added_set_and_taken_away_in_the_start_tag_only() {
        let data = br#"<?xml version="1.0"?><pivotCacheDefinition xmlns="x" r:id="rId1" refreshedBy="A" recordCount="2"><cacheSource/></pivotCacheDefinition>"#;
        let (s, e) = start_tag(data).unwrap();
        assert!(!is_on(&data[s..e]));
        let tag = &data[s..e];
        assert!(flag(tag).is_none());
        let with = br#"<x:pivotCacheDefinition refreshOnLoad = '0' a="1">"#;
        let (fs, fe) = flag(with).unwrap();
        assert_eq!(&with[fs..fe], b" refreshOnLoad = '0'");
        assert!(start_tag(br#"<pivotCacheDefinitionX/><y:pivotCacheDefinition/>"#).is_some_and(|(s, _)| s > 0));
    }
}
