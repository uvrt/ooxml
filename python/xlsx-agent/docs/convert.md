# Converting a workbook to Markdown (`xlsx_agent.convert`)

`xlsx_agent.convert` reads a workbook's sheets as Markdown where the package lies. The
workbook's structure (the sheet list, its shared strings and styles) is read at open. Each
sheet is then read a window of rows at a time, each window written and let go, so memory does
not grow with the number of rows. It is for ingesting workbooks (search, retrieval, a model's
context), not for editing them: the agent tools (`xlsx_agent.tools`) do that.

```python
from xlsx_agent.convert import open_xlsx

with open_xlsx("inventory.xlsx") as book:
    with open("inventory.md", "w", encoding="utf-8") as out:
        book.write_markdown(out)
    for picture in book.pictures():
        print(picture.sheet, picture.anchor, picture.ordinal, picture.target, picture.alt)
```

The converter is the same as docx-agent's `open_docx` and pptx-agent's `open_pptx` (all are
ooxml-edit's `ooxml_edit.convert.Converter`), in shape and in meaning:

- the same sources;
- the same `markdown()`, `write_markdown()` (with one option more, `repeated_rows`, below),
  `open_part()`, `part_names()` and `counters()`;
- the same descriptions (`picture_text`, `ahead`, `max_held_bytes`, `before_chars`, `cell_descriptions`);
- the same `prepare()`;
- the same limits and refusals.

docx-agent's [docs/convert.md](../../docx-agent/docs/convert.md) describes each of these;
this page gives only what is the workbook's own.

A workbook's pictures float over the sheet, never in a cell, so `cell_descriptions` changes nothing here.

## Sources

`open_xlsx(source, *, limits=None)` takes a path, `bytes` or `bytearray` (not copied), or
a binary file object (one with a descriptor on Unix is read through a descriptor of its
own, by position). A text file object is refused (`TypeError`). It reads `.xlsx`, `.xlsm`,
`.xltx` and `.xltm`.

## What is written

Each sheet in the workbook's order, the sheets separated by a blank line:

```markdown
Sheet: Sales (A1:F3) (hidden)

| Region | Units | Booked | Share | Total |
| --- | --- | --- | --- | --- |
| North | 12 | 1/15/24 | 12.50% | $1,234.50 |
| South\|East | 3 |  |  |  |

![A made-up logo](xl/media/image1.png "Logo")

[chart: column; series: Sales; categories: Q1, Q2]
```

- **A label line.** `Sheet: ` and the sheet's name, then the range its `dimension` gives
  (none where the sheet has none), then ` (hidden)` for a hidden or a very hidden sheet.
  Hidden sheets are written, labelled.
- **Its cells as a GFM table.** The first row that shows a value is the header; the rows
  after it that show one are its rows. A value is written as its number format shows it in
  en-US (dates, percents, currency, booleans as `TRUE`/`FALSE`, errors as `#DIV/0!`); a
  cell's lines are joined by `<br>`, and Markdown and `|` are escaped. The columns are the
  `dimension`'s, else those the first window of rows fills.
- **A formula with no saved value shows its formula.** A workbook written by a generator
  (openpyxl, say) and never opened in Excel stores formulas with no result: there is no
  value to show, and an empty cell would hide that something is there. Such a cell is
  written as its formula's text after `=`, as a code span: `` `=SUM(B2:B9)` ``. The code
  span marks it as a formula, not a value: nothing has calculated it, and its result may be
  anything. A `|` in it is escaped (`\|`), as GFM tables need; a line break in it is a space.
  A shared formula's other cells show the group's formula moved to their place, as Excel
  shows them (`=A6+$A$1` in B6, `=A7+$A$1` in B7). Where the text is withheld (it holds a
  term the workbook redacts) or cannot be known, the cell is `` `=…` ``.
  `counters()["formulas_unsaved"]` counts these cells. A formula with a saved value is
  written as its value, as before. Nothing is calculated here, because that would hold whole
  sheets in memory: open the workbook in a session, whose `xlsx_read`, `read_rows` and copies
  into a document or deck give calculated values.
- **Its drawings' pictures and charts**, after the table, in anchor order (by row, then
  column; an absolute anchor last):
  - a picture, as a Markdown image to its media part, with the shape's name as its title;
    an external picture links to its URI;
  - a chart, as its summary (`[chart: column; series: Sales; categories: Q1, Q2]`).

A sheet shows no embedded object: `embedded()` is always empty, and `embedded_text` is never
asked for. `Embedded` is exported as ooxml-edit's, for the same names as the other formats.

### Runs of identical rows

