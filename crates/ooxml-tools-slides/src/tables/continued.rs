//! Owns: `ppt_add_table` with `continue` (pptx-agent 0.1's `_continued` and `_next_slide`):
//! the table measured into pages as the measure form measures it ([`super::measure`]), the
//! first page placed on the slide given and each next one on a new slide right after the one
//! before -- on the given slide's layout, its title the given slide's, its other empty
//! placeholders deleted -- every page under the header row, its rows at their measured
//! heights, in one step; the values `data` wrote by reference and, with `from`, each page's
//! source rows kept on that page's table.
//!
//! Must not: add a slide but as `ppt_add_slide` adds one (`crate::slides::new_slide_in`), or
//! empty one but as `delete_empty_placeholders` does.

use super::add_table::{build, data_cell, size_of, Built, Spec};
use super::default_size::{default_size, said};
use super::from::{page_from, PageFrom};
use super::measure::{measured_heights, too_tall, Measured};
use super::{table_in, table_json, with_table};
use crate::args::AddTable;
use crate::call::DeckCall;
use crate::edit::{DeckEdit, Working};
use crate::place::Host;
use crate::read::sheet::pt;
use crate::shapes::change_shape;
use crate::shapes::new_look::theme_part;
use crate::slides::empty_placeholders::{emptied, emptied_in};
use crate::slides::{new_slide_in, slide_title, top_placeholders};
use crate::text::facts::Spot;
use crate::text::table_text::TableText;
use crate::text::{write_text, Found};
use ooxml_slides::new_parts::default_language;
use ooxml_slides::provenance::tags::PROVENANCE_TAG;
use ooxml_slides::table::{self as model, table_of};
use ooxml_slides::{LedgerKey, Sheet};
use ooxml_tools::news::News;
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::ops::Range;

const WHERE: &str = "tools-slides:add_table continue";

/// `ppt_add_table` with `continue`, the call's fields already read into `spec`.
///
/// # Errors
/// 0.1's refusals (a layout or master given; no width); as the edit's.
pub(super) fn continued(args: &AddTable, call: &DeckCall<'_>, spec: &Spec) -> Result<Done, ToolError> {
    let Sheet::Slide(_) = spec.host.sheet else {
        let kind = if matches!(spec.host.sheet, Sheet::Layout(_)) {
            "layout"
        } else {
            "master"
        };
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            format!("continue adds slides: give a slide, not a {kind}"),
            WayOut::one(Value::from("s:256")),
        )
        .at("continue"));
    };
    if spec.widths.is_none() && args.box_.as_ref().is_some_and(|b| b.w <= 0.0) {
        return Err(ToolError::refusal(
            Refusal::InvalidArguments,
            "continuing needs a width over 0, or widths",
            WayOut::one(Value::from(100)),
        )
        .at("box.w"));
    }
    let Measured {
        heights,
        page_height,
        pages,
        ..
    } = measured_heights(spec, call)?;
    let first = usize::from(spec.header());
    let mut pages = pages;
    if pages.is_empty() {
        pages.push(first..first);
    }
    let language = default_language(call.deck.package(), call.deck.presentation(), Some(call.language));
    let picked = (
        args.from_columns.as_deref(),
        args.header.as_deref(),
        args.date_format.as_deref(),
    );
    let mut froms = Vec::new();
    if let Some(given) = args.from_.as_deref() {
        for page in &pages {
            froms.push(page_from(call, given, picked, page.start - first..page.end - first)?);
        }
    }
    let edit = Continued {
        spec,
        heights: &heights,
        pages: &pages,
        first,
        froms: &froms,
        written: call.written,
        language: &language,
    };
    let edited = call.editor()?.run(&edit)?;
    Ok(reply(args, spec, &edited.out, too_tall(&heights, page_height, first)))
}

