//! Owns: `set_properties` on a workbook (round 61, #10 and #12; decisions
//! xlsx-workbook-properties-2026-12-11, xlsx-pivot-refresh-on-load-2026-12-11): the core
//! properties a workbook takes (title, author as `dc:creator`, subject), its custom
//! properties (`custom`: each a name and one typed value, none removing it), and its pivot
//! caches refreshed when Excel opens the file (`refresh_pivots`, all or `pivots` by name), in
//! one step, through [`ooxml_opc::properties`] and [`ooxml_sheets::pivots`].
//!
//! Accepting intent (rule 1): a custom name is the property of that name case aside, as
//! Office compares names. Every problem is refused before anything changes, with the way out
//! (rule 2); a property already so, or caches already so, changes nothing (`changed` false,
//! a note; rule 3). The reply names what changed, never a value.
//!
//! Must not: set the modified date, or a language (a workbook has no editing language).

use super::{edit_error, read_again, BookEdit, Head, Prepared};
use crate::call::BookCall;
use ooxml_opc::properties::{core_text, custom_properties, with_core, with_custom, CustomValue, MAX_CUSTOM_NAME};
use ooxml_opc::Package;
use ooxml_sheets::pivots::{pivot_caches, with_refresh_on_load, PivotCache};
use ooxml_tools::{Done, Refusal, ToolError, ToolResult, TryCall, WayOut};
use ooxml_tools_shared::{SetProperties, SetPropertiesCustom};
use serde_json::{Map, Value};

/// Where this module's internal errors say they came from.
const WHERE: &str = "tools-sheets:set_properties";
/// What a workbook's `set_properties` sets.
const SETS: [&str; 5] = ["title", "author", "subject", "custom", "refresh_pivots"];
/// The core properties a workbook's call sets, by argument and element.
const CORE: [(&str, &str); 3] = [
    ("title", "dc:title"),
    ("author", "dc:creator"),
    ("subject", "dc:subject"),
];

/// `set_properties`' handler for a workbook.
pub fn set_properties(args: &SetProperties, call: &BookCall<'_>) -> ToolResult<Value> {
    match run(args, call) {
        Ok(done) => ToolResult::done(done),
        Err(error) => ToolResult::failed(error),
    }
}

fn run(args: &SetProperties, call: &BookCall<'_>) -> Result<Done<Value>, ToolError> {
    if args.language.is_some() {
        let mut arguments = call.arguments.clone();
        arguments.remove("language");
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "a workbook has no editing language; set title, author, subject, custom or refresh_pivots",
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            }),
        )
        .at("language"));
    }
    if args.clear.is_some() {
        let mut arguments = call.arguments.clone();
        arguments.remove("clear");
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "clear is for decks; set a workbook's title, author or subject to \"\" instead, or a custom property with no value",
            WayOut::call(TryCall {
                tool: call.tool.to_owned(),
                arguments,
                fill: Vec::new(),
            }),
        )
        .at("clear"));
    }
    if args.pivots.is_some() && args.refresh_pivots.is_none() {
        return Err(invalid(
            call,
            "pivots names the PivotTables refresh_pivots marks: give refresh_pivots too",
            "refresh_pivots",
        ));
    }
    let custom = checked_custom(args.custom.as_deref().unwrap_or_default())?;
    let core: Vec<(&str, &str, &str)> = CORE
        .iter()
        .zip([&args.title, &args.author, &args.subject])
        .filter_map(|((name, tag), value)| value.as_deref().map(|v| (*name, *tag, v)))
        .collect();
    if core.is_empty() && custom.is_empty() && args.refresh_pivots.is_none() {
        let names = WayOut::names(SETS).unwrap_or_else(|| WayOut::one(Value::from("title")));
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "nothing to set: give title, author, subject, custom or refresh_pivots",
            names,
        ));
    }
    let Some(editor) = call.editor else {
        return Err(ToolError::internal("no editor for a workbook edit", WHERE));
    };
    let edit = PropertiesEdit {
        core,
        custom,
        pivots: args.refresh_pivots.map(|on| (on, args.pivots.clone())),
        doc: call.doc,
    };
    let edited = editor.run(&edit)?;
    let mut done = Done::new(if edited.changed {
        "Set the workbook's properties"
    } else {
        "The workbook's properties are already so"
    });
    if edited.changed {
        done.changed.push(call.doc.to_owned());
    }
    done.data = Some(edited.out);
    Ok(done)
}

