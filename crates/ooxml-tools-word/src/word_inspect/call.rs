//! Owns: one `word_inspect` call's writing of its reply from lists of records -- whole, or
//! a page of whole top-level blocks within the reply's budget (round 70 B3). A story or a
//! span is paged through the reader's windows of groups ([`Window`]): a page reads only the
//! groups it holds and the next chunk past them, never the whole story. Any other target
//! (a section, a cell, a text range, a notes part) is selected whole and paged by its
//! records' units.
//!
//! Must not: know the reply's keys (the block writer and [`Parts`] do) or name a cursor
//! (the tool does, from the place this gives).

use super::blocks::{InCell, Writer};
use super::paging::{units_of, Unit};
use super::{extras, placed, Detail, Parts, Placing, WordInspect};
use crate::describe::cancelled;
use ooxml_base::Cancel;
use ooxml_tools::{Data, ToolError};
use ooxml_word_model::docx::Docx;
use ooxml_word_model::markdown::read::{Groups, Reader, Record};
use ooxml_word_model::markdown::select::{Selected, Window};
use ooxml_word_model::view::View;
use serde_json::Value;
use std::ops::RangeInclusive;
use std::sync::Arc;

/// The groups a page reads at once, past those it has written, while it fills.
const CHUNK: usize = 64;

/// Records to write as blocks, or a notes part whose notes are written.
pub(super) enum List<'r> {
    Notes(&'r str),
    Records { records: &'r [Record], cell: bool },
}

/// What `selected` gives to write, whole.
pub(super) fn lists(selected: &[Selected]) -> Vec<List<'_>> {
    selected
        .iter()
        .map(|found| match found {
            Selected::Notes(part) => List::Notes(part),
            Selected::Records { records, cell, .. } => List::Records { records, cell: *cell },
        })
        .collect()
}

/// The units (top-level blocks) of `selected`, in order.
pub(super) fn units(selected: &[Selected]) -> Vec<Unit> {
    let mut out = Vec::new();
    for (list, found) in selected.iter().enumerate() {
        if let Selected::Records { records, .. } = found {
            units_of(list, records, &mut out);
        }
    }
    out
}

/// A page written: its reply, the blocks before it, the blocks on it and in all, and
/// where the next page starts (a unit, or a group of the window), if one does.
pub(super) struct Page {
    pub(super) data: Data,
    pub(super) before: usize,
    pub(super) count: usize,
    pub(super) total: usize,
    pub(super) next: Option<usize>,
}

/// One call's reading: its arguments, document, target and who places its blocks.
pub(super) struct Call<'c> {
    pub(super) args: &'c WordInspect,
    pub(super) docx: &'c Arc<Docx>,
    /// The target, its renames followed.
    pub(super) target: &'c str,
    /// The table style a cell target's blocks are read in.
    pub(super) style: Option<String>,
    pub(super) placer: Option<Placing<'c>>,
    pub(super) cancel: &'c dyn Cancel,
}

