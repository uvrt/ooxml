//! Owns: `ppt_read_slides`'s handler ([`read_slides`]), as pptx-agent 0.1.27's: the slides
//! (and layouts and masters by their keys) it is asked for, checked and in order once each
//! ([`targets`]); `outline` as Markdown paged by characters; `compact` as rows paged by
//! shape (`crate::read::compact`); `geometry` as entries paged by shape
//! (`crate::read::geometry`); `svg` as each slide's agent view (`ooxml_slides_render::agent`),
//! addressed by the tools' shape ids (`data-id`), paged by slide ([`svg`]); `room` as how much text
//! each target holds (`crate::read::room`); `write` as the texts in the form `ppt_set_text` takes
//! (`crate::read::write`).
//!
//! Must not: change the deck.

use crate::args::{ReadSlides, ReadSlidesDetail};
use crate::call::DeckCall;
use crate::checks::Measuring;
use crate::read::compact::{self, Listed};
use crate::read::geometry::{self, Placed};
use crate::read::outline::{outline, ReadError};
use crate::read::room::{ignored, room};
use crate::read::write::write;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_slides::{Deck, SlideEntry, SlidesError};
use ooxml_slides_layout::resolve::Layer;
use ooxml_slides_layout::resolve_slide;
use ooxml_slides_render::{agent_slide, pptx2svg_address, AgentView};
use ooxml_tools::paging::{page_list, page_text};
use ooxml_tools::{Done, Failure, IntOrStr, Refusal, ToolError, TryCall, WayOut};
use serde_json::{json, Map, Value};

/// The room a reply's envelope keeps (0.1's `max_result_chars - 2000`).
pub(super) const MARGIN: usize = 2000;

/// A slide by its number from 1, or a layout's or master's key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Target {
    Slide(usize),
    Template(String),
}

/// `ppt_read_slides` on a deck.
///
/// # Errors
/// A refusal for slides the deck does not have, for a layout or master asked of `outline` or
/// `svg`, and for a form not served yet; an internal error where a part cannot be read.
pub fn read_slides(args: &ReadSlides, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    if args.detail == ReadSlidesDetail::Room {
        return room(args, call);
    }
    let mut done = match args.detail {
        ReadSlidesDetail::Write => write(args, call)?,
        _ => read(args, call)?,
    };
    done.warnings.extend(ignored(args));
    Ok(done)
}

/// Every detail but `room` and `write`.
fn read(args: &ReadSlides, call: &DeckCall<'_>) -> Result<Done, ToolError> {
    let deck = call.deck;
    let chosen = match &args.slides {
        None => (1..=deck.slides().len()).map(Target::Slide).collect(),
        Some(items) => targets(deck, items)?,
    };
    let templates: Vec<&str> = chosen
        .iter()
        .filter_map(|t| match t {
            Target::Template(key) => Some(key.as_str()),
            Target::Slide(_) => None,
        })
        .collect();
    let detail = match args.detail {
        ReadSlidesDetail::Outline => "outline",
        ReadSlidesDetail::Svg => "svg",
        ReadSlidesDetail::Compact => "compact",
        ReadSlidesDetail::Geometry => "geometry",
        ReadSlidesDetail::Room => "room",
        ReadSlidesDetail::Write => "write",
    };
    if !templates.is_empty() && matches!(args.detail, ReadSlidesDetail::Outline | ReadSlidesDetail::Svg) {
        let way_out = WayOut::names(["compact", "geometry"]).unwrap_or_else(|| WayOut::one(Value::from("compact")));
        return Err(ToolError::refusal(
            Refusal::Refused,
            format!(
                "{detail} reads slides only, not {}: read a layout or master with detail compact or geometry, \
                 describe (its placeholders and text) or render (its picture)",
                templates.join(", ")
            ),
            way_out,
        )
        .at("detail"));
    }
    if args.detail == ReadSlidesDetail::Compact {
        return compact(args, call, &chosen, !templates.is_empty());
    }
    if args.detail == ReadSlidesDetail::Geometry {
        return geometry(args, call, &chosen, !templates.is_empty());
    }
    if args.detail == ReadSlidesDetail::Svg {
        return svg(args, call, &chosen);
    }
    let entries: Vec<&SlideEntry> = chosen
        .iter()
        .filter_map(|t| match t {
            Target::Slide(n) => deck.slides().get(n - 1),
            Target::Template(_) => None,
        })
        .collect();
    let text = outline(deck, call.office, &entries).map_err(read_error)?;
    let first = TryCall {
        tool: "ppt_read_slides".into(),
        arguments: match json!({"doc": args.doc, "detail": "outline"}) {
            Value::Object(map) => map,
            _ => Map::new(),
        },
        fill: Vec::new(),
    };
    let limit = call.limits.result_chars.saturating_sub(MARGIN);
    let (page, next) = page_text(&text, args.cursor.as_deref(), limit, first)?;
    let numbers: Vec<usize> = chosen
        .iter()
        .filter_map(|t| match t {
            Target::Slide(n) => Some(*n),
            Target::Template(_) => None,
        })
        .collect();
    let numbers: Vec<Target> = numbers.into_iter().map(Target::Slide).collect();
    let mut done = Done::new(format!("Outline of slide(s) {}", span(&numbers)));
    done.data = Some(Value::from(page).into());
    done.next_cursor = next;
    Ok(done)
}

