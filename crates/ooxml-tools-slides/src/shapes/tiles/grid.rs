//! Owns: `ppt_tiles`' new shapes: where each goes ([`Grid`]: equal cells row by row, each
//! group from a new line), the shapes made there like the pattern ([`made`]), their size and
//! groups' boxes in the reply, and the refusal where no tile's text fits, which says what
//! would.
//!
//! Must not: read the source or the text (the edit's), or fill a shape there already
//! ([`super::targets`]).

use super::pattern::Pattern;
use super::{listed, Shape, TilesEdit, GROUPS_LISTED, WHERE};
use crate::args::TilesGrid;
use crate::edit::Working;
use crate::looks::defined::default_for;
use crate::looks::wear::DeckLook;
use crate::place::host_at;
use crate::read::describe::slide_content_area;
use crate::read::sheet::{box_pt, pt, Frame};
use crate::shapes::arrange::layout::{share, start};
use crate::shapes::emu;
use crate::shapes::fit::{converged_height, not_a_slide, Fitted};
use crate::shapes::frames::whole;
use crate::shapes::new_look::theme_part;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::default_text::Made;
use ooxml_slides::new_shapes::with_shapes_added;
use ooxml_slides_layout::checks::FitFacts;
use ooxml_tools::sources::first_rows;
use ooxml_tools::{Refusal, ToolError, WayOut};
use serde_json::{json, Map, Value};
use std::sync::Arc;

/// A shape per row made on `slide`, in `grid`: what the edit returns.
///
/// # Errors
/// No such slide, a pattern shape no tile is like, no room, no tile's text fitting.
pub(super) fn made(
    edit: &TilesEdit<'_>,
    working: &mut Working,
    slide: &str,
    given: &TilesGrid,
) -> Result<Value, ToolError> {
    let like = edit.args.like.as_deref();
    let host = host_at(working.deck(), slide, "slide")?;
    let slide = working.deck().slides().iter().find(|s| s.part == host.part).cloned();
    let slide = slide.ok_or_else(|| not_a_slide(&host.sheet))?;
    working.reads_design(&host.part);
    let look = edit.args.look.as_deref().filter(|name| !name.trim().is_empty());
    let look = match look {
        Some(name) => DeckLook::named(working, name, "look")?,
        None if like.is_none() => {
            let theme = theme_part(working, &host.part);
            default_for(working, theme.as_deref(), Made::Shape)?
        }
        None => None,
    };
    let mut pattern = Pattern::of(working, &host, (like, look.as_ref()), &edit.language)?;
    let area = match &given.box_ {
        Some(b) => (emu(b.x), emu(b.y), emu(b.w), emu(b.h)),
        None => slide_content_area(working.deck(), &slide).map_err(|e| ToolError::internal(e.to_string(), WHERE))?,
    };
    let grid = Grid::of(area, given, &edit.groups.0, edit.groups.1.len())?;
    let ids = working.new_shape_ids(&host.key, &host.part, edit.texts.len())?;
    let tree = working.tree(&host.part)?;
    let mut warnings = Vec::new();
    if let (Some(look), Some(id)) = (&look, ids.first()) {
        // (the tiles are one size: they have the corner of the first)
        pattern.wear(working, &host, (look, *id, grid.tile), &mut warnings)?;
        working.put(&host.part, tree.clone());
    }
    let tiles = ids
        .iter()
        .zip(&edit.texts)
        .zip(&grid.places)
        .map(|((id, text), &(x, y))| {
            let frame = Transform {
                x,
                y,
                cx: grid.tile.0,
                cy: grid.tile.1,
                ..Transform::default()
            };
            pattern.tile(*id, &frame, &text.text)
        });
    let root = with_shapes_added(tree.root(), tiles.collect());
    let root = root.ok_or_else(|| ToolError::internal(format!("{} has no shape tree", host.part), WHERE))?;
    working.put(&host.part, tree.with_root(Arc::new(root)));
    let shapes: Vec<Shape> = ids
        .iter()
        .map(|id| Shape {
            part: host.part.clone(),
            local: id.to_string(),
            address: host.address(&id.to_string()),
        })
        .collect();
    let (fits, unknown) = edit.fits(working, &shapes)?;
    warnings.extend(unknown);
    refuse_unfit(edit, working, given, &grid, &shapes, &fits)?;
    edit.keep_values(working, &shapes)?;
    if let Some(like) = like {
        warnings.extend(edit.more_lines(like, pattern.lines()));
    }
    let created: Vec<&String> = shapes.iter().map(|s| &s.address).collect();
    let mut data = Map::new();
    data.insert("tile".into(), json!({ "w": pt(grid.tile.0), "h": pt(grid.tile.1) }));
    data.insert("box".into(), box_pt(Some(grid.area)));
    if edit.args.group_by.is_some() {
        let groups = edit.groups.1.iter().zip(&grid.groups);
        let groups =
            groups.map(|(value, (count, frame))| json!({"group": value, "shapes": count, "box": box_pt(Some(*frame))}));
        listed(&mut data, "groups", groups.collect(), GROUPS_LISTED);
    }
    edit.said_of(&mut data, &shapes, &fits, edit.args.preview != Some(true));
    Ok(json!({
        "said": format!(
            "{} shape(s) to {}, {} line(s) of {} at most",
            shapes.len(), host.place(), grid.lines, given.columns
        ),
        "created": created,
        "data": data,
        "warnings": warnings,
    }))
}

/// Where no tile's text fits, the refusal: the height the tallest needs, the box that
/// would do, how many rows fit this one.
///
/// # Errors
/// That refusal; as [`converged_height`].
fn refuse_unfit(
    edit: &TilesEdit<'_>,
    working: &mut Working,
    given: &TilesGrid,
    grid: &Grid,
    shapes: &[Shape],
    fits: &[Option<FitFacts>],
) -> Result<(), ToolError> {
    let Some(tallest) = super::none_fits(fits) else {
        return Ok(());
    };
    let Some(shape) = shapes.get(tallest) else {
        return Ok(());
    };
    let frame = Transform {
        cx: grid.tile.0,
        cy: grid.tile.1,
        ..Transform::default()
    };
    let fitted = Fitted {
        part: &shape.part,
        local: &shape.local,
        address: &shape.address,
        inherited: frame,
        measuring: edit.measuring,
    };
    let needs = converged_height(working, &fitted, grid.tile.1)?;
    let (x, y, w, h) = grid.area;
    let tall = grid.lines * needs + grid.gaps;
    let mut options = Vec::new();
    let mut ways = Vec::new();
    if y + tall <= working.deck().size().1 {
        ways.push(format!("a box {} pt tall", pt(tall)));
        options.push(json!({ "box": box_pt(Some((x, y, w, tall))) }));
    }
    let gap = emu(given.gap);
    let rows = (h + gap) / (needs + gap).max(1) * given.columns;
    if edit.args.group_by.is_none() && rows > 0 {
        if let Some(fewer) = first_rows(&edit.args.from_, rows) {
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
        edit.row_number(tallest),
        pt(needs),
        ways.join(", or ")
    );
    let way_out = WayOut::options(options).unwrap_or_else(|| WayOut::call(edit.retry.clone()));
    Err(ToolError::refusal(Refusal::Refused, message, way_out).at("grid"))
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