fn invalid(call: &BookCall<'_>, message: &str, field: &str) -> ToolError {
    let mut arguments = call.arguments.clone();
    arguments.insert(field.into(), Value::Bool(true));
    ToolError::refusal(
        Refusal::InvalidArguments,
        message,
        WayOut::call(TryCall {
            tool: call.tool.to_owned(),
            arguments,
            fill: vec![field.to_owned()],
        }),
    )
    .at(field)
}

/// The custom properties given, checked: a name of 1 to 255 characters on one line, once
/// (case aside); at most one value, a date as W3CDTF in UTC.
fn checked_custom(given: &[SetPropertiesCustom]) -> Result<Vec<(String, Option<CustomValue>)>, ToolError> {
    let mut out: Vec<(String, Option<CustomValue>)> = Vec::new();
    for (index, item) in given.iter().enumerate() {
        // the path is built only when this item is refused
        let at = || format!("custom[{index}]");
        let name = item.name.trim();
        if name.is_empty() || item.name.chars().count() > MAX_CUSTOM_NAME || item.name.chars().any(char::is_control) {
            return Err(invalid_at(
                &at(),
                "a custom property's name is text of 1 to 255 characters, no control characters",
                "Run",
            ));
        }
        if out.iter().any(|(n, _)| n.to_lowercase() == item.name.to_lowercase()) {
            return Err(invalid_at(
                &at(),
                "a custom property is named twice (names compare case aside)",
                &item.name,
            ));
        }
        let values = [
            item.text.is_some(),
            item.number.is_some(),
            item.bool.is_some(),
            item.date.is_some(),
        ];
        if values.iter().filter(|v| **v).count() > 1 {
            return Err(ToolError::refusal(
                Refusal::InvalidArguments,
                "give one of text, number, bool or date (none removes the property)",
                WayOut::names(["text", "number", "bool", "date"]).unwrap_or_else(|| WayOut::one(Value::from("text"))),
            )
            .at(at()));
        }
        let value = if let Some(text) = &item.text {
            if text.chars().any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')) {
                return Err(invalid_at(
                    &at(),
                    "a property's text holds no control characters but tabs and line breaks",
                    "text",
                ));
            }
            Some(CustomValue::Text(text.clone()))
        } else if let Some(number) = item.number {
            if !number.is_finite() {
                return Err(invalid_at(&at(), "a property's number is finite", "12.5"));
            }
            #[allow(clippy::cast_possible_truncation)]
            let whole = (number.fract() == 0.0 && number.abs() < 2f64.powi(31)).then_some(number as i64);
            Some(whole.map_or(CustomValue::Number(number), CustomValue::Integer))
        } else if let Some(flag) = item.bool {
            Some(CustomValue::Bool(flag))
        } else if let Some(date) = &item.date {
            let Some(text) = w3cdtf(date) else {
                return Err(invalid_at(
                    &at(),
                    "a date is YYYY-MM-DD or YYYY-MM-DDThh:mm:ssZ (UTC)",
                    "2026-11-09",
                ));
            };
            Some(CustomValue::Date(text))
        } else {
            None
        };
        out.push((item.name.clone(), value));
    }
    Ok(out)
}

fn invalid_at(at: &str, message: &str, example: &str) -> ToolError {
    ToolError::refusal(Refusal::InvalidArguments, message, WayOut::one(Value::from(example))).at(at)
}

