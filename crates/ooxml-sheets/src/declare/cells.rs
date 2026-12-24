//! Owns: the cells declaring tables reads ([`SheetCells`]): each sheet read once, in one
//! pass, its cells that hold something kept by row, its used range and its merged areas; and the sheet globs
//! of a declaration ([`globbed`], Python's `fnmatch.fnmatchcase`).
//!
//! Must not: keep cells past the declaration (they are dropped with it).

use crate::book::SheetEntry;
use crate::cells::{holds_something, read_cells, ReadSettings, TypedCell, ValueType};
use crate::{Area, SheetsError, Workbook};
use std::collections::{BTreeMap, HashMap};

/// One sheet's cells that hold a value or a formula, by row, each row by column; its used
/// range and its merged areas.
#[derive(Debug, Default)]
pub(crate) struct SheetCells {
    rows: BTreeMap<u32, Vec<TypedCell>>,
    pub(crate) used: Option<Area>,
    pub(crate) merges: Vec<Area>,
}

impl SheetCells {
    /// The cell at `row`, `column`, when it holds something.
    pub(crate) fn cell(&self, row: u32, column: u32) -> Option<&TypedCell> {
        let cells = self.rows.get(&row)?;
        let at = cells.binary_search_by_key(&column, |c| c.cell.column).ok()?;
        cells.get(at)
    }

    /// Whether no cell of `row` from column `left` to `right` [`holds_something`].
    pub(crate) fn ends_at(&self, row: u32, left: u32, right: u32) -> bool {
        self.held(row, left, right).next().is_none()
    }

    /// The cells of `row` from column `left` to `right` that do not read blank, in order.
    pub(crate) fn in_row(&self, row: u32, left: u32, right: u32) -> impl Iterator<Item = &TypedCell> {
        self.held(row, left, right).filter(|c| c.t != ValueType::Blank)
    }

    /// The cells of `row` from column `left` to `right` that hold a value or a formula (a
    /// formula with no saved value reads blank, and holds one), in order.
    pub(crate) fn held(&self, row: u32, left: u32, right: u32) -> impl Iterator<Item = &TypedCell> {
        self.rows
            .get(&row)
            .into_iter()
            .flatten()
            .filter(move |c| (left..=right).contains(&c.cell.column))
    }

    /// The rows from `top` to `bottom` that hold anything, in order (none when `top` is
    /// below `bottom`).
    pub(crate) fn rows(&self, top: u32, bottom: u32) -> impl Iterator<Item = u32> + '_ {
        let range = (top <= bottom).then(|| self.rows.range(top..=bottom));
        range.into_iter().flatten().map(|(row, _)| *row)
    }
}

/// The sheets read so far, by name.
pub(crate) struct Reader<'a> {
    workbook: &'a Workbook,
    settings: &'a ReadSettings,
    read: HashMap<String, SheetCells>,
    empty: SheetCells,
}

impl<'a> Reader<'a> {
    pub(crate) fn new(workbook: &'a Workbook, settings: &'a ReadSettings) -> Reader<'a> {
        Reader {
            workbook,
            settings,
            read: HashMap::new(),
            empty: SheetCells::default(),
        }
    }

    /// `sheet`'s cells, read now unless read already.
    pub(crate) fn sheet(&mut self, sheet: &SheetEntry) -> Result<&SheetCells, SheetsError> {
        if let std::collections::hash_map::Entry::Vacant(slot) = self.read.entry(sheet.name.clone()) {
            let mut rows: BTreeMap<u32, Vec<TypedCell>> = BTreeMap::new();
            let facts = read_cells(self.workbook, sheet, self.settings, &mut |cell| {
                if holds_something(cell.t, cell.formula.is_some()) {
                    rows.entry(cell.cell.row).or_default().push(cell);
                }
                true
            })?;
            for cells in rows.values_mut() {
                cells.sort_by_key(|c| c.cell.column);
                cells.dedup_by_key(|c| c.cell.column);
            }
            slot.insert(SheetCells {
                rows,
                used: facts.used,
                merges: facts.merges,
            });
        }
        Ok(self.read.get(&sheet.name).map_or(&self.empty, |s| s))
    }

    /// One that has read nothing: for what this one let go ([`Reader::keep_only`]).
    pub(crate) fn anew(&self) -> Reader<'a> {
        Reader::new(self.workbook, self.settings)
    }

    /// Lets go of every cell read but those of `columns`, each on a sheet by name.
    pub(crate) fn keep_only(&mut self, columns: &[(String, u32)]) {
        self.read.retain(|name, cells| {
            let kept: Vec<u32> = columns.iter().filter(|(s, _)| s == name).map(|(_, c)| *c).collect();
            cells.rows.retain(|_, row| {
                row.retain(|cell| kept.contains(&cell.cell.column));
                row.shrink_to_fit();
                !row.is_empty()
            });
            !kept.is_empty()
        });
    }
}

