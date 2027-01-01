//! Owns: `ppt_set_theme`'s `looks`: each name and its words read ([`Given::read`]; an object, as other
//! tools take a fill or a shadow, is refused with the words that say the same, [`words_of`]), made or
//! changed among the looks the deck keeps ([`Given::write`]; a hex that is one theme colour's
//! exactly becomes it), and the reply.
//!
//! Must not: read a look's words (`crate::looks::words`), or keep them (`ooxml_slides::looks`).

use super::edit_master::Again;
use super::table_style::themed;
use crate::args::SetThemeLook;
use crate::edit::Working;
use crate::looks::words::{LookChange, LookWords, EXAMPLE};
use ooxml_base::pyfmt::repr_str;
use ooxml_slides::looks::{home, looks_in, with_looks, KeptLook};
use ooxml_tools::{Done, NameOr, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

const WHERE: &str = "tools-slides:looks";
/// The argument, and the reply's member.
pub(super) const KEY: &str = "looks";
/// The most looks a deck keeps, and the most characters of a name.
const MOST: usize = 24;
const LONGEST: usize = 40;

/// The call's `looks`, read.
pub(super) struct Given<'a> {
    looks: Vec<(&'a str, LookChange)>,
}

impl<'a> Given<'a> {
    /// `given` read; `again` the call, for a refusal's way out.
    ///
    /// # Errors
    /// A name that is blank, too long, `none` or given twice; a look that is an object, or whose
    /// words are not read.
    pub(super) fn read(given: &'a [SetThemeLook], again: Again<'a>) -> Result<Given<'a>, ToolError> {
        if given.iter().any(|look| matches!(look.look, NameOr::Given(_))) {
            return Err(object_refused(given, again));
        }
        let mut looks: Vec<(&str, LookChange)> = Vec::new();
        for (at, look) in given.iter().enumerate() {
            let name = look.name.trim();
            let wrong = if name.is_empty() {
                Some("a look has a name, like 'card'".to_owned())
            } else if name.eq_ignore_ascii_case("none") {
                Some("none is no name for a look: it says that a shape has none".to_owned())
            } else if name.chars().count() > LONGEST {
                let length = name.chars().count();
                Some(format!(
                    "a look's name has at most {LONGEST} characters; this has {length}"
                ))
            } else if looks.iter().any(|(other, _)| same(other, name)) {
                Some(format!("the look {} is given twice; give each once", repr_str(name)))
            } else {
                None
            };
            if let Some(message) = wrong {
                let way_out = WayOut::one(json!({"name": "card", "look": EXAMPLE}));
                return Err(
                    ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(format!("{KEY}[{at}].name"))
                );
            }
            let NameOr::Name(words) = &look.look else { continue };
            let change = LookChange::read(words).map_err(|error| error.at(format!("{KEY}[{at}].look")))?;
            looks.push((name, change));
        }
        Ok(Given { looks })
    }

    /// The looks made or changed in `working`; what the reply says of them.
    ///
    /// # Errors
    /// More looks than a deck keeps; one that would say nothing; one there whose words are not read
    /// here, changed.
    pub(super) fn write(&self, working: &mut Working) -> Result<Value, ToolError> {
        let deck = working.deck_now()?;
        let theme = home(&deck).map_err(|e| internal(&e))?;
        let theme = theme.ok_or_else(|| internal(&"the deck has no theme"))?;
        let tree = working.tree(&theme)?;
        let mut kept = looks_in(tree.root());
        let (mut said, mut made, mut changed) = (Map::new(), Vec::new(), Vec::new());
        let mut icons = false;
        for (at, (name, change)) in self.looks.iter().enumerate() {
            let there = kept.iter().position(|look| same(&look.name, name));
            let refused = |message: String| {
                let way_out = WayOut::one(Value::from(EXAMPLE));
                ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(format!("{KEY}[{at}].look"))
            };
            let before = there.and_then(|at| kept.get(at)).map(|look| look.words.as_str());
            // (one a later version wrote, not read here, is said anew)
            let own = before.and_then(LookWords::kept).unwrap_or_default();
            let mut look = own.changed(change);
            themed(&deck, look.colours_mut())?;
            if look.is_empty() {
                return Err(refused(format!("the look {} would say nothing", repr_str(name))));
            }
            icons |= look.icon.is_some();
            let words = look.to_string();
            let name = match there.and_then(|at| kept.get_mut(at)) {
                Some(look) => {
                    if look.words != words {
                        changed.push(look.name.clone());
                        look.words.clone_from(&words);
                    }
                    look.name.clone()
                }
                None => {
                    made.push((*name).to_owned());
                    kept.push(KeptLook {
                        name: (*name).to_owned(),
                        words: words.clone(),
                    });
                    (*name).to_owned()
                }
            };
            said.insert(name, Value::from(words));
        }
        if kept.len() > MOST && !made.is_empty() {
            let count = kept.len();
            let message =
                format!("a deck keeps at most {MOST} looks; with these it would have {count}: change one there");
            let there = kept
                .into_iter()
                .map(|look| look.name)
                .filter(|name| !made.contains(name));
            let way_out = WayOut::names(there).unwrap_or_else(|| WayOut::one(Value::from("card")));
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(KEY));
        }
        if !made.is_empty() || !changed.is_empty() {
            let root = with_looks(tree.root(), &kept);
            working.put(&theme, tree.with_root(Arc::new(root)));
        }
        Ok(json!({"said": said, MADE: made, CHANGED: changed, ICONS: icons}))
    }
}

