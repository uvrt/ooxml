//! Owns: `ppt_tiles` (new since 0.1, decision tiles-from-rows-2026-12-23): one shape per row
//! of a dataset or a table, in equal cells of a grid, grouped by a column's values, each
//! shape's text from its row's columns ([`template`]) in the format of a shape it is made like
//! ([`pattern`]), every value kept on its shape with where it came from, as a value written by
//! reference is. Its reply: the shapes in row order, the tile's size, each group's box, and
//! the tiles whose text does not fit; where no tile's text fits, nothing is made and the
//! refusal says what would. Its preview is the same edit, dropped.
//!
//! Must not: colour a tile (`style_by_value` does), check the deck after the edit or commit.

mod pattern;
mod template;

use super::arrange::layout::{share, start};
use super::emu;
use super::fit::{converged_height, not_a_slide, Fitted};
use super::frames::whole;
use crate::args::{Tiles, TilesGrid};
use crate::call::DeckCall;
use crate::checks::{measured_slide, Measuring};
use crate::edit::{DeckEdit, Working};
use crate::place::host_at;
use crate::read::describe::slide_content_area;
use crate::read::faces::asked;
use crate::read::sheet::{box_pt, pt, Frame};
use crate::tables::from::again;
use crate::text::facts::Spot;
use ooxml_base::pyfmt::repr_str;
use ooxml_base::Cancel;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::new_parts::default_language;
use ooxml_slides::new_shapes::with_shape_added;
use ooxml_slides::{SeenIds, ShapeIndex};
use ooxml_slides_layout::checks::{slide_report_with, FitFacts};
use ooxml_tools::sources::{first_rows, SourceRows, ValueAt};
use ooxml_tools::written::Written;
use ooxml_tools::{Done, Failure, Refusal, ToolError, ToolResult, TryCall, WayOut};
use pattern::Pattern;
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::sync::Arc;
use template::{Template, TileText};

/// Where internal errors say they came from.
const WHERE: &str = "tools-slides:tiles";
/// The most rows one call makes shapes of.
const MOST: usize = 200;
/// The most tiles that do not fit, and groups, a reply lists.
const LISTED: usize = 20;
const GROUPS_LISTED: usize = 50;

/// `ppt_tiles`.
pub fn tiles(args: &Tiles, call: &DeckCall<'_>) -> ToolResult {
    let made = || -> Result<Done, ToolError> {
        let out = call.editor()?.run(&TilesEdit::of(args, call)?)?.out;
        Ok(reply(&out, "Added", true))
    };
    made().map_or_else(ToolResult::failed, ToolResult::done)
}

/// `ppt_tiles` with `preview`: what it would make, nothing added, its shapes unnamed.
///
/// # Errors
/// As the call itself is refused.
pub fn preview(args: &Tiles, call: &DeckCall<'_>, _: &dyn Cancel) -> Result<Done, ToolError> {
    let package = call.deck.package().clone();
    let mut working = Working::new(call.deck.clone(), SeenIds::opened(package), Arc::clone(call.office));
    let out = TilesEdit::of(args, call)?.prepare(&mut working)?;
    Ok(reply(&out, "Would add", false))
}

/// The reply of what the edit returned.
fn reply(out: &Value, verb: &str, made: bool) -> Done {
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
    let mut done = Done::new(format!("{verb} {said}"));
    if made {
        done.created = strings("created");
    }
    done.warnings = strings("warnings");
    done.data = out.get("data").cloned().map(Into::into);
    done
}

