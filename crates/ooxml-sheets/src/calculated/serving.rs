//! Owns: a read's formula cells given their calculated values ([`Serving`]) where they have no
//! saved value Excel would keep, typed as a saved value is; and why the others have none
//! ([`Unserved`]).
//!
//! Must not: change a cell that keeps its saved value, or calculate for one.

use super::{CalculateError, Calculated, Cause, Limits, Reading, Value, Values};
use crate::book::{BuiltinFormats, Cache, Styles};
use crate::cells::{calculated, CellData, ReadSettings, TypedCell};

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
        }
    }

    /// Whether `cell` holds a formula and no saved value a read keeps.
    #[must_use]
    pub fn wants(cell: &TypedCell) -> bool {
        cell.formula.as_ref().is_some_and(|f| !f.cache.is_input())
    }

    /// Each of `cells` (ones [`Serving::wants`] says yes to, with their sheet's place in the
    /// workbook) given its calculated value; `Some` for one that is not, left as it was.
    ///
    /// # Errors
    /// [`CalculateError`]: the read was cancelled, or a part cannot be read.
    pub fn serve(&mut self, cells: &mut [(usize, &mut TypedCell)]) -> Result<Vec<Option<Unserved>>, CalculateError> {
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
                    calculated(cell, data(value), &styles.format(style), workbook.date1904(), on);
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

impl std::fmt::Debug for Serving<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let Limits { cells, .. } = self.reading.limits;
        f.debug_struct("Serving").field("cells", &cells).finish_non_exhaustive()
    }
}
