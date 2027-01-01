//! Owns: `look` of `ppt_set_shape` (decision look-set-2027-01-01): the shape an item names given one of the
//! deck's looks, or freed of the one it has (`none`), after its size and before what the item states; the
//! shapes a look is not for refused, with the call that is; and what the reply says of all of them
//! ([`Looks`]).
//!
//! Must not: write a look (`crate::looks::given`).

use super::super::{element_now, says_nothing};
use super::Item;
use crate::check::contrast::graphic_of;
use crate::edit::Working;
use crate::looks::given::{freed, Giving, Is};
use crate::looks::wear::DeckLook;
use crate::looks::words::Piece;
use ooxml_tools::unchanged::Judged;
use ooxml_tools::{Refusal, ToolError, WayOut};
use ooxml_xml::Element;
use serde_json::{json, Map, Value};

/// The reply's member for the looks shapes took, each with how many.
pub(super) const LOOKS: &str = "looks";
const NONE: &str = "none";
/// How many shapes a warning names.
const NAMED: usize = 5;

/// What became of the shapes of a call that were given a look.
#[derive(Default)]
pub(super) struct Looks {
    /// Each look, and how many shapes it changed.
    taken: Map<String, Value>,
    /// What a shape did not take, and the shapes.
    warnings: Vec<(String, Vec<String>)>,
}

impl Looks {
    fn took(&mut self, look: &str) {
        let before = self.taken.get(look).and_then(Value::as_u64).unwrap_or_default();
        self.taken.insert(look.to_owned(), json!(before + 1));
    }

    fn warn(&mut self, what: &str, address: &str) {
        // (said of one shape as `: what`)
        let what = what.trim_start_matches([':', ' ']);
        match self.warnings.iter_mut().find(|(known, _)| known == what) {
            Some((_, shapes)) => shapes.push(address.to_owned()),
            None => self.warnings.push((what.to_owned(), vec![address.to_owned()])),
        }
    }

    /// What the reply counts, where a shape changed; the warnings added to `warnings`, one for each thing.
    pub(super) fn told(self, warnings: &mut Vec<String>) -> Option<Value> {
        for (what, shapes) in self.warnings {
            let more = match shapes.len().saturating_sub(NAMED) {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            let named: Vec<String> = shapes.into_iter().take(NAMED).collect();
            warnings.push(format!("{}{more}: {what}", named.join(", ")));
        }
        (!self.taken.is_empty()).then_some(Value::Object(self.taken))
    }
}

impl Item<'_> {
    /// The item's `look` given to the shape; `judged` and `looks` told.
    ///
    /// # Errors
    /// A name of none of the deck's looks; a group, a table, a chart or a diagram; as [`Giving::to`].
    pub(super) fn dressed(
        &self,
        working: &mut Working,
        judged: &mut Judged,
        looks: &mut Looks,
    ) -> Result<(), ToolError> {
        let item = self.item;
        let Some(name) = item.look.as_deref().filter(|name| !name.trim().is_empty()) else {
            return Ok(());
        };
        let at = format!("{}.look", self.field);
        let look = DeckLook::named(working, name, &at)?;
        let Some(before) = element_now(working, self.found)? else {
            return Ok(());
        };
        let is = Is::of(&before, &self.found.local);
        if let Is::Group(_) | Is::Frame = is {
            return Err(self.untaken(&is, &before).at(at));
        }
        let name = look.as_ref().map_or(NONE, DeckLook::name).to_owned();
        match look {
            None => freed(working, (self.found, &is))?,
            Some(look) => {
                let look = match &item.line {
                    Some(line) => look.under_line(line),
                    None => look,
                };
                let giving = Giving {
                    look: &look,
                    own: &self.own(),
                    filled: item.fill.is_some(),
                    sized: item.w.is_some() || item.h.is_some(),
                    pictures: *self.pictures,
                };
                let mut warnings = Vec::new();
                giving.to(working, (self.found, &is), &mut warnings)?;
                for what in warnings {
                    looks.warn(&what, &self.address);
                }
            }
        }
        let changed = element_now(working, self.found)?.as_ref() != Some(&before);
        judged.note(&self.address, "look", changed);
        if changed {
            looks.took(&name);
        }
        Ok(())
    }

    /// The pieces of a look the item states itself.
    fn own(&self) -> Vec<Piece> {
        let item = self.item;
        let said = [
            (Piece::Fill, item.fill.is_some() || item.gradient.is_some()),
            (Piece::Line, item.line.as_ref().is_some_and(|line| !says_nothing(line))),
            (Piece::Corner, item.adjustments.as_ref().is_some_and(|a| !a.is_empty())),
            (Piece::Shadow, item.shadow.is_some()),
        ];
        said.into_iter().filter_map(|(piece, on)| on.then_some(piece)).collect()
    }

    /// The refusal of a look for what the shape `is`, as it was `before`: a group's shapes are named in its
    /// place, else the tool that styles what it shows.
    fn untaken(&self, is: &Is, before: &Element) -> ToolError {
        let members = if let Is::Group(members) = is {
            members.as_slice()
        } else {
            &[]
        };
        if members.is_empty() {
            let (styled, tool) = match (is, graphic_of(before)) {
                (Is::Frame, Some("chart")) => (". A chart's colors and lines are edit_chart's", "edit_chart"),
                (Is::Frame, None) => (". A table's is its style (ppt_edit_table set_style)", "ppt_edit_table"),
                _ => ("", "ppt_add_shape"),
            };
            let message = format!("{} takes no look: shapes, pictures and lines do{styled}", self.address);
            let way_out = WayOut::one(Value::from(tool));
            return ToolError::refusal(Refusal::InvalidArguments, message, way_out);
        }
        let members: Vec<String> = members.iter().map(|id| format!("{}.{id}", self.found.sheet)).collect();
        let message = format!("{} is a group, which takes no look: its shapes do", self.address);
        let way_out = self.of().again(|item| {
            let named = self.call.targets.get(self.index).into_iter().flatten();
            let targets = named.flat_map(|one| match one.address == self.given {
                true => members.clone(),
                false => vec![one.address.clone()],
            });
            let targets: Vec<String> = targets.collect();
            item.remove("target");
            item.insert("targets".into(), json!(targets));
        });
        ToolError::refusal(Refusal::InvalidArguments, message, way_out)
    }
}