/// The edit: every row's text worked out before it, the shapes made in it.
struct TilesEdit<'a> {
    args: &'a Tiles,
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
        if let Some(name) = &args.group_by {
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
    /// It reads the slide's members (the ids in use; its places, at the end), its own new
    /// shapes, the shape it copies, and the layout, master and theme they inherit from.
    fn reads_shapes_only(&self) -> bool {
        true
    }

    fn prepare(&self, working: &mut Working) -> Result<Value, ToolError> {
        let host = host_at(working.deck(), &self.args.slide, "slide")?;
        let slide = working.deck().slides().iter().find(|s| s.part == host.part).cloned();
        let slide = slide.ok_or_else(|| not_a_slide(&host.sheet))?;
        working.reads_design(&host.part);
        let pattern = Pattern::of(working, &host, self.args.like.as_deref(), &self.language)?;
        let area = match &self.args.grid.box_ {
            Some(b) => (emu(b.x), emu(b.y), emu(b.w), emu(b.h)),
            None => {
                slide_content_area(working.deck(), &slide).map_err(|e| ToolError::internal(e.to_string(), WHERE))?
            }
        };
        let grid = Grid::of(area, &self.args.grid, &self.groups.0, self.groups.1.len())?;
        let ids = working.new_shape_ids(&host.key, &host.part, self.texts.len())?;
        let tree = working.tree(&host.part)?;
        let mut root = tree.root().clone();
        for ((id, text), &(x, y)) in ids.iter().zip(&self.texts).zip(&grid.places) {
            let frame = Transform {
                x,
                y,
                cx: grid.tile.0,
                cy: grid.tile.1,
                ..Transform::default()
            };
            let with = with_shape_added(&root, pattern.tile(*id, &frame, &text.text));
            root =
                Arc::new(with.ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?);
        }
        working.put(&host.part, tree.with_root(root));
        let shapes: Vec<(String, String)> = ids
            .iter()
            .map(|id| (id.to_string(), host.address(&id.to_string())))
            .collect();
        let (fits, mut warnings) = self.fits(working, &host.part, &slide, &shapes)?;
        self.refuse_unfit(working, &host.part, &grid, &shapes, &fits)?;
        for ((local, _), text) in shapes.iter().zip(&self.texts) {
            let values: Vec<(usize, &Written)> = text.values.iter().map(|(at, value)| (*at, value)).collect();
            if !values.is_empty() {
                Spot::at(&host.part, local, None).written(working, Some(""), &values)?;
            }
        }
        let most = self.texts.iter().map(|t| t.text.split('\n').count()).max().unwrap_or(0);
        if let Some(like) = self.args.like.as_deref().filter(|_| most > pattern.lines()) {
            let (held, first) = (pattern.lines(), pattern.lines() + 1);
            let lines = if first == most {
                format!("line {most} takes")
            } else {
                format!("lines {first}-{most} take")
            };
            warnings.push(format!(
                "{like} has {held} paragraph(s) and text {most}: {lines} its last one's format"
            ));
        }
        warnings.splice(0..0, self.warnings.iter().cloned());
        let created: Vec<&String> = shapes.iter().map(|(_, address)| address).collect();
        Ok(json!({
            "said": format!(
                "{} shape(s) to {}, {} line(s) of {} at most",
                shapes.len(), host.place(), grid.lines, self.args.grid.columns
            ),
            "created": created,
            "data": self.data(&grid, &shapes, &fits),
            "warnings": warnings,
        }))
    }
}

