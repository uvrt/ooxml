//! A call's arguments checked against its schema and normalised, as today's Python
//! validator does it (`schema.py`, `validate_call`), with the same messages.
//!
//! Owns: the walk over the arguments (unknown names with "did you mean" and "belongs one
//! level up/down", required ones, types, enums, bounds, formats), the schema-level intent
//! rules applied on the way (`orSingle`, `orMap`, `orInteger`, `orNumber`, `orNull`,
//! `orText`, `orObject`, `orNumeric`, `valueAliases`, a `null` optional read as absent, `3.0` read as `3`, and the declared
//! `empty_is_absent`), the notes they add, and for each problem the way out
//! ([`CallError::retry`]: the options, or a value that would do at the field).
//!
//! Must not: know tool names, aliases of argument names, defaults or document kinds
//! ([`crate::intent`] applies those around this walk).

use crate::arg_path::ArgPath;
use crate::difflib::{close_match, fold};
use crate::pyfmt::{number, repr_str};
use crate::schema::{ArrayNode, Bound, Format, Kind, NumberNode, ObjectNode, Schema, StringNode};
use serde_json::{json, Map, Value};
use std::borrow::Cow;

mod meant;

/// What is wrong with a call; every refusal site of the tool contract is one of these, so
/// a test can walk them all ([`Problem::ALL`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Problem {
    /// The arguments are not JSON.
    NotJson,
    /// An object argument is not an object.
    NotObject,
    /// A name the schema does not have.
    UnknownArgument,
    /// A required argument is missing.
    Required,
    /// An argument and its alias both given.
    AliasTwice,
    /// Not exactly one of a group given.
    NotExactlyOne,
    /// Not an array.
    NotArray,
    /// Fewer items than `minItems`.
    TooFewItems,
    /// More items than `maxItems`.
    TooManyItems,
    /// Not a string (nor a number where one may stand in).
    NotString,
    /// Not one of the enum's values.
    NotInEnum,
    /// Shorter than `minLength`.
    TooShort,
    /// Longer than `maxLength`.
    TooLong,
    /// Not a date or date-time of the format.
    NotFormat,
    /// Not `true` or `false`.
    NotBoolean,
    /// Not a number.
    NotNumber,
    /// Not a whole number.
    NotWhole,
    /// Below `minimum`.
    BelowMinimum,
    /// Above `maximum`.
    AboveMaximum,
}

impl Problem {
    /// Every problem.
    pub const ALL: [Problem; 19] = [
        Self::NotJson,
        Self::NotObject,
        Self::UnknownArgument,
        Self::Required,
        Self::AliasTwice,
        Self::NotExactlyOne,
        Self::NotArray,
        Self::TooFewItems,
        Self::TooManyItems,
        Self::NotString,
        Self::NotInEnum,
        Self::TooShort,
        Self::TooLong,
        Self::NotFormat,
        Self::NotBoolean,
        Self::NotNumber,
        Self::NotWhole,
        Self::BelowMinimum,
        Self::AboveMaximum,
    ];
}

/// The way out of a problem.
#[derive(Debug, Clone, PartialEq)]
pub enum Retry {
    /// The values or names to choose from.
    Options(Vec<Value>),
    /// A value at the field that would pass: `fill` when it only shows the kind wanted.
    Value {
        /// The value.
        value: Value,
        /// Whether the caller must replace it with its own.
        fill: bool,
    },
    /// The whole arguments, every required one shown by an example.
    Example,
}

/// A call that does not match its schema.
#[derive(Debug, Clone, PartialEq)]
pub struct CallError {
    /// What is wrong.
    pub problem: Problem,
    /// The message, as Python writes it.
    pub message: String,
    /// The dotted path of the argument (`box.x`, `cells[2].text`); `None` for the whole.
    pub field: Option<String>,
    /// The way out.
    pub retry: Retry,
}

impl CallError {
    pub(crate) fn new(problem: Problem, message: String, field: &str, retry: Retry) -> Box<Self> {
        let field = (!field.is_empty()).then(|| field.to_owned());
        Box::new(Self {
            problem,
            message,
            field,
            retry,
        })
    }
}

type Outer<'a> = Option<(&'a ObjectNode, ArgPath<'a>)>;

