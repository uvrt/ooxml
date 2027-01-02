//! Owns: a drafted slide's tables and pictures, as pptx-agent 0.1.27's `outline/draft.py`
//! adds them (`_add_table`, `_add_picture`): a table a row of [`ROW_HEIGHT`] per outline row
//! at most, its cells' text written plain, in the deck's default text size where it has one; a picture fitted inside its frame keeping its
//! shape, or cropped to fill a picture placeholder; either made the content of the
//! placeholder it went into (`_adopt_placeholder`).
//!
//! Must not: place a picture but as `ppt_add_picture` does (`shapes::add_picture::Placing`).

use super::build::{internal, Build, Frame, Ph, Slot};
use super::outline::Block;
use super::write::{fill_body, Writer};
use crate::place::Host;
use crate::read::markdown::{Inline, ListKind};
use crate::shapes::add_picture::{Image, Placing};
use crate::tables::default_size::default_size;
use ooxml_drawingml::picture_header::image_pixel_size;
use ooxml_drawingml::shape_props::Transform;
use ooxml_slides::new_shapes::{adopt_placeholder, default_name, table, NewShape, DEFAULT_TABLE_STYLE, TABLE_NAME};
use ooxml_slides::pictures::{crop, cropped};
use ooxml_slides::table::set_text_size;
use ooxml_slides::{LedgerKey, Sheet};
use ooxml_tools::ToolError;
use ooxml_xml::owned::Owned;
use std::collections::BTreeMap;

/// The height of a drafted table's row, EMU (0.1's `ROW_HEIGHT`).
const ROW_HEIGHT: i64 = 370_840;

/// The outline's images, by the source its pictures name (`![alt](b2)`: the blob `b2`).
pub(crate) type Images = BTreeMap<String, Image>;

/// The frame `frame` shrunk to an image of `pixels`, keeping its shape, centred (0.1's
/// `_fit`); `frame` where the image's size is unknown.
fn fit(frame: Frame, pixels: Option<(u32, u32)>) -> Frame {
    let (x, y, width, height) = frame;
    let Some((pw, ph)) = pixels.filter(|(w, h)| *w > 0 && *h > 0) else {
        return frame;
    };
    #[allow(
        clippy::cast_precision_loss,
        clippy::cast_possible_truncation,
        reason = "EMU far below 2^52, as 0.1's floats"
    )]
    {
        let ratio = f64::from(pw) / f64::from(ph);
        if width as f64 / height.max(1) as f64 > ratio {
            let fitted = (height as f64 * ratio).round_ties_even() as i64;
            return (x + (width - fitted).div_euclid(2), y, fitted, height);
        }
        let fitted = (width as f64 / ratio).round_ties_even() as i64;
        (x, y + (height - fitted).div_euclid(2), width, fitted)
    }
}

fn transform((x, y, cx, cy): Frame) -> Transform {
    Transform {
        x,
        y,
        cx,
        cy,
        ..Transform::default()
    }
}