impl TilesEdit<'_> {
    /// Each tile's fit, measured with the slide (`None`: no text), and a warning per face
    /// whose widths are not known here.
    #[allow(clippy::cast_precision_loss, reason = "a deck's EMU are far below 2^52")]
    fn fits(
        &self,
        working: &mut Working,
        part: &str,
        slide: &ooxml_slides::SlideEntry,
        shapes: &[(String, String)],
    ) -> Result<(Vec<Option<FitFacts>>, Vec<String>), ToolError> {
        let tree = working.tree(part)?;
        let index = ShapeIndex::of_part(tree.root());
        let paths: Vec<Vec<usize>> = shapes
            .iter()
            .filter_map(|(local, _)| index.find(local).map(|s| s.path.clone()))
            .collect();
        let deck = working.deck_now()?;
        let (width, height) = deck.size();
        let measured = measured_slide(&deck, slide, self.measuring, |fitting, resolved, context| {
            let report = slide_report_with(fitting, resolved, context, (width as f64, height as f64), false);
            let mut fits: HashMap<Vec<usize>, FitFacts> = report.fits.into_iter().collect();
            let measure = self.measuring.measure(&deck, resolved).measure;
            let mut unknown: Vec<String> = Vec::new();
            for element in resolved.elements.iter().filter(|e| paths.contains(&e.path)) {
                for (_, face) in asked(element) {
                    if !measure.measures(&face) && !unknown.contains(&face) {
                        unknown.push(face);
                    }
                }
            }
            (paths.iter().map(|path| fits.remove(path)).collect(), unknown)
        });
        let (fits, unknown) = measured.ok_or_else(|| ToolError::internal(format!("{part} did not resolve"), WHERE))?;
        let warnings = unknown.iter().map(|face| {
            format!(
                "face {} is not on this server: heights are measured in another face's widths and may differ in \
                 PowerPoint",
                repr_str(face)
            )
        });
        Ok((fits, warnings.collect()))
    }

    /// Where no tile's text fits, the refusal: the height the tallest needs, the box that
    /// would do, how many rows fit this one.
    fn refuse_unfit(
        &self,
        working: &mut Working,
        part: &str,
        grid: &Grid,
        shapes: &[(String, String)],
        fits: &[Option<FitFacts>],
    ) -> Result<(), ToolError> {
        let texts = || {
            fits.iter()
                .enumerate()
                .filter_map(|(at, fit)| Some((at, fit.as_ref()?)))
        };
        let Some((tallest, _)) = texts().max_by_key(|(_, fit)| fit.needed - fit.available) else {
            return Ok(());
        };
        if texts().any(|(_, fit)| !fit.overflows()) {
            return Ok(());
        }
        let Some((local, address)) = shapes.get(tallest) else {
            return Ok(());
        };
        let frame = Transform {
            cx: grid.tile.0,
            cy: grid.tile.1,
            ..Transform::default()
        };
        let shape = Fitted {
            part,
            local,
            address,
            inherited: frame,
            measuring: self.measuring,
        };
        let needs = converged_height(working, &shape, grid.tile.1)?;
        let (x, y, w, h) = grid.area;
        let tall = grid.lines * needs + grid.gaps;
        let mut options = Vec::new();
        let mut ways = Vec::new();
        if y + tall <= working.deck().size().1 {
            ways.push(format!("a box {} pt tall", pt(tall)));
            options.push(json!({ "box": box_pt(Some((x, y, w, tall))) }));
        }
        let gap = emu(self.args.grid.gap);
        let rows = (h + gap) / (needs + gap).max(1) * self.args.grid.columns;
        if self.args.group_by.is_none() && rows > 0 {
            if let Some(fewer) = first_rows(&self.args.from_, rows) {
                ways.push(format!("{rows} rows ({fewer})"));
                options.push(json!({ "from": fewer }));
            }
        }
        ways.push("more columns, a smaller gap, shorter text or a smaller size (like)".to_owned());
        let message = format!(
            "no tile's text fits: {} line(s) in {} pt give tiles {} x {} pt, and row {}'s text needs {} pt. Give {}",
            grid.lines,
            pt(h),
            pt(grid.tile.0),
            pt(grid.tile.1),
            self.row_number(tallest),
            pt(needs),
            ways.join(", or ")
        );
        let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::call(self.retry.clone()));
        Err(ToolError::refusal(Refusal::Refused, message, way_out).at("grid"))
    }

    /// The reply's data: the tile's size, the box filled, the groups' boxes, the tiles whose
    /// text does not fit and those with no value.
    fn data(&self, grid: &Grid, shapes: &[(String, String)], fits: &[Option<FitFacts>]) -> Value {
        let mut out = Map::new();
        out.insert("tile".into(), json!({ "w": pt(grid.tile.0), "h": pt(grid.tile.1) }));
        out.insert("box".into(), box_pt(Some(grid.area)));
        let mut list = |key: &str, all: Vec<Value>, most: usize| {
            if all.len() > most {
                out.insert(format!("{key}_left_out"), Value::from(all.len() - most));
            }
            if !all.is_empty() {
                out.insert(
                    key.to_owned(),
                    Value::from(all.into_iter().take(most).collect::<Vec<_>>()),
                );
            }
        };
        if self.args.group_by.is_some() {
            let groups = self.groups.1.iter().zip(&grid.groups);
            let groups = groups
                .map(|(value, (count, frame))| json!({"group": value, "shapes": count, "box": box_pt(Some(*frame))}));
            list("groups", groups.collect(), GROUPS_LISTED);
        }
        let entry = |at: usize| {
            let mut entry = Map::new();
            entry.insert("row".into(), Value::from(self.row_number(at)));
            if let Some((_, address)) = shapes.get(at).filter(|_| self.args.preview != Some(true)) {
                entry.insert("shape".into(), Value::from(address.as_str()));
            }
            entry
        };
        let unfit = fits.iter().enumerate().filter_map(|(at, fit)| {
            let fit = fit.as_ref().filter(|f| f.overflows())?;
            let mut entry = entry(at);
            entry.insert("needs".into(), pt(fit.needed));
            entry.insert("has".into(), pt(fit.available));
            Some(Value::Object(entry))
        });
        list("not_fitting", unfit.collect(), LISTED);
        let blank = self.texts.iter().enumerate().filter(|(_, t)| t.blank);
        list("blank", blank.map(|(at, _)| Value::Object(entry(at))).collect(), LISTED);
        Value::Object(out)
    }
}