Registers often have formulas or default values filled down far past the last entry. Each such
row shows a value, so each is written, and thousands of them can say the same. With
`repeated_rows="once"`, `markdown()` and `write_markdown()` write such a run once:

```python
with open_xlsx("register.xlsx") as book:
    text = "".join(book.markdown(repeated_rows="once"))
```

```markdown
| Item | Status | Days open |
| --- | --- | --- |
| Pump 7 | Closed | 12 |
|  | Open | 0 |
| (rows 4–10301: the same as row 3) |  |  |
```

- **The note** is a table row whose first cell is `(rows A–B: the same as row N)`, with an en
  dash, and whose other cells are empty. N is the row written just above it, and A to B are
  the rows after it that are left out. All are the sheet's own row numbers.
- **Identical** means the same text in the same columns, as written. A number format can
  show two different values the same way; such rows are identical here.
- **At least 3 repeats** after the first row make a note. Fewer are written in full.
- **What ends a run:** a row that shows something else, a row that shows nothing (it is left
  out, as always), a gap in the row numbers, a row stored out of order, a wider window's new
  table (below) and the end of the sheet. What a note says is therefore true of every row it
  names.
- **The header row counts as a row:** equal rows right after it are a run of the header's row.
- **Formulas with no saved value** show their formula's text, which usually moves with the row
  (`=A5+1`, `=A6+1`). Such rows are not identical and are written in full. Rows whose text
  does not move (`=$A$1`) are identical.

The default, `repeated_rows="all"`, writes every row in full. Any other value is a
`ValueError`. The option is the workbook's own: `open_docx` and `open_pptx` do not take it.
`pictures()` gives the offsets in the text last read to its end, so read the Markdown with the
option first.

### Known differences from a reading of the whole sheet

The sheet is read a window of rows at a time, so the reading cannot look ahead:

- **The header row** is the first row that shows a value, whatever it holds. A formula with
  no saved value counts as one: a row of only such formulas, once left out, can now be the
  header, and is written as a row where it once was not.
- **Rows that show nothing are left out**, so row numbers are not kept (only the notes of
  `repeated_rows="once"` name them).
- **A wider window starts a new table.** A later window that fills a column outside the
  table ends it; a new table starts with the columns of both, its header the sheet's header
  row again (empty above the new columns). `counters()["tables_widened"]` counts them.
- **Merged-away cells are written as the file stores them** (Excel stores them empty):
  `mergeCells` comes after the rows and is not waited for.
- **Rows are written in the order the file stores them.**

## Counters

`counters()` gives, after a reading has ended (`None` before one), as for a Word document:

- `sheets`: the sheets written;
- `rows`: the rows written, a table's header row once per table;
- `rows_repeated`: the rows the notes of `repeated_rows="once"` stand for (0 with `"all"`).
  A note is not a row: `rows + rows_repeated` is the `rows` of `"all"`;
- `tables_widened`: the tables a wider window started (above);
- `formulas_unsaved`: the formula cells with no saved value, written as their formula (those
  of the rows a note stands for too);
- `largest_piece`: the largest piece of Markdown written at once (a window's rows), in bytes;
- `outstanding_peak` and `held_peak`: the most description requests outstanding at once, and
  the most Markdown held behind one, in bytes (0 without descriptions).

## Records

`pictures()` gives ooxml-edit's record (`ooxml_edit.convert.Picture`) as a subclass that
adds two fields:

- `sheet`: the name of the sheet the picture is on;
- `anchor`: the cell its anchor starts at (`B3`), `None` for an absolute anchor.

On a workbook:

- `heading` is the sheet's name;
- a picture's `caption` is always `None`, because a workbook has no captions;
- `title` is the shape's name, and `source_part` the drawing part.

`offset`, `sha256`, `pixels`, `format` and `content_type` mean what they mean for a Word
document.

`media()` lists the package's pictures, then the external pictures the sheets' drawings link
to, each URI once.

## Limits and refusals

`limits` takes the same settings as `open_docx` (`xlsx_agent.convert.LIMIT_SETTINGS`). The
refusals are the same classes:

- `EncryptedDocumentError`;
- `PackageLimitError`;
- `NotAPackageError`: no ZIP archive, no OPC package, a legacy binary `.xls`, a binary
  `.xlsb`, a package with no workbook part, or one whose main part is another format's (a
  Word document's, a deck's). It is the base class of docx-agent's `NotAWordPackageError`.

A sheet that cannot be read is a `ValueError` naming the sheet.

## Memory

Made-up books of 1 M and 5 M cells, read from a path, each peak within 64 MB above the
interpreter plus the shared strings, and the peak does not grow from 1 M to 5 M.
`tests/test_convert.py` checks this in a process of its own (run with `--run-slow`; the PR
suites read a 50,000-cell book).