/// `compact`: a row per shape of each sheet, 300 a page, 120 where a page of 300 is longer
/// than the reply's room.
fn compact(args: &ReadSlides, call: &DeckCall<'_>, chosen: &[Target], templates: bool) -> Result<Done, ToolError> {
    let deck = call.deck;
    let sheets = listed(deck, chosen)?;
    let rows = compact::rows(deck, call.office, &sheets, templates).map_err(read_error)?;
    let first = TryCall {
        tool: "ppt_read_slides".into(),
        arguments: match json!({"doc": args.doc, "detail": "compact"}) {
            Value::Object(map) => map,
            _ => Map::new(),
        },
        fill: Vec::new(),
    };
    let mut paged = page_list(&rows, args.cursor.as_deref(), 300, first.clone())?;
    let room = call.limits.result_chars.saturating_sub(MARGIN);
    if serde_json::to_string(&paged.0).map_or(0, |s| s.chars().count()) > room {
        paged = page_list(&rows, args.cursor.as_deref(), 120, first)?;
    }
    let (page, total, next) = paged;
    let mut columns: Vec<Value> = compact::COLUMNS.iter().map(|c| Value::from(*c)).collect();
    if templates {
        columns.push(Value::from("placeholder"));
    }
    let mut done = Done::new(format!("Shapes of slide(s) {} in brief: {total}", span(chosen)));
    done.data = Some(json!({"columns": columns, "shapes": page}).into());
    done.total = u64::try_from(total).ok();
    done.next_cursor = next;
    Ok(done)
}

/// The sheets `chosen` names, each with its part and its shapes' address prefix.
pub(super) fn listed(deck: &Deck, chosen: &[Target]) -> Result<Vec<Listed>, ToolError> {
    let internal = |e: SlidesError| ToolError::internal(e.to_string(), "ppt_read_slides");
    let mut sheets = Vec::new();
    for target in chosen {
        sheets.push(match target {
            Target::Slide(n) => {
                let entry = deck
                    .slides()
                    .get(n - 1)
                    .ok_or_else(|| ToolError::internal(format!("slide {n} is gone"), "ppt_read_slides"))?;
                Listed {
                    part: entry.part.clone(),
                    prefix: entry.id.to_string(),
                }
            }
            Target::Template(key) => {
                let sheet = ooxml_slides::Sheet::parse(key)
                    .ok_or_else(|| ToolError::internal(format!("{key} is no key"), "ppt_read_slides"))?;
                let template = deck
                    .template(&sheet)
                    .map_err(internal)?
                    .ok_or_else(|| ToolError::internal(format!("{key} is gone"), "ppt_read_slides"))?;
                Listed {
                    part: template.part,
                    prefix: key.clone(),
                }
            }
        });
    }
    Ok(sheets)
}