impl Build<'_> {
    /// The outline's table in `frame` (0.1's `_add_table`): no taller than a row of
    /// [`ROW_HEIGHT`] each; the deck's default table style, as `ppt_add_table` gives one
    /// (decision `table-style-def-2026-12-04`); each cell with text one plain paragraph; the
    /// content of the placeholder `adopted`, where it went into one. As a slot.
    pub(super) fn new_table(
        &mut self,
        slots: &mut Vec<Slot>,
        blocks: &[Block],
        frame: Frame,
        adopted: Option<Ph>,
    ) -> Result<usize, ToolError> {
        let Some(Block::Table(header, rows)) = blocks.first() else {
            return Err(internal("a table item without a table"));
        };
        let grid: Vec<&Vec<Vec<Inline>>> = std::iter::once(header).chain(rows).collect();
        let columns = grid.iter().map(|r| r.len()).max().unwrap_or(1).max(1);
        let tall = ROW_HEIGHT * i64::try_from(grid.len()).unwrap_or(1);
        let (x, y, width, height) = frame;
        let height = if height == 0 { tall } else { height.min(tall).max(1) };
        let id = self.new_id()?;
        let name = default_name(TABLE_NAME, id);
        let style = self
            .working
            .deck()
            .default_table_style()
            .map_err(|e| internal(&e.to_string()))?;
        let shape = NewShape {
            id,
            name: &name,
            frame: transform((x, y, width, height)),
            language: &self.language,
        };
        let element = table(
            &shape,
            grid.len(),
            columns,
            style.as_deref().unwrap_or(DEFAULT_TABLE_STYLE),
        );
        let mut owned = Owned::open(&element);
        let mut writer = Writer::new(&mut *self.working, &self.part, Vec::new(), &self.language, self.values);
        let local = id.to_string();
        let tbl = owned
            .child("graphic")
            .and_then(|g| g.child("graphicData"))
            .and_then(|d| d.child("tbl"))
            .ok_or_else(|| internal("a new table without its a:tbl"))?;
        for ((r, row), place) in grid.iter().enumerate().zip(tbl.places("tr")) {
            let Some(tr) = tbl.at(place) else { continue };
            for ((c, inline), place) in row.iter().enumerate().zip(tr.places("tc")) {
                if inline.is_empty() {
                    continue;
                }
                let paragraph = writer.paragraph(ListKind::Plain, 0, 1, inline, false)?;
                self.kept.add(&local, Some((r, c)), writer.placed())?;
                if let Some(body) = tr.at(place).and_then(|tc| tc.child("txBody")) {
                    fill_body(body, vec![paragraph], &self.language);
                }
            }
        }
        if let Some(size) = default_size(self.working, self.sheets.theme.as_deref())? {
            set_text_size(tbl, size);
        }
        if let Some((kind, idx)) = adopted {
            adopt_placeholder(&mut owned, kind.as_deref(), idx);
        }
        Ok(push(slots, owned))
    }

    /// The outline's picture in `frame` (0.1's `_add_picture`): placed as `ppt_add_picture`
    /// places one, its alt text its description; in a picture placeholder `frame` itself,
    /// the image cropped to fill it, else fitted inside it; the content of the placeholder
    /// `adopted`, where it went into one. As a slot.
    pub(super) fn new_picture(
        &mut self,
        slots: &mut Vec<Slot>,
        blocks: &[Block],
        frame: Frame,
        adopted: Option<Ph>,
    ) -> Result<usize, ToolError> {
        let Some(Block::P(inline, _)) = blocks.first() else {
            return Err(internal("a picture item without a picture"));
        };
        let Some(Inline::Img(alt, src, _)) = inline.first() else {
            return Err(internal("a picture item without a picture"));
        };
        let image = self
            .images
            .get(src)
            .ok_or_else(|| internal("an image not read first"))?;
        let pixels = image_pixel_size(&image.data);
        let in_picture = adopted.as_ref().is_some_and(|(kind, _)| kind.as_deref() == Some("pic"));
        let (frame, cut) = if in_picture {
            (frame, crop((frame.2, frame.3), pixels))
        } else {
            (fit(frame, pixels), None)
        };
        let host = Host {
            part: self.part.clone(),
            sheet: Sheet::Slide(self.slide),
            key: LedgerKey::Slide(self.slide),
        };
        let placing = Placing {
            image,
            pictures: self.pictures,
        };
        let placed = placing.placed(&mut *self.working, &host, (frame.0, frame.1), Some((frame.2, frame.3)))?;
        let mut owned = Owned::open(&placed.element);
        if let Some(properties) = owned.child("nvPicPr").and_then(|n| n.child("cNvPr")) {
            if !alt.is_empty() {
                properties.set_attr("descr", alt);
            }
        }
        if let Some(cut) = cut {
            cropped(&mut owned, &cut);
        }
        if let Some((kind, idx)) = adopted {
            adopt_placeholder(&mut owned, kind.as_deref(), idx);
        }
        Ok(push(slots, owned))
    }
}

/// `shape` a new slot, as written.
fn push(slots: &mut Vec<Slot>, shape: Owned) -> usize {
    slots.push(Slot {
        element: shape.close(),
        placeholder: None,
        used: true,
    });
    slots.len() - 1
}

#[cfg(test)]
mod tests {
    use super::fit;

    #[test]
    fn a_picture_is_fitted_inside_its_frame_keeping_its_shape() {
        // a wide image in a square frame: full width, centred down; a tall one: full height
        assert_eq!(fit((0, 0, 100, 100), Some((200, 100))), (0, 25, 100, 50));
        assert_eq!(fit((10, 0, 100, 100), Some((1, 2))), (35, 0, 50, 100));
        assert_eq!(fit((0, 0, 100, 100), None), (0, 0, 100, 100));
    }
}