/// `arguments` checked against the object `root` and normalised; `notes` gets a line for
/// each value read as another.
///
/// # Errors
/// The first problem found, as [`CallError`].
pub fn validate(root: &ObjectNode, arguments: &Value, notes: &mut Vec<String>) -> Result<Value, Box<CallError>> {
    let checked = checked_root(root, arguments, notes, None)?;
    Ok(checked.apply(arguments.clone()))
}

/// [`validate`] of arguments the caller gives up: what passes as given is moved into the
/// result, never copied (phase 5, A3: a call's rows are one tree, not two). On a problem,
/// the arguments come back untouched with it, for the refusal's way out.
///
/// # Errors
/// The first problem found, as [`CallError`], and the arguments as given.
#[allow(clippy::result_large_err)] // the arguments go back to the caller, as given
pub fn validate_owned(
    root: &ObjectNode,
    arguments: Value,
    notes: &mut Vec<String>,
) -> Result<Map<String, Value>, (Box<CallError>, Value)> {
    validate_apart(root, arguments, None, notes)
}

/// [`validate_owned`] of arguments whose property `apart` (a typed field, [`crate::typed`])
/// was read apart and taken: it counts as given and as taken, and is not in `arguments`.
///
/// # Errors
/// As [`validate_owned`].
#[allow(clippy::result_large_err)] // the arguments go back to the caller, as given
pub fn validate_apart(
    root: &ObjectNode,
    arguments: Value,
    apart: Option<&str>,
    notes: &mut Vec<String>,
) -> Result<Map<String, Value>, (Box<CallError>, Value)> {
    let checked = match checked_root(root, &arguments, notes, apart) {
        Ok(checked) => checked,
        Err(error) => return Err((error, arguments)),
    };
    match checked.apply(arguments) {
        Value::Object(map) => Ok(map),
        // (the root is an object: checked_root refuses anything else)
        other => Err((not_object(), other)),
    }
}

fn not_object() -> Box<CallError> {
    CallError::new(
        Problem::NotObject,
        "the arguments must be a JSON object".into(),
        "",
        Retry::Example,
    )
}

fn checked_root<'s>(
    root: &'s ObjectNode,
    arguments: &Value,
    notes: &mut Vec<String>,
    apart: Option<&str>,
) -> Result<Checked<'s>, Box<CallError>> {
    if !arguments.is_object() {
        return Err(not_object());
    }
    object(root, arguments, ArgPath::ROOT, notes, (None, apart))
}

/// A value as the walk reads it, against the value given: the same, a new value, or (an
/// object, an array) the given one with some of its members read as others. The walk only
/// borrows the arguments; [`Checked::apply`] then makes the result from them, moving what
/// is the same -- byte for byte what a rebuild of every value would make.
#[derive(Debug)]
enum Checked<'s> {
    /// Exactly as given.
    Same,
    /// Another value.
    New(Value),
    /// An object made of the given one's properties, in the schema's order: each kept
    /// property's name and how it reads (properties not named here are left out).
    Fields(Vec<(&'s str, Checked<'s>)>),
    /// The given array with the items at these indexes read as others.
    Items(Vec<(usize, Checked<'s>)>),
}

impl Checked<'_> {
    fn is_same(&self) -> bool {
        matches!(self, Checked::Same)
    }

    /// The value it reads as, made from `given` (the value it was checked against).
    fn apply(self, given: Value) -> Value {
        match (self, given) {
            (Checked::Same, given) => given,
            (Checked::New(value), _) => value,
            (Checked::Fields(fields), Value::Object(mut map)) => {
                let mut out = Map::new();
                for (name, checked) in fields {
                    if let Some(value) = map.remove(name) {
                        out.insert(name.to_owned(), checked.apply(value));
                    }
                }
                Value::Object(out)
            }
            (Checked::Items(changed), Value::Array(mut items)) => {
                for (index, checked) in changed {
                    if let Some(item) = items.get_mut(index) {
                        let given = std::mem::take(item);
                        *item = checked.apply(given);
                    }
                }
                Value::Array(items)
            }
            // (a walk of another value: never made)
            (_, given) => given,
        }
    }
}

/// The member `name` of a JSON object: a small object's by comparing names (a cell's one
/// key), a larger one's by its hash.
fn member<'v>(map: &'v Map<String, Value>, name: &str) -> Option<&'v Value> {
    if map.len() <= SMALL_OBJECT {
        map.iter().find(|(key, _)| *key == name).map(|(_, value)| value)
    } else {
        map.get(name)
    }
}

