//! Owns: how the rows of a table share its room ([`share`]), and how small its text has to be for them to fit
//! it ([`fit`]). Several tables count as one, side by side: their rows and their text size are the same.
//!
//! Must not: know where the room comes from, or write anything.

use crate::checks::row_heights;
use ooxml_drawingml::layout::table::TableNeeds;
use ooxml_slides_layout::fit::{Less, OneTable};

/// What text is made smaller by at a time, points.
const STEP: f64 = 0.5;
/// How far past its room a table may run and still fit it, EMU: a tenth of a point, by which an `end` read
/// from a reply can be short.
const TOLERANCE: i64 = 1270;

/// Each row's height, EMU, where the cells need `needs` and there is `room`: a row has at least its height in
/// `rows` (0: its text's); those that have none there share what is left, alike but for one whose text needs
/// more.
///
/// # Errors
/// The rows as low as their texts allow, where that is more than the room.
pub(super) fn share(needs: &TableNeeds, rows: &[Option<i64>], room: i64) -> Result<Vec<i64>, Vec<i64>> {
    let at = |level: i64| row_heights(needs, &rows.iter().map(|row| row.unwrap_or(level)).collect::<Vec<_>>());
    let lowest = at(0);
    if lowest.iter().sum::<i64>() > room + TOLERANCE {
        return Err(lowest);
    }
    // the highest level that fits: the higher it is, the taller the table
    let (mut fits, mut past) = (0, room.max(0) + 1);
    while past - fits > 1 {
        let level = fits + (past - fits) / 2;
        if at(level).iter().sum::<i64>() <= room {
            fits = level;
        } else {
            past = level;
        }
    }
    Ok(at(fits))
}

/// Tables made to fit their room.
pub(super) struct Found<'f> {
    /// Each with its text made smaller, and how; `None`: as it was.
    pub smaller: Vec<Option<(Less, OneTable<'f>)>>,
    /// Their rows' heights, EMU.
    pub heights: Vec<i64>,
    /// By how much they are too tall, EMU: their text is then as small as it may be.
    pub past: i64,
}

/// What the cells of `tables` need, as those of one table.
pub(super) fn needs<'t, 'f: 't>(tables: impl Iterator<Item = &'t OneTable<'f>>) -> TableNeeds {
    TableNeeds {
        cells: tables.flat_map(|table| table.fit.needs.cells.clone()).collect(),
    }
}

/// `tables` with their text as `less` says, their `rows` sharing the `room` (`None`: each its text's height).
fn tried<'f>(tables: &[OneTable<'f>], less: Vec<Option<Less>>, rows: &[Option<i64>], room: Option<i64>) -> Found<'f> {
    let smaller: Vec<Option<(Less, OneTable<'f>)>> = (tables.iter().zip(less))
        .map(|(table, less)| less.map(|less| (less, table.smaller(less))))
        .collect();
    let now = tables.iter().zip(&smaller);
    let needs = needs(now.map(|(table, smaller)| smaller.as_ref().map_or(table, |(_, smaller)| smaller)));
    let shared = share(&needs, rows, room.unwrap_or(0));
    let past = match (&shared, room) {
        (Err(lowest), Some(room)) => lowest.iter().sum::<i64>() - room,
        _ => 0,
    };
    Found {
        smaller,
        heights: shared.unwrap_or_else(|lowest| lowest),
        past,
    }
}

