# Bulk reads of a workbook's cells (`read_rows`, `read_cells`)

An application that needs many cells of an open workbook (an export, an index, a check of its
own) reads them with `xlsx_agent.tools.read_rows` or `xlsx_agent.tools.read_cells`. Neither is
a tool: a model never sees them, and they cost no definition tokens. Both read a target as
`xlsx_read` reads it:

- the same targets: a range, whole columns or rows, a sheet, a table, its rows and columns;
- the same cells withheld from the model;
- the same value of a formula cell: the saved one where Excel would keep it, else the
  calculated one, else the old saved one (or none), with the reason;
- the same texts redacted;
- the same roles (`roles=`), and the same refusals, raised as a `ToolError`.

No text is cut: every cell comes whole.

## `read_rows`: a page at a time

```python
from xlsx_agent.tools import read_rows

for page in read_rows(session, "d1", "Sales", page_rows=10_000):
    for row in page.rows:
        load(row)
```

`read_rows(session, doc, target, *, form="values", page_rows=10_000, formulas=False,
roles=None, caller=None)` returns an iterator of pages.

- Each page is read when it is asked for, with the interpreter lock let go.
- Each page is made Python's straight from Rust, with no JSON text between.
- Only one page is held at a time, so memory follows `page_rows`, not the size of the target.
- Every page reads the version the read started on, whatever writers commit meanwhile.
- `page.version` says which version that is.
- Every page is calculated at the moment the read started, by the session's `clock` in its
  `time_zone`: `TODAY()` and `NOW()` do not change between two pages. Without a `time_zone` they
  are not calculated (reason `time_zone`).

A page (`RowsPage`) has these fields:

- `first_row`: its first row's position in the target, counted from 1.
- `columns`: a table's column names, or else the sheet's column letters.
- `rows`: a list per row (see the forms below).
- `formulas`: with `formulas=True`, each row's formula texts. `None` stands for a cell
  without a formula, or one whose text is withheld because it reads a cell withheld from the
  model.
- `version`: the version every page reads.
- `warnings`: what the read says, given once on the page it concerns.
- `cut`: what the page did not give, or `None`:
  - `withheld`: the cells withheld from the model, given as `None`;
  - `formula_withheld`: the formulas whose text was withheld.

  Each is `{"count", "first"}`, `first` being the first three addresses.
- `calculated`: the page's formula cells given a calculated value, as `{"count", "first"}`;
  `None` where there are none.
- `not_calculated`: why other formula cells without a saved value Excel would keep are not
  calculated, as `xlsx_read` says it, or `None`: a list of `{"reason", "name", "at", "count"}`,
  one for each reason and name, `at` being the first cell it arose in. Such a cell is given its
  old saved value (`old_values` counts these), or `None` where it has none. Past ten entries, the
  cells are counted in `cut["not_calculated"]`.
- `data`: with `form="cells"`, the page's data as `xlsx_read` gives it (target, sheet,
  range, columns, merged areas...); its `rows` entry is `None`.
- `next_cursor`: `xlsx_read`'s cursor at the next page's first row; `None` on the last page.

There are three forms:

- `"values"`: each cell is a plain Python value:
  - `None` for a blank;
  - `bool`, `int`, `float`;
  - `str` for text, and for an error's code (`"#N/A"`);
  - `datetime.date`, `datetime.datetime` or `datetime.time` for a date, a date and time, or a
    time of day;
  - `datetime.timedelta` for an elapsed time (a format such as `[h]:mm`);
  - a `list` of `str` where a declared column's rule split a value.

  A date the 1900 date system has but no calendar does (1900-02-29) stays the text Excel
  shows.
- `"cells"`: each cell is the dict `xlsx_read` gives (`a`, `v`, `t`, `format`, `f`...).
  `cache` says of each formula cell whether its value is saved, old or calculated.
- `"arrow"`: each page's values as one pyarrow `RecordBatch` (see below).

### `form="arrow"`

```python
import pyarrow as pa

table = pa.Table.from_batches(page.rows for page in read_rows(session, "d1", "Sales", form="arrow"))
```

Each page's `rows` is one `pyarrow.RecordBatch`, and `len(page)` its rows. The batch is built
and written in Rust, with the interpreter lock let go; pyarrow reads it without a Python object
per cell. pyarrow is an optional extra, `pip install 'xlsx-agent[arrow]'`. Without it the call
raises an `ImportError` that names the extra.

The columns:

- Each column is named after `page.columns`. A repeated name gets `_2`, `_3`, and so on; an
  empty name becomes `column_N`, where N is its position counted from 1.