impl Call<'_> {
    fn outline(&self) -> bool {
        self.args.detail == Some(Detail::Outline)
    }

    /// `lists` written as blocks into `writer`; whether a cell was the target.
    fn write_blocks(&self, reader: &mut Reader<'_>, writer: &mut Writer<'_>, lists: &[List<'_>]) -> bool {
        let mut cell = false;
        writer.out.open(b'[');
        for list in lists {
            match list {
                List::Notes(part) => writer.notes_of_part(part),
                List::Records { records, cell: alone } => {
                    cell |= *alone;
                    let within = self
                        .style
                        .as_deref()
                        .filter(|_| *alone)
                        .map(|style| InCell { style, as_read: false });
                    writer.items(reader, records, within);
                }
            }
        }
        writer.out.close(b']');
        cell
    }

    /// The reply of `lists`, and its characters.
    pub(super) fn reply(&self, reader: &mut Reader<'_>, lists: &[List<'_>]) -> Result<(Data, usize), ToolError> {
        let outline = self.outline();
        let mut writer = Writer::new(self.docx);
        writer.outline = outline;
        if self.placer.is_some() {
            writer.placing = Some(Vec::new());
        }
        let cell = self.write_blocks(reader, &mut writer, lists);
        let blocks = std::mem::take(&mut writer.out);
        if !outline {
            for list in lists {
                if let List::Records { records, .. } = list {
                    writer.referenced_notes(records);
                }
            }
        }
        self.cancel.check().map_err(cancelled)?;
        let found = if cell && !outline {
            extras::cell(self.docx, self.target)
        } else {
            None
        };
        writer.notes(reader);
        let notes = std::mem::take(&mut writer.out);
        let (comments, revisions, styles) = if outline {
            (Value::Null, Value::Null, Value::Null)
        } else {
            (writer.comments(reader), writer.revisions(), writer.styles())
        };
        let answers = match (self.placer, writer.placing.take()) {
            (Some(placer), Some(asked)) => {
                self.cancel.check().map_err(cancelled)?;
                placed(self.args, placer, &asked, self.docx, self.cancel)?
            }
            _ => Vec::new(),
        };
        let parts = Parts {
            cell: found,
            styles,
            blocks,
            notes,
            comments,
            revisions,
        };
        parts.reply(&answers)
    }

    /// The page of whole units from `from` of `selected` (its `units`) within `budget`.
    pub(super) fn records_page(
        &self,
        reader: &mut Reader<'_>,
        selected: &[Selected],
        units: &[Unit],
        from: usize,
        budget: usize,
    ) -> Result<Page, ToolError> {
        let page_lists = |range: std::ops::Range<usize>| -> Vec<List<'_>> {
            let mut out = Vec::new();
            for (list, found) in selected.iter().enumerate() {
                match found {
                    // a notes part's notes go with the first page
                    Selected::Notes(part) if range.start == 0 => out.push(List::Notes(part)),
                    Selected::Notes(_) => {}
                    Selected::Records { records, cell, .. } => {
                        for unit in units
                            .get(range.clone())
                            .unwrap_or(&[])
                            .iter()
                            .filter(|u| u.list == list)
                        {
                            let records = records.get(unit.records.clone()).unwrap_or(&[]);
                            out.push(List::Records { records, cell: *cell });
                        }
                    }
                }
            }
            out
        };
        // the blocks alone, unit by unit, until past the budget: where each ends (written
        // with a reading of their own, so that the reply's reading writes them first)
        let mut scratch = Reader::new(self.docx, View::Final);
        let mut sizing = Writer::new(self.docx);
        sizing.outline = self.outline();
        let mut ends = Vec::new();
        let mut at = from;
        while at < units.len() {
            self.cancel.check().map_err(cancelled)?;
            self.write_blocks(&mut scratch, &mut sizing, &page_lists(at..at + 1));
            at += 1;
            ends.push(sizing.out.len());
            if sizing.out.len() > budget && ends.len() > 1 {
                break;
            }
        }
        drop(sizing);
        let starts: Vec<usize> = (from..at).collect();
        let (data, count, end) = fit(&ends, &starts, at, budget, |end| {
            self.reply(reader, &page_lists(from..end))
        })?;
        Ok(Page {
            data,
            before: from,
            count,
            total: units.len(),
            next: (end < units.len()).then_some(end),
        })
    }

    /// The page of whole groups' blocks from the group `from` of `window` within `budget`,
    /// reading the groups a chunk at a time.
    pub(super) fn window_page(&self, window: &Window, from: usize, budget: usize) -> Result<Page, ToolError> {
        let groups = &window.groups;
        // a reading of its own for every window read: a window counts the list items before
        // it from a fresh reading's counters (one reading's second window would count twice)
        let fresh = || {
            let mut reader = Reader::new(self.docx, View::Final);
            if let Some(part) = self.docx.part(groups.part()) {
                let _ = reader.groups_of(part);
            }
            reader
        };
        let mut sizing = Writer::new(self.docx);
        sizing.outline = self.outline();
        // each block's first group and where its blocks end, in the sizing writer
        let (mut starts, mut ends) = (Vec::new(), Vec::new());
        let mut group = from;
        'read: while group <= window.last {
            self.cancel.check().map_err(cancelled)?;
            let last = groups.through((group + CHUNK - 1).min(window.last)).max(group);
            let mut reader = fresh();
            let records = reader.read_window(groups.clone(), group..=last);
            let mut units = Vec::new();
            units_of(0, &records, &mut units);
            for unit in units {
                let records = records.get(unit.records).unwrap_or(&[]);
                let place = records
                    .first()
                    .and_then(|r| group_of(groups, group..=last, r))
                    .filter(|at| starts.last().is_none_or(|before| at > before));
                self.write_blocks(&mut reader, &mut sizing, &[List::Records { records, cell: false }]);
                match (place, ends.last_mut()) {
                    // a block no group of its own starts goes with the one before it
                    (None, Some(end)) => *end = sizing.out.len(),
                    (place, _) => {
                        starts.push(place.unwrap_or(group));
                        ends.push(sizing.out.len());
                    }
                }
                if sizing.out.len() > budget && ends.len() > 1 {
                    break 'read;
                }
            }
            group = last + 1;
        }
        drop(sizing);
        let (data, count, end) = fit(&ends, &starts, group, budget, |end| {
            let mut reader = fresh();
            let records = match end.checked_sub(1).filter(|to| *to >= from) {
                Some(to) => reader.read_window(groups.clone(), from..=to),
                None => Vec::new(),
            };
            self.reply(
                &mut reader,
                &[List::Records {
                    records: &records,
                    cell: false,
                }],
            )
        })?;
        Ok(Page {
            data,
            before: blocks_between(groups, window.first, from),
            count,
            total: blocks_between(groups, window.first, window.last + 1),
            next: (end <= window.last).then_some(end),
        })
    }
}