/// `geometry`: an entry per shape of each sheet, 60 a page, 25 where a page of 60 is longer
/// than the reply's room.
fn geometry(args: &ReadSlides, call: &DeckCall<'_>, chosen: &[Target], templates: bool) -> Result<Done, ToolError> {
    let deck = call.deck;
    let sheets: Vec<Placed> = listed(deck, chosen)?
        .into_iter()
        .zip(chosen)
        .map(|(listed, target)| Placed {
            place: match target {
                Target::Slide(_) => format!("s:{}", listed.prefix),
                Target::Template(key) => key.clone(),
            },
            listed,
        })
        .collect();
    let measuring = call.measuring();
    let drawing = call
        .pictures
        .fonts
        .map(|fonts| crate::read::faces::Drawing::of(deck, fonts, &measuring));
    let entries = geometry::entries(deck, &sheets, templates, measuring, drawing.as_ref()).map_err(read_error)?;
    let first = TryCall {
        tool: "ppt_read_slides".into(),
        arguments: match json!({"doc": args.doc, "detail": "geometry"}) {
            Value::Object(map) => map,
            _ => Map::new(),
        },
        fill: Vec::new(),
    };
    let mut paged = page_list(&entries, args.cursor.as_deref(), 60, first.clone())?;
    let room = call.limits.result_chars.saturating_sub(MARGIN);
    if serde_json::to_string(&paged.0).map_or(0, |s| s.chars().count()) > room {
        paged = page_list(&entries, args.cursor.as_deref(), 25, first)?;
    }
    let (page, total, next) = paged;
    let mut done = Done::new(format!("Geometry of slide(s) {}: {total} shape(s)", span(chosen)));
    done.data = Some(Value::Array(page).into());
    done.total = u64::try_from(total).ok();
    done.next_cursor = next;
    Ok(done)
}

/// `svg`: each slide's agent view, whole slides a page within the reply's room, the first
/// always (0.1's `_svg`). A cursor that names no page starts at the first.
fn svg(args: &ReadSlides, call: &DeckCall<'_>, chosen: &[Target]) -> Result<Done, ToolError> {
    let deck = call.deck;
    let numbers: Vec<usize> = chosen
        .iter()
        .filter_map(|t| match t {
            Target::Slide(n) => Some(*n),
            Target::Template(_) => None,
        })
        .collect();
    let budget = call.limits.result_chars.saturating_sub(MARGIN);
    let cursor = args.cursor.as_deref();
    let start = cursor
        .and_then(|c| c.strip_prefix('c'))
        .filter(|d| !d.is_empty() && d.chars().all(|c| c.is_ascii_digit()))
        .and_then(|d| d.parse::<usize>().ok())
        .unwrap_or(0);
    if start >= numbers.len() && !numbers.is_empty() {
        let first = TryCall {
            tool: "ppt_read_slides".into(),
            arguments: match json!({"doc": args.doc, "detail": "svg"}) {
                Value::Object(map) => map,
                _ => Map::new(),
            },
            fill: Vec::new(),
        };
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("cursor {} is past the end", repr_str(cursor.unwrap_or(""))),
            WayOut::call(first),
        )
        .at("cursor"));
    }
    let measuring = call.measuring();
    let mut pages = Vec::new();
    let mut used = 0;
    for &number in numbers.iter().skip(start) {
        let entry = deck
            .slides()
            .get(number - 1)
            .ok_or_else(|| ToolError::internal(format!("slide {number} is gone"), "ppt_read_slides"))?;
        let view = agent_view(deck, entry, &measuring).map_err(|why| {
            let way_out = WayOut::names(["outline", "geometry", "compact"])
                .unwrap_or_else(|| WayOut::one(Value::from("outline")));
            ToolError::refusal(
                Refusal::Refused,
                format!("the SVG view is not available: {why}"),
                way_out,
            )
        })?;
        let chars = view.chars().count();
        if !pages.is_empty() && used + chars > budget {
            break;
        }
        pages.push(json!({"slide": format!("s:{}", entry.id), "n": number, "chars": chars, "svg": view}));
        used += chars;
    }
    let end = start + pages.len();
    let shown: Vec<Target> = numbers
        .iter()
        .skip(start)
        .take(pages.len())
        .map(|n| Target::Slide(*n))
        .collect();
    let mut done = Done::new(format!("SVG view of slide(s) {}", span(&shown)));
    done.data = Some(Value::Array(pages).into());
    done.total = u64::try_from(numbers.len()).ok();
    done.next_cursor = (end < numbers.len()).then(|| format!("c{end}"));
    Ok(done)
}