/// The members an object may have to be looked up by name rather than by hash.
const SMALL_OBJECT: usize = 8;

fn label(at: ArgPath<'_>) -> String {
    if at.is_empty() {
        "the arguments".to_owned()
    } else {
        at.to_string()
    }
}

pub(crate) fn join(where_: &str, name: &str) -> String {
    if where_.is_empty() {
        name.to_owned()
    } else {
        format!("{where_}.{name}")
    }
}

fn check<'s>(
    schema: &'s Schema,
    value: &Value,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
    outer: Outer<'_>,
) -> Result<Checked<'s>, Box<CallError>> {
    if value.is_null() && schema.or_null {
        return Ok(Checked::Same);
    }
    match &schema.kind {
        Kind::Object(node) => object(node, value, at, notes, (outer, None)),
        Kind::Free => match value {
            Value::Object(_) => Ok(Checked::Same),
            _ => Err(type_error(Problem::NotObject, "must be an object", schema, at)),
        },
        Kind::Named(values) => meant::named(values, schema, value, at, notes),
        Kind::Array(node) => array(node, schema, value, at, notes, outer),
        Kind::String(node) => string(node, schema, value, at, notes, outer),
        Kind::Boolean => match value {
            Value::Bool(_) => Ok(Checked::Same),
            _ => Err(type_error(Problem::NotBoolean, "must be true or false", schema, at)),
        },
        Kind::Integer(node) => numeric(node, true, schema, value, at),
        Kind::Number(node) => numeric(node, false, schema, value, at),
    }
}

/// The problem at `at`, its path written out (the walk writes a path only here).
fn refused(problem: Problem, message: String, at: ArgPath<'_>, retry: Retry) -> Box<CallError> {
    CallError::new(problem, message, &at.to_string(), retry)
}

fn type_error(problem: Problem, what: &str, schema: &Schema, at: ArgPath<'_>) -> Box<CallError> {
    let where_ = at.to_string();
    let retry = Retry::Value {
        value: example(schema, &where_),
        fill: true,
    };
    CallError::new(problem, format!("{} {what}", label(at)), &where_, retry)
}

/// An object given as the one word `text` of its argument `name` (`text_as`), told in `notes`.
fn worded<'s>(
    node: &'s ObjectNode,
    name: &str,
    text: &str,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
    from: (Outer<'_>, Option<&str>),
) -> Result<Checked<'s>, Box<CallError>> {
    let read = json!({ name: text });
    notes.push(format!(
        "{at}: {} read as {}",
        repr_str(text),
        crate::pyfmt::repr(&read)
    ));
    let checked = object(node, &read, at, notes, from)?;
    Ok(Checked::New(checked.apply(read)))
}

