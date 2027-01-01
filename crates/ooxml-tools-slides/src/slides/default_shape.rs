//! Owns: `ppt_set_theme`'s `default_shape`: one of the deck's looks made the one new shapes get, or none
//! ([`write`]), in the theme of every master, so that a shape a person draws has it too; the same again
//! where that look was changed or taken away; and the reply ([`said`]).
//!
//! A default a person set in PowerPoint since stays until a call names one again, which says so.
//!
//! Must not: say what a look comes to in a theme (`crate::looks::defined`), or keep it
//! (`ooxml_slides::default_shape`).

use super::looks::same;
use crate::edit::Working;
use crate::looks::defined::defining;
use crate::looks::words::LookWords;
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::default_shape::{as_its_own, without_default, written, Written};
use ooxml_slides::looks::{default_in, default_look, home, looks_in, with_looks, KeptLook};
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:default_shape";
/// The argument, and the reply's member.
pub(super) const KEY: &str = "default_shape";
/// The word that takes the default away.
const NONE: &str = "none";

/// What the edit says for [`said`].
const LOOK: &str = "look";
const MASTERS: &str = "masters";
const CHANGED: &str = "changed";
const THEIRS: &str = "theirs";
const CORNER: &str = "corner";
const ASKED: &str = "asked";

/// The look `asked` for made the one new shapes get, or none; not asked, what there is brought up to the
/// looks as they are now; `before` the look they had before the call. What the reply says of it; `None` where there is nothing to say.
///
/// # Errors
/// A look the deck does not have, or whose words are not read here.
pub(super) fn write(
    working: &mut Working,
    asked: Option<&str>,
    before: Option<&KeptLook>,
) -> Result<Option<Value>, ToolError> {
    let deck = working.deck_now()?;
    let home = home(&deck).map_err(|e| internal(&e))?;
    let home = home.ok_or_else(|| internal(&"the deck has no theme"))?;
    let tree = working.tree(&home)?;
    let (looks, was) = (looks_in(tree.root()), default_in(tree.root()).map(str::to_owned));
    let name = match asked.map(str::trim) {
        Some(name) if name.eq_ignore_ascii_case(NONE) => None,
        Some(name) => Some(name),
        None if was.is_none() => return Ok(None),
        None => was.as_deref(),
    };
    let look = name.and_then(|name| looks.iter().find(|look| same(&look.name, name)));
    let missing = name.filter(|_| look.is_none() && asked.is_some());
    if let Some(name) = missing {
        return Err(no_look(name, &looks));
    }
    let words = match look.map(|look| LookWords::kept(&look.words).ok_or(look)) {
        None => None,
        Some(Ok(words)) => Some(words),
        // (one a later version wrote: what it put there stays)
        Some(Err(_)) if asked.is_none() => return Ok(None),
        Some(Err(look)) => {
            let message = format!("the look {} is not read here; looks says it anew", repr_str(&look.name));
            return Err(ToolError::refusal(Refusal::Refused, message, WayOut::one(Value::from("looks"))).at(KEY));
        }
    };
    let now = look.map(|look| look.name.as_str());
    let mut changed = now != was.as_deref();
    if changed {
        working.put(&home, tree.with_root(Arc::new(with_looks(tree.root(), &looks, now))));
    }
    let masters = deck.masters().map_err(|e| internal(&e))?;
    let themes: Vec<&str> = masters
        .iter()
        .filter_map(|master| deck.theme_of(&master.part))
        .collect();
    let (mut done, mut theirs, mut have): (Vec<&str>, _, _) = (Vec::new(), 0_usize, themes.len());
    for theme in &themes {
        if done.contains(theme) {
            continue;
        }
        done.push(theme);
        let tree = working.tree(theme)?;
        let there = written(tree.root());
        let persons = there.as_ref().is_some_and(|there| !there.stands);
        // (written for another deck's look, whose theme came with a slide: that template's own here)
        let foreign = |there: &Written| there.stands && before.is_none_or(|before| before.words != there.words);
        theirs += usize::from(persons);
        let root = match (words.as_ref().zip(look), &there) {
            (None, None) => continue,
            (None, Some(there)) if foreign(there) => continue,
            (None, Some(_)) => without_default(tree.root()),
            // (a master that came since, or a person's default: only when asked)
            (Some(_), there) if asked.is_none() && (persons || there.as_ref().is_none_or(foreign)) => {
                have -= themes.iter().filter(|other| *other == theme).count();
                continue;
            }
            (Some((_, look)), Some(there)) if there.stands && there.words == look.words => continue,
            (Some((words, look)), Some(there)) if foreign(there) => {
                defining(&as_its_own(tree.root()), words, &look.words)?
            }
            (Some((words, look)), _) => defining(tree.root(), words, &look.words)?,
        };
        changed = true;
        working.put(theme, tree.with_root(Arc::new(root)));
    }
    let corner = words
        .as_ref()
        .is_some_and(|words| words.corner.is_some_and(|c| c > 0.0));
    let out =
        json!({LOOK: now, MASTERS: have, CHANGED: changed, THEIRS: theirs, CORNER: corner, ASKED: asked.is_some()});
    Ok((changed || asked.is_some()).then_some(out))
}

