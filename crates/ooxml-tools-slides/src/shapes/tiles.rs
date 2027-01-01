//! Owns: `ppt_tiles` (new since 0.1, decision tiles-from-rows-2026-12-23): one shape per row
//! of a dataset or a table, new in equal cells of a grid ([`grid`]) or each a shape the call
//! names (`targets`, [`targets`]), its text from its row's columns ([`template`]) in the
//! format of a shape it is made like, in one of the deck's looks, or its own ([`pattern`]), every value kept on its shape
//! with where it came from, as a value written by reference is. What both share: the rows'
//! texts, worked out before the edit; each shape's fit, and which do not fit; the reply. Where
//! no shape's text fits, nothing is written and the refusal says what would. Its preview is
//! the same edit, dropped.
//!
//! Must not: colour a shape (`style_by_value` does), check the deck after the edit or commit.

mod grid;
mod pattern;
mod targets;
mod template;

use crate::args::{Tiles, TilesGrid};
use crate::call::DeckCall;
use crate::checks::{measured_slide, Measuring};
use crate::edit::{DeckEdit, Working};
use crate::read::faces::asked;
use crate::read::sheet::pt;
use crate::tables::from::again;
use crate::text::facts::replace_each;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::{SeenIds, ShapeIndex};
use ooxml_slides_layout::checks::{slide_report_with, Autofit, FitFacts};
use ooxml_tools::sources::{first_rows, SourceRows, ValueAt};
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, TryCall, WayOut};
use serde_json::{Map, Value};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use template::{Template, TileText};

/// Where internal errors say they came from.
const WHERE: &str = "tools-slides:tiles";
/// The most rows one call makes shapes of.
const MOST: usize = 200;
/// The most shapes that do not fit, and groups, a reply lists.
const LISTED: usize = 20;
const GROUPS_LISTED: usize = 50;

/// `ppt_tiles`.
pub fn tiles(args: &Tiles, call: &DeckCall<'_>) -> ToolResult {
    let made = || -> Result<Done, ToolError> {
        let out = call.editor()?.run(&TilesEdit::of(args, call)?)?.out;
        Ok(reply(&out, true, call.batch))
    };
    made().map_or_else(ToolResult::failed, ToolResult::done)
}

/// `ppt_tiles` with `preview`: what it would write, nothing written, new shapes unnamed.
///
/// # Errors
/// As the call itself is refused.
pub fn preview(args: &Tiles, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let package = call.deck.package().clone();
    let mut working = Working::new(call.deck.clone(), SeenIds::opened(package), Arc::clone(call.office));
    let out = TilesEdit::of(args, call)?.prepare(&mut working)?;
    Ok(reply(&out, false, call.batch))
}

/// The reply of what the edit returned (`made`: written, else a preview). Where every target
/// (`kept`) already had its row's text and values it says so, and that there is no undo step: an
/// undo after it would take back an earlier one. A batch says that of its ops together.
fn reply(out: &Value, made: bool, batch: bool) -> Done {
    let strings = |key: &str| -> Vec<String> {
        let found = out.get(key).and_then(Value::as_array);
        found
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect()
    };
    let said = out.get("said").and_then(Value::as_str).unwrap_or_default();
    let verb = match (out.get("created").is_some(), made) {
        (true, true) => "Added",
        (true, false) => "Would add",
        (false, true) => "Filled",
        (false, false) => "Would fill",
    };
    let kept = out.get("kept").and_then(Value::as_u64).unwrap_or(0);
    let summary = if kept == 0 {
        format!("{verb} {said}")
    } else if !strings("changed").is_empty() {
        format!("{verb} {said}; {kept} already had what was given")
    } else if made {
        let step = if batch { "" } else { "; no undo step was made" };
        format!("Nothing changed: {kept} shape(s) already have what was given{step}")
    } else {
        format!("Nothing would change: {kept} shape(s) already have what was given")
    };
    let mut done = Done::new(summary);
    if made {
        done.created = strings("created");
        done.changed = strings("changed");
    }
    done.warnings = strings("warnings");
    done.data = out.get("data").cloned().map(Into::into);
    done
}

/// Where the rows' texts go.
#[derive(Debug, Clone, Copy)]
enum Place<'a> {
    /// Into new shapes of a slide, laid out in a grid.
    New(&'a str, &'a TilesGrid),
    /// Into these shapes, row k into the k-th.
    Into(&'a [String]),
}