/// The reply of the most units of those sized (their sizes `ends`, in order; `starts`
/// where each starts, `after` where the one after the last starts) that fits `budget`, one
/// at least: the last dropped where it passed the budget alone, then as many more as the
/// reply's referenced parts push it over. The reply, its units and where the next starts.
fn fit(
    ends: &[usize],
    starts: &[usize],
    after: usize,
    budget: usize,
    mut reply_of: impl FnMut(usize) -> Result<(Data, usize), ToolError>,
) -> Result<(Data, usize, usize), ToolError> {
    let sized = ends.len();
    let size = |k: usize| k.checked_sub(1).and_then(|k| ends.get(k)).copied().unwrap_or(0);
    let mut count = if sized > 1 && size(sized) > budget {
        sized - 1
    } else {
        sized
    };
    loop {
        let end = if count < sized {
            starts.get(count).copied().unwrap_or(after)
        } else {
            after
        };
        let (data, chars) = reply_of(end)?;
        if chars <= budget || count <= 1 {
            return Ok((data, count, end));
        }
        // drop the last units until what they wrote covers what is over
        let over = chars - budget;
        let top = size(count);
        let mut cut = count - 1;
        while cut > 1 && top - size(cut) < over {
            cut -= 1;
        }
        count = cut;
    }
}

/// The group of `within` that `record` starts in.
fn group_of(groups: &Groups, within: RangeInclusive<usize>, record: &Record) -> Option<usize> {
    match record {
        Record::Paragraph(p) => groups.position_in(within, p.elements.first().map(|e| &*e.path), None),
        Record::Table(t) => groups.position_in(within, Some(&t.path), None),
        Record::Marker(m) => groups.position_in(within, None, Some(&m.id)),
    }
}

/// The top-level blocks (a control with all it holds one) between the groups `from` and
/// `to` (not included).
fn blocks_between(groups: &Groups, from: usize, to: usize) -> usize {
    let (mut count, mut at) = (0, from);
    while at < to {
        count += 1;
        at = groups.through(at).max(at) + 1;
    }
    count
}
