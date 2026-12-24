//! Owns: which shapes an item of a changing tool names, its `target` or its `targets`
//! (`ppt_set_shape`, `ppt_format_text`): one reading of the two ([`named`]) -- one of them given,
//! a list written in one string read as the list, a shape named twice once -- and where a
//! refusal of one of them points ([`Named::at`]: `items[0].targets[3]`).
//!
//! Must not: resolve an address, or know what a tool does with a shape.

use ooxml_base::pyfmt::repr_str;
use ooxml_slides::ShapeId;
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::{json, Map, Value};

/// The call an item is of, for a refusal's way out.
#[derive(Clone, Copy)]
pub(crate) struct ItemOf<'a> {
    /// The tool.
    pub tool: &'a str,
    /// Its arguments, as the host took them.
    pub arguments: &'a Map<String, Value>,
    /// The item's place in `items`.
    pub index: usize,
}

impl ItemOf<'_> {
    /// The call made again with `fix` applied to this item.
    pub(crate) fn again(&self, fix: impl FnOnce(&mut Map<String, Value>)) -> WayOut {
        let mut arguments = self.arguments.clone();
        if let Some(Value::Object(item)) = arguments
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.get_mut(self.index))
        {
            fix(item);
        }
        WayOut::call(TryCall {
            tool: self.tool.to_owned(),
            arguments,
            fill: Vec::new(),
        })
    }

    /// The call made again with `targets` in place of the item's targets.
    fn with_targets(&self, targets: &[&str]) -> WayOut {
        self.again(|item| {
            item.remove("target");
            item.insert("targets".into(), json!(targets));
        })
    }
}

/// One address an item names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Named {
    /// The address, as given.
    pub address: String,
    /// Its place in the item's `targets`; `None` where it is the item's `target`.
    pub place: Option<usize>,
}

impl Named {
    /// The argument it is given in, of the item `field` (`items[0]`).
    pub(crate) fn field(&self, field: &str) -> String {
        match self.place {
            Some(place) => format!("{field}.targets[{place}]"),
            None => format!("{field}.target"),
        }
    }

    /// `error`, where it is about the item's target, at the argument that names this one; a
    /// string that looks like a list told how several are given.
    pub(crate) fn at(&self, error: ToolError, field: &str) -> ToolError {
        if error.field() != Some(format!("{field}.target").as_str()) {
            return error;
        }
        let error = error.at(self.field(field));
        if self.address.split(',').skip(1).any(|piece| piece.contains('.')) {
            let message = format!(
                "{}; several shapes are a list in targets: [\"256.3\", \"256.9\"]",
                error.message()
            );
            return error.with_message(message);
        }
        error
    }

    /// The item's argument naming this one made `address` instead.
    pub(crate) fn put(&self, item: &mut Map<String, Value>, address: &str) {
        let held = match self.place {
            Some(place) => item.get_mut("targets").and_then(|targets| targets.get_mut(place)),
            None => item.get_mut("target"),
        };
        // (one of a list written in a string is replaced in it)
        if let Some(Value::String(text)) = held {
            *text = text.replace(&self.address, address);
        }
    }
}

/// The addresses `text` lists, where it is more than one, parted by commas, and every piece is
/// a shape's whole address (`256.3/cell1,2` is one).
fn listed(text: &str) -> Option<Vec<&str>> {
    let pieces: Vec<&str> = text.split(',').map(str::trim).collect();
    let whole = |piece: &&str| {
        let head = piece.split('/').next().unwrap_or_default();
        !head.contains(char::is_whitespace) && ShapeId::parse(head).is_ok()
    };
    (pieces.len() > 1 && pieces.iter().all(whole)).then_some(pieces)
}

/// The addresses an item names: its `target`, or its `targets` in order, each once. An empty
/// one beside the other says nothing; a `target` that is among the `targets` too is one of
/// them (`notes` says so, and that a string was read as a list).
///
/// # Errors
/// `invalid_arguments`: neither given, or a `target` beside `targets` it is not among.
pub(crate) fn named(
    of: ItemOf<'_>,
    target: Option<&str>,
    targets: Option<&[String]>,
    notes: &mut Vec<String>,
) -> Result<Vec<Named>, ToolError> {
    let field = format!("items[{}]", of.index);
    let list = targets.unwrap_or_default();
    let single = target.filter(|t| list.is_empty() || !t.trim().is_empty());
    if list.is_empty() {
        let Some(address) = single else {
            // the definition of ppt_set_shape shows targets alone
            let shown: &[&str] = if of.tool == "ppt_set_shape" {
                &["targets"]
            } else {
                &["target", "targets"]
            };
            let message = match shown {
                ["targets"] => "give targets, a list with at least one shape",
                _ => "give target, or targets with at least one shape",
            };
            let way_out = WayOut::names(shown.iter().copied()).unwrap_or_else(|| WayOut::one(Value::from("targets")));
            let at = if targets.is_some() || shown.len() == 1 {
                "targets"
            } else {
                "target"
            };
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(format!("{field}.{at}")));
        };
        let Some(pieces) = listed(address) else {
            return Ok(vec![Named {
                address: address.to_owned(),
                place: None,
            }]);
        };
        notes.push(format!("{field}.target: {} read as targets, a list", repr_str(address)));
        return Ok(once(pieces.into_iter().map(|piece| (piece, None))));
    }
    if let Some(address) = single {
        if !list.iter().any(|t| t == address) {
            let mut all = vec![address];
            all.extend(list.iter().map(String::as_str));
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "give target or targets, not both: {} is not among the targets",
                    repr_str(address)
                ),
                of.with_targets(&all),
            )
            .at(format!("{field}.target")));
        }
        notes.push(format!("{field}: target is among targets; targets used"));
    }
    let mut given = Vec::new();
    for (place, text) in list.iter().enumerate() {
        match listed(text) {
            Some(pieces) => {
                notes.push(format!(
                    "{field}.targets[{place}]: {} read as {} targets",
                    repr_str(text),
                    pieces.len()
                ));
                given.extend(pieces.into_iter().map(|piece| (piece, Some(place))));
            }
            None => given.push((text.as_str(), Some(place))),
        }
    }
    Ok(once(given.into_iter()))
}

/// Each address once, where it is first named.
fn once<'a>(given: impl Iterator<Item = (&'a str, Option<usize>)>) -> Vec<Named> {
    let mut seen = std::collections::BTreeSet::new();
    given
        .filter(|(address, _)| seen.insert(*address))
        .map(|(address, place)| Named {
            address: address.to_owned(),
            place,
        })
        .collect()
}

#[cfg(test)]
mod tests;
