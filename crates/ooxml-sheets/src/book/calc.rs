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
//! asks for it (`fullCalcOnLoad`), has an older `calcId` than its engine's
//! ([`EXCEL_CALC_ID`]; a later one keeps the values), or lacks the `fileVersion` or the
//! `calcFeatures` extension it writes; in manual calculation it shows the saved values as
//! they are, whatever engine saved them; a formula with no saved value it computes.
//! Where it keeps them it still calculates each formula it marked itself (`ca="1"`: `TODAY`,
//! `OFFSET` and all that reads such a one; today-excel.json, 2026-12-24).
//! [`Calculation`] keeps what those facts are read from, and [`Calculation::cache`] is the
//! rule: a saved value is trusted only where Excel would keep it on open
//! (`stale-saved-values-served-2026-12-12`: a caller serves the others, said as unverified).
//!
//! Must not: evaluate a formula, or decide what a caller does with a stale value.

use ooxml_base::pystr::py_space;
use ooxml_xml::Element;

/// The calculation engine of the Excel measured (16.106 Mac writes `calcId="191029"`): a
/// workbook last calculated by this engine or a later one keeps its saved values on open.
pub const EXCEL_CALC_ID: u64 = 191_029;

/// The workbook extension Excel writes after `calcPr` naming the calculation features it
/// saved with (`xcalcf:calcFeatures`); without it Excel recalculates on open.
pub const CALC_FEATURES_URI: &str = "{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}";

/// Why a formula's saved value may not be the one its formula gives now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaleReason {
    /// The workbook asks for a full recalculation when it opens (`fullCalcOnLoad`).
    FullCalcOnLoad,
    /// The workbook was saved with manual calculation (`calcMode="manual"`).
    ManualCalculation,
    /// The workbook was edited here since it was last calculated (the edits, E5).
    EditedSinceCalculation,
    /// Excel recalculates the workbook when it opens it: it does not look last saved by a
    /// current Excel (`calcId` below [`EXCEL_CALC_ID`] or missing, no `fileVersion`, or no
    /// `calcFeatures` extension); or the formula alone, which Excel marked (`ca`).
    RecalculatedOnOpen,
    /// The value rests on `TODAY` or `NOW`, and is not calculated.
    RestsOnClock,
}

impl StaleReason {
    /// The reason as a refusal's details name it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            StaleReason::FullCalcOnLoad => "full_calc_on_load",
            StaleReason::ManualCalculation => "manual_calculation",
            StaleReason::EditedSinceCalculation => "edited_since_calculation",
            StaleReason::RecalculatedOnOpen => "recalculated_on_open",
            StaleReason::RestsOnClock => "rests_on_today_or_now",
        }
    }
}

/// What a formula cell's saved value is worth.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Cache {
    /// As last saved, with no known invalidation (0.1's `cached_unverified`).
    Saved,
    /// As last saved, of a formula Excel marked (`ca`) as one it calculates on open, others
    /// kept: [`crate::calculated::Serving`] finds whether the day or the moment is behind it.
    /// If so it is calculated, or [`StaleReason::RestsOnClock`]; else it is [`Cache::Saved`].
    /// Unasked it reads as that.
    Marked,
    /// The cell has no saved value (0.1's `absent`).
    Absent,
    /// The saved value may be stale (0.1's `invalidated`), and why.
    Stale(StaleReason),
    /// The saved value is of before an edit it may rest on, and is taken out
    /// ([`crate::calculated::Serving`]): the cell reads as one without a saved value.
    Outdated,
    /// The value is calculated here ([`crate::calculated::Serving`]), not saved; where it rests
    /// on a saved one Excel would not vouch for, why that one may be stale.
    Calculated(Option<StaleReason>),
}