/// An object checked; `apart`: the property read apart and taken (the arguments' only).
fn object<'s>(
    node: &'s ObjectNode,
    value: &Value,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
    (outer, apart): (Outer<'_>, Option<&str>),
) -> Result<Checked<'s>, Box<CallError>> {
    if let (Some(name), Value::String(text)) = (&node.text_as, value) {
        return worded(node, name, text, at, notes, (outer, apart));
    }
    let Value::Object(given) = value else {
        let schema = Schema::new(Kind::Object(node.clone()));
        return Err(type_error(Problem::NotObject, "must be an object", &schema, at));
    };
    if let Some(unknown) = given.keys().find(|key| node.property(key).is_none()) {
        let name = at.name(unknown).to_string();
        let sent = node.properties().iter().filter(|p| !p.intent.not_sent);
        let names: Vec<&str> = sent.map(|p| p.name.as_str()).collect();
        let refused = node
            .properties()
            .iter()
            .find(|p| p.intent.refused_aliases.iter().any(|a| a == unknown))
            .map(|p| format!("; did you mean {}?", repr_str(&p.name)));
        let hint = refused
            .or_else(|| misplaced(unknown, node, at, outer))
            .unwrap_or_else(|| did_you_mean(unknown, &names));
        let mut sorted: Vec<&str> = names.clone();
        sorted.sort_unstable();
        let options = sorted.into_iter().map(Value::from).collect();
        return Err(CallError::new(
            Problem::UnknownArgument,
            format!("unknown argument {}{hint}", repr_str(&name)),
            &name,
            Retry::Options(options),
        ));
    }
    // The same as given while each property kept is the given one's next, as given: the
    // fields are written out only from the first that is not.
    let mut fields: Option<Vec<(&'s str, Checked<'s>)>> = None;
    let mut in_order = given.keys();
    let mut kept = 0usize;
    for property in node.properties() {
        if apart == Some(property.name.as_str()) {
            continue;
        }
        let path = at.name(&property.name);
        let found = member(given, &property.name).filter(|v| !v.is_null());
        let found = match found {
            Some(v) if property.intent.empty_is_absent && !property.required && is_empty(v) => {
                notes.push(format!("{path} ignored: it is empty"));
                None
            }
            other => other,
        };
        let Some(found) = found else {
            if property.required {
                let path = path.to_string();
                let retry = Retry::Value {
                    value: example(&property.schema, &path),
                    fill: true,
                };
                return Err(CallError::new(
                    Problem::Required,
                    format!("{} is required", repr_str(&path)),
                    &path,
                    retry,
                ));
            }
            continue;
        };
        let checked = check(&property.schema, found, path, notes, Some((node, at)))?;
        if fields.is_none() && checked.is_same() && in_order.next().is_some_and(|key| *key == property.name) {
            kept += 1;
            continue;
        }
        fields
            .get_or_insert_with(|| same_fields(node, given, kept))
            .push((property.name.as_str(), checked));
    }
    Ok(match fields {
        None if kept == given.len() => Checked::Same,
        None => Checked::Fields(same_fields(node, given, kept)),
        Some(fields) => Checked::Fields(fields),
    })
}

/// The first `count` properties of `given`, each kept as given (the walk found them the
/// same and in the schema's order).
fn same_fields<'s>(node: &'s ObjectNode, given: &Map<String, Value>, count: usize) -> Vec<(&'s str, Checked<'s>)> {
    given
        .keys()
        .take(count)
        .filter_map(|key| node.property(key))
        .map(|property| (property.name.as_str(), Checked::Same))
        .collect()
}

/// A value that asks for nothing: `false`, `""`, an empty array or object (not `0`, which
/// is a measure).
#[must_use]
pub fn is_empty(value: &Value) -> bool {
    match value {
        Value::Bool(b) => !b,
        Value::String(s) => s.is_empty(),
        Value::Array(items) => items.is_empty(),
        Value::Object(map) => map.is_empty(),
        Value::Null | Value::Number(_) => false,
    }
}

fn did_you_mean(value: &str, options: &[&str]) -> String {
    match close_match(value, options) {
        Some(found) if found != value => format!("; did you mean {}?", repr_str(&found)),
        _ => String::new(),
    }
}

/// What to say of `text`, given as a value of the enum at `at`, when it names another argument
/// beside that one (`include: ["contrast"]`): to give that argument, with an example where the
/// schema has one ([`shown_example`]).
fn own_argument(text: &str, at: ArgPath<'_>, outer: Outer<'_>) -> Option<String> {
    let (node, up_at) = outer?;
    let property = node.property(text)?;
    let given = at.to_string();
    let field = match given.strip_suffix(']').and_then(|g| g.rsplit_once('[')) {
        Some((array, _)) => array,
        None => &given,
    };
    let meant = up_at.name(text).to_string();
    if meant == field {
        return None;
    }
    let example = shown_example(&property.schema).map_or_else(String::new, |e| format!(", for example {e}"));
    Some(format!(
        "; {meant} is an argument of its own, not a value of {field}: give {meant}{example}"
    ))
}

/// A value the schema itself shows for an argument: `true`, an enum's first, or the number its
/// description explains (`4.5 is WCAG's`, `8 is usual`) within its bounds; `None` otherwise.
fn shown_example(schema: &Schema) -> Option<String> {
    let (node, whole) = match &schema.kind {
        Kind::Boolean => return Some("true".to_owned()),
        Kind::String(node) => return node.values.first().map(|v| repr_str(v)),
        Kind::Integer(node) => (node, true),
        Kind::Number(node) => (node, false),
        _ => return None,
    };
    let words: Vec<&str> = schema.description.as_deref()?.split_whitespace().collect();
    words.windows(2).find_map(|pair| {
        let [number, "is"] = pair else { return None };
        let x: f64 = number.parse().ok()?;
        let within = x.is_finite()
            && node.minimum.is_none_or(|m| x >= m.as_f64())
            && node.maximum.is_none_or(|m| x <= m.as_f64());
        (within && (!whole || x.fract() == 0.0)).then(|| (*number).to_owned())
    })
}