/// The reply of a table continued over slides: the first page's table, the pages, the rows too
/// tall for a page; the summary in 0.1's words.
fn reply(args: &AddTable, spec: &Spec, out: &Value, tall: Vec<usize>) -> Done {
    let first = usize::from(spec.header());
    let listed: Vec<Value> = out.get("pages").and_then(Value::as_array).cloned().unwrap_or_default();
    let created: Vec<String> = out
        .get("created")
        .and_then(Value::as_array)
        .map(|c| c.iter().filter_map(Value::as_str).map(str::to_owned).collect())
        .unwrap_or_default();
    let mut data = out.get("table").and_then(Value::as_object).cloned().unwrap_or_default();
    data.insert("pages".into(), Value::from(listed.clone()));
    if !tall.is_empty() {
        data.insert("too_tall".into(), json!(tall));
    }
    let rows_of = |page: &Value| page.get("rows").and_then(Value::as_str).unwrap_or_default().to_owned();
    let spread: Vec<String> = listed.iter().take(10).map(rows_of).collect();
    let added: Vec<String> = listed
        .iter()
        .skip(1)
        .take(10)
        .filter_map(|p| p.get("slide").and_then(Value::as_str).map(str::to_owned))
        .collect();
    let from = spec
        .from
        .as_ref()
        .map_or_else(String::new, |f| format!(" from {}", f.address));
    let mut summary = format!(
        "Added a table of {} rows{from} on {} slide(s), the header on each: rows {}",
        spec.rows - first,
        listed.len(),
        spread.join(", ")
    );
    if !added.is_empty() {
        summary.push_str(&format!("; new slides {}", added.join(", ")));
    }
    summary.push_str(&said(size_of(out)));
    let removed = super::removed(out);
    summary.push_str(&spec.said_place(&removed));
    let mut done = Done::new(summary);
    if let (Some(name), Some(table)) = (
        args.ref_.clone().filter(|r| !r.is_empty()),
        listed.first().and_then(|p| p.get("table")).and_then(Value::as_str),
    ) {
        done.refs.push((name, table.to_owned()));
    }
    done.created = created;
    let data = Value::Object(data);
    let news = News {
        removed: removed.clone(),
        ..super::news::continued(&listed, &data).with("placed", spec.place())
    };
    done.news = Some(news.into());
    done.removed = removed;
    done.data = Some(data.into());
    done
}

/// The edit: each page's table placed, on the given slide and the new ones after it.
struct Continued<'a> {
    spec: &'a Spec,
    heights: &'a [i64],
    pages: &'a [Range<usize>],
    first: usize,
    /// Each page's `from` and record, with `from`.
    froms: &'a [PageFrom],
    written: &'a [Written],
    language: &'a str,
}