impl<'a> Place<'a> {
    /// What the call names; an empty argument says nothing.
    ///
    /// # Errors
    /// `targets` beside what lays out new shapes; neither, or half of the latter.
    fn of(args: &'a Tiles, retry: &TryCall) -> Result<Place<'a>, ToolError> {
        let given = |text: &Option<String>| text.as_deref().is_some_and(|t| !t.is_empty());
        let slide = args.slide.as_deref().filter(|s| !s.is_empty());
        let refused = |message: String, way_out: Option<WayOut>, at: &str| {
            let way_out = way_out.unwrap_or_else(|| WayOut::call(retry.clone()));
            Err(ToolError::refusal(Refusal::InvalidArguments, message, way_out).at(at))
        };
        let targets = args.targets.as_deref().filter(|t| !t.is_empty());
        let Some(targets) = targets else {
            return match (slide, &args.grid) {
                (Some(_), Some(_)) if given(&args.like) && given(&args.look) => {
                    let mut call = retry.clone();
                    call.arguments.remove("like");
                    refused(
                        "like gives new shapes that shape's format and look one of the deck's: give one of them"
                            .to_owned(),
                        Some(WayOut::call(call)),
                        "look",
                    )
                }
                (Some(slide), Some(grid)) => Ok(Place::New(slide, grid)),
                (one, other) => refused(
                    "give targets (shapes to fill), or slide and grid (new shapes)".to_owned(),
                    WayOut::names(["targets", "slide", "grid"]),
                    match (one, other) {
                        (Some(_), None) => "grid",
                        (None, Some(_)) => "slide",
                        _ => "targets",
                    },
                ),
            };
        };
        let layout = [
            ("slide", slide.is_some()),
            ("grid", args.grid.is_some()),
            ("like", given(&args.like)),
            ("look", given(&args.look)),
            ("group_by", given(&args.group_by)),
        ];
        let beside: Vec<&str> = layout.iter().filter(|(_, on)| *on).map(|(name, _)| *name).collect();
        if beside.is_empty() {
            return Ok(Place::Into(targets));
        }
        let mut call = retry.clone();
        for name in &beside {
            call.arguments.remove(*name);
        }
        refused(
            format!(
                "targets fills those shapes where they are, in their own format: leave out {}, or leave out targets \
                 to make new shapes",
                beside.join(", ")
            ),
            Some(WayOut::call(call)),
            "targets",
        )
    }
}

/// A shape written: its part, its local id there and its address.
struct Shape {
    part: String,
    local: String,
    address: String,
}

/// The edit: every row's text worked out before it, the shapes made or filled in it.
struct TilesEdit<'a> {
    args: &'a Tiles,
    place: Place<'a>,
    rows: &'a SourceRows,
    texts: Vec<TileText>,
    /// Each row's group, and each group's value.
    groups: (Vec<usize>, Vec<String>),
    language: String,
    measuring: Measuring<'a>,
    retry: TryCall,
    warnings: Vec<String>,
}

impl<'a> TilesEdit<'a> {
    /// # Errors
    /// The source refused, or with no rows or more than [`MOST`]; the text or the group's
    /// column refused; a value no text takes.
    fn of(args: &'a Tiles, call: &DeckCall<'a>) -> Result<TilesEdit<'a>, ToolError> {
        let retry = again(call);
        let place = Place::of(args, &retry)?;
        let given = &args.from_;
        let rows = call.sources.resolved(given, &retry)?;
        let count = rows.rows.len();
        if count == 0 {
            let message = format!("{} has no rows: nothing to make shapes of", rows.address);
            return Err(ToolError::refusal(Refusal::InvalidArguments, message, WayOut::call(retry)).at("from"));
        }
        if count > MOST {
            let fewer = first_rows(given, i64::try_from(MOST).unwrap_or(i64::MAX));
            let fewer = fewer.map_or(String::new(), |f| format!(", as {f}"));
            let message = format!(
                "{} gives {count} rows, one shape each: give at most {MOST}{fewer}",
                rows.address
            );
            let error = ToolError::failure(Failure::Limit, message);
            return Err(error.with_limit(MOST, count).at("from"));
        }
        let writer = call.sources.merge;
        let writer = writer.ok_or_else(|| ToolError::internal("ppt_tiles was handed no values to write", WHERE))?;
        let locale = call.sources.locale.cloned().unwrap_or_default();
        let template = Template::read(&args.text, call.written, rows, &retry)?;
        let texts = (0..count).map(|row| template.fill(writer, (rows, row), &locale, &retry));
        let texts = texts.collect::<Result<Vec<_>, _>>()?;
        let mut groups = (vec![0; count], vec![String::new()]);
        if let Some(name) = args.group_by.as_deref().filter(|name| !name.is_empty()) {
            let column = rows.column(name, "group_by", &retry)?;
            groups.1.clear();
            for row in 0..count {
                let value = ValueAt {
                    rows,
                    row,
                    column,
                    format: None,
                    field: "group_by",
                };
                let value = writer
                    .written(value, &locale, &retry)?
                    .map_or(String::new(), |(text, _)| text);
                let at = groups.1.iter().position(|g| *g == value).unwrap_or(groups.1.len());
                if at == groups.1.len() {
                    groups.1.push(value);
                }
                if let Some(slot) = groups.0.get_mut(row) {
                    *slot = at;
                }
            }
        }
        let warnings = template.doubled.iter().map(|name| {
            format!("text keeps {{{{{name}}}}} as it is: single braces, {{{name}}}, write the column's value")
        });
        Ok(TilesEdit {
            args,
            place,
            rows,
            texts,
            groups,
            language: default_language(call.deck.package(), call.deck.presentation(), Some(call.language)),
            measuring: call.measuring(),
            retry,
            warnings: warnings.collect(),
        })
    }

    /// The row's number in its whole source (from 1), as its values' sources give it, where
    /// the rows are not named by key.
    fn row_number(&self, row: usize) -> usize {
        let first = self
            .rows
            .address
            .rsplit_once("/#")
            .map(|(_, r)| r.split([':', '/']).next().unwrap_or(r));
        first.and_then(|f| f.parse::<usize>().ok()).unwrap_or(1) + row
    }
}