/// Where an unknown `key` of the object at `where_` belongs when it is a property one
/// level up or one level down.
fn misplaced(key: &str, node: &ObjectNode, at: ArgPath<'_>, outer: Outer) -> Option<String> {
    let where_ = &at.to_string();
    let folded = fold(key);
    let named = |object: &ObjectNode| -> Option<String> {
        // Python's dict of folded names: the last name of a folded key wins.
        object
            .properties()
            .iter()
            .rev()
            .find(|p| fold(&p.name) == folded)
            .map(|p| p.name.clone())
    };
    if let Some((up, up_at)) = outer {
        if let Some(meant) = named(up) {
            let up_where = &up_at.to_string();
            let inner = if up_where.is_empty() {
                where_.to_owned()
            } else {
                where_
                    .get(up_where.len()..)
                    .unwrap_or("")
                    .trim_start_matches('.')
                    .to_owned()
            };
            let place = if up_where.is_empty() {
                "at the top level".to_owned()
            } else {
                format!("on {up_where}")
            };
            return Some(format!("; {meant} belongs one level up, {place}, not in {inner}"));
        }
    }
    let mut below = Vec::new();
    for property in node.properties() {
        let (child, many) = match &property.schema.kind {
            Kind::Array(array) => (&array.items, true),
            _ => (&property.schema, false),
        };
        if let Kind::Object(object) = &child.kind {
            if let Some(meant) = named(object) {
                below.push(format!(
                    "{}{}.{meant}",
                    join(where_, &property.name),
                    if many { "[]" } else { "" }
                ));
            }
        }
    }
    match below.as_slice() {
        [] => None,
        [one] => Some(format!("; {key} belongs one level down: {one}")),
        many => Some(format!(
            "; {key} belongs one level down, in one of: {}",
            many.join(", ")
        )),
    }
}

/// An `orMap` array's two item properties, in order.
fn pair_names(items: &Schema) -> Option<(&str, &str)> {
    let object = items.as_object()?;
    match object.properties() {
        [a, b] if a.required && b.required && a.schema.type_name() == "string" && b.schema.type_name() == "string" => {
            Some((a.name.as_str(), b.name.as_str()))
        }
        _ => None,
    }
}

fn array<'s>(
    node: &'s ArrayNode,
    schema: &Schema,
    value: &Value,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
    outer: Outer<'_>,
) -> Result<Checked<'s>, Box<CallError>> {
    // Borrowed unless an intent rule reads it as another value: then a new value, made of
    // that one.
    let mut value = Cow::Borrowed(value);
    if node.map_as_pairs {
        if let (Value::Object(map), Some((first, second))) = (&*value, pair_names(&node.items)) {
            let pairs: Vec<Value> = map
                .iter()
                .map(|(a, b)| {
                    let mut pair = Map::new();
                    pair.insert(first.to_owned(), Value::from(a.as_str()));
                    pair.insert(second.to_owned(), b.clone());
                    Value::Object(pair)
                })
                .collect();
            notes.push(format!(
                "{} given as an object: read as {} pair(s) {{{first}, {second}}}",
                label(at),
                pairs.len()
            ));
            value = Cow::Owned(Value::Array(pairs));
        }
    }
    if node.single_as_list && !value.is_array() {
        // One item in the array's place: a one-item array, when it is an item.
        let mut ignored = Vec::new();
        if check(&node.items, &value, at.index(0), &mut ignored, outer).is_ok() {
            value = Cow::Owned(Value::Array(vec![value.into_owned()]));
        }
    }
    let Value::Array(items) = &*value else {
        return Err(type_error(Problem::NotArray, "must be an array", schema, at));
    };
    if let Some(least) = node.min_items {
        if items.len() < usize::from(least) {
            let retry = Retry::Value {
                value: example(schema, &at.to_string()),
                fill: true,
            };
            let message = format!("{} needs at least {least} item(s)", label(at));
            return Err(refused(Problem::TooFewItems, message, at, retry));
        }
    }
    if let Some(most) = node.max_items {
        if items.len() as u64 > most {
            let kept: Vec<Value> = items
                .iter()
                .take(usize::try_from(most).unwrap_or(usize::MAX))
                .cloned()
                .collect();
            let retry = Retry::Value {
                value: Value::Array(kept),
                fill: true,
            };
            let message = format!("{} has {} items; at most {most}", label(at), items.len());
            return Err(refused(Problem::TooManyItems, message, at, retry));
        }
    }
    let mut changed = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let checked = check(&node.items, item, at.index(index), notes, outer)?;
        if !checked.is_same() {
            changed.push((index, checked));
        }
    }
    let checked = if changed.is_empty() {
        Checked::Same
    } else {
        Checked::Items(changed)
    };
    Ok(match value {
        Cow::Borrowed(_) => checked,
        Cow::Owned(made) => Checked::New(checked.apply(made)),
    })
}

