//! Owns: a read's formula cells given their calculated values ([`Serving`]) where they have no
//! saved value Excel would keep, typed as a saved value is; and why the others have none
//! ([`Unserved`]). Every reader of a formula cell's value goes through it, so that one version
//! gives one value.
//!
//! Must not: change a cell that keeps its saved value, or calculate for one; or say anything of
//! a cell hidden from the model.

use super::{CalculateError, Calculated, Cause, Limits, Reading, Room, Value, Values};
use crate::book::{BuiltinFormats, Cache, NumberFormat, Styles};
use crate::cells::{calculated, CellData, ReadSettings, TypedCell};
use crate::Area;
use std::collections::HashMap;

/// Why a cell is not given a calculated value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unserved {
    /// It is not calculated.
    Cause(Cause),
    /// The read's [`Limits`] came first.
    Limit,
}

/// One read's formula cells, calculated as they are met, within one read's [`Limits`].
pub struct Serving<'a> {
    reading: Reading<'a>,
    settings: &'a ReadSettings,
    styles: Option<Styles>,
    /// The formats of the styles met: one is worked out once a read, not once a cell.
    formats: HashMap<i64, NumberFormat>,
    /// The sheet looked up last, as an address writes it.
    sheet: Option<Sheet>,
}

/// A sheet a read's cells lie on.
struct Sheet {
    written: String,
    /// Its place in the workbook; `None`: it has no such sheet.
    at: Option<usize>,
    /// Its cells hidden from the model.
    hidden: Vec<Area>,
}

impl<'a> Serving<'a> {
    /// Nothing calculated yet; `reading`'s decimal sign is `settings`'.
    #[must_use]
    pub fn new(reading: Reading<'a>, settings: &'a ReadSettings) -> Serving<'a> {
        Serving {
            reading: Reading {
                point: settings.locale.decimal_separator == '.',
                ..reading
            },
            settings,
            styles: None,
            formats: HashMap::new(),
            sheet: None,
        }
    }

    /// Where `cell` lies in the workbook; `None` for one hidden from the model.
    fn place(&mut self, cell: &TypedCell) -> Option<usize> {
        let written = cell.address.rsplit_once('!').map_or("", |(sheet, _)| sheet);
        if self.sheet.as_ref().is_none_or(|s| s.written != written) {
            let mut sheets = self.reading.workbook.sheets().iter().enumerate();
            let found = sheets.find(|(_, s)| s.written() == written);
            self.sheet = Some(Sheet {
                written: written.to_owned(),
                at: found.map(|(at, _)| at),
                hidden: found.map_or_else(Vec::new, |(_, s)| self.reading.regions.withheld(&s.name)),
            });
        }
        let sheet = self.sheet.as_ref()?;
        sheet.at.filter(|_| !sheet.hidden.iter().any(|a| a.contains(cell.cell)))
    }

    /// Bytes a call holds of what it was served, taken from the session's budget until dropped.
    pub(crate) fn taken(&self, bytes: usize) -> Taken {
        let mut room = self.reading.versions.room();
        room.take(bytes);
        Taken(room)
    }

    /// Whether `cell` holds a formula and neither a saved value a read keeps nor a calculated one.
    #[must_use]
    pub fn wants(cell: &TypedCell) -> bool {
        cell.formula.as_ref().is_some_and(|f| Self::calculates(f.cache))
    }

    /// Whether a formula whose value is worth `cache` is calculated.
    #[must_use]
    pub fn calculates(cache: Cache) -> bool {
        !cache.is_input() && !matches!(cache, Cache::Calculated(_))
    }

    /// Those of `cells` that ask for it ([`Serving::wants`]) and are not hidden from the model
    /// given their calculated values; for each asking one left as it was, its place in `cells`
    /// and why.
    ///
    /// # Errors
    /// [`CalculateError`]: the read was cancelled, or a part cannot be read.
    pub fn serve<'t>(
        &mut self,
        cells: impl IntoIterator<Item = &'t mut TypedCell>,
    ) -> Result<Vec<(usize, Unserved)>, CalculateError> {
        let (mut places, mut asked) = (Vec::new(), Vec::new());
        for (place, cell) in cells.into_iter().enumerate().filter(|(_, cell)| Self::wants(cell)) {
            if let Some(sheet) = self.place(cell) {
                places.push(place);
                asked.push((sheet, cell));
            }
        }
        if asked.is_empty() {
            return Ok(Vec::new());
        }
        let why = places.into_iter().zip(self.each(&mut asked)?);
        Ok(why.filter_map(|(place, why)| Some((place, why?))).collect())
    }

    /// Each of `cells`, with its sheet's place, given its value; `Some` for one that has none.
    fn each(&mut self, cells: &mut [(usize, &mut TypedCell)]) -> Result<Vec<Option<Unserved>>, CalculateError> {
        let Reading { workbook, cache, .. } = self.reading;
        let styles = match &mut self.styles {
            Some(styles) => styles,
            none => none.insert(workbook.styles(BuiltinFormats::for_locale(&self.settings.locale))?),
        };
        let asked: Vec<_> = cells.iter().map(|(sheet, cell)| (*sheet, cell.cell)).collect();
        let (found, spent) = Values::of(cache).read_each(&self.reading, &asked)?;
        self.reading.limits.cells = self.reading.limits.cells.saturating_sub(spent);
        let rests_on = match workbook.calculation().cache() {
            Cache::Stale(why) => Some(why),
            _ => None,
        };
        let formats = &mut self.formats;
        let served = cells.iter_mut().zip(found).map(|((_, cell), found)| {
            let Some(Calculated {
                value,
                unverified,
                style,
            }) = found
            else {
                return Some(Unserved::Limit);
            };
            match value {
                Err(cause) => Some(Unserved::Cause(cause)),
                Ok(value) => {
                    let on = rests_on.filter(|_| unverified);
                    let format = formats.entry(style).or_insert_with(|| styles.format(style));
                    calculated(cell, data(value), format, workbook.date1904(), on);
                    None
                }
            }
        });
        Ok(served.collect())
    }
}

/// A value as a cell saves it: an error's code apart.
fn data(value: Value) -> Result<CellData, &'static str> {
    Ok(match value {
        // as Excel writes one: a whole number without a point
        #[allow(clippy::cast_possible_truncation)] // whole, and far from the limit
        Value::Number(n) if n.fract() == 0.0 && n.abs() < 1e15 => CellData::Integer(n as i128),
        Value::Number(n) => CellData::Float(n),
        Value::Text(text) => CellData::Text(text.to_string()),
        Value::Bool(b) => CellData::Bool(b),
        Value::Error(error) => return Err(error.code()),
        Value::Blank | Value::NotCalculated(_) => CellData::Blank,
    })
}

/// Bytes taken of the session's budget, given back as it drops.
pub(crate) struct Taken(#[allow(dead_code)] Room);

impl std::fmt::Debug for Serving<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Limits { cells, .. } = self.reading.limits;
        f.debug_struct("Serving").field("cells", &cells).finish_non_exhaustive()
    }
}