impl Cache {
    /// Whether a calculation takes a formula's saved value as it is, not calculating it: one
    /// Excel keeps on open (in manual calculation too), and one another application saved,
    /// which every read serves (the user, 2026-12-22). Any edit asks for a full calculation
    /// (`fullCalcOnLoad`), so no value saved before one is taken after it.
    #[must_use]
    pub fn is_input(self) -> bool {
        matches!(
            self,
            Cache::Saved | Cache::Stale(StaleReason::ManualCalculation | StaleReason::RecalculatedOnOpen)
        )
    }

    /// This, of a formula with a saved value, `marked` where Excel calculates it on open.
    pub(crate) fn of(self, marked: bool) -> Cache {
        match self {
            Cache::Saved if marked => Cache::Marked,
            other => other,
        }
    }

    /// The status as xlsx-agent 0.1 names it.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Cache::Saved | Cache::Marked => "cached_unverified",
            Cache::Absent | Cache::Outdated => "absent",
            Cache::Stale(_) => "invalidated",
            Cache::Calculated(_) => "calculated",
        }
    }

    /// The status as xlsx-agent 0.1's read gave it on a value: a saved value Excel
    /// recalculates on open because another application saved it last is
    /// `cached_unverified`, as 0.1, which did not know that reason, said it.
    #[must_use]
    pub fn as_read(self) -> &'static str {
        match self {
            Cache::Stale(StaleReason::RecalculatedOnOpen) => "cached_unverified",
            other => other.as_str(),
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
    /// The workbook has a `fileVersion`.
    pub file_version: bool,
    /// The workbook has the `calcFeatures` extension ([`CALC_FEATURES_URI`]).
    pub calc_features: bool,
    /// Numbers are calculated as their formats show them (`fullPrecision` is off).
    pub as_displayed: bool,
}

/// An `xsd:boolean` as 0.1 reads one on: `1` or `true`, space around it aside.
pub(crate) fn on(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim_matches(py_space), "1" | "true"))
}

impl Calculation {
    /// The `calcPr` of the workbook part's root (none: every flag off).
    pub(crate) fn read(root: &Element) -> Calculation {
        let file_version = root.child_elements().any(|e| crate::items::is_main(e, "fileVersion"));
        let calc_features = root
            .child_elements()
            .filter(|e| crate::items::is_main(e, "extLst"))
            .flat_map(|list| list.child_elements())
            .any(|ext| {
                crate::items::is_main(ext, "ext")
                    && ext.attribute(None, "uri") == Some(CALC_FEATURES_URI)
                    && ext.child_elements().any(|e| e.name().local() == "calcFeatures")
            });
        let Some(node) = root.child_elements().find(|e| crate::items::is_main(e, "calcPr")) else {
            return Calculation {
                file_version,
                calc_features,
                ..Calculation::default()
            };
        };
        Calculation {
            full_calc_on_load: on(node.attribute(None, "fullCalcOnLoad")),
            manual: node.attribute(None, "calcMode").map(|m| m.trim_matches(py_space)) == Some("manual"),
            calc_id: node.attribute(None, "calcId").map(str::to_owned),
            file_version,
            calc_features,
            as_displayed: node
                .attribute(None, "fullPrecision")
                .is_some_and(|v| matches!(v.trim_matches(py_space), "0" | "false")),
        }
    }

