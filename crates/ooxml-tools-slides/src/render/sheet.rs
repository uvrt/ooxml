//! Owns: `render` with `sheet` on a deck (pptx-agent 0.1's `_render_sheet`): the slides tiled
//! into one image, in order, each labelled `3 · s:258` (` · hidden` after a hidden slide's)
//! with `ooxml_tools::tiles`. `sheet.width` is each tile's, `width` standing in for it; given
//! neither, a tile is as wide as the width rule gives the slide that needs least (decision
//! render-width-smallest-text-2026-12-06: the fewest px a point over the slides), and a width
//! given is held to the slide's ceiling, `sheet.shrunk` saying so. Tiles too wide or too tall
//! for the image's edge are drawn narrower, from the slides' shape, before anything is drawn.
//! The tiles are the images single renders keep (`cached_tiles` lists those held); the sheet
//! is kept whole, one entry ([`sheet_key`]).
//!
//! Must not: draw but through the port ([`super::DeckDrawing`]).

use super::{draw, drawing_of, entry_of, slide_width, slides_of, with_facts};
use crate::call::DeckCall;
use ooxml_base::Cancel;
use ooxml_slides::{Deck, SlideEntry, EMU_PER_POINT};
use ooxml_tools::tiles::{
    check_size, fit, png_size, tiling_of, Tile, TileAsk, TileOptions, Tiling, MAX_TILES, MAX_WIDTH, MIN_WIDTH,
};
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
    let numbers = slides_of(deck, args.slides.as_deref().unwrap_or_default())?;
    let ask = TileAsk {
        name: "sheet",
        what: "slides",
        width: args.width,
        max_edge: call.limits.image_edge,
    };
    let tiling = tiling(deck, &numbers, (args, sheet), ask)?;
    let drawing = drawing_of(call)?;
    // before drawing: a refused call costs nothing
    call.limits.check_images(1, drawing.budgets())?;
    let mut done = Done::new(format!(
        "Rendered {} slide(s) as one sheet, {} column(s) of {} px{}, labelled with number and id",
        numbers.len(),
        tiling.columns,
        tiling.width,
        tiling.narrowed_note()
    ));
    let width = u32::try_from(tiling.width).unwrap_or(u32::MAX);
    let (mut views, mut labels, mut keys, mut cached_tiles) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut fresh = Vec::new();
    for &number in &numbers {
        crate::check::stopped(cancel, "render")?;
        let entry = entry_of(deck, number)?;
        let drawn = draw(call, drawing, (number, entry), width, (&mut done.warnings, &mut fresh))?;
        let (w, h) = png_size(&drawn.png).ok_or_else(|| ToolError::internal("a tile is not a PNG", "render.sheet"))?;
        if drawn.cached {
            cached_tiles.push(number);
        }
        labels.push(label(deck, number, entry));
        keys.push(drawn.key);
        views.push((drawn.png, i64::from(w), i64::from(h)));
    }
    let heights: Vec<i64> = views.iter().map(|(_, _, h)| *h).collect();
    check_size(&tiling, &heights, ask)?;
    let tiles: Vec<Tile<'_>> = views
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
    let shown: Vec<String> = numbers
        .iter()
        .filter_map(|n| deck.slides().get(n - 1).map(|s| format!("s:{}", s.id)))
        .collect();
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
    with_facts(call, &numbers, (&mut done, data), cancel);
    Ok(done)
}

/// The tiling of `numbers`: `sheet`'s, `args.width` standing in for its width, else the
/// least width the slides need; held to the slide's ceiling and fitted to the edge by the
/// slides' shape.
///
/// # Errors
/// `tiles`' refusals: too many slides or columns, a width out of bounds, too tall even at the
/// narrowest.
fn tiling(
    deck: &Deck,
    numbers: &[usize],
    (args, sheet): (&Render, RenderSheet),
    ask: TileAsk<'_>,
) -> Result<Tiling, ToolError> {
    #[allow(clippy::cast_precision_loss)]
    let (page_pt, shape) = {
        let (cx, cy) = deck.size();
        (cx as f64 / EMU_PER_POINT, cy as f64 / cx.max(1) as f64)
    };
    let given = sheet.width.is_some() || args.width.is_some_and(|w| w != 0);
    let options = TileOptions {
        columns: sheet.columns,
        width: match sheet.width {
            None if !given && numbers.len() <= MAX_TILES => Some(least_width(deck, numbers, page_pt)?),
            width => width,
        },
    };
    let tiling = held(tiling_of(options, numbers.len(), ask)?, page_pt);
    fit(&tiling, &vec![shape; numbers.len()], ask)
}

/// A tile's width where the call gives none: the width rule's for the slide that needs the
/// fewest px a point, within a tile's bounds.
fn least_width(deck: &Deck, numbers: &[usize], page_pt: f64) -> Result<i64, ToolError> {
    let mut least = MAX_WIDTH;
    for &number in numbers {
        let width = i64::from(slide_width(deck, entry_of(deck, number)?, page_pt, None));
        least = least.min(width);
    }
    Ok(least.clamp(MIN_WIDTH, MAX_WIDTH))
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

/// A tile's label: `3 · s:258`, ` · hidden` after a hidden slide's.
fn label(deck: &Deck, number: usize, entry: &SlideEntry) -> String {
    let hidden = deck
        .package()
        .tree(&entry.part)
        .ok()
        .flatten()
        .is_some_and(|tree| matches!(tree.root().as_ref().attribute(None, "show"), Some("0" | "false")));
    format!("{number} · s:{}{}", entry.id, if hidden { " · hidden" } else { "" })
}