fn string<'s>(
    node: &'s StringNode,
    schema: &Schema,
    value: &Value,
    at: ArgPath<'_>,
    notes: &mut Vec<String>,
    outer: Outer<'_>,
) -> Result<Checked<'s>, Box<CallError>> {
    if let (Some(object), Value::Object(_)) = (&node.or_object, value) {
        return check(object, value, at, notes, outer);
    }
    if let Value::Number(_) = value {
        if let Some(least) = node.or_integer {
            let whole = NumberNode {
                minimum: Some(Bound::Int(least)),
                ..NumberNode::default()
            };
            return numeric(&whole, true, &Schema::new(Kind::Integer(whole.clone())), value, at);
        }
        if node.or_number {
            let any = NumberNode::default();
            return numeric(&any, false, &Schema::new(Kind::Number(any.clone())), value, at);
        }
    }
    if node.or_bool && value.is_boolean() {
        return Ok(Checked::Same);
    }
    let Value::String(text) = value else {
        let what = if node.or_number && node.or_bool {
            "must be a number, true, false or a string"
        } else if node.or_number {
            "must be a number or a string"
        } else if node.or_integer.is_some() {
            "must be a whole number or a string"
        } else {
            "must be a string"
        };
        return Err(type_error(Problem::NotString, what, schema, at));
    };
    let mut text = Cow::Borrowed(text);
    if !node.value_aliases.is_empty() && !node.values.contains(&*text) {
        let lower = text.to_lowercase();
        // Python's dict of lower-cased aliases: the last of a folded alias wins.
        if let Some((_, meant)) = node
            .value_aliases
            .iter()
            .rev()
            .find(|(alias, _)| alias.to_lowercase() == lower)
        {
            notes.push(format!("{} {} read as {}", label(at), repr_str(&text), repr_str(meant)));
            text = Cow::Owned(meant.clone());
        }
    }
    if !node.values.is_empty() && !node.values.contains(&*text) {
        let options: Vec<&str> = node.values.iter().map(String::as_str).collect();
        let message = format!(
            "{} is {}; not one of the allowed values{}",
            label(at),
            repr_str(&text),
            own_argument(&text, at, outer).unwrap_or_else(|| did_you_mean(&text, &options))
        );
        let retry = Retry::Options(node.values.iter().map(|v| Value::from(v.as_str())).collect());
        return Err(refused(Problem::NotInEnum, message, at, retry));
    }
    lengths_and_format(node, schema, &text, at)?;
    Ok(match text {
        Cow::Borrowed(_) => Checked::Same,
        Cow::Owned(text) => Checked::New(Value::String(text)),
    })
}

/// A string's `minLength`, `maxLength` and `format`.
fn lengths_and_format(node: &StringNode, schema: &Schema, text: &str, at: ArgPath<'_>) -> Result<(), Box<CallError>> {
    let length = text.chars().count() as u64;
    if let Some(least) = node.min_length.filter(|least| length < *least) {
        let message = format!("{} must be at least {least} characters", label(at));
        let retry = Retry::Value {
            value: example(schema, &at.to_string()),
            fill: true,
        };
        return Err(refused(Problem::TooShort, message, at, retry));
    }
    if let Some(most) = node.max_length.filter(|most| length > *most) {
        let message = format!("{} is {length} characters; at most {most}", label(at));
        let cut: String = text.chars().take(usize::try_from(most).unwrap_or(usize::MAX)).collect();
        let retry = Retry::Value {
            value: Value::String(cut),
            fill: true,
        };
        return Err(refused(Problem::TooLong, message, at, retry));
    }
    if let Some(format) = node.format {
        let (ok, what) = match format {
            Format::Date => (crate::dates::is_date(text), "must be a date, YYYY-MM-DD"),
            Format::DateTime => (
                crate::dates::is_date_time(text),
                "must be a date-time, YYYY-MM-DDThh:mm:ssZ",
            ),
        };
        if !ok {
            return Err(type_error(Problem::NotFormat, what, schema, at));
        }
    }
    Ok(())
}