/// Slide `entry`'s agent view, each shape addressed by its id as the tools take it
/// (`256.4`; a layout's and master's own shapes `lay:`/`mst:` and their `cNvPr@id`, as 0.1
/// left them).
fn agent_view(deck: &Deck, entry: &SlideEntry, measuring: &Measuring<'_>) -> Result<String, String> {
    let slide = resolve_slide(deck, measuring.office, entry)
        .map_err(|e| e.to_string())?
        .ok_or("its part reads as nothing")?;
    let index = deck.shape_index(&entry.part).map_err(|e| e.to_string())?;
    let measure = measuring.measure(deck);
    let fitting = measuring.fitting(deck, entry, &measure);
    let fallback = pptx2svg_address(entry.id);
    let address = |layer: Layer, path: &[usize], id: &str| match (layer, index.local_at(path)) {
        (Layer::Slide, Some(local)) => format!("{}.{local}", entry.id),
        _ => fallback(layer, path, id),
    };
    let view = AgentView {
        attribute: "data-id",
        address: &address,
    };
    agent_slide(deck, entry, &slide, &fitting, &view).map_err(|e| e.to_string())
}

/// A read's error as the reply says it (`save_document`'s outline says it the same).
pub(crate) fn read_error(error: ReadError) -> ToolError {
    match error {
        ReadError::Deck(e) => ToolError::internal(e.to_string(), "ppt_read_slides"),
        ReadError::MissingChart(id) => ToolError::failure(Failure::Unit, format!("{id}: the chart's part is missing")),
    }
}