/// The refusal of `name`, which none of `looks` has.
fn no_look(name: &str, looks: &[KeptLook]) -> ToolError {
    let name = repr_str(name);
    let (message, way_out) = match WayOut::names(looks.iter().map(|look| look.name.clone())) {
        Some(names) => (format!("no look {name} in this deck"), names),
        None => (
            format!("this deck has no looks, so none named {name}; looks makes one"),
            WayOut::one(Value::from("looks")),
        ),
    };
    ToolError::refusal(Refusal::NotFound, message, way_out).at(KEY)
}

/// [`write`], where the call changes no look.
///
/// # Errors
/// As [`write`].
pub(super) fn alone(working: &mut Working, asked: Option<&str>) -> Result<Option<Value>, ToolError> {
    let home = home(working.deck()).map_err(|e| internal(&e))?;
    let before = home.map(|home| working.tree(&home)).transpose()?;
    let before = before.and_then(|home| default_look(home.root()));
    write(working, asked, before.as_ref())
}

/// The default in the reply `out`, and what was done in `done`'s lists and summary (beside what else the
/// call did, where `beside`).
pub(super) fn said(out: &mut Value, done: &mut Done, beside: bool) {
    let Some(given) = out.get_mut(KEY) else { return };
    let of = given.take();
    let is = |key: &str| of.get(key) == Some(&Value::Bool(true));
    let (look, asked) = (of.get(LOOK).and_then(Value::as_str), is(ASKED));
    let theirs = of.get(THEIRS).and_then(Value::as_u64).unwrap_or_default() > 0;
    let what = match (look, is(CHANGED)) {
        (Some(look), true) if asked => format!("new shapes get the look {}", repr_str(look)),
        (Some(look), true) => format!("new shapes get {} as it is now", repr_str(look)),
        (Some(look), false) => format!("new shapes get the look {} already", repr_str(look)),
        (None, true) => "new shapes get the template's default again".to_owned(),
        (None, false) => "new shapes had no look by default".to_owned(),
    };
    if is(CHANGED) {
        done.changed.push(KEY.to_owned());
    }
    done.summary = match beside {
        true => format!("{}; {what}", done.summary),
        false => format!(
            "{}{}",
            what.get(..1).unwrap_or_default().to_uppercase(),
            what.get(1..).unwrap_or_default()
        ),
    };
    *given = match look {
        None => Value::from(NONE),
        Some(look) => {
            let corner = if is(CORNER) {
                " without its corner, and"
            } else {
                ", but"
            };
            let note =
                format!("a shape a person draws in PowerPoint has the look{corner} does not follow it when it changes");
            match asked {
                true => json!({"look": look, "masters": of.get(MASTERS), "note": note}),
                false => json!({"look": look, "masters": of.get(MASTERS)}),
            }
        }
    };
    let warning = match (look, asked) {
        _ if !theirs => return,
        (Some(_), true) => "this replaced a default shape a person set in PowerPoint; none brings that back",
        (Some(_), false) => {
            "a person set another default shape in PowerPoint: it stays; default_shape given again replaces it"
        }
        (None, _) => "a person set another default shape in PowerPoint: it stays",
    };
    done.warnings.push(warning.to_owned());
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
