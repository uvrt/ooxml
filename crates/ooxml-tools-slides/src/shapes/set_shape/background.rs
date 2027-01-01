//! Owns: `ppt_set_shape` items whose target is a slide (`256`, `s:256`), a layout (`L2`) or a
//! master (`M0`): that sheet's background set from the item's `fill` or `gradient`, as
//! PowerPoint's Format Background writes it (`ooxml_slides::background_change`; decision
//! slide-background-tool-2026-12-15). `inherit` follows the layout or master again (Reset
//! Background); `none` is no fill. The target `all` is Format Background's Apply to All, as
//! measured (observation slide-background-apply-all-powerpoint-2026-12-15): every master takes
//! the background (`none` as `a:noFill`; `inherit` leaves the masters as they are), and every
//! layout and slide follows its master again; Hide Background Graphics is left as it is (main's
//! p5-c1all ruling). Every other field of such an item is refused, the call without them the way
//! out; so is a picture fill.
//!
//! Must not: write the background element (`ooxml-slides` does) or parse a colour twice.

use crate::args::SetShapeItem;
use crate::edit::Working;
use crate::shapes::fill_of;
use crate::shapes::look::gradient_of;
use ooxml_drawingml::shape_props::Fill;
use ooxml_slides::background_change::{with_background, NewBackground, Written};
use ooxml_slides::{Deck, PartKind, Sheet};
use ooxml_tools::{Refusal, ToolError, TryCall, WayOut};
use serde_json::{Map, Value};
use std::sync::Arc;

/// The sheet an item's target names, where it names one: its part, its address (`256`,
/// `L2`, `M0`) and whether it is a master.
pub(super) struct SheetTarget {
    pub part: String,
    pub label: String,
    pub master: bool,
    /// Whether it is one of the sheets of `all`, and which.
    pub scope: Scope,
}

/// The part a sheet plays in its item.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Scope {
    /// The one sheet the target names.
    One,
    /// A master of `all`: it takes the background as Apply to All writes it.
    AllMaster,
    /// A layout or slide of `all`: it follows its master, whatever the item asks.
    AllFollower,
}

impl Scope {
    /// Whether the sheet is one of `all`'s (whose no-ops the call notes once, not per sheet).
    pub(super) fn of_all(self) -> bool {
        self != Scope::One
    }
}

/// The sheets `target` names: `all` every master, then every layout and slide (following
/// their masters); else the one [`sheet_target`] names. `Ok(None)` where it names a shape.
///
/// # Errors
/// As [`sheet_target`].
pub(super) fn sheet_targets(deck: &Deck, target: &str, field: &str) -> Result<Option<Vec<SheetTarget>>, ToolError> {
    if !target.trim().eq_ignore_ascii_case("all") {
        return Ok(sheet_target(deck, target, field)?.map(|one| vec![one]));
    }
    let mut out = Vec::new();
    let templates = crate::text::templates(deck);
    for want_master in [true, false] {
        for (key, _) in &templates {
            let Some(sheet) = Sheet::parse(key) else { continue };
            if matches!(sheet, Sheet::Master(_)) != want_master {
                continue;
            }
            if let Some(found) = deck.template(&sheet).ok().flatten() {
                out.push(SheetTarget {
                    part: found.part,
                    label: key.clone(),
                    master: want_master,
                    scope: if want_master {
                        Scope::AllMaster
                    } else {
                        Scope::AllFollower
                    },
                });
            }
        }
    }
    for slide in deck.slides() {
        out.push(SheetTarget {
            part: slide.part.clone(),
            label: slide.id.to_string(),
            master: false,
            scope: Scope::AllFollower,
        });
    }
    Ok(Some(out))
}

/// The sheet `target` names (`256`, `s:256`, `L2`, `M0`), where it is one and the deck has
/// it; `Ok(None)` where it names a shape.
///
/// # Errors
/// `not_found` for a layout or master the deck has not, listing those it has.
pub(super) fn sheet_target(deck: &Deck, target: &str, field: &str) -> Result<Option<SheetTarget>, ToolError> {
    let text = target.trim();
    let head = text.strip_prefix("s:").unwrap_or(text).trim();
    let Some(sheet) = Sheet::parse(head) else {
        return Ok(None);
    };
    let part = match &sheet {
        Sheet::Slide(id) => match deck.slide(*id) {
            Some(entry) => entry.part.clone(),
            None => {
                return Err(crate::place::slide_at(deck, text, field)
                    .err()
                    .unwrap_or_else(|| missing(deck, text, field)))
            }
        },
        template => match deck.template(template).ok().flatten() {
            Some(found) => found.part,
            None => return Err(missing(deck, text, field)),
        },
    };
    let master = deck.kind_of(&part) == Some(PartKind::Master);
    Ok(Some(SheetTarget {
        part,
        label: sheet.to_string(),
        master,
        scope: Scope::One,
    }))
}

/// No such sheet: the slides, layouts and masters the deck has.
fn missing(deck: &Deck, target: &str, field: &str) -> ToolError {
    let mut options: Vec<Value> = deck
        .slides()
        .iter()
        .take(20)
        .map(|s| Value::from(format!("s:{}", s.id)))
        .collect();
    options.extend(
        crate::text::templates(deck)
            .into_iter()
            .map(|(key, _)| Value::from(key)),
    );
    ToolError::refusal(
        Refusal::NotFound,
        format!("no slide, layout or master {target:?}"),
        WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe"))),
    )
    .at(field.to_owned())
}