/// A date given as Office writes a `vt:filetime`: `YYYY-MM-DDThh:mm:ssZ`, UTC, whole seconds.
fn w3cdtf(text: &str) -> Option<String> {
    let text = text.trim();
    let (day, time) = match text.split_once(['T', ' ']) {
        Some((day, time)) => (day, Some(time.trim_end_matches(['Z', 'z']))),
        None => (text, None),
    };
    let parts: Vec<&str> = day.split('-').collect();
    let [y, m, d] = parts.as_slice() else { return None };
    let (y, m, d): (u32, u32, u32) = (y.parse().ok()?, m.parse().ok()?, d.parse().ok()?);
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = [31, if leap { 29 } else { 28 }, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31];
    if !(1601..=9999).contains(&y)
        || !(1..=12).contains(&m)
        || d == 0
        || days.get((m - 1) as usize).is_none_or(|last| d > *last)
    {
        return None;
    }
    let (h, mi, s) = match time {
        None => (0, 0, 0),
        Some(time) => {
            let parts: Vec<u32> = time
                .split(':')
                .map(|p| p.split('.').next().unwrap_or(p).parse().ok())
                .collect::<Option<_>>()?;
            match parts.as_slice() {
                [h, mi] => (*h, *mi, 0),
                [h, mi, s] => (*h, *mi, *s),
                _ => return None,
            }
        }
    };
    if h > 23 || mi > 59 || s > 59 {
        return None;
    }
    Some(format!("{y:04}-{m:02}-{d:02}T{h:02}:{mi:02}:{s:02}Z"))
}

/// The call's changes, worked out on the head.
struct PropertiesEdit<'a> {
    core: Vec<(&'static str, &'static str, &'a str)>,
    custom: Vec<(String, Option<CustomValue>)>,
    pivots: Option<(bool, Option<Vec<String>>)>,
    doc: &'a str,
}

fn internal(error: &dyn std::fmt::Display) -> ToolError {
    ToolError::internal(error.to_string(), WHERE)
}

/// A refusal of the edit by its code, the way out describing the workbook again.
fn refused(code: &str, message: &str, doc: &str) -> ToolError {
    edit_error(
        code,
        Some(message.into()),
        &[],
        &[],
        0,
        &[],
        read_again(doc, "describe"),
    )
}