- A calculated value counts as any other. A column of formulas without saved values, which was
  a `string` column of nulls before values were calculated, has the type of its calculated
  values.
- The first page fixes the schema, so every page's batch has the same schema. The batches
  make one table.
- A column's type comes from the first page's values (blanks aside):

  | The first page's values | Type |
  |---|---|
  | all booleans | `bool` |
  | whole numbers | `int64` |
  | numbers, some not whole | `float64` |
  | dates | `date32` |
  | dates, some with a time | `timestamp[us]` (no time zone) |
  | times of day | `time64[us]` |
  | elapsed times | `duration[us]` |
  | lists of texts (a declared column's rule split them) | `list<string>` |
  | anything else: texts, error codes, a mix, or no value at all | `string` |

- A `string` column gives every value as text:
  - numbers as their shortest text that reads back the same (`1.5`, `2.0`, `1e300`);
  - booleans as `true` and `false`;
  - dates as ISO 8601 (`2026-03-01`, `2026-03-01T08:30:00`, `08:30:00`);
  - elapsed times as `xlsx_read` gives them (`PT36H0M0S`);
  - errors as their code;
  - a list as a JSON array.
- On a later page, a value the column's type cannot hold is null. A text in an `int64` column
  is one example. Such values are counted in `cut["unfit"]` as `{"count", "first", "way_out"}`;
  `first` names the first three as `<column>, row <n>`, with `n` counted as `first_row` is. A
  whole number fits a `float64` column, a date a `timestamp` column, and a whole float an
  `int64` column. To read such a column whole, read it with `form="values"`.
- Formulas are not in the batch. With `formulas=True`, `page.formulas` holds them as lists, as
  with `form="values"`.
- A cell withheld from the model is null, counted in `cut["withheld"]`.

A refusal of the target (a sheet the workbook lacks, say) is raised as the read's `ToolError`.
It comes when the first page is asked for. A document that is not open is refused at once.

## `read_cells`: every cell in one answer

```python
from xlsx_agent.tools import read_cells

answer = read_cells(session, "d1", "t:Sales", formats=True)
rows = answer["data"]["rows"]
```

`read_cells(session, doc, target, *, max_rows=None, roles=None, caller=None, **options)` reads
the whole target with `read_rows(form="cells")` and joins the pages into one answer.

- `options` are `xlsx_read`'s other arguments: `formats`, `formulas`, `comments`,
  `hyperlinks`, `merges`, `columns`, `validations`, `cells_only`...
- The answer is `{"data", "pages", "version", "warnings"}`, where `data` is the first page's
  with every row. Merged areas, array blocks and the annotated cells past the values are
  gathered from every page, each once. `data["not_calculated"]` counts the whole read's cells
  (`data["more_not_calculated"]`: those past its entries).
- `max_rows` stops once that many rows are read (in pages of equal size, at most 1,000 rows
  each). The answer's `next_cursor` (`xlsx_read`'s) goes on from there.

The whole answer is held at once. For a target too large for that, read it with `read_rows`.
A service can cap `read_cells` with `Limits.max_read_cells`, which is off by default: past the
cap the read is refused (`limit`, `details.setting` is `max_read_cells`), and the refusal
names `read_rows`.

Since round 69, `read_cells` reads through `read_rows`. Its answer is the one it gave before,
byte for byte, except for the following:

- `pages` counts the bulk read's pages, not `xlsx_read`'s.
- `data.cleaned` and `data.extract_unmatched` count the whole read's cells, where they used to
  count the first page's only. The warning about cells holding an extract's label without a
  value is given once, for the whole read, at the end of the warnings.
- The options that only paged `xlsx_read`'s reply are not used: `limit`, `max_chars`,
  `text_chars` and `cursor`.
- Every page reads one version, so the read is never restarted, and never refused as
  `changed_while_read`.
- A single cell whose note, link or formula text was longer than a whole `xlsx_read` page
  used to be cut to fit; it now comes whole.
- The session's call log no longer records an `xlsx_read` call per page.

## Memory

A page is read from the sheet's store. The store keeps the whole sheet's row index and its
limit on XML nodes (`max_nodes`) per part. The rows themselves are decoded a page at a time,
and only the page asked for is held.

What is calculated is kept with the workbook, for the next page and the next read, within the
same limits as `xlsx_read`'s calculations. A cell's value does not depend on the size of the page
or on what was read before. There is no limit on the time a page takes: a page of formulas that
each read a large part of the workbook can take long. `pages.close()` on the iterator ends the
read, from another thread too; so does closing the session. A formula that needs more memory than
the limit even when calculated alone has the reason `limit`.