impl DeckEdit for TilesEdit<'_> {
    /// New shapes read the slide's members (the ids in use; their places, at the end), the
    /// shape they copy and themselves; filled ones themselves; all of them the layout, master
    /// and theme they inherit from.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let mut out = match self.place {
            Place::New(slide, given) => grid::made(self, working, slide, given)?,
            Place::Into(addresses) => targets::filled(self, working, addresses)?,
        };
        if let Some(Value::Array(warnings)) = out.get_mut("warnings") {
            warnings.splice(0..0, self.warnings.iter().map(|w| Value::from(w.as_str())));
        }
        Ok(out)
    }
}

impl TilesEdit<'_> {
    /// Each shape's fit, measured with its slide (`None`: no text), and a warning per face
    /// whose widths are not known here.
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    fn fits(&self, working: &mut Working, shapes: &[Shape]) -> Result<(Vec<Option<FitFacts>>, Vec<String>), ToolError> {
        let mut slides: Vec<&str> = Vec::new();
        for shape in shapes {
            if !slides.contains(&shape.part.as_str()) {
                slides.push(&shape.part);
            }
        }
        let mut fits: Vec<Option<FitFacts>> = shapes.iter().map(|_| None).collect();
        let mut unknown: Vec<String> = Vec::new();
        for part in slides {
            let tree = working.tree(part)?;
            let index = ShapeIndex::of_part(tree.root());
            // each shape's place in its part, and in `shapes`
            let paths: HashMap<Vec<usize>, usize> = shapes
                .iter()
                .enumerate()
                .filter(|(_, shape)| shape.part == part)
                .filter_map(|(at, shape)| Some((index.find(&shape.local)?.path.clone(), at)))
                .collect();
            let deck = working.deck_now()?;
            let (width, height) = deck.size();
            let slide = deck.slides().iter().find(|s| s.part == part);
            let measured = slide.and_then(|slide| {
                measured_slide(&deck, slide, self.measuring, |fitting, resolved, context| {
                    let report = slide_report_with(fitting, resolved, context, (width as f64, height as f64), false);
                    for (path, fit) in report.fits {
                        if let Some(slot) = paths.get(&path).and_then(|at| fits.get_mut(*at)) {
                            *slot = Some(fit);
                        }
                    }
                    let measure = self.measuring.measure(&deck).measure;
                    for element in resolved.elements.iter().filter(|e| paths.contains_key(&e.path)) {
                        for (_, face) in asked(element) {
                            if !measure.measures(&face) && !unknown.contains(&face) {
                                unknown.push(face);
                            }
                        }
                    }
                })
            });
            measured.ok_or_else(|| ToolError::internal(format!("{part} did not resolve"), WHERE))?;
        }
        let warnings = unknown.iter().map(|face| {
            format!(
                "face {} is not on this server: heights are measured in another face's widths and may differ in \
                 PowerPoint",
                repr_str(face)
            )
        });
        Ok((fits, warnings.collect()))
    }

    /// Each shape's values kept on it with where they came from, in place of any it had:
    /// for each shape, whether that changed what it keeps.
    ///
    /// # Errors
    /// As [`replace_each`].
    fn keep_values(&self, working: &mut Working, shapes: &[Shape]) -> Result<Vec<bool>, ToolError> {
        let mut parts: Vec<(&str, Vec<_>)> = Vec::new();
        for (shape, text) in shapes.iter().zip(&self.texts) {
            let values: Vec<(usize, &Written)> = text.values.iter().map(|(at, value)| (*at, value)).collect();
            let written = (shape.local.as_str(), values);
            match parts.iter_mut().find(|(part, _)| *part == shape.part) {
                Some((_, held)) => held.push(written),
                None => parts.push((&shape.part, vec![written])),
            }
        }
        let mut changed: HashSet<(&str, &str)> = HashSet::new();
        for (part, written) in &parts {
            let wrote = replace_each(working, part, written)?;
            changed.extend(wrote.into_iter().map(|local| (*part, local)));
        }
        let wrote = |shape: &Shape| changed.contains(&(shape.part.as_str(), shape.local.as_str()));
        Ok(shapes.iter().map(wrote).collect())
    }

    /// The warning where the text has more lines than `like` has paragraphs (`held`) to take
    /// their formats from.
    fn more_lines(&self, like: &str, held: usize) -> Option<String> {
        let most = self.texts.iter().map(|t| t.text.split('\n').count()).max().unwrap_or(0);
        (most > held).then(|| {
            let first = held + 1;
            let lines = if first == most {
                format!("line {most} takes")
            } else {
                format!("lines {first}-{most} take")
            };
            format!("{like} has {held} paragraph(s) and text {most}: {lines} its last one's format")
        })
    }

    /// The reply's lists of shapes, each by its row and, where `named`, its address: those
    /// whose text does not fit, those PowerPoint fits when it next edits them (their text
    /// shrinks, or they grow), and those with no value.
    fn said_of(&self, data: &mut Map<String, Value>, shapes: &[Shape], fits: &[Option<FitFacts>], named: bool) {
        let entry = |at: usize| {
            let mut entry = Map::new();
            entry.insert("row".into(), Value::from(self.row_number(at)));
            if let Some(shape) = shapes.get(at).filter(|_| named) {
                entry.insert("shape".into(), Value::from(shape.address.as_str()));
            }
            entry
        };
        let over = |autofit: bool| -> Vec<Value> {
            let over = fits.iter().enumerate().filter_map(|(at, fit)| {
                let fit = fit.as_ref().filter(|f| f.overflows())?;
                if (fit.autofit != Autofit::None) != autofit {
                    return None;
                }
                let mut entry = entry(at);
                entry.insert("needs".into(), pt(fit.needed));
                entry.insert("has".into(), pt(fit.available));
                if autofit {
                    entry.insert("autofit".into(), Value::from(fit.autofit.name()));
                }
                Some(Value::Object(entry))
            });
            over.collect()
        };
        listed(data, "not_fitting", over(false), LISTED);
        listed(data, "autofit", over(true), LISTED);
        let blank = self.texts.iter().enumerate().filter(|(_, t)| t.blank);
        listed(
            data,
            "blank",
            blank.map(|(at, _)| Value::Object(entry(at))).collect(),
            LISTED,
        );
    }
}

/// `data`'s list `key`, where there is anything to list: at most `most`, and how many more.
fn listed(data: &mut Map<String, Value>, key: &str, all: Vec<Value>, most: usize) {
    if all.len() > most {
        data.insert(format!("{key}_left_out"), Value::from(all.len() - most));
    }
    if !all.is_empty() {
        data.insert(
            key.to_owned(),
            Value::from(all.into_iter().take(most).collect::<Vec<_>>()),
        );
    }
}

/// Where no shape's text fits, the one it is most too tall for; `None` where one fits, or
/// PowerPoint fits one itself (autofit), or none has text.
fn none_fits(fits: &[Option<FitFacts>]) -> Option<usize> {
    let texts = || {
        fits.iter()
            .enumerate()
            .filter_map(|(at, fit)| Some((at, fit.as_ref()?)))
    };
    if texts().any(|(_, fit)| !fit.overflows() || fit.autofit != Autofit::None) {
        return None;
    }
    let past = |fit: &FitFacts| fit.needed - fit.available;
    let tallest = texts().reduce(|most, next| if past(next.1) > past(most.1) { next } else { most });
    tallest.map(|(at, _)| at)
}