/// How much smaller the text of `tables` can be made, the least first, none below `least`: not at all (of
/// several tables at the smallest of their sizes), then by a step more each time.
fn every_step(tables: &[OneTable<'_>], least: f64) -> impl Iterator<Item = Vec<Option<Less>>> {
    let sizes: Vec<Vec<(f64, usize)>> = tables.iter().map(OneTable::sizes).collect();
    // a table's size is that of most of its text; how much larger each is than the smallest
    let main = |sizes: &Vec<(f64, usize)>| sizes.iter().max_by_key(|size| size.1).map(|size| size.0);
    let smallest = sizes.iter().filter_map(main).fold(f64::INFINITY, f64::min);
    let larger: Vec<f64> = (sizes.iter())
        .map(|sizes| main(sizes).map_or(0.0, |size| size - smallest))
        .collect();
    let spare = sizes.iter().zip(&larger).flat_map(|(sizes, larger)| {
        let sizes = sizes.iter().map(|size| size.0).filter(move |size| *size >= least);
        sizes.map(move |size| size - larger - least)
    });
    let most = spare.reduce(f64::min).unwrap_or(0.0).max(0.0);
    let last = 1 + (most / STEP - 1e-9).ceil().max(0.0) as usize;
    // (step 1 keeps the sizes too, but gives a cell without text that of its row)
    (0..=last).map(move |step| {
        let by = (step.saturating_sub(1) as f64 * STEP).min(most);
        let less = larger.iter().map(|larger| Less { by: larger + by, least });
        less.map(|less| (step > 0 || less.by > 0.0).then_some(less)).collect()
    })
}

/// `tables`, their `rows` in the `room`, their text no smaller than `least` and as large as fits: every step
/// is tried from the largest down, for a smaller text can need more room ([`OneTable::smaller`]); else as
/// small as it may be.
pub(super) fn fit<'f>(tables: &[OneTable<'f>], rows: &[Option<i64>], room: Option<i64>, least: f64) -> Found<'f> {
    if room.is_none() {
        return tried(tables, vec![None; tables.len()], rows, room);
    }
    let mut steps = every_step(tables, least);
    let mut found = tried(tables, steps.next().unwrap_or_default(), rows, room);
    for less in steps {
        if found.past == 0 {
            break;
        }
        found = tried(tables, less, rows, room);
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use ooxml_drawingml::drawable::{
        BodyProperties, Paragraph, ParagraphProperties, RunProperties, Table, TableCell, TableRow, TextBody, TextRun,
    };
    use ooxml_drawingml::layout::table::CellNeed;
    use ooxml_drawingml::text::Spacing;
    use ooxml_fonts::testing::repo_office_tables;
    use ooxml_render::{TableMeasurer, POWERPOINT};
    use ooxml_slides_layout::resolve::Layer;
    use ooxml_text::{DrawingMeasure, Faces, Style};

    const PT: f64 = 12_700.0;

    /// What `share` makes, points to a tenth, of cells that need so much (row, rows it spans, height), rows
    /// that have so much or share, and so much room.
    fn shared(cells: &[(usize, usize, f64)], rows: &[Option<f64>], room: f64) -> Result<Vec<f64>, Vec<f64>> {
        let cell = |&(row, rows, height): &(usize, usize, f64)| CellNeed {
            row,
            column: 0,
            rows,
            height: height * PT,
            words: Vec::new(),
        };
        let needs = TableNeeds {
            cells: cells.iter().map(cell).collect(),
        };
        let rows: Vec<Option<i64>> = rows.iter().map(|row| row.map(|h| (h * PT) as i64)).collect();
        let points = |heights: Vec<i64>| heights.iter().map(|h| (*h as f64 / PT * 10.0).round() / 10.0).collect();
        share(&needs, &rows, (room * PT) as i64).map(points).map_err(points)
    }

    #[test]
    fn rows_are_alike_but_for_one_whose_text_needs_more() {
        let texts = [(0, 1, 21.6), (1, 1, 64.8), (2, 1, 21.6), (3, 1, 50.4)];
        let header = [Some(0.0), None, None, None];
        assert_eq!(shared(&texts, &header, 198.2), Ok(vec![21.6, 64.8, 55.9, 55.9]));
        assert_eq!(shared(&texts, &header, 321.6), Ok(vec![21.6, 100.0, 100.0, 100.0]));
        // without a header it takes part; a row that keeps its height does not
        assert_eq!(shared(&texts, &[None; 4], 200.0), Ok(vec![42.4, 64.8, 42.4, 50.4]));
        let kept = [Some(30.0), Some(20.0), None, None];
        assert_eq!(shared(&texts, &kept, 214.8), Ok(vec![30.0, 64.8, 60.0, 60.0]));
        // what does not fit is as low as its texts allow; a tenth of a point is none
        assert_eq!(shared(&texts, &header, 158.0), Err(vec![21.6, 64.8, 21.6, 50.4]));
        assert!(shared(&texts, &header, 158.32).is_ok());
    }

    #[test]
    fn a_cell_over_several_rows_takes_what_they_have_together() {
        // rows 1 and 2 hold a text of 100 pt beside texts of 21.6
        let texts = [(0, 1, 21.6), (1, 2, 100.0), (1, 1, 21.6), (2, 1, 21.6), (3, 1, 21.6)];
        let header = [Some(0.0), None, None, None];
        assert_eq!(shared(&texts, &header, 201.6), Ok(vec![21.6, 60.0, 60.0, 60.0]));
        // with less room the last row it is in takes what is missing
        assert_eq!(shared(&texts, &header, 161.6), Ok(vec![21.6, 40.0, 60.0, 40.0]));
        assert_eq!(shared(&texts, &header, 140.0), Err(vec![21.6, 21.6, 78.4, 21.6]));
    }

    /// Numbers that look drawn at random, the same at every run (xorshift64*).
    struct Drawn(u64);

    impl Drawn {
        /// One below `most`.
        fn below(&mut self, most: usize) -> usize {
            self.0 ^= self.0 >> 12;
            self.0 ^= self.0 << 25;
            self.0 ^= self.0 >> 27;
            (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % most
        }

        /// A text of up to seven words, one in six of them wider than many a column.
        fn text(&mut self) -> String {
            let mut text = String::new();
            for _ in 0..self.below(8) {
                let long = if self.below(6) == 0 { 40 } else { 9 };
                for _ in 0..=self.below(long) {
                    text.push(['a', 'e', 'i', 'm', 'W', 'r', 'T', 'o', '-', '\u{e9}'][self.below(10)]);
                }
                text.push([' ', ' ', ' ', '\u{a0}', '\n'][self.below(5)]);
            }
            text
        }

        /// A cell of up to two paragraphs of up to three sizes each, from `least` points.
        fn cell(&mut self, least: f64) -> TableCell {
            let mut paragraphs = Vec::new();
            for _ in 0..=self.below(2) {
                let sized = |size: usize| RunProperties {
                    font_size: Some(least + size as f64 * 0.5),
                    font_family: Some("Calibri".into()),
                    ..RunProperties::default()
                };
                let runs = (0..=self.below(3)).map(|_| TextRun {
                    text: self.text(),
                    properties: sized(self.below(24)),
                });
                paragraphs.push(Paragraph {
                    runs: runs.collect(),
                    end_properties: Some(sized(0)),
                    properties: ParagraphProperties {
                        space_after: Spacing::Points(self.below(9) as f64 * 100.0),
                        ..ParagraphProperties::default()
                    },
                });
            }
            TableCell {
                text: Some(TextBody {
                    paragraphs,
                    properties: BodyProperties::default(),
                }),
                grid_span: 1,
                row_span: 1,
                ..TableCell::default()
            }
        }

        fn table<'f>(&mut self, measure: &'f dyn DrawingMeasure) -> OneTable<'f> {
            let (columns, rows) = (1 + self.below(3), 2 + self.below(3));
            let least = 9.0 + self.below(6) as f64;
            let mut cells: Vec<Vec<TableCell>> = (0..rows)
                .map(|_| (0..columns).map(|_| self.cell(least)).collect())
                .collect();
            if self.below(2) == 0 {
                // the first cell of a row over the one below it
                let row = self.below(rows - 1);
                cells[row][0].row_span = 2;
                cells[row + 1][0].v_merge = true;
            }
            let table = Table {
                columns: (0..columns).map(|_| (40 + self.below(160)) as f64 * PT).collect(),
                rows: cells.into_iter().map(|cells| TableRow { height: 0.0, cells }).collect(),
                ..Table::default()
            };
            OneTable::new((Layer::Slide, vec![0]), table, (1.0, 1.0), measure)
        }
    }

    /// Tables drawn at random, each in a room some step fits or none does: the text is as large as the largest
    /// step that fits, every one tried; and the rows are those of all its cells, laid out anew.
    #[test]
    fn the_text_is_the_largest_that_fits() {
        let measure = TableMeasurer::for_rules(&POWERPOINT, repo_office_tables());
        let mut drawn = Drawn(0x00C0_FFEE);
        let (mut smaller, mut none) = (0, 0);
        for nth in 0..30 {
            let tables = [drawn.table(&measure)];
            let rows = vec![None; tables[0].table.rows.len()];
            let heights: Vec<i64> = every_step(&tables, 8.0)
                .map(|less| tried(&tables, less, &rows, Some(0)).past)
                .collect();
            let room = heights[drawn.below(heights.len())] - drawn.below(3) as i64 * 40_000;
            let fits = |height: &i64| *height <= room + TOLERANCE;
            let largest = heights.iter().position(fits);
            let found = fit(&tables, &rows, Some(room), 8.0);
            let last = every_step(&tables, 8.0).last().unwrap();
            let step = every_step(&tables, 8.0).nth(largest.unwrap_or(heights.len() - 1));
            let less: Vec<Option<Less>> = found
                .smaller
                .iter()
                .map(|s| s.as_ref().map(|(less, _)| *less))
                .collect();
            assert_eq!(Some(&less), step.as_ref(), "table {nth}");
            assert_eq!(found.past > 0, largest.is_none(), "table {nth}");
            let now = found.smaller[0].as_ref().map_or(&tables[0], |(_, table)| table);
            let anew = OneTable::new((Layer::Slide, vec![0]), now.table.clone(), (1.0, 1.0), &measure);
            // no text makes a row taller than it was made (but for a rounded EMU)
            let grown = row_heights(&anew.fit.needs, &found.heights);
            let held = found.heights.iter().zip(&grown).all(|(made, drawn)| drawn - made <= 1);
            assert!(held, "table {nth}: {:?} {grown:?}", found.heights);
            none += usize::from(less == last && largest.is_none());
            smaller += usize::from(largest.is_some_and(|step| step > 1));
        }
        assert!(smaller > 15 && none > 0, "{smaller} {none}");
    }

    /// Letters half as wide as they are high, a line 1.2 times as high.
    struct Even;

    impl DrawingMeasure for Even {
        fn width(&self, text: &str, size: f64, _: Style, _: Faces<'_>) -> f64 {
            text.chars().count() as f64 * size * 0.5 * 96.0 / 72.0
        }
        fn kern_between(&self, _: &str, _: &str, _: f64, _: Style, _: Faces<'_>) -> f64 {
            0.0
        }
        fn line_height_ratio(&self, _: Faces<'_>) -> f64 {
            1.2
        }
        fn ascender_ratio(&self, _: Faces<'_>) -> f64 {
            0.95
        }
    }

    /// Half a point smaller the text fits, and at no size below that: from a point on, a large word stands on
    /// each of two lines. Halving the steps would find none.
    #[test]
    fn a_size_that_fits_is_found_where_none_below_it_does() {
        let run = |text: &str, size: f64| TextRun {
            text: text.into(),
            properties: RunProperties {
                font_size: Some(size),
                ..RunProperties::default()
            },
        };
        let cell = TableCell {
            text: Some(TextBody {
                paragraphs: vec![Paragraph {
                    runs: vec![run("aaaaaaaa ", 12.0), run("BIG BIG", 24.0)],
                    ..Paragraph::default()
                }],
                properties: BodyProperties::default(),
            }),
            grid_span: 1,
            row_span: 1,
            ..TableCell::default()
        };
        let table = Table {
            columns: vec![100.0 * PT],
            rows: vec![TableRow {
                height: 0.0,
                cells: vec![cell],
            }],
            ..Table::default()
        };
        let tables = [OneTable::new((Layer::Slide, vec![0]), table, (1.0, 1.0), &Even)];
        let all = every_step(&tables, 8.0).map(|less| tried(&tables, less, &[None], Some(0)).past);
        let points: Vec<f64> = all.map(|height| (height as f64 / PT * 10.0).round() / 10.0).collect();
        assert_eq!(points, [50.4, 50.4, 49.2, 62.4, 61.2, 60.0, 58.8, 57.6, 56.4, 55.2]);
        let found = fit(&tables, &[None], Some((49.2 * PT) as i64), 8.0);
        assert_eq!(
            (found.past, found.smaller[0].as_ref().map(|(less, _)| less.by)),
            (0, Some(0.5))
        );
    }
}
