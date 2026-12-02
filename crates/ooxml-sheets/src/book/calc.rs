//! Owns: the workbook's calculation properties as written (`calcPr`, [`Calculation`]) and
//! what they say of a formula's saved value ([`Cache`]): the trust the user decided on
//! (2026-12-01) -- a formula cell gives the value Excel last saved, with whether that value
//! can be trusted.
//!
//! [`Cache`] is xlsx-agent 0.1's cache status, one to one: [`Cache::Saved`] is its
//! `cached_unverified` (as last saved, with no known invalidation, never checked to be
//! current), [`Cache::Absent`] its `absent` (no saved value), [`Cache::Stale`] its
//! `invalidated`, with why ([`StaleReason`]).
//!
//! Measured in Excel (crates/ooxml-oracle/excel/observations/saved-values-excel.json, Excel
//! 16.106 Mac, 2026-12-02): Excel recalculates every formula when it opens a workbook that
//! asks for it (`fullCalcOnLoad`), has an older `calcId` than its engine's, or lacks the
//! `fileVersion` or the `calcFeatures` extension it writes; in manual calculation it shows
//! the saved values as they are. [`Calculation`] keeps what those facts are read from.
//!
//! Must not: evaluate a formula, or decide what a caller does with a stale value.

use ooxml_xml::view::py_space;
use ooxml_xml::Element;

/// Why a formula's saved value may not be the one its formula gives now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaleReason {
    /// The workbook asks for a full recalculation when it opens (`fullCalcOnLoad`).
    FullCalcOnLoad,
    /// The workbook was saved with manual calculation (`calcMode="manual"`).
    ManualCalculation,
    /// The workbook was edited here since it was last calculated (the edits, E5).
    EditedSinceCalculation,
}

/// What a formula cell's saved value is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cache {
    /// As last saved, with no known invalidation (0.1's `cached_unverified`).
    Saved,
    /// The cell has no saved value (0.1's `absent`).
    Absent,
    /// The saved value may be stale (0.1's `invalidated`), and why.
    Stale(StaleReason),
}

impl Cache {
    /// The status as xlsx-agent 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Cache::Saved => "cached_unverified",
            Cache::Absent => "absent",
            Cache::Stale(_) => "invalidated",
        }
    }
}

/// The workbook's `calcPr`, as written.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Calculation {
    /// `fullCalcOnLoad` is on.
    pub full_calc_on_load: bool,
    /// `calcMode` is `manual`.
    pub manual: bool,
    /// The `calcId`, as written.
    pub calc_id: Option<String>,
}

/// An `xsd:boolean` as 0.1 reads one on: `1` or `true`, space around it aside.
pub(crate) fn on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim_matches(py_space), "1" | "true"))
}

impl Calculation {
    /// The `calcPr` of the workbook part's root (none: every flag off).
    pub(crate) fn read(root: &Element) -> Calculation {
        let Some(node) = root.child_elements().find(|e| crate::items::is_main(e, "calcPr")) else {
            return Calculation::default();
        };
        Calculation {
            full_calc_on_load: on(node.attribute(None, "fullCalcOnLoad")),
            manual: node.attribute(None, "calcMode").map(|m| m.trim_matches(py_space)) == Some("manual"),
            calc_id: node.attribute(None, "calcId").map(str::to_owned),
        }
    }

    /// Why saved values may be stale, as 0.1 lists it: `full_calc_on_load`, then
    /// `manual_calculation`.
    #[must_use]
    pub fn flags(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if self.full_calc_on_load {
            out.push("full_calc_on_load");
        }
        if self.manual {
            out.push("manual_calculation");
        }
        out
    }

    /// What a formula's saved value is worth in this workbook, the cell having one.
    #[must_use]
    pub fn cache(&self) -> Cache {
        if self.full_calc_on_load {
            Cache::Stale(StaleReason::FullCalcOnLoad)
        } else if self.manual {
            Cache::Stale(StaleReason::ManualCalculation)
        } else {
            Cache::Saved
        }
    }
}
