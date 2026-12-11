//! Owns: a sheet's merged areas and its protection as written: `mergeCells` read and written
//! back whole (its `count` kept true, taken out when it holds none), and `sheetProtection`
//! read and replaced (taken out to unprotect), each in schema order.
//!
//! Must not: change a cell (merging's cells are the caller's: `WorkbookWriter::merge`).

use super::super::nodes::element;
use super::SheetEdit;
use crate::cells::area_of;
use crate::items::is;
use crate::{Area, SheetsError};
use ooxml_xml::{Element, Node};
use std::sync::Arc;

impl SheetEdit {
    /// The merged areas, in the file's order (a `ref` that is not an area left out).
    pub(crate) fn merges(&self) -> Vec<Area> {
        self.root
            .child_elements()
            .filter(|c| is(c, "mergeCells"))
            .flat_map(|cells| cells.child_elements().filter(|c| is(c, "mergeCell")))
            .filter_map(|merge| merge.attribute(None, "ref").and_then(area_of))
            .collect()
    }

    /// `areas` written as the sheet's merged areas, in that order; whether anything changed.
    ///
    /// # Errors
    /// An area off the grid.
    pub(crate) fn put_merges(&mut self, areas: &[Area]) -> Result<bool, SheetsError> {
        if self.merges() == areas {
            return Ok(false);
        }
        let node = if areas.is_empty() {
            None
        } else {
            let mut children = Vec::with_capacity(areas.len());
            for area in areas {
                let reference = area.reference()?;
                let merge = element(&self.root, "mergeCell", &[("ref", &reference)], Vec::new());
                children.push(Node::Element(Arc::new(merge)));
            }
            let count = areas.len().to_string();
            Some(element(&self.root, "mergeCells", &[("count", &count)], children))
        };
        self.put_child("mergeCells", node);
        Ok(true)
    }

    /// The sheet's `sheetProtection`, if any (protected or not: its `sheet` says).
    pub(crate) fn protection(&self) -> Option<Arc<Element>> {
        self.root.child_elements().find(|c| is(c, "sheetProtection")).cloned()
    }

    /// The sheet's `sheetProtection` replaced by one of `attributes`, or with `None` taken
    /// out; whether anything changed.
    pub(crate) fn put_protection(&mut self, attributes: Option<&[(&str, String)]>) -> bool {
        let node = attributes.map(|attrs| {
            let pairs: Vec<(&str, &str)> = attrs.iter().map(|(n, v)| (*n, v.as_str())).collect();
            element(&self.root, "sheetProtection", &pairs, Vec::new())
        });
        if node.is_none() && self.protection().is_none() {
            return false;
        }
        self.put_child("sheetProtection", node);
        true
    }
}