/// Whether `name` matches the glob `pattern` as Python's `fnmatch.fnmatchcase` matches it:
/// `*` any run, `?` one character, `[...]` one of a set (`[!...]` none of it), case kept.
pub(crate) fn globbed(name: &str, pattern: &str) -> bool {
    let name: Vec<char> = name.chars().collect();
    let pattern: Vec<char> = pattern.chars().collect();
    matches(&name, &pattern)
}

fn matches(name: &[char], pattern: &[char]) -> bool {
    let Some((&first, rest)) = pattern.split_first() else {
        return name.is_empty();
    };
    let next = name.split_first();
    match first {
        '*' => (0..=name.len()).any(|skip| name.get(skip..).is_some_and(|tail| matches(tail, rest))),
        '?' => next.is_some_and(|(_, tail)| matches(tail, rest)),
        '[' => match Set::read(rest) {
            Some(set) => next.is_some_and(|(c, tail)| set.holds(*c) && matches(tail, set.after)),
            None => next.is_some_and(|(c, tail)| *c == '[' && matches(tail, rest)),
        },
        _ => next.is_some_and(|(c, tail)| *c == first && matches(tail, rest)),
    }
}

/// A glob's set, `[...]`.
struct Set<'p> {
    negated: bool,
    members: Vec<(char, char)>,
    /// The pattern after its `]`.
    after: &'p [char],
}

impl<'p> Set<'p> {
    /// The set after a `[`; `None` when it has no `]` (the `[` is then itself).
    fn read(pattern: &'p [char]) -> Option<Set<'p>> {
        let negated = pattern.first() == Some(&'!');
        let mut body = if negated { pattern.get(1..)? } else { pattern };
        // A `]` first is a member.
        let skip = usize::from(body.first() == Some(&']'));
        let close = skip + body.get(skip..)?.iter().position(|c| *c == ']')?;
        let after = body.get(close + 1..)?;
        body = body.get(..close)?;
        let mut members = Vec::new();
        while let Some((&low, rest)) = body.split_first() {
            match rest {
                ['-', high, tail @ ..] => {
                    members.push((low, *high));
                    body = tail;
                }
                _ => {
                    members.push((low, low));
                    body = rest;
                }
            }
        }
        Some(Set {
            negated,
            members,
            after,
        })
    }

    fn holds(&self, c: char) -> bool {
        self.members.iter().any(|(low, high)| (*low..=*high).contains(&c)) != self.negated
    }
}

#[cfg(test)]
mod tests {
    use super::globbed;

    #[test]
    fn globs_match_as_fnmatchcase_does() {
        assert!(globbed("area north", "area *"));
        assert!(!globbed("zone north", "area *"));
        assert!(globbed("q1", "q?"));
        assert!(globbed("q3", "q[1-3]"));
        assert!(!globbed("q4", "q[1-3]"));
        assert!(globbed("q4", "q[!1-3]"));
        assert!(globbed("a[b", "a[b"));
        assert!(globbed("]", "[]]"));
    }
}
