//! Owns: `render` with `sheet` on a deck (pptx-agent 0.1's `_render_sheet`): the slides tiled
//! into one image, in order, each labelled `3 · s:258` (` · hidden` after a hidden slide's)
//! with `ooxml_tools::tiles`; a layout or master its template view, `L2 Title Only`. `sheet.width` is each tile's, `width` standing in for it; given
//! neither, tiles are 0.1's 360 px (a sheet is an overview: the width rule is a single slide's,
//! main's ruling), and a width given is held to the slide's ceiling (decision
//! render-width-smallest-text-2026-12-06), `sheet.shrunk` saying so. Tiles too wide or too tall
//! for the image's edge are drawn narrower, from the slides' shape, before anything is drawn.
//! The tiles are the images single renders keep (`cached_tiles` lists those held); the sheet
//! is kept whole, one entry ([`sheet_key`]).
//!
//! Must not: draw but through the port ([`super::DeckDrawing`]).

use super::{draw, drawing_of, views_of, with_facts, View};
use crate::call::DeckCall;
use ooxml_base::Cancel;
use ooxml_slides::{Deck, EMU_PER_POINT};
use ooxml_tools::tiles::{check_size, fit, png_size, tiling_of, Tile, TileAsk, TileOptions, Tiling, MIN_WIDTH};
use ooxml_tools::{Done, File, ToolError};
use ooxml_tools_shared::images::sheet_key;
use ooxml_tools_shared::{Render, RenderSheet};
use serde_json::{json, Map, Value};

/// `render` of `args.slides` as one sheet.
pub(super) fn render_sheet(
    args: &Render,
    sheet: RenderSheet,
    call: &DeckCall<'_>,
    cancel: &dyn Cancel,
) -> Result<Done<Value>, ToolError> {
    let deck = call.deck;
    let views = views_of(deck, args.slides.as_deref().unwrap_or_default())?;
    let ask = TileAsk {
        name: "sheet",
        what: "slides",
        width: args.width,
        max_edge: call.limits.image_edge,
    };
    let tiling = tiling(deck, views.len(), sheet, ask)?;
    let drawing = drawing_of(call)?;
    // before drawing: a refused call costs nothing
    call.limits.check_images(1, drawing.budgets())?;
    let mut done = Done::new(format!(
        "Rendered {} slide(s) as one sheet, {} column(s) of {} px{}, labelled with number and id",
        views.len(),
        tiling.columns,
        tiling.width,
        tiling.narrowed_note()
    ));
    let width = u32::try_from(tiling.width).unwrap_or(u32::MAX);
    let (mut drawn_tiles, mut labels, mut keys, mut cached_tiles) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut fresh = Vec::new();
    for view in &views {
        crate::check::stopped(cancel, "render")?;
        let drawn = draw(call, drawing, view, width, (&mut done.warnings, &mut fresh))?;
        let (w, h) = png_size(&drawn.png).ok_or_else(|| ToolError::internal("a tile is not a PNG", "render.sheet"))?;
        if drawn.cached {
            cached_tiles.push(view.listed());
        }
        labels.push(label(deck, view));
        keys.push(drawn.key);
        drawn_tiles.push((drawn.png, i64::from(w), i64::from(h)));
    }
    let heights: Vec<i64> = drawn_tiles.iter().map(|(_, _, h)| *h).collect();
    check_size(&tiling, &heights, ask)?;
    let tiles: Vec<Tile<'_>> = drawn_tiles
        .iter()
        .zip(&labels)
        .map(|((png, width, height), label)| Tile {
            png,
            width: *width,
            height: *height,
            label,
        })
        .collect();
    let key = sheet_key(&keys, tiling.columns, tiling.width);
    let (png, cached) = drawing
        .sheet(key, &tiles, &tiling)
        .map_err(|e| ToolError::internal(format!("the sheet could not be drawn: {e}"), "render.sheet"))?;
    let shown: Vec<String> = views.iter().map(View::shown).collect();
    let more = if shown.len() > 3 { ", ..." } else { "" };
    done.files.push(File {
        name: format!(
            "sheet of {}: {}{more}",
            shown.len(),
            shown.iter().take(3).cloned().collect::<Vec<_>>().join(", ")
        ),
        format: "png".to_owned(),
        bytes: png.to_vec(),
    });
    let mut described = tiling.described();
    described.insert("slides".into(), json!(shown));
    let mut data = Map::new();
    data.insert("sheet".into(), Value::Object(described));
    data.insert("cached".into(), Value::from(cached));
    if !cached && !cached_tiles.is_empty() {
        data.insert("cached_tiles".into(), json!(cached_tiles));
    }
    with_facts(call, &views, (&mut done, data), cancel);
    Ok(done)
}

/// The tiling of `count` slides: `sheet`'s, the call's `width` standing in for its width (in
/// `ask`), else 0.1's 360 px; held to the slide's ceiling and fitted to the edge by the slides'
/// shape.
///
/// # Errors
/// `tiles`' refusals: too many slides or columns, a width out of bounds, too tall even at the
/// narrowest.
fn tiling(deck: &Deck, count: usize, sheet: RenderSheet, ask: TileAsk<'_>) -> Result<Tiling, ToolError> {
    #[allow(clippy::cast_precision_loss)]
    let (page_pt, shape) = {
        let (cx, cy) = deck.size();
        (cx as f64 / EMU_PER_POINT, cy as f64 / cx.max(1) as f64)
    };
    let options = TileOptions {
        columns: sheet.columns,
        width: sheet.width,
    };
    let tiling = held(tiling_of(options, count, ask)?, page_pt);
    fit(&tiling, &vec![shape; count], ask)
}

/// `tiling` with its tiles held to the slide's ceiling (the width rule's most px a point).
pub(super) fn held(tiling: Tiling, page_pt: f64) -> Tiling {
    let ceiling = i64::from(ooxml_render::width::render_width(page_pt, None, None)).max(MIN_WIDTH);
    if tiling.width <= ceiling {
        return tiling;
    }
    let why = format!("{} px is over the slide's {ceiling} px ceiling", tiling.width);
    tiling.narrowed(ceiling, &why)
}

/// A tile's label: `3 · s:258`, ` · hidden` after a hidden slide's; `L2 Title Only`.
fn label(deck: &Deck, view: &View<'_>) -> String {
    let (number, entry) = match view {
        View::Slide(number, entry) => (number, entry),
        View::Template(t) => return format!("{} {}", t.key, t.name),
    };
    let hidden = deck
        .package()
        .tree(&entry.part)
        .ok()
        .flatten()
        .is_some_and(|tree| matches!(tree.root().as_ref().attribute(None, "show"), Some("0" | "false")));
    format!("{number} · s:{}{}", entry.id, if hidden { " · hidden" } else { "" })
}