impl PropertiesEdit<'_> {
    /// `package` with the core properties given that differ, and their names.
    fn core(&self, mut package: Package) -> Result<(Package, Vec<&'static str>), ToolError> {
        let mut changed = Vec::new();
        for (name, tag, value) in &self.core {
            // "" takes the property out
            let wanted = Some(*value).filter(|v| !v.is_empty());
            if core_text(&package, tag).map_err(|e| internal(&e))?.as_deref() != wanted {
                package = with_core(&package, &[(tag, wanted)]).map_err(|e| internal(&e))?;
                changed.push(*name);
            }
        }
        Ok((package, changed))
    }

    /// `package` with the custom properties given that differ, and their names as stored.
    fn custom(&self, head: &Head<'_>, package: Package) -> Result<(Package, Vec<String>), ToolError> {
        let held = custom_properties(head.package).map_err(|e| internal(&e))?;
        let mut changes = Vec::new();
        for (name, value) in &self.custom {
            let found = held.iter().find(|p| p.name.to_lowercase() == name.to_lowercase());
            if let (Some(link), Some(_)) = (found.and_then(|f| f.linked.as_ref()), value) {
                return Err(ToolError::refusal(
                    Refusal::Refused,
                    format!("custom property {name:?} is linked to {link:?}, whose value Excel sets: remove it (no value) instead"),
                    WayOut::one(Value::from(name.as_str())),
                )
                .at("custom"));
            }
            let same = match (found, value) {
                (None, None) => true,
                (Some(found), Some(value)) => found.value == *value,
                _ => false,
            };
            if !same {
                let key = found.map_or_else(|| name.clone(), |f| f.name.clone());
                changes.push((key, value.clone()));
            }
        }
        let names = changes.iter().map(|(n, _)| n.clone()).collect();
        if changes.is_empty() {
            return Ok((package, names));
        }
        Ok((with_custom(&package, &changes).map_err(|e| internal(&e))?, names))
    }

    /// The caches of the PivotTables named (all where none are), refused where there is none
    /// or a name names none.
    fn chosen(&self, head: &Head<'_>, names: Option<&[String]>) -> Result<Vec<PivotCache>, ToolError> {
        let caches = pivot_caches(head.book).map_err(|e| internal(&e))?;
        if caches.is_empty() {
            return Err(refused("no_pivot", "the workbook has no PivotTable caches", self.doc));
        }
        let Some(names) = names else { return Ok(caches) };
        let every: Vec<String> = caches
            .iter()
            .flat_map(|c| c.pivots.iter().map(|(n, _)| n.clone()))
            .collect();
        let named = |n: &str| names.iter().any(|w| w.trim().to_lowercase() == n.to_lowercase());
        let missing: Vec<&String> = names
            .iter()
            .filter(|n| !every.iter().any(|e| e.to_lowercase() == n.trim().to_lowercase()))
            .collect();
        if !missing.is_empty() || names.is_empty() {
            return Err(ToolError::refusal(
                Refusal::NotFound,
                format!("no PivotTable {missing:?}; the workbook's PivotTables are {every:?}"),
                WayOut::names(every.iter().take(50).cloned()).unwrap_or_else(|| read_again(self.doc, "describe")),
            )
            .at("pivots")
            .with_detail("code", Value::from("no_pivot")));
        }
        Ok(caches
            .into_iter()
            .filter(|c| c.pivots.iter().any(|(n, _)| named(n)))
            .collect())
    }

    /// `package` with the chosen caches' `refreshOnLoad` set to `on`, and the PivotTables
    /// whose caches changed.
    fn pivots(
        &self,
        head: &Head<'_>,
        mut package: Package,
        reads: &mut Vec<String>,
    ) -> Result<(Package, Vec<String>), ToolError> {
        let mut changed = Vec::new();
        let Some((on, names)) = &self.pivots else {
            return Ok((package, changed));
        };
        for cache in self.chosen(head, names.as_deref())? {
            reads.push(cache.part.clone());
            if cache.on == *on {
                continue;
            }
            let Some(next) = with_refresh_on_load(&package, &cache.part, *on).map_err(|e| internal(&e))? else {
                let message = "a PivotTable cache's start tag cannot be read as text: nothing was changed";
                return Err(refused("pivot_part", message, self.doc));
            };
            package = next;
            changed.extend(cache.pivots.iter().map(|(n, _)| n.clone()));
            if cache.pivots.is_empty() {
                changed.push(format!("cache {}", cache.cache_id));
            }
        }
        Ok((package, changed))
    }
}

impl BookEdit for PropertiesEdit<'_> {
    fn prepare(&self, head: &Head<'_>) -> Result<Prepared, ToolError> {
        if head.book.strict() {
            return Err(edit_error(
                "strict",
                None,
                &[],
                &[],
                0,
                &[],
                read_again(self.doc, "describe"),
            ));
        }
        let mut reads = vec![head.book.part().to_owned()];
        let (package, changed_core) = self.core(head.package.clone())?;
        let (package, changed_custom) = self.custom(head, package)?;
        let (package, changed_pivots) = self.pivots(head, package, &mut reads)?;
        let changed = !(changed_core.is_empty() && changed_custom.is_empty() && changed_pivots.is_empty());
        let mut out = Map::new();
        out.insert("core".into(), Value::from(changed_core));
        out.insert("custom".into(), Value::from(changed_custom));
        if let Some((on, _)) = &self.pivots {
            out.insert("refresh_pivots".into(), Value::Bool(*on));
            out.insert("pivots".into(), Value::from(changed_pivots));
            out.insert(
                "pivot_note".into(),
                Value::from("Excel for Windows refreshes these PivotTables when it opens the file; Excel for Mac keeps the flag but does not refresh"),
            );
        }
        if !changed {
            out.insert("note".into(), Value::from("the properties are already so"));
        }
        // what the tool returns for every kind: the properties as they now are
        let now = crate::read::catalogue::properties::properties_of(&package, head.book);
        out.insert("properties".into(), now.unwrap_or_else(|| Value::Object(Map::new())));
        Ok(Prepared {
            out: Value::Object(out),
            package: changed.then_some(package),
            reads,
            carried: None,
        })
    }
}