fn numeric<'s>(
    node: &NumberNode,
    whole: bool,
    schema: &Schema,
    value: &Value,
    at: ArgPath<'_>,
) -> Result<Checked<'s>, Box<CallError>> {
    if let (true, Value::String(text)) = (node.or_numeric, value) {
        if let Some(read) = meant::number_text(text).map(Value::Number) {
            let checked = numeric(node, whole, schema, &read, at)?;
            return Ok(Checked::New(checked.apply(read)));
        }
    }
    let Value::Number(n) = value else {
        return Err(type_error(Problem::NotNumber, "must be a number", schema, at));
    };
    let mut n = Cow::Borrowed(n);
    if whole && n.is_f64() {
        let float = n.as_f64().unwrap_or(f64::NAN);
        if float.fract() != 0.0 || !float.is_finite() {
            let retry = Retry::Value {
                value: Value::from(float.round()),
                fill: true,
            };
            let message = format!("{} must be a whole number", label(at));
            return Err(refused(Problem::NotWhole, message, at, retry));
        }
        #[allow(clippy::cast_possible_truncation)] // whole and finite
        let int = float as i64;
        n = Cow::Owned(int.into());
    }
    let float = n.as_f64().unwrap_or(0.0);
    if let Some(least) = node.minimum.filter(|least| float < least.as_f64()) {
        let message = format!("{} is {}; at least {}", label(at), number(&n), bound(least));
        let retry = Retry::Value {
            value: least.to_json(),
            fill: false,
        };
        return Err(refused(Problem::BelowMinimum, message, at, retry));
    }
    if let Some(most) = node.maximum.filter(|most| float > most.as_f64()) {
        let message = format!("{} is {}; at most {}", label(at), number(&n), bound(most));
        let retry = Retry::Value {
            value: most.to_json(),
            fill: false,
        };
        return Err(refused(Problem::AboveMaximum, message, at, retry));
    }
    Ok(match n {
        Cow::Borrowed(_) => Checked::Same,
        Cow::Owned(n) => Checked::New(Value::Number(n)),
    })
}

fn bound(value: Bound) -> String {
    match value {
        Bound::Int(n) => n.to_string(),
        Bound::Float(f) => crate::pyfmt::repr_float(f),
    }
}

/// A value of the kind `schema` wants, to show in a call that would work: an enum's first
/// value, a number within the bounds, `false`, an array of one example item, an object of
/// its required properties, and for a free string `<path>`.
#[must_use]
pub fn example(schema: &Schema, where_: &str) -> Value {
    match &schema.kind {
        Kind::String(node) => match (node.values.first(), node.format) {
            (Some(first), _) => Value::from(first.as_str()),
            (None, Some(Format::Date)) => Value::from("2026-10-07"),
            (None, Some(Format::DateTime)) => Value::from("2026-10-07T09:00:00Z"),
            (None, None) => Value::from(format!("<{}>", if where_.is_empty() { "text" } else { where_ })),
        },
        Kind::Integer(node) | Kind::Number(node) => match (node.minimum, node.maximum) {
            (Some(least), _) => least.to_json(),
            (None, Some(most)) if most.as_f64() < 0.0 => most.to_json(),
            _ => Value::from(0),
        },
        Kind::Boolean => Value::Bool(false),
        Kind::Array(node) => Value::Array(vec![example(&node.items, &format!("{where_}[0]"))]),
        Kind::Object(node) => Value::Object(
            node.properties()
                .iter()
                .filter(|p| p.listed_required())
                .map(|p| (p.name.clone(), example(&p.schema, &join(where_, &p.name))))
                .collect(),
        ),
        Kind::Free => Value::Object(Map::new()),
        Kind::Named(values) => json!({"<name>": example(values, where_)}),
    }
}