/// The fields an item gives that a background does not take.
fn other_fields(item: &SetShapeItem) -> Vec<&'static str> {
    let given = [
        ("x", item.x.is_some()),
        ("y", item.y.is_some()),
        ("w", item.w.is_some()),
        ("h", item.h.is_some()),
        ("rotation", item.rotation.is_some()),
        ("flip", item.flip.is_some()),
        ("flip_h", item.flip_h.is_some()),
        ("flip_v", item.flip_v.is_some()),
        ("look", item.look.is_some()),
        ("line", item.line.is_some()),
        ("shadow", item.shadow.is_some()),
        ("soft_edge", item.soft_edge.is_some()),
        ("preset", item.preset.is_some()),
        ("adjustments", item.adjustments.is_some()),
        ("name", item.name.is_some()),
        ("alt_text", item.alt_text.is_some()),
        ("alt_title", item.alt_title.is_some()),
        ("link", item.link.is_some()),
    ];
    given.into_iter().filter(|(_, on)| *on).map(|(name, _)| name).collect()
}

/// One background item being applied.
pub(super) struct BackgroundItem<'a> {
    pub item: &'a SetShapeItem,
    pub index: usize,
    pub sheet: SheetTarget,
    /// Whether its `fill` names an image (a picture fill).
    pub picture: bool,
    /// The call, for the way out of a refusal.
    pub tool: &'a str,
    pub arguments: &'a Map<String, Value>,
}

impl BackgroundItem<'_> {
    /// The sheet's background set; whether it changed. A note in `warnings` where PowerPoint
    /// writes a master's otherwise, or where it is so already.
    ///
    /// # Errors
    /// Fields a background does not take, a picture fill, fill and gradient together, no
    /// fill or gradient, a colour that is none.
    pub(super) fn apply(&self, working: &mut Working, warnings: &mut Vec<String>) -> Result<bool, ToolError> {
        let field = format!("items[{}]", self.index);
        let label = &self.sheet.label;
        let others = other_fields(self.item);
        if let Some(first) = others.first() {
            return Err(self.refused(
                format!(
                    "{label} is a {}: set_shape changes its background, which takes fill or gradient only, not {}",
                    self.kind(),
                    others.join(", ")
                ),
                &others,
                &format!("{field}.{first}"),
            ));
        }
        if self.picture {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                format!(
                    "a picture background is not offered for {label}; give a colour, a theme colour, none or inherit"
                ),
                WayOut::names(["accent1", "FFFFFF", "none", "inherit"])
                    .unwrap_or_else(|| WayOut::one(Value::from("none"))),
            )
            .at(format!("{field}.fill")));
        }
        let new = match (&self.item.fill, &self.item.gradient) {
            (Some(_), Some(_)) => {
                return Err(self.refused(
                    "give fill or gradient, not both".to_owned(),
                    &["gradient"],
                    &format!("{field}.gradient"),
                ))
            }
            (Some(fill), None) if fill.trim().eq_ignore_ascii_case("inherit") => NewBackground::Follow,
            (Some(fill), None) => NewBackground::Fill(fill_of(fill).map_err(|e| e.at(format!("{field}.fill")))?),
            (None, Some(gradient)) => NewBackground::Fill(Fill::Gradient(gradient_of(gradient, warnings)?)),
            (None, None) => {
                return Err(ToolError::refusal(
                    Refusal::InvalidArguments,
                    format!("{label} is a {}: give its background as fill (a colour, a theme colour, none or inherit) or gradient", self.kind()),
                    WayOut::names(["fill", "gradient"]).unwrap_or_else(|| WayOut::one(Value::from("fill"))),
                )
                .at(field))
            }
        };
        let new = match (self.sheet.scope, new) {
            (Scope::AllFollower, _) => NewBackground::Follow,
            // Apply to All from a slide that follows leaves the masters as they are
            (Scope::AllMaster, NewBackground::Follow) => return Ok(false),
            (Scope::AllMaster, NewBackground::Fill(Fill::None)) => NewBackground::NoFillAsStated,
            (_, new) => new,
        };
        let part = &self.sheet.part;
        // the background is no shape: the commit depends on the whole part
        working.depends_on(part);
        let tree = working.tree(part)?;
        let Some((root, written)) = with_background(tree.root(), &new, self.sheet.master) else {
            if !self.sheet.scope.of_all() {
                warnings.push(format!("{label}'s background is that already: nothing changed"));
            }
            return Ok(false);
        };
        match written {
            Written::AsAsked => {}
            Written::MasterNoneAsBg1 => warnings.push(format!(
                "{label} is a master, which PowerPoint gives no 'no fill' background: it is solid bg1, as PowerPoint \
                 writes it (a slide's or layout's background can be none)"
            )),
            Written::MasterFollowAsTheme => warnings.push(format!(
                "{label} is a master, which follows nothing: its background is the theme's background fill in bg1, \
                 as a new deck's master has"
            )),
        }
        working.watch(part, &tree);
        working.put(part, tree.with_root(Arc::new(root)));
        Ok(true)
    }

    fn kind(&self) -> &'static str {
        if self.sheet.master {
            "master"
        } else if self.sheet.label.starts_with('L') {
            "layout"
        } else {
            "slide"
        }
    }

    /// A refusal whose way out is the call with `drop` taken out of this item.
    fn refused(&self, message: String, drop: &[&str], at: &str) -> ToolError {
        let mut arguments = self.arguments.clone();
        if let Some(item) = arguments
            .get_mut("items")
            .and_then(Value::as_array_mut)
            .and_then(|items| items.get_mut(self.index))
            .and_then(Value::as_object_mut)
        {
            for name in drop {
                item.remove(*name);
            }
        }
        let call = TryCall {
            tool: self.tool.to_owned(),
            arguments,
            fill: Vec::new(),
        };
        ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(call)).at(at.to_owned())
    }
}

#[cfg(test)]
mod tests;
