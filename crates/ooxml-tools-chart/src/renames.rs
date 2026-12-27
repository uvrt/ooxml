//! Owns: `edit_chart`'s `renames`: categories given other labels, many in one call -- in a
//! new chart's labels before it is made ([`relabel`]), and on a chart there
//! (`rename_category`, [`planned`]) -- each named as `names` resolves them; what is said of
//! those not found, and of a source's rows that no longer match ([`UNMATCHED`]).
//!
//! Must not: change the chart (`data` does).

use crate::data::DataAction;
use crate::names::{category_names, several, Stop};
use crate::{EditChart, Rename};
use ooxml_chart::data::ChartData;
use ooxml_tools::{ArgEnum, TryCall};

/// What is said where the chart's rows came from a source by the labels renamed.
pub(crate) const UNMATCHED: &str = "the categories have other labels than their source's rows now: a later set_values \
                                    or add_series with from matches rows by the labels shown, so give values there";

/// `labels` with `renames` made, each category named by its label or its position; what
/// was not found.
///
/// # Errors
/// None of them found.
pub(crate) fn relabel(labels: &mut [String], renames: &[Rename], read: &TryCall) -> Result<Vec<String>, Stop> {
    let given: Vec<String> = renames.iter().map(|r| r.category.clone()).collect();
    let (found, notes) = several(labels, &given, ("category", "renames", ""), read)?;
    for (at, rename) in found {
        if let (Some(label), Some(rename)) = (labels.get_mut(at), renames.get(rename)) {
            label.clone_from(&rename.text);
        }
    }
    Ok(notes)
}

/// `rename_category` with `renames`: every category resolved before any is renamed, so two
/// may take each other's label; the action and what is said of it.
///
/// # Errors
/// None of them found.
pub(crate) fn planned(
    args: &EditChart,
    data: &ChartData,
    renames: &[Rename],
    hint: &str,
    read: &TryCall,
) -> Result<(DataAction, Vec<String>), Stop> {
    let given: Vec<String> = renames.iter().map(|r| r.category.clone()).collect();
    let names = category_names(data);
    let (found, notes) = several(&names, &given, ("category", args.action.as_str(), hint), read)?;
    let renames = found
        .into_iter()
        .filter_map(|(at, rename)| Some((at, renames.get(rename)?.text.clone())))
        .collect();
    Ok((DataAction::RenameCategories { renames }, notes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read() -> TryCall {
        TryCall {
            tool: "edit_chart".to_owned(),
            arguments: serde_json::Map::new(),
            fill: Vec::new(),
        }
    }

    fn pair(category: &str, text: &str) -> Rename {
        Rename {
            category: category.to_owned(),
            text: text.to_owned(),
        }
    }

    #[test]
    fn labels_may_take_each_others_place_and_one_not_there_is_told() {
        let mut labels = vec!["A1".to_owned(), "B2".to_owned(), "C3".to_owned()];
        let renames = [pair("A1", "B2"), pair("b2", "A1"), pair("D4", "Delta")];
        let notes = relabel(&mut labels, &renames, &read()).ok().unwrap_or_default();
        assert_eq!(labels, ["B2", "A1", "C3"]);
        assert_eq!(notes.len(), 1, "{notes:?}");
        assert!(notes.iter().all(|n| n.contains("'D4'")), "{notes:?}");
        assert!(relabel(&mut labels, &[pair("D4", "Delta")], &read()).is_err());
    }
}