/// `1-4` for a run of more than three slides, else the slides and keys listed.
pub(super) fn span(chosen: &[Target]) -> String {
    let numbers: Vec<usize> = chosen
        .iter()
        .filter_map(|t| match t {
            Target::Slide(n) => Some(*n),
            Target::Template(_) => None,
        })
        .collect();
    if let (Some(first), Some(last)) = (numbers.first(), numbers.last()) {
        if numbers.len() == chosen.len() && chosen.len() > 3 && numbers.iter().enumerate().all(|(k, n)| *n == first + k)
        {
            return format!("{first}-{last}");
        }
    }
    chosen
        .iter()
        .map(|t| match t {
            Target::Slide(n) => n.to_string(),
            Target::Template(key) => key.clone(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// What the call reads, in order and once each: slide numbers, and layouts' and masters'
/// keys (0.1's `targets`).
///
/// # Errors
/// `not_found` for a slide or key the deck does not have, `invalid_arguments` for an item
/// that names none.
pub(crate) fn targets(deck: &Deck, items: &[IntOrStr<1>]) -> Result<Vec<Target>, ToolError> {
    let mut out: Vec<Target> = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let field = format!("slides[{index}]");
        let found = match item {
            IntOrStr::Str(raw) if is_template_key(raw.trim()) => {
                let key = raw.trim();
                let known = deck
                    .masters()
                    .and_then(|m| Ok(m.into_iter().chain(deck.layouts()?).collect::<Vec<_>>()))
                    .map_err(|e| ToolError::internal(e.to_string(), "ppt_read_slides"))?;
                if !known.iter().any(|t| t.key.to_string() == key) {
                    let names: Vec<String> = known.iter().take(50).map(|t| t.key.to_string()).collect();
                    let options = known
                        .iter()
                        .take(50)
                        .map(|t| Value::from(format!("{} ({})", t.key, t.name)))
                        .collect();
                    return Err(refusal(
                        Refusal::NotFound,
                        format!(
                            "no layout or master {}; the deck has {}",
                            repr_str(key),
                            names.join(", ")
                        ),
                        options,
                    )
                    .at(field));
                }
                Target::Template(key.to_owned())
            }
            // 0.1 reads the item as a list of one: its message names `slides[0]`, its
            // field the item's place
            IntOrStr::Str(raw) => Target::Slide(number(
                deck,
                position(deck, raw, "slides[0]").map_err(|e| e.at(&field))?,
                "slides",
            )?),
            IntOrStr::Int(n) => Target::Slide(number(deck, *n, "slides")?),
        };
        if !out.contains(&found) {
            out.push(found);
        }
    }
    Ok(out)
}

/// Slide numbers from 1, checked, in order and once each (0.1's `numbers`).
///
/// # Errors
/// As [`targets`] for a slide.
pub(crate) fn slide_numbers(deck: &Deck, items: &[IntOrStr<1>]) -> Result<Vec<usize>, ToolError> {
    let mut out = Vec::new();
    for (index, item) in items.iter().enumerate() {
        let found = match item {
            IntOrStr::Str(raw) => number(deck, position(deck, raw, &format!("slides[{index}]"))?, "slides")?,
            IntOrStr::Int(n) => number(deck, *n, "slides")?,
        };
        if !out.contains(&found) {
            out.push(found);
        }
    }
    Ok(out)
}

/// `L<n>` or `M<n>` (0.1's `is_template_key`).
fn is_template_key(text: &str) -> bool {
    let mut chars = text.chars();
    matches!(chars.next(), Some('L' | 'M')) && text.chars().count() > 1 && chars.all(|c| c.is_ascii_digit())
}

fn refusal(code: Refusal, message: String, options: Vec<Value>) -> ToolError {
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::one(Value::from("describe")));
    ToolError::refusal(code, message, way_out)
}

fn slide_ids(deck: &Deck) -> Vec<Value> {
    deck.slides()
        .iter()
        .take(50)
        .map(|s| Value::from(format!("s:{}", s.id)))
        .collect()
}

/// The position of the slide a string names: `"2"` the second, `"s:257"` that slide.
fn position(deck: &Deck, item: &str, field: &str) -> Result<i64, ToolError> {
    let text = item.trim();
    if !text.is_empty() && text.chars().all(|c| c.is_ascii_digit()) {
        return Ok(text.parse().unwrap_or(i64::MAX));
    }
    let head = text
        .strip_prefix("s:")
        .filter(|h| !h.is_empty() && h.chars().all(|c| c.is_ascii_digit()));
    let Some(head) = head else {
        return Err(refusal(
            Refusal::InvalidArguments,
            format!(
                "{field} is {}: give a slide number from 1 or a slide's id, s:<id>",
                repr_str(item)
            ),
            slide_ids(deck),
        )
        .at(field));
    };
    let wanted: u64 = head.parse().unwrap_or(u64::MAX);
    let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
    match ids.iter().position(|id| u64::from(*id) == wanted) {
        Some(k) => Ok(i64::try_from(k + 1).unwrap_or(i64::MAX)),
        None => {
            let hint = usize::try_from(wanted)
                .ok()
                .filter(|n| (1..=ids.len()).contains(n))
                .and_then(|n| {
                    ids.get(n - 1)
                        .map(|id| format!("; slide {n} is s:{id}: write 's:{id}' or {n}"))
                })
                .unwrap_or_default();
            Err(refusal(
                Refusal::NotFound,
                format!("no slide {}{hint}", repr_str(item)),
                slide_ids(deck),
            )
            .at(field))
        }
    }
}

/// A slide number, checked against the deck (0.1's `numbers` for one item); the refusal at
/// `field`.
pub(crate) fn number(deck: &Deck, number: i64, field: &str) -> Result<usize, ToolError> {
    let count = deck.slides().len();
    match usize::try_from(number) {
        Ok(n) if (1..=count).contains(&n) => Ok(n),
        _ => {
            let ids: Vec<u32> = deck.slides().iter().map(|s| s.id).collect();
            let hint = ids
                .iter()
                .position(|id| i64::from(*id) == number)
                .map(|k| {
                    format!(
                        "; slide id {number} is slide {}: write 's:{number}' or {}",
                        k + 1,
                        k + 1
                    )
                })
                .unwrap_or_default();
            let options = (1..=count).take(50).map(Value::from).collect();
            Err(refusal(
                Refusal::NotFound,
                format!("no slide {number} (the deck has {count}){hint}"),
                options,
            )
            .at(field))
        }
    }
}

#[cfg(test)]
mod tests;