/// Where every tile goes: equal cells row by row, each group from a new line.
struct Grid {
    area: Frame,
    /// A tile's width and height, EMU.
    tile: (i64, i64),
    /// How many lines of tiles.
    lines: i64,
    /// The gaps between all the lines together, EMU.
    gaps: i64,
    /// Each row's tile's left and top.
    places: Vec<(i64, i64)>,
    /// Each group's tiles and the box around them.
    groups: Vec<(i64, Frame)>,
}

impl Grid {
    /// The rows `of` (each its group, of `count` groups) in `area`.
    ///
    /// # Errors
    /// Gaps that leave the tiles no room.
    fn of(area: Frame, grid: &TilesGrid, of: &[usize], count: usize) -> Result<Grid, ToolError> {
        let (x0, y0, w0, h0) = area;
        let (columns, gap) = (grid.columns, emu(grid.gap));
        let extra = grid.group_gap.map_or(gap, emu) - gap;
        let sizes: Vec<i64> = (0..count)
            .map(|g| of.iter().filter(|o| **o == g).map(|_| 1).sum())
            .collect();
        let lines_of = |size: i64| (size + columns - 1) / columns;
        let lines: i64 = sizes.iter().map(|size| lines_of(*size)).sum();
        let gaps = gap * (lines - 1) + extra * (i64::try_from(count).unwrap_or(1) - 1);
        let (width, height) = (share(w0, gap * (columns - 1), columns), share(h0, gaps, lines));
        if width < 1.0 || height < 1.0 {
            let (what, of) = if width < 1.0 {
                ("columns", columns)
            } else {
                ("lines", lines)
            };
            let message = format!(
                "the gaps leave {of} {what} no room in a box of {} x {} pt: give a smaller gap, fewer rows or a larger box",
                pt(w0),
                pt(h0)
            );
            let way_out = WayOut::names(["gap", "group_gap", "columns", "box"]);
            let way_out = way_out.unwrap_or_else(|| WayOut::one(Value::from("box")));
            return Err(ToolError::refusal(Refusal::Refused, message, way_out).at("grid"));
        }
        let tile = (whole(width), whole(height));
        let place = |group: usize, line: i64, column: i64| {
            let top = y0 + extra * i64::try_from(group).unwrap_or(0);
            (
                whole(start(x0, column, width, gap)),
                whole(start(top, line, height, gap)),
            )
        };
        let mut firsts = Vec::new();
        let mut groups = Vec::new();
        let mut line = 0;
        for (group, size) in sizes.iter().enumerate() {
            let (left, top) = place(group, line, 0);
            let (right, bottom) = place(group, line + lines_of(*size) - 1, size.min(&columns) - 1);
            groups.push((*size, (left, top, right + tile.0 - left, bottom + tile.1 - top)));
            firsts.push(line);
            line += lines_of(*size);
        }
        let mut seen = vec![0; count];
        let mut places = Vec::new();
        for group in of {
            let (Some(first), Some(at)) = (firsts.get(*group), seen.get_mut(*group)) else {
                continue;
            };
            places.push(place(*group, first + *at / columns, *at % columns));
            *at += 1;
        }
        Ok(Grid {
            area,
            tile,
            lines,
            gaps,
            places,
            groups,
        })
    }
}