    /// Whether the workbook looks last saved by a current Excel, so that Excel keeps its
    /// saved values on open: a `calcId` of [`EXCEL_CALC_ID`] or later, a `fileVersion` and
    /// the `calcFeatures` extension.
    #[must_use]
    pub fn kept_on_open(&self) -> bool {
        let engine = self
            .calc_id
            .as_deref()
            .and_then(|id| id.trim_matches(py_space).parse::<u64>().ok());
        engine.is_some_and(|id| id >= EXCEL_CALC_ID) && self.file_version && self.calc_features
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

    /// What a formula's saved value is worth in this workbook, the cell having one, as
    /// Excel would keep it on open: recalculated when the workbook asks for it, shown as
    /// saved (but maybe out of date) in manual calculation whatever engine saved it,
    /// recalculated when it does not look last saved by a current Excel
    /// ([`Calculation::kept_on_open`]), else kept.
    #[must_use]
    pub fn cache(&self) -> Cache {
        if self.full_calc_on_load {
            Cache::Stale(StaleReason::FullCalcOnLoad)
        } else if self.manual {
            Cache::Stale(StaleReason::ManualCalculation)
        } else if !self.kept_on_open() {
            Cache::Stale(StaleReason::RecalculatedOnOpen)
        } else {
            Cache::Saved
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The workbook part's `calcPr` and what Excel 16.106 writes beside it, as given.
    fn calculation(calc_pr: &str, file_version: bool, calc_features: bool) -> Calculation {
        let version = if file_version {
            r#"<fileVersion appName="xl" lastEdited="7" lowestEdited="7" rupBuild="10208"/>"#
        } else {
            ""
        };
        let features = if calc_features {
            r#"<extLst><ext uri="{B58B0392-4F1F-4190-BB64-5DF3571DCE5F}" xmlns:xcalcf="http://schemas.microsoft.com/office/spreadsheetml/2018/calcfeatures"><xcalcf:calcFeatures><xcalcf:feature name="microsoft.com:RD"/></xcalcf:calcFeatures></ext></extLst>"#
        } else {
            ""
        };
        let xml = format!(
            r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{version}<sheets/>{calc_pr}{features}</workbook>"#
        );
        let tree = ooxml_xml::parse(xml.as_bytes(), &ooxml_xml::Limits::default()).unwrap();
        Calculation::read(tree.root())
    }

    const CURRENT: &str = r#"<calcPr calcId="191029"/>"#;

    // saved-values-excel.json's cases, one per reason and the workbook Excel keeps

    #[test]
    fn a_workbook_last_saved_by_a_current_excel_keeps_its_values() {
        assert_eq!(calculation(CURRENT, true, true).cache(), Cache::Saved); // excel_saved
        assert_eq!(
            calculation(r#"<calcPr calcId="999999"/>"#, true, true).cache(),
            Cache::Saved
        ); // excel_newer_engine
    }

    #[test]
    fn full_calc_on_load_is_recalculated() {
        let found = calculation(r#"<calcPr calcId="191029" fullCalcOnLoad="1"/>"#, true, true);
        assert_eq!(found.cache(), Cache::Stale(StaleReason::FullCalcOnLoad));
    }

    #[test]
    fn manual_calculation_shows_saved_values_that_may_be_out_of_date() {
        let found = calculation(r#"<calcPr calcId="191029" calcMode="manual"/>"#, true, true);
        assert_eq!(found.cache(), Cache::Stale(StaleReason::ManualCalculation));
        // excel_manual_older_engine: Excel keeps the values of a manual workbook of any engine
        let older = calculation(r#"<calcPr calcId="124519" calcMode="manual"/>"#, false, false);
        assert_eq!(older.cache(), Cache::Stale(StaleReason::ManualCalculation));
    }

    #[test]
    fn a_workbook_not_last_saved_by_a_current_excel_is_recalculated_on_open() {
        let recalculated = Cache::Stale(StaleReason::RecalculatedOnOpen);
        assert_eq!(
            calculation(r#"<calcPr calcId="124519"/>"#, true, true).cache(),
            recalculated
        ); // older engine
        assert_eq!(calculation("", true, true).cache(), recalculated); // no calcPr
        assert_eq!(calculation(r#"<calcPr/>"#, true, true).cache(), recalculated); // no calcId
        assert_eq!(calculation(CURRENT, false, true).cache(), recalculated); // no fileVersion
        assert_eq!(calculation(CURRENT, true, false).cache(), recalculated); // no calcFeatures
        assert_eq!(calculation(CURRENT, false, false).cache(), recalculated); // a made-up workbook
    }

    #[test]
    fn edited_since_calculation_is_named() {
        // the edits (E5) set it; here only its name
        assert_eq!(StaleReason::EditedSinceCalculation.as_str(), "edited_since_calculation");
        assert_eq!(Cache::Stale(StaleReason::RecalculatedOnOpen).as_str(), "invalidated");
    }
}