/// What the edit says for [`said`] alone.
const MADE: &str = "made";
const CHANGED: &str = "changed";
const ICONS: &str = "icons";

/// The looks in the reply `out`, each in its words, and what was done said in `done`'s lists and
/// summary (beside what else the call did, where `beside`).
pub(super) fn said(out: &mut Value, done: &mut Done, beside: bool) {
    let Some(looks) = out.get_mut(KEY) else { return };
    let given = looks.take();
    let names = |key: &str| -> Vec<String> {
        let names = given.get(key).and_then(Value::as_array).into_iter().flatten();
        names.filter_map(Value::as_str).map(repr_str).collect()
    };
    let (made, changed) = (names(MADE), names(CHANGED));
    let icons = given.get(ICONS) == Some(&Value::Bool(true));
    *looks = given.get("said").cloned().unwrap_or_default();
    let mut what: Vec<String> = Vec::new();
    for (names, verb) in [(&made, "made"), (&changed, "changed")] {
        if !names.is_empty() {
            let looks = if names.len() == 1 { "the look" } else { "the looks" };
            what.push(format!("{verb} {looks} {}", names.join(", ")));
        }
    }
    if what.is_empty() {
        what.push("the looks were so already".to_owned());
    } else {
        done.changed.push(KEY.to_owned());
    }
    let what = what.join("; ");
    done.summary = if beside {
        format!("{}; {what}", done.summary)
    } else {
        let mut letters = what.chars();
        let first = letters.next().map(char::to_uppercase);
        first.into_iter().flatten().chain(letters).collect()
    };
    if icons {
        done.warnings
            .push("a look's icon is kept, but nothing uses it yet".to_owned());
    }
    if !changed.is_empty() {
        done.warnings
            .push("shapes that have a look already keep what it gave them; new ones get it as it is now".to_owned());
    }
}

/// Whether two names are one look's.
fn same(one: &str, other: &str) -> bool {
    one.to_lowercase() == other.to_lowercase()
}

/// The refusal of looks given as objects: the call with each in words that say the same.
fn object_refused(given: &[SetThemeLook], again: Again<'_>) -> ToolError {
    let (mut looks, mut first, mut left, mut wrong) = (Vec::new(), None, Vec::new(), Vec::new());
    for (at, look) in given.iter().enumerate() {
        let words = match &look.look {
            NameOr::Name(words) => words.clone(),
            NameOr::Given(object) => {
                first.get_or_insert(at);
                let (words, others, error) = words_of(object);
                left.extend(
                    others
                        .into_iter()
                        .filter(|name| !left.contains(name))
                        .collect::<Vec<_>>(),
                );
                wrong.extend(error);
                words
            }
        };
        looks.push(json!({"name": look.name, "look": words}));
    }
    let mut message = "a look is said in words, not as an object".to_owned();
    if !left.is_empty() {
        message.push_str(&format!("; a look has no {}", left.join(", ")));
    }
    for error in wrong {
        message.push_str(&format!("; {error}"));
    }
    let field = format!("{KEY}[{}].look", first.unwrap_or_default());
    again.refused(message, Some(&field), KEY, Value::Array(looks))
}