impl DeckEdit for Continued<'_> {
    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let spec = self.spec;
        let first = self.first;
        let Sheet::Slide(host_id) = spec.host.sheet else {
            return Err(ToolError::internal("continue on a template", WHERE));
        };
        // the slide found again on the version this prepare runs on, before any id is drawn:
        // one another writer took out is refused with nothing drawn
        let mut host = spec.host.again(working.deck(), "slide")?;
        let (mut pages, mut created, mut first_table) = (Vec::new(), Vec::new(), None);
        let default_size = match spec.size {
            Some(_) => None,
            None => {
                let theme = theme_part(working, &host.part);
                default_size(working, theme.as_deref())?
            }
        };
        let removed = match spec.unplaced {
            true => emptied_in(working, host_id, Some(spec.area()))?.deleted,
            false => Vec::new(),
        };
        for (n, page) in self.pages.iter().enumerate() {
            if n > 0 {
                let after = match host.sheet {
                    Sheet::Slide(id) => id,
                    _ => host_id,
                };
                host = next_slide(working, host_id, after, self.language)?;
                created.push(host.place());
            }
            let rows: Vec<usize> = (0..first).chain(page.clone()).collect();
            let heights: Vec<i64> = rows
                .iter()
                .map(|r| self.heights.get(*r).copied().unwrap_or(0))
                .collect();
            let height: i64 = heights.iter().sum();
            let mut paged = spec.clone();
            paged.rows = rows.len();
            paged.data = rows
                .iter()
                .map(|r| spec.data.get(*r).cloned().unwrap_or_default())
                .collect();
            paged.frame.cy = height;
            // (the theme of a slide this edit adds is the given slide's)
            paged.size = spec.size.or(default_size);
            let Built { found, .. } = build(working, &paged, &host, self.language)?;
            let stored: Vec<(usize, i64)> = heights.iter().copied().enumerate().collect();
            change_shape(working, &found.part, &found.local, |shape, _| {
                with_table(shape, |table| model::set_row_heights(table, &stored));
                Some(())
            })?;
            keep_page_facts(working, &found, self.written, |row| {
                if row < first {
                    Some(row)
                } else {
                    page.contains(&row).then(|| row - page.start + first)
                }
            })?;
            let address = host.address(&found.local);
            created.push(address.clone());
            let mut entry = Map::new();
            entry.insert("slide".into(), Value::from(host.place()));
            entry.insert("table".into(), Value::from(address));
            entry.insert(
                "rows".into(),
                Value::from(format!("{}-{}", page.start - first + 1, page.end - first)),
            );
            entry.insert("h".into(), pt(height));
            if let Some(from) = self.froms.get(n) {
                Spot::of(&found, None).store(working, PROVENANCE_TAG, Some(&from.record))?;
                entry.insert("from".into(), Value::Object(from.said.clone()));
            }
            pages.push(Value::Object(entry));
            if first_table.is_none() {
                first_table = Some(found);
            }
        }
        let found = first_table.ok_or_else(|| ToolError::internal("no page placed", WHERE))?;
        let frame = table_in(working, &found.part, &found.local)?;
        let table = table_of(&frame).ok_or_else(|| ToolError::internal("the new frame holds no table", WHERE))?;
        let address = spec.host.address(&found.local);
        Ok(json!({
            "pages": pages,
            "created": created,
            "default_size": default_size,
            "removed": removed,
            "table": table_json(working.deck(), &address, table)?,
        }))
    }
}

/// A new slide right after the slide `after` for a continued table (0.1's `_next_slide`): on
/// the slide `host`'s layout, its title `host`'s title text, its other empty placeholders
/// deleted.
fn next_slide(working: &mut Working, host: u32, after: u32, language: &str) -> Result<Host, ToolError> {
    let deck = working.deck_now()?;
    let entry = deck
        .slide(host)
        .cloned()
        .ok_or_else(|| ToolError::internal(format!("no slide {host}"), WHERE))?;
    let layout = entry
        .layout
        .clone()
        .ok_or_else(|| ToolError::internal(format!("slide {host} has no layout"), WHERE))?;
    let title = slide_title(&deck, &entry);
    let index = deck.slides().iter().position(|s| s.id == after).map(|at| at + 1);
    let (id, part) = new_slide_in(working, &layout, index, language)?;
    if !title.is_empty() {
        let tree = working.tree(&part)?;
        let titled = top_placeholders(&tree)
            .into_iter()
            .find(|(_, kind)| matches!(kind.as_deref(), Some("title" | "ctrTitle")));
        if let Some((local, _)) = titled {
            let found = Found {
                part: part.clone(),
                sheet: Sheet::Slide(id),
                local,
            };
            write_text(working, &found, &title)?;
        }
    }
    emptied(working, id)?;
    Ok(Host {
        part,
        sheet: Sheet::Slide(id),
        key: LedgerKey::Slide(id),
    })
}

/// The values `data` wrote by reference kept on a page's table `found`: each in the cell of
/// the table row `table_row(data row)` gives (`None`: not on this page; 0.1's
/// `_keep_data_facts`).
pub(super) fn keep_page_facts(
    working: &mut Working,
    found: &Found,
    written: &[Written],
    table_row: impl Fn(usize) -> Option<usize>,
) -> Result<(), ToolError> {
    let mut by_cell: BTreeMap<(usize, usize), Vec<(usize, &Written)>> = BTreeMap::new();
    for fact in written {
        if let Some((row, column)) = data_cell(&fact.field) {
            if let Some(row) = table_row(row) {
                by_cell.entry((row, column)).or_default().push((fact.start, fact));
            }
        }
    }
    let mut cells = TableText::of(found);
    for (cell, placed) in by_cell {
        cells.wrote(working, cell, Some(""), &placed)?;
    }
    cells.finish(working)
}
