//! Owns: a read's formula cells given their calculated values ([`Serving`]) where they have no
//! saved value Excel would keep, typed as a saved value is; and why the others have none
//! ([`Unserved`]), their saved value taken out where an edit may have outdated it. Every reader of
//! a formula cell's value goes through it, so that one version gives one value. The other cells
//! an array formula, a spill or a data table fills follow its first: their values go with its.
//!
//! Must not: change a cell that keeps its saved value, or calculate for one; or say anything of
//! a cell hidden from the model.

use super::{CalculateError, Calculated, Cause, Limits, Past, Reading, Rests, Room, Stopped, Value, Values};
use crate::book::{BuiltinFormats, Cache, NumberFormat, StaleReason, Styles};
use crate::cells::{calculated, outdated, CellData, Filled, ReadSettings, TypedCell};
use crate::{Area, Cell};
use std::collections::HashMap;

/// Why a cell is not given a calculated value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Unserved {
    /// It is not calculated.
    Cause(Cause),
    /// The read's [`Limits`] came first.
    Limit,
    /// One of these, and an edit may have outdated its saved value: it is taken out.
    Outdated(Box<Unserved>),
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
    /// Whether each cell has a budget of its own ([`Serving::renewing`]).
    renewing: bool,
    /// [`Reading::live`], once a cell asks for it.
    live: Option<bool>,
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
                now: settings.now,
                ..reading
            },
            settings,
            styles: None,
            formats: HashMap::new(),
            sheet: None,
            renewing: false,
            live: None,
        }
    }

    /// These with the [`Limits`]' cells for as often as they run out: what a cell is given does
    /// not depend on the cells asked for with it, or on what was read before. Only what has no
    /// room alone is [`Unserved::Limit`]; the read's cancellation ends the rest.
    #[must_use]
    pub fn renewing(self) -> Serving<'a> {
        Serving { renewing: true, ..self }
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

    /// Whether `cell` asks for its calculated value; one marked in a workbook where no formula
    /// can rest on the clock keeps its saved value.
    fn asks(&mut self, cell: &mut TypedCell) -> bool {
        match &mut cell.formula {
            Some(formula) if formula.cache == Cache::Marked => {
                let live = *self.live.get_or_insert_with(|| self.reading.live());
                if !live {
                    formula.cache = Cache::Saved;
                }
                live
            }
            _ => Self::wants(cell),
        }
    }

    /// Bytes a call holds of what it was served, taken from the session's budget until dropped.
    pub(crate) fn taken(&self, bytes: usize) -> Taken {
        let mut room = self.reading.versions.room();
        room.take(bytes);
        Taken(room)
    }

    /// Whether `cell` holds a formula that is to be calculated still: neither its saved value
    /// stays, nor was it calculated or its saved value taken out; or a block fills it, and
    /// its value was not taken out.
    #[must_use]
    pub fn wants(cell: &TypedCell) -> bool {
        match &cell.formula {
            Some(formula) => Self::calculates(formula.cache),
            None => matches!(cell.filled, Some(Filled::By(_))),
        }
    }

    /// Whether a formula whose value is worth `cache` is calculated.
    #[must_use]
    pub fn calculates(cache: Cache) -> bool {
        !cache.is_input() && !matches!(cache, Cache::Calculated(_) | Cache::Outdated)
    }

    /// Those of `cells` that ask for it ([`Serving::wants`]) and are not hidden from the model
    /// given their calculated values; for each asking one not calculated, its place in `cells`
    /// and why. It is left as it was, or [`Cache::Outdated`]. Of a cell a block fills, only that
    /// its value was taken out is said.
    ///
    /// # Errors
    /// [`CalculateError`]: the read was cancelled, or a part cannot be read.
    pub fn serve<'t>(
        &mut self,
        cells: impl IntoIterator<Item = &'t mut TypedCell>,
    ) -> Result<Vec<(usize, Unserved)>, CalculateError> {
        let (mut places, mut asked) = (Vec::new(), Vec::new());
        for (place, cell) in cells.into_iter().enumerate() {
            if !self.asks(cell) {
                continue;
            }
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
        let asked: Vec<_> = cells.iter().map(|(sheet, cell)| (*sheet, self.asked(cell))).collect();
        let Reading { workbook, cache, .. } = self.reading;
        let styles = match &mut self.styles {
            Some(styles) => styles,
            none => none.insert(workbook.styles(BuiltinFormats::for_locale(&self.settings.locale))?),
        };
        let found = if self.renewing {
            each_renewed(&self.reading, &asked)?
        } else {
            let (found, spent) = Values::of(cache).read_each(&self.reading, &asked)?;
            self.reading.limits.cells = self.reading.limits.cells.saturating_sub(spent);
            found
        };
        let rests_on = match workbook.calculation().cache() {
            Cache::Stale(why) => Some(why),
            _ => None,
        };
        let formats = &mut self.formats;
        let served = cells.iter_mut().zip(found).map(|((_, cell), found)| {
            let marked = cell.formula.as_mut().filter(|f| f.cache == Cache::Marked);
            let is_marked = marked.is_some();
            let stays = |c: &Calculated| c.rests == Rests::Neither && c.value.is_ok();
            let kept = is_marked && found.as_ref().is_ok_and(stays);
            if let Some(formula) = marked {
                formula.cache = if kept {
                    Cache::Saved
                } else {
                    Cache::Stale(StaleReason::RestsOnClock)
                };
            }
            if kept {
                return None;
            }
            let Ok(Calculated {
                value,
                unverified,
                style,
                ..
            }) = found
            else {
                return Some(Unserved::Limit);
            };
            match value {
                Err(cause) => Some(Unserved::Cause(cause)),
                Ok(_) if cell.filled.is_some() => Some(Unserved::Limit), // no block is calculated
                Ok(value) => {
                    let rests_on = if is_marked {
                        Some(StaleReason::RecalculatedOnOpen)
                    } else {
                        rests_on
                    };
                    let on = rests_on.filter(|_| unverified);
                    let format = formats.entry(style).or_insert_with(|| styles.format(style));
                    calculated(cell, data(value), format, workbook.date1904(), on);
                    None
                }
            }
        });
        let mut served: Vec<_> = served.collect();
        self.take_out(cells, &asked, &mut served)?;
        Ok(served)
    }

    /// The cell whose value decides `cell`'s: its own, or the first of the block that fills it.
    /// Where that one is hidden from the model nothing is told of it: `cell` is asked itself,
    /// which holds no formula.
    fn asked(&self, cell: &TypedCell) -> Cell {
        let hidden = self.sheet.as_ref().map_or(&[][..], |sheet| &sheet.hidden);
        match cell.filled {
            Some(Filled::By(first)) if !hidden.iter().any(|a| a.contains(first)) => first,
            _ => cell.cell,
        }
    }

    /// The saved values of those of `cells` that are not `served` taken out where an edit may
    /// have outdated them.
    fn take_out(
        &self,
        cells: &mut [(usize, &mut TypedCell)],
        asked: &[(usize, Cell)],
        served: &mut [Option<Unserved>],
    ) -> Result<(), CalculateError> {
        let saved = |cell: &TypedCell| cell.formula.as_ref().is_none_or(|f| f.cache != Cache::Absent);
        let mut left: Vec<_> = cells
            .iter_mut()
            .zip(asked)
            .zip(served)
            .filter(|(((_, cell), _), why)| why.is_some() && saved(cell))
            .collect();
        let asked: Vec<_> = left.iter().map(|((_, asked), _)| **asked).collect();
        let found = Values::of(self.reading.cache).outdated(&self.reading, &asked)?;
        for ((((_, cell), _), why), is) in left.iter_mut().zip(found) {
            if is {
                outdated(cell);
                **why = why.take().map(|why| Unserved::Outdated(Box::new(why)));
            } else if cell.filled.is_some() {
                **why = None;
            }
        }
        Ok(())
    }
}