/// The words that say what `object` does, a look in the shape other tools take its pieces in, and
/// the members that are no part of a look; and what is wrong with a piece that is not read, its words
/// as given.
fn words_of(object: &Map<String, Value>) -> (String, Vec<String>, Option<String>) {
    let word = |value: &Value| match value {
        Value::String(text) => Some(text.trim().to_owned()).filter(|text| !text.is_empty()),
        Value::Number(number) => Some(number.to_string()),
        _ => None,
    };
    let flag = |name: &str, value: &Value| match value {
        Value::Bool(true) => Some(name.to_owned()),
        Value::Bool(false) => Some(format!("not {name}")),
        _ => None,
    };
    // each of `names` that `of` has, in their order, a number under its own name where `named`
    let members = |of: &Value, names: &[&str], named: bool| -> Option<String> {
        let Value::Object(of) = of else { return word(of) };
        let said = names.iter().filter_map(|name| {
            let said = word(of.get(*name)?)?;
            Some(if named && *name != "color" {
                format!("{name} {said}")
            } else {
                said
            })
        });
        let said: Vec<String> = said.collect();
        (!said.is_empty()).then(|| said.join(" "))
    };
    let (mut pieces, mut text, mut left) = (Vec::new(), [None, None, None, None], Vec::new());
    for (name, value) in object {
        let said = match name.as_str() {
            "fill" | "gradient" => gradient_words(value)
                .or_else(|| word(value))
                .map(|said| format!("fill {said}")),
            "line" => members(value, &["color", "width", "dash"], false).map(|said| format!("line {said}")),
            "corner" => word(value).map(|said| format!("corner {said}")),
            "shadow" => {
                members(value, &["color", "blur", "distance", "angle"], true).map(|said| format!("shadow {said}"))
            }
            "picture" | "icon" => members(value, &["color", "size"], false).map(|said| format!("icon {said}")),
            "text" | "size" | "bold" | "italic" => {
                let [colour, size, bold, italic] = &mut text;
                match name.as_str() {
                    "text" => *colour = members(value, &["color", "size"], false),
                    "size" => *size = word(value),
                    "bold" => *bold = flag("bold", value),
                    _ => *italic = flag("italic", value),
                }
                continue;
            }
            _ => None,
        };
        match said {
            Some(said) => pieces.push(said),
            None if value.is_null() => {}
            None => left.push(name.clone()),
        }
    }
    let text: Vec<String> = text.into_iter().flatten().collect();
    if !text.is_empty() {
        pieces.push(format!("text {}", text.join(" ")));
    }
    let words = pieces.join("; ");
    match LookChange::read(&words) {
        Ok(change) => (change.says.to_string(), left, None),
        Err(error) => (words, left, Some(error.message().to_owned())),
    }
}

/// A gradient argument (`stops`, `kind`, `angle`) in words.
fn gradient_words(value: &Value) -> Option<String> {
    let stops = value.get("stops")?.as_array()?;
    let stops = stops.iter().filter_map(|stop| {
        let colour = stop.get("color")?.as_str()?;
        Some(match stop.get("position").and_then(Value::as_f64) {
            Some(position) => format!("{colour} {position}%"),
            None => colour.to_owned(),
        })
    });
    let mut said = stops.collect::<Vec<_>>().join(" > ");
    let kind = value.get("kind").or_else(|| value.get("path")).and_then(Value::as_str);
    match (
        kind.filter(|kind| *kind != "linear"),
        value.get("angle").and_then(Value::as_f64),
    ) {
        (Some(kind), _) => said.push_str(&format!(" {kind}")),
        (None, Some(angle)) => said.push_str(&format!(" {angle}")),
        (None, None) => {}
    }
    Some(said)
}

fn internal(e: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(e.to_string(), WHERE)
}