/// The values of `asked`, column by column, `reading`'s cells for each round of them: between two
/// rounds another caller has its turn. Where a round finishes none, the first is calculated
/// whatever it reads.
fn each_renewed(
    reading: &Reading<'_>,
    asked: &[(usize, Cell)],
) -> Result<Vec<Result<Calculated, Past>>, CalculateError> {
    let values = Values::of(reading.cache);
    let mut out: Vec<Result<Calculated, Past>> = asked.iter().map(|_| Err(Past::Cells)).collect();
    let mut left: Vec<(usize, (usize, Cell))> = asked.iter().copied().enumerate().collect();
    left.sort_by_key(|(_, (sheet, cell))| (*sheet, cell.column, cell.row));
    let mut round = *reading;
    while !left.is_empty() {
        if reading.cancel.is_cancelled() {
            return Err(CalculateError::Stopped(Stopped::Cancelled));
        }
        let alone = round.limits.cells == u64::MAX;
        let cells: Vec<_> = left
            .iter()
            .map(|(_, cell)| *cell)
            .take(if alone { 1 } else { left.len() })
            .collect();
        let (found, _) = values.read_each(&round, &cells)?;
        let before = left.len();
        for ((place, _), value) in left.iter().zip(found) {
            if let Some(slot) = out.get_mut(*place) {
                *slot = value;
            }
        }
        left.retain(|(place, _)| matches!(out.get(*place), Some(Err(Past::Cells))));
        round.limits.cells = if left.len() == before {
            u64::MAX
        } else {
            reading.limits.cells
        };
    }
    Ok(out)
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
