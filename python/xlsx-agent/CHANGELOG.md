# Changelog

xlsx-agent has not been released to PyPI; it is installed from source. Each version that
reaches `main` is tagged `v<version>`, from 0.1.1, the first tagged. [`ROADMAP.md`](ROADMAP.md)
has the detail of every milestone. Why each dependency is needed at its version:
[Dependencies](#dependencies), at the end.

## 0.2.22 -- v2027.01.01

### Fixed

- The AutoFilter of `xlsx_format` reads a value written with quotes round it as the filters of
  `xlsx_query` do (it hid every row), and names a filter that finds no rows.

- A filter value written with quotes round it (`"\"Access\""`) no longer finds nothing without
  a word: where no cell of its text column holds the quotes and one holds the text, it is read
  without them, and a warning and `unquoted` say so. This holds for every filter that compares
  text: `xlsx_query`, `xlsx_derive` (its `pivot_values` too), `data_query`, `data_group`, `data_distinct`, `data_join` and
  `data_search`. A dataset the data tools keep records the filter as it was applied.
- A filter that finds no rows is named in a warning, and `where_unmatched` gives a few of the
  values its column has (the least and greatest of numbers and dates).
- The filters' descriptions say that a text goes in as it is, without quotes.

- `set_properties` (`title`, `subject`) fills in a reference to a value (`{{d:x/#1/y}}`). Until now the code
  itself was written. A reference that names no value is refused; `\{{` writes the braces as text.

## 0.2.21 -- v2026.12.30

### Fixed

- The system prompt no longer tells an agent to render a workbook and to run `check` before it saves. No workbook tool does either, so
  an agent looked for them in vain. Nothing else changes in the text for all the workbook tools.
- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send, those of the data tools too. Nothing tells an agent that only reads to
  change or save. If your model searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with
  names the line about searching is left out.

- A chart title of several formats keeps them by words when `edit_chart` changes it: bold no longer ends inside a word.

## 0.2.20 -- v2026.12.28.1

### Fixed

- A filter that compares text keeps the rows Excel keeps. `gt` "n" no longer keeps Émile, and `stra?e` finds Straße. Letters with an
  accent stand with the plain letter, ß is ss, and spaces around a cell's text do not count. `ne` 5 keeps the text "5", and a pattern
  such as `5*` is not met by a number.
- `xlsx_format` refuses a text comparison that Excel for Windows and for Mac answer differently: where a hyphen or an apostrophe
  decides (`co-op` against `coop`), two different marks, or only the accents; and where an accented letter decides in a locale other
  than English, Dutch, German, French, Italian or Portuguese (in Danish and Norwegian also `aa`). The refusal says how many rows, names up to three cells and gives the
  call with `values` that works.
- Formulas that compare text in order are calculated where they were left as not measured: with accented letters, spaces and marks
  in the text. A workbook saved from here can hold values it did not hold before, for `<`, `>`, `<=` and `>=`, `COUNTIF`, `COUNTIFS`,
  `SUMIF`, `SUMIFS`, `AVERAGEIF`, `AVERAGEIFS`, `MAXIFS` and `MINIFS` with such a comparison, `MATCH`, `LOOKUP`, `VLOOKUP` and `HLOOKUP`
  that look for the nearest, and `XLOOKUP` for the next smaller or larger. Patterns and `SEARCH` also take ß.

## 0.2.19 -- v2026.12.28

### Fixed

- A comma right before the decimal point of a number format divides by a thousand (`0,.0` shows 1234.5678 as 1.2), and commas
  elsewhere show, group or do nothing as in Excel; `General` writes very small numbers, and powers of ten of three digits, as Excel does.
- A column fitted to numbers with two commas between digits (`0,,0.0`) is wide enough for the number: it shows grouped
  (`1,234.6`), where its last three digits were divided away before.
- A number in a cell with a format of text shows without the format's words, as in Excel (12 in `"t:"@` is `12`), and its
  column is fitted to that.

## 0.2.18 -- v2026.12.26.1

### Added

- `xlsx_read` and every tool that takes a workbook's values calculate 15 more functions as Excel does: `CHOOSE`, `IFS`,
  `SWITCH`, `MAXIFS`, `MINIFS`, `MEDIAN`, `POWER`, `EXP`, `LN`, `LOG10`, `CEILING`, `FLOOR` and others, and the last number
  of a column by `LOOKUP(9.99E+307,A:A)`.

- 26 more functions are calculated as Excel does: `XLOOKUP`, `SUBTOTAL`, `TEXT`, `VALUE`, `LEFT`, `RIGHT`, `MID`, `LEN`,
  `TRIM`, `UPPER`, `LOWER`, `FIND`, `SEARCH`, `SUBSTITUTE`, `REPLACE`, `REPT`, `EXACT`, `CONCATENATE`, `CONCAT`,
  `TEXTJOIN`, `RANK`, `SMALL`, `LARGE`, `WEEKDAY`, `SQRT` and `SIGN`. A formula with one read `unknown_function` before.
- `SUBTOTAL` leaves out the rows a filter hides, and from 101 on those hidden by hand too; a filter set in the session
  changes it at once. Over a range with a cell hidden from the model it is `withheld`, as any other formula.
- `TEXT` is calculated for a session whose locale is English with `.` and `,` (`application_locale` otherwise: another
  language's Excel reads other letters in a code), and for the format codes measured (`text_format` otherwise).

- 12 more functions are calculated as Excel does: `LOOKUP`, `WEEKNUM`, `ISOWEEKNUM`, `DATEDIF`, `NETWORKDAYS`, `WORKDAY`,
  `YEARFRAC`, `DATEVALUE`, `HOUR`, `MINUTE`, `SECOND` and `TIME`. A formula with one read `unknown_function` before.
- `DATEDIF` has Excel's faults too: `"md"` may be negative (31 January to 1 March gives -2), and `"yd"` may be a day off.
- `DATEVALUE` reads `2026-01-31` and `2026/01/31`, with a time or without, which are the same in every region; a date
  whose order of day and month is the region's is `text_number`.

- `xlsx_read`, `xlsx_trace` and `find_text` find a row by a key that differs from the record's by leading zeros or
  a letter prefix alone (`t:Parts/7` for `007`, `t:Parts/12` for `R-12`) where exactly one row matches, with a
  warning that names the row by its position. Several matches are refused with their rows. Writes
  (`xlsx_set_cells`, `xlsx_record_values`), joins, filters and compares still match keys exactly.
- `xlsx_query` takes `max_chars` for its `text_chars` (characters per text), with a warning. In `xlsx_read`
  `max_chars` is still the size of a page.

### Fixed

- A workbook whose number format or `TEXT` formula has 64 or more digit places after a fraction's slash no longer keeps
  `xlsx_read` and the other tools running without end for some small values.

## 0.2.17 -- v2026.12.26

### Changed

- The first save after an edit of a large workbook costs less: the pass that finds a sheet's rows for its first edit keeps its cells, so the save does not read the sheet again, and a formula filled down is recognised by its text instead of read anew in every row. At a million rows edited before anything was read, edit and save together take more than a third less work; one calculated formula takes about a third less. The edit itself costs about a third more there, and the version then holds the cells of the sheet, as after a read.

- `xlsx_read` gives a formula's calculated value where the workbook has no saved value Excel would keep: none saved, or changed since. Such a cell reads `cache: calculated`; `inputs` says when it rests on a saved value that may be old. What is not calculated reads as before, and `not_calculated` says why, once for each reason, with the first cell and the number of cells on the page. A workbook last saved by another program keeps its saved values until it is edited.
- The first read of a formula's calculated value after an edit reads again only the rows the edit wrote, not the whole sheet, and none after an edit of another sheet. After a format of cells it still reads the sheet once. An edit that writes every row (rows or columns put in or taken out) reads the sheet again. A formula over a range with nothing in it no longer looks at every row beside it.

- `xlsx_read` calculates `SUMPRODUCT`, and arrays inside `INDEX`, `ROWS` and `COLUMNS` in any formula (`MATCH(1,INDEX((A1:A9="x")*(B1:B9=2),0),0)`). `ROWS` and `COLUMNS` of an operation on a range now give its rows and columns, not 1 or an error.

- One workbook version gives one value of a formula cell, whichever tool reads it: `xlsx_query`, `xlsx_derive`, `xlsx_profile`, `xlsx_validate_data`, `xlsx_trace`, `xlsx_record_values`, `xlsx_compare` by key and `describe` calculate a formula where the workbook has no saved value Excel would keep, as `xlsx_read` does, and count such cells as `calculated` in `cache`. What is not calculated reads as before; `not_calculated` says why, once for each reason, with the first cell, the number of cells and how many show an old value. A row whose key is a formula is named by its calculated key.
- `xlsx_set_cells`: `expect_value` on a formula cell is met by the value `xlsx_read` gives.
- `xlsx_compare`: a formula with no value on one side is counted in `not_compared` and no longer reported as added or removed; `old_values` counts the cells compared by an old saved value; two numbers of which one is calculated are the same when their 15 significant digits are.
- `describe` calculates at most 200,000 cells: columns past it are described as saved, with the reason `limit`. It no longer says `cache: invalidated` of the whole workbook after an edit.

- `xlsx_compare` with `cells`, `find_text` and validation lists taken from cells (`xlsx_read` with `validations`, `xlsx_profile`, `xlsx_validate_data` and the check on writes) use the value `xlsx_read` gives a formula: calculated where the workbook has no saved value Excel would keep. `not_calculated` says which are not, and why.
- `xlsx_compare` with `cells`: `cache_changed` is the same formula with another such value, numbers by their 15 significant digits where one is calculated. A cell with no value on a side is counted in `not_compared`, no longer as changed; `old_values` counts those compared by an old one.
- `find_text` finds a formula's calculated text and no longer its old one; a formula not calculated is searched by its old text, and the summary counts these.
- `xlsx_compare` with `cells` and `find_text` without `range` calculate at most 200,000 cells of a workbook; the others have the reason `limit`.
- A value written that is not in a list with values not calculated is `unchecked`, not `invalid`. `xlsx_validate_data` does not use a list that has a formula with no value (`no_validation_list`, reason `not_calculated`).

- `read_rows` and `read_cells` give a formula the value `xlsx_read` gives it: calculated where the workbook has no saved value Excel would keep. Until now they gave the old saved value, or `None`. A page of `read_rows` has two new attributes: `calculated` (how many cells, and the first) and `not_calculated` (why others are not, once for each reason). `read_cells` says it in `data["not_calculated"]`.
- `read_rows(form="arrow")`: a column of formulas without saved values, which was a `string` column of nulls, now has the type of its calculated values. As before, the first page fixes the type, and a later value that does not fit is null and counted in `cut["unfit"]`.
- `close()` on the iterator of `read_rows` ends a page being read in another thread.
- A formula cell of `xlsx_read` has the reason `limit` in fewer cases: it no longer depends on what earlier reads kept in memory.

- `TODAY()` and `NOW()`, and every formula that rests on them, are calculated in every tool, in `read_rows` and in `read_cells`, once the application gives `time_zone` (see ooxml-edit). Until now they never were. All pages of one `read_rows` have one moment, and so has a `batch`.
- Without a `time_zone`, the reason of such a cell in `not_calculated` is `time_zone`; it was `unknown_function`.
- In a workbook Excel saved last, a cell that Excel marked to be recalculated on opening and that has `TODAY` or `NOW` behind it no longer gives its saved value as if it were current: it is calculated (`cache: calculated`), or keeps the old value as `invalidated` with the reason, `time_zone` where none was given. All other cells keep their saved values. A workbook another application saved last keeps the day of its last save until it is edited.
- Datasets and placed tables keep the values of when they were made; a new day does not mark them stale.

- The key column of a declared table may hold formulas: its keys are checked as the workbook opens by the values a read gives, not by the saved ones alone. A workbook without saved values, or with outdated ones, was refused (`no_key`, `duplicate_key`) and now opens where the calculated keys are good.
- A workbook that opened before is refused where its saved keys are each their own but the calculated ones are blank or double. The codes are the same, and the message says that the values are calculated and in how many of the cells the file has another one saved.
- Keys not known at opening (not calculated, calculated from a saved value that may be out of date, or resting on `TODAY` or `NOW`) are neither blank nor double. The table is declared, and `session.opening_warnings(doc)` and `open_document`'s `warnings` say how many, why, and the first cells.

- Saving a workbook with many outdated formulas takes less time and memory, and saving the same version again only copies it. The first save after an edit that outdates few formulas takes slightly longer. `save_document` now checks each calculated value in the written file against the calculation's results.

- After an edit, a formula that is not calculated here no longer shows a saved value the edit may have outdated. Where a cell it rests on changed, however far back, or that cannot be ruled out (`INDIRECT`, `OFFSET`, a circle, a sheet, name or table that changed, cells the application withholds), it reads as a formula without a value (`cache: absent`) in every tool, and `not_calculated` counts it in the new `outdated`; Excel calculates it when it opens the file. All others keep their saved value, now `cache: invalidated` in the sense of "not known to be outdated by your edits". A change of formats alone takes nothing away.
  - Measures leave such a cell out, a filter sees a blank, `find_text` does not find the old text, `xlsx_compare` counts it in `not_compared`, and a deck or document places a blank and says so in its warning.
  - `xlsx_set_cells`: the old value no longer meets `expect_value`.
  - The other cells an array formula, a spill or a data table fills follow its first cell: blank with it (`cache: absent`, no `formula`) and counted with it, in every tool, a source's rows and a validation list's values too.

- A workbook saved after an edit holds the calculated value beside each formula, in `save_document` and in the application's own save: programs that do not calculate (previews, mail clients, openpyxl) show the numbers the tools give instead of the ones from before the edit. Excel still calculates the whole workbook when it opens the file.
  - A formula that is not calculated here and that the edit outdated is saved without a value: an empty cell in such a program until Excel opens and saves the file. One the edit did not outdate keeps the value it had. A workbook never edited, or only formatted, keeps every formula cell as it was.
  - `save_document` says how many formula cells have no value (`saved.without_value`) and why (`saved.not_calculated`, as in a read).
  - Cells you hide from the model: a hidden formula cell is saved with its value. A visible formula that reads a hidden cell or a redacted text, also through other formulas, is saved without one once an edit outdated it, because the file may be opened for the same model again. For a program that does not calculate, that cell is empty until Excel opens the file.
  - `TODAY` and `NOW` are saved as of the moment of the save, where the session has a time zone.

- `INDIRECT`, `OFFSET` and ranges between two references (`A1:INDEX(B1:B9,3)`) are calculated as Excel does, with every formula that rests on them; so are defined names whose formula gives a reference (`OFFSET(Stock!$B$2,0,0,COUNT(Stock!$B:$B),1)`, the dynamic range) inside other formulas.
  - `INDIRECT` takes A1 and R1C1 text, other sheets, whole rows and columns, and names of cells. A text that spells no reference is `#REF!`, as in Excel.
  - Not calculated, with the reason: another workbook's cells, an array of references (`SUMPRODUCT(INDIRECT("A"&ROW(1:3)))`), names of a relative reference. The cause never says the text `INDIRECT` was given.

- Formulas with structured references are calculated as Excel does: `Sales[Qty]`, `Sales[[#This Row],[Qty]]`, `Sales[]`, `#All`, `#Headers`, `#Data`, `#Totals`, runs of columns, names with escaped signs; also inside `INDIRECT` and `OFFSET`, and in a defined name (`Quantities` = `Sales[Qty]`). So are defined names of one constant (`Tax` = 0.21, a text, `TRUE`).
  - As in Excel, `[@Qty]` and `Sales[@Qty]` in a cell's formula are `#REF!`: a file holds the formula's own row as `Sales[[#This Row],[Qty]]`. In an `INDIRECT` text `Sales[@Qty]` is that row. An unknown table or column is `#REF!`.
  - A saved value now survives more edits of a table where its formula cannot be calculated: renaming another column, or adding rows under `Sales[#Headers]` or `Sales[[#This Row],[Qty]]`.
  - A reference to a hidden column or a table on a withheld sheet is `withheld`, also where only its size is asked (`ROWS`), and so is an unknown column of a table with hidden cells. With hidden cells in the workbook, the text of a formula with a `:` between two references that are not a range's corners (`Sales[Qty]:Sales[Total]`, `A1:INDEX(...)`) is withheld too.
  - Not calculated, with the reason: names whose formula calculates (`SUM(...)`) or is an array (`{1,2,3}`), and a shared formula with a structured reference, for which Excel opened no file.

- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (glibc was 2.17:
  ooxml-core's wheels, which xlsx-agent installs; Python is unchanged).

### Fixed

- A regular expression with a back reference now ignores case where the search does, as in Python: `(?i)(\w+) \1`
  finds "The the".

- A row that holds only formulas without saved values is a row of its table, as it is once their values are saved; until now it counted as blank. A table's rows end at the first row that holds neither a value nor a formula, so it has the same rows before a save and after. Excel tables are as before.
  - Declared and detected tables without saved values get longer: a row of formulas in the middle no longer ends them, and rows of formulas at the bottom count, those calculated to `""` too. What was detected below such a row as a region of its own (`t:Sheet1!A4`) is now part of the table above it.
  - A table declared with `capacity` over such rows opens; it was refused `capacity_not_empty`.
  - A declared table with a `key` is refused `no_key` where such a row has no key: a total directly under the data, for one. It opened without that row, and was refused already once saved by Excel. The refusal says how many of the rows hold only formulas and, where it can be used, the `last_row` that leaves them out.
  - `rows_below` is said where only such formulas lie below the end.

- `xlsx_set_cells` refuses every cell of a data table (`array_formula`), as Excel does, not only its first: a value written into another one was accepted and then given by no read. `xlsx_format` merges none of them, and a read lists the data table in `arrays`.

- `undo` with `redo` and no caller named, refused because the same sheet changed since, replies `entangled` and says what to do next. Before, it replied `internal`. A named caller's undo through the session's own call (`session.view(context=...).undo(doc)`) changes its error code the same way, from `internal` to `entangled`.

## 0.2.16 -- v2026.12.25.1

### Fixed

- A formula written with a table's own row as a person types it (`=[@Qty]*2`, `=Sales[@[Unit price]]`, `=SUM(Sales[@[Qty]:[Cost]])`) is stored as Excel stores it, `Sales[[#This Row],[Qty]]*2`. Until now `xlsx_set_cells` and `xlsx_write_table` stored the text as given: Excel then showed `#REF!`, and with a name in its own brackets (`[@[Qty]]`) Excel did not open the workbook in our measurements.
  - A reference without a table's name (`[@Qty]`, `[Qty]`) gets the name of the table around its cell, also in a table the same call makes or grows. Text in quotes stays as it is, for `INDIRECT("Sales[@Qty]")` too.
  - Refused as `bad_formula`, with what to write instead: such a reference outside a table, a table or column that is not there, and a spelling Excel does not take. A column you hide from the model and one that does not exist are refused in the same words.
  - Workbooks written before are not repaired: write such a formula again with `replace_formulas`.

- A formula with a function newer than the file format (`=XLOOKUP(...)`, `CONCAT`, `TEXTJOIN`, `IFS`, `MAXIFS`, `STDEV.S`, `LET`, `FILTER` and 150 more) is stored as Excel stores it, `_xlfn.XLOOKUP(...)`. Until now `xlsx_set_cells` and `xlsx_write_table` stored the text as given: Excel then showed `#NAME?`, asked to repair a workbook with `SORT`, `FILTER` or `E9#`, and gave a wrong number for `=COUNTA(UNIQUE(...))`. The spelling of each of Excel for Mac's functions is measured.
  - The names `LET` and `LAMBDA` give (`_xlpm.x`), `@` and `#` are stored as Excel stores them too. A text that has the prefix already, a formula already in the workbook that a tool moves or fills down, and a `LAMBDA` name of the workbook's own stay as they are.
  - New warnings, for a formula that is written but does not show in one cell what it would typed in Excel: `one_of_many` (`=SORT(A2:A9)` shows one value and fills no other cell), `other_value` (`=SUM(A2:A9*B2:B9)` is wrong or an error; use `SUMPRODUCT`) and `unknown_function` (neither a function we measured nor a name of the workbook).
  - Workbooks written before are not repaired: write such a formula again with `replace_formulas`.

## 0.2.15 -- v2026.12.25

### Changed

- The `arrow` extra asks for `pyarrow>=23.0.1` (it was `>=21`): older versions have a known
  vulnerability, a use after free when an Arrow IPC file is read with pre-buffering
  (PYSEC-2026-113). An application that holds pyarrow at an older version raises it.

- `xlsx_derive` with `sort` or `top`, and nothing grouped or measured, gives the rows, sorted and
  cut. Before, `top` alone (with or without `round`) and `sort: count` alone gave the count of the
  rows; for a count give `measures: [{fn: count}]`. `round` is now refused beside them, as beside
  `where`, and a sort by `count` as by any other column the rows do not have.
- `xlsx_read` and `xlsx_trace` say to leave `max_chars` out for the largest page, not its number.

## 0.2.14 -- v2026.12.24

### Fixed

- `xlsx_derive` with `coerce: ["number_as_text"]` now works on a dataset (`from: "d:..."`, or either side of a join) as on the table it was made from: a dataset keeps the number format of its workbook. Without `coerce`, the refusal of a text column of numbers says that `coerce` reads them. A dataset whose number format is not known (one from the application, or one saved and loaded) reads only text that is the same number everywhere (`12`, `1.5`); for `1,234` or `1.234` the refusal says why and to derive the dataset again from its table.
- `fill` with `coerce: "number"` reads the text of a derived dataset in its workbook's number format; it read it as en-US. A fill from an application's dataset is unchanged.
- An argument given as a value of another (`"round"` in `coerce`) is refused saying it is an argument of its own.

## 0.2.13 -- v2026.12.23.1

### Added

`open_xlsx(...).markdown(repeated_rows="once")`, and `write_markdown` with it: a run of
identical rows (formulas or default values filled down past a register's last entry) is written
as its first row and one row that says which of the sheet's rows it stands for:
`| (rows 303–10301: the same as row 302) |  |  |`. It takes at least 3 repeats, in rows whose
numbers follow each other. The default, `"all"`, writes the text as before. `counters()` has
`rows_repeated`, the rows the notes stand for. [docs/convert.md](docs/convert.md) has the rules.

## 0.2.12 -- v2026.12.21

### Changed

- The first `xlsx_set_cells` on a workbook just opened no longer reads every cell of the sheet: where its rows are written plainly, as Excel and this library write them, it indexes them from their bytes, and takes the merged cells, protection and data-validation rules from the part around the rows and the array formulas from that one pass (about half the CPU on made-up sheets of 1 M and 5 M cells). A call refused after that pass does not read the sheet again, and the next write does not either. A sheet written otherwise is read as before. That one pass also finds what reads need of the cells (the used range, array formulas, shared strings missing from the table), so a range read right after the write does not read the sheet again either. Efficiency E3 part 2.

## 0.2.11 -- v2026.12.20.3

### Added

- `open_xlsx`'s converter has a public `counters()`: what the last reading to its end met and held at most, as a dict, `None` before one (docs/convert.md lists the keys). Round 72.

### Changed

- `xlsx_read`, `open_xlsx`, `read_rows` and autofit show fraction number formats as Excel does (measured): `# ??/??` picks Excel's fraction, `26/43` for 0.6045, not the nearest one (`55/91`); `?/10` and `?/100` show tenths and hundredths (`5/10`, not `1/2`).

### Fixed

- `xlsx_format`'s `number_format` writes a code as a built-in id only where every locale reads that id as the code (ids 0–4, 9–13, 18, 19, 45, 46, 48 and 49); any other code is the workbook's own, so it reads back as given. Before, `#,##0.00;(#,##0.00)` was written as id 39, which Excel and the reader show as `#,##0.00_);(#,##0.00)` (likewise 37, 38, 40). Round 72.

## 0.2.10 -- v2026.12.20.2

### Added

- `markdown()` and `write_markdown()` take `cell_descriptions` (`"inline"`, `"after_table"`, `"auto"`), as docx-agent's; it changes nothing here: no picture is ever in a table cell (see docs/convert.md). Round 72.

- `markdown()` and `write_markdown()` take `before_chars`: a describer callable is then given the request too, with the record as read so far and the Markdown before the marker (see docs/convert.md). Round 72.

### Changed

- `xlsx_read`, `open_xlsx`, `read_rows` and autofit show built-in number format ids as Excel shows them in the session's locale (measured for en-US, nl-BE and fr-BE): a date in built-in format 14 reads `1/15/24` in en-US, not `01-15-24`; currency (5–8) and accounting (41–44) ids show their symbols; ids 27–36 and 50–81 read as the id Excel saves them as. Other locales keep ECMA-376's table.
- Dates written for the fr-BE locale use Excel's French (Belgium) short day names, without a dot (`lun`, not `lun.`).

- `prepare()` reads a lossless JPEG (grey or RGB, 2 to 16 bits a sample): decoded whole within the 512 MiB whole-decode budget (checked from its header before decoding: about 64 Mpx grey or 14 Mpx RGB at 8 bits), each sample shown at 8 bits as round(v × 255 / (2^bits − 1)), as libjpeg-turbo and Pillow show it. Before, it was a `ValueError`. Arithmetic-coded and 12-bit JPEGs are still refused, and the refusal now names which ("an arithmetic-coded JPEG", "a 12-bit JPEG"). Round 72, r72-r4a.

- `prepare()` reads a TIFF (its first page); before, it was a `ValueError`. It is read one band at a time (a strip, or a row of tiles), so a large one never sits in memory whole: uncompressed, PackBits, LZW and Deflate (with or without the predictor), CCITT fax (Modified Huffman, Group 3 1-D, Group 4, either bit order) and JPEG; 1 to 16 bits a sample, grey, RGB, palette or CMYK, with or without alpha, in strips or tiles, chunky or planar. `format` is `"tiff"`; `notes` says when there is more than one page. A band over 512 MiB, and kinds not read (floating-point samples, CIE L*a*b*, 2-D Group 3, old-style JPEG...), are refused before anything is decoded, naming which. Round 72, r72-r4b.

- `open_xlsx` shows a formula cell with no saved value (a workbook a generator such as openpyxl wrote, never calculated) as its formula in a code span, `` `=1+1` ``, instead of an empty cell; a shared formula's other cells show the group's formula moved to their place, and a withheld text shows as `` `=…` ``. A row of only such cells now counts as showing a value, so it can be a sheet's header row. `counters()["formulas_unsaved"]` counts them. Saved values, `xlsx_read`, `read_rows` and copies into documents and decks are unchanged. Round 72.

## 0.2.9 -- v2026.12.20.1

### Added

- `xlsx_agent.tools.read_rows(session, doc, target, *, form="values", page_rows=10_000, formulas=False, roles=None, caller=None)`: the application's paged bulk read of an open workbook's cells, an iterator of `RowsPage` (`first_row`, `columns`, `rows`, `formulas`, `version`, `warnings`, `cut`, `data`, `next_cursor`), every page of the version the read started on, only the page asked for read and held. The target is read as `xlsx_read` reads it (the same cells withheld, texts redacted, roles and refusals), no text cut. `form="values"` gives plain Python values (dates as `datetime.date`/`datetime.datetime`/`datetime.time`, an elapsed time as `datetime.timedelta`, a withheld cell `None` counted in `cut["withheld"]`), `form="cells"` `xlsx_read`'s cell dicts. docs/bulk-reads.md.

- `read_rows(..., form="arrow")`: each page's values as one `pyarrow.RecordBatch` (`page.rows`), built and written in Rust with the interpreter lock let go, no Python object per cell. The first page fixes the schema (bool, int64, float64, date32, timestamp[us], time64[us], duration[us], list<string>, else string), so the batches make one table (`pyarrow.Table.from_batches`); a later value a column's type cannot hold is null, counted in `cut["unfit"]`. Formulas stay in `page.formulas`. pyarrow is the new optional extra `xlsx-agent[arrow]`; without it the call raises an `ImportError` naming the extra. docs/bulk-reads.md.

### Changed

- `read_cells` reads through `read_rows(form="cells")`: each page made Python's straight from Rust, no JSON text. Its answer is the one before, byte for byte, except: `pages` counts the bulk read's pages (up to 1,000 rows each); `data.cleaned` and `data.extract_unmatched` count the whole read's cells, not the first page's, and the extract warning is given once for the whole read, last; `limit`, `max_chars`, `text_chars` and `cursor` are not used; every page reads one version, so the read never restarts and is never refused as `changed_while_read`; a single cell whose note, link or formula text was longer than an `xlsx_read` page comes whole rather than cut; the session's call log no longer records an `xlsx_read` call per page. `max_rows` stops once that many rows are read (equal pages of at most 1,000 rows). `Limits.max_read_cells` (off by default) caps it, refused as `limit` naming `read_rows`. docs/bulk-reads.md.

## 0.2.8 -- v2026.12.20

### Added

- `xlsx_agent.convert.open_xlsx(source, *, limits=None)`: a workbook's sheets read as Markdown where the package lies, a window of rows at a time, as `docx_agent.convert.open_docx` reads a Word document: from a path, a file descriptor or bytes (not copied); `markdown()` in chunks, `write_markdown()`, `picture_text` (a mapping, a callable, or a callable returning a future), `pictures()`, `embedded()` (always empty: a sheet shows no embedded object), `media()`, `prepare()` and `open_part()`. Each sheet is a label line (`Sheet: Sales (A1:F2000)`, ` (hidden)` for a hidden or very hidden sheet), its cells as a GFM table with values as their number formats show them in en-US, then its drawings' pictures and charts in anchor order. The `Picture` record is ooxml-edit's with the sheet and anchor cell it is at (`sheet`, `anchor`), `heading` the sheet's name. Refusals are the Word library's: `EncryptedDocumentError`, `PackageLimitError`, and `NotAPackageError` (also a `.xls`, a `.xlsb`, another format's package). docs/convert.md.

### Fixed

- Opening a workbook of many small parts allocates far less: each XML part's parse sizes its sharing tables to the part, instead of allocating and clearing about 2.5 MB of tables for every part however small. Parts of a megabyte or more parse as before, and every parse reads the same.

- `xlsx_set_cells` (and the other cell writes) of a few cells into a large sheet no longer parses the whole sheet. Only the rows written are read and written again; the others are kept as they are. A sheet's first write in a session still scans its XML once, without building a tree; later writes cost the rows they touch, whatever the sheet's size. Saved workbooks are byte for byte the same.

- The first `xlsx_set_cells` (and other cell writes) on a large sheet now reads the sheet once, not twice. One streamed pass finds the sheet's facts (merged areas, array formulas, protection, used range) and the rows the writer needs. The sheet's bytes are no longer held after that pass: a row the write does not touch stays where it is in the workbook's file, and is read from there again when a later write or the save needs it. On a made-up 5 M-cell sheet, the first write's memory rise drops from about 418 MB to about 55 MB, and its CPU time drops by about a third. A later write of 100 cells on far-apart rows now takes about 50–75 ms (it was about 10 ms). A later write of a block of nearby rows still takes a few milliseconds. Saving such a workbook takes about 1 s more CPU at 5 M cells. Saved workbooks are byte for byte the same. Round 69.

- The first `xlsx_read` page (and `read_cells`) of a big sheet no longer holds the sheet's whole XML in memory: the sheet is read while it is inflated, about 1 MiB of its text at a time (on a made-up sheet of 5 M cells that whole text was 292 MB). Pages give the same output as before. One thing changes for a damaged sheet: bytes not valid in the part's encoding, or a corrupt zip entry (a bad CRC-32, data that does not inflate to its size), used to refuse every read of the sheet; now only a read that gets to the fault (within about 1 MiB of text read ahead, or the entry's end for a CRC-32) is refused, and its error names the part and what is wrong. Round 69.

- The first `xlsx_read` page and the first `xlsx_set_cells` (and other cell writes) on a large sheet no longer type every cell of the sheet to learn its merged areas, array formulas, protection, rules and used range. One streamed scan finds those facts. It keeps no cell, and nothing past the rows a request reads goes into the sheet's store. The facts are kept for the version, and later pages and writes reuse them. Replies and saved workbooks are unchanged. One thing changes for a sheet over the XML node limit (`Limits.max_nodes`, 50 M nodes per part by default). That scan counts the limit per 1,024 rows, as streamed bulk reads count it per page, so the first pages of such a sheet are read. Only a read that gets past the limit in the sheet's store is refused; read the sheet in ranges, or raise `max_nodes`. Round 69.

## 0.2.7 -- v2026.12.18

### Fixed

- `xlsx_read` pages, and so `read_cells`, deep in a big sheet cost what the first page costs: a page starts at its own first row, where it passed the sheet again from the top, so a whole read grew with the square of the rows. What a page gives is unchanged.

## 0.2.6 -- v2026.12.16.1

### Changed

- Writing rows costs less: `xlsx_write_table` and `xlsx_set_cells` read a call's rows and cells straight from its JSON text. With 50,000 rows of 10 columns in one call, the CPU fell from about 4.5 s to about 3.5 s and peak memory from about 772 MB to about 515 MB; `xlsx_set_cells` takes about a tenth less CPU. ooxml-core's entries give the detail. Replies, refusals and saved files are unchanged (phase 5, A3).

## 0.2.5 -- v2026.12.16

### Changed

- Writing many rows costs less: `xlsx_write_table` and `xlsx_set_cells` build each new row once, check a block once per sheet and row, and take a call's arguments without copying them; rows appended to a table (`t:<table>`) cost the same on every call however large the table has grown. ooxml-core's entries give each step's measured saving. Replies, refusals and saved files are unchanged (phase 5, A1–A3).
- A `batch` or `read_batch` op is admitted as the same call on its own: its refusal is the call's own refusal, at its field in the op.
- Case-insensitive key and column lookups fold as Python's `str.casefold`; messages quote values as Python writes them.

## 0.2.4 -- v2026.12.14

### Changed

- The tools README lists `max_field_bytes` (2 MiB), the bytes of one field of a data export
  that an application may raise or lower (round 65 L1).
- A long field no longer refuses its whole export: a CSV field or JSON value is read whole up to
  `Limits.max_field_bytes`, now 2 MiB (was 32 KiB). Past it, the export is refused with the
  field's whole length, and the refusal's details give `limit`, `given`, `setting`, `record` and
  `column` (round 65 L1).
- A text cut in a data tool's reply ends with `…`, and `data_query`'s `cut.long` lists up to 5
  cut texts as `[row, column, whole length in characters]`. A row longer than the reply's budget
  has its texts cut to fit, where it used to be given whole (round 65 L1).

## 0.2.3 -- v2026.12.13

### Added

- `xlsx_agent.tools.read_cells(session, doc, target, **options)`: the application's whole read
  of a workbook's cells, `xlsx_read`'s pages followed in the host and long texts joined.
- SUPPORTED.md lists each workbook tool's stable `details.code` refusal reasons; the README
  describes `read_cells` and what `xlsx_read` gives past the values (round 63).

- `data_open` (in `DATA_TOOLS`) takes `delimiter` (`,`, `;`, `|` or `tab`) over the one found
  (round 64 D1).

- The tools' README and SUPPORTED.md describe `data_join`'s counting over a parent and its
  children (`right_where`, `kind: "anti"`, `group_by` and `measures`, `count_distinct`) and
  `toolbox.session(tools=sent)`, which keeps a refusal from naming a tool the session does not
  offer (round 64, D2).

- `xlsx_format` `hide_rows: false` saves a filter's criteria without hiding or showing a row, and lists the rows they exclude as `would_hide` (Excel shows them until Data > Reapply). Its targets take a table's cells at its current range (`t:Orders`, `t:Orders/header` or `[#Headers]`, `t:Orders[Qty]`), and `like` takes a whole column (`Stock!D:D`), whose format and width go onto every target's columns (round 63).
- `xlsx_rows_columns` `move` takes `order` (`lines: "A:C", order: ["C", "A", "B"]`): a new order in one call and one undo step. A delete that takes a merged area's first cell lists the value Excel drops there as `merged_values_dropped` (round 63).
- `xlsx_read` of a range, whole columns or rows lists, on its first page, the cells past the values that hold a note or link asked for (`annotated`), and with `merges` the merged areas there. `describe` gives each sheet's and table's AutoFilter (`autofilter`, `filtered`) and a protected sheet's `allow` list, with `password: true` where it has one (round 63).
- `data_join` counts parents by their children in one call: `right_where` filters the right's rows before they join, `kind: "anti"` gives the left rows without a match, and `group_by` and `measures` group the joined rows as `data_group` does. `count_distinct` is a measure of `data_group` and `data_join` (round 64).
- `toolbox.session(tools=sent)`, optional: the tools the application sends the model, so that a refusal names no tool the session does not offer (round 64).
- `ooxml_edit.tools.data.LOCALES` and `LANGUAGES`, the locale tags the data tools know, and `registered_key` (the SHA-256 the application registered a file with) in `data_open`'s export entries and kept datasets' provenance (round 64).

### Changed

- The tools README says how an application raises the cells one write holds (`Limits.max_cells_per_write`) and that a refused write, or an `atomic` batch of writes, leaves nothing half written.

- The tools README's data exports section says which key is which. A reply's `key` is the
  store's content key (BLAKE3 of how the export was read and of its bytes). `registered_key` is
  the SHA-256 the application registered the file with. The section also covers the system
  prompt following the tools offered, the known locale tags, and the data tools' definition
  cost after round 64's trim.

- **The eight data tool definitions cost about 3,220 estimated tokens, up from 3,183 at v2026.12.12, and 2,710 o200k tokens as compact JSON (4,510 with `json.dumps(indent=2)`), up from 2,646 (4,293).** `data_join`'s counting (+242) and `data_open`'s `delimiter` add to them; the definitions' wording is otherwise shorter, saying each thing once. `xlsx_format` (+58) and `xlsx_rows_columns` (+40) cost 98 o200k tokens more.
- Every export's store is built again once, on its first open after this release: the import rules moved to version 8.
- `system_prompt(tools=...)` follows the tools sent: the Excel workbook fragment and the lines about documents, checks, renders and saving come only with a workbook tool, and the data tools get their own fragment (`ooxml_edit.tools.data.PROMPT`). A data-only agent no longer gets the workbook prompt (round 64).
- The cells one `xlsx_set_cells` or `xlsx_write_table` call writes are the session's `Limits.max_cells_per_write` (5,000 by default), which an application may raise; the refusal carries `limit`, `given` and `setting` (round 63).

### Fixed

- A `;` export with decimal commas keeps its header when one record has an extra field: the delimiter is decided on the header and the records together, a close call is warned of with the `data_open` call (`delimiter`) that reads it the other way, and `|` is found (round 64).
- A text column gives `date_order` and `decimal` only as its values settle them, each with its `_by`. Skipped lines above the header are given whole up to 200 characters. A `.zst` or extensionless file is typed by its decompressed content. "opened with the default readings" is said once per export (round 64).

## 0.2.2 -- v2026.12.12

### Changed

- **The eight data tool definitions cost about 3,183 estimated tokens, up from 2,842 at v2026.12.11, and about 4,020 counted with o200k on the team's reference, up from 3,678; the Anthropic count is to follow.** The estimate is characters / 3.5 of each tool's name, description and schema.
- `data_open` takes `encoding`, `skip_lines` and `blank_values`, and a `read` entry takes `blank_values`: exports in UTF-16, Windows-1252 and other encodings, lines above the header, extra fields and listed blank values are read and reported (the tools' README says how).
- A data tool's `table` may name a table by the unique last parts of its name, and defaults to the records' table of a JSON export whose root is one row (`default_table`). `data_join`'s `right_table` defaults to `left_table`'s parent.
- An export registered with its `key` reopens from `data_dir` without reading the file, once it has been opened with that key: `session.register_data(name, path, key=None, *, locale=None)`, where `key` is the SHA-256 hex digest of the file. The key is trusted, not checked.
- `data_open` of a zip with more data exports than may be open (32) lists its members a page at a time (`cursor`) instead of refusing; open one as `zip/member`. Past 32 open exports, opening another closes the least recently used one and names it in the reply's warnings.
- Every export's store is built again once, on its first open after this release: the import rules and the JSON reader changed.

- `describe`'s `doc` is optional: without it, `describe` lists the session's open documents, datasets and exports. Tools README: merged cells are `xlsx_format`'s `merge` (since round 61), not host calls.

- The data tools' definitions (`DATA_TOOLS`) take the new filter operators `ne`, `not_in`, `not_contains`, `gt` and `lt`. `data_profile` lists each column's most frequent values, `data_distinct` gives the most frequent past 100,000 values, and `data_group` gives the largest groups first.

- The data tools' replies are shorter: the envelope fields that say nothing are left out (`doc`, `version`, and `changed`, `created`, `removed`, `renamed`, `warnings`, `checks` and `next_cursor` when empty), and `total` is said once, in the reply beside `next_cursor`, no longer in `data` too: 33 to 38 o200k tokens fewer per reply. A page's total and next cursor are on the reply, not in `data` (the tools' README says so).
- `data_query`, `data_group`, `data_join` and `data_distinct` take `id`: the whole answer is kept as the dataset `d:<id>` for `xlsx_write_table` and `xlsx_derive` (`from`).
- `session.register_data(name, path, locale="nl-BE")` gives one export its own user locale. A BCP 47 tag is now taken wherever a locale is (`Toolbox(locale="nl-BE")` raised `ArgumentTypeError`). For the data tools, a tag reads its decimal mark and date order from the Unicode CLDR.

## 0.2.1 -- v2026.12.11

### Added

- `DATA_TOOLS`, opt-in beside `TOOLS` (`Toolbox([*TOOLS, *DATA_TOOLS], ..., data_dir=folder)`): query CSV, TSV,
  JSON and NDJSON exports the application registers by name (`session.register_data(name, path)`), alone or in a
  zip, without loading them into a workbook. Open them, filter, sort and page through their rows, profile their
  columns, count distinct values, search, group and join them. The eight tools are `data_open`, `data_query`,
  `data_profile`, `data_distinct`, `data_search`, `data_group`, `data_join` and `data_close`; their definitions
  cost about 2,840 estimated tokens (characters / 3.5). `data_dir` is the folder their stores are built in, and a
  toolbox given them without one is refused. The model names an export, never its path. `TOOLS` and their
  definitions are unchanged.

- `describe` takes `max_tokens` (1,000 to 60,000; about 40 tokens more in its definition), lists the tables first and
  never cuts them, and gives each sheet's column `widths`; `xlsx_format`'s `like` copies a column's width onto whole
  columns. The tools' README says how.

- `xlsx_rows_columns` (group `xlsx_edit`): insert or delete whole rows or columns, every reference following as in
  Excel (0.1's `insert_rows`, `delete_rows`, `insert_columns` and `delete_columns`, now a tool). Formulas and
  names, tables, merged areas, conditional formats and data validations, hyperlinks, notes and drawings follow.

- `xlsx_rows_columns` moves whole rows or columns (`action: "move"` with `before`), every reference following as in
  Excel's Cut and Insert Cut Cells: for bringing a returned sheet back to a template's column order (0.1's
  `rearrange_columns`, now a tool).

- Workbooks are offered `set_properties` (title, author, subject, typed custom properties, PivotTables refreshed on
  open) and `xlsx_set_cells` writes cell notes (`comment`); `describe` gives a workbook's properties (round 61).

- `xlsx_format` sets an AutoFilter (`autofilter: on` on a header row or a table's header row) and filters by column
  (`filter`): a value list, including `TRUE` and `FALSE` in a column of booleans, or Excel's custom comparisons. The
  rows the criteria exclude are hidden, as Excel shows them; `autofilter: none` takes the filter away.

- Merged cells, sheet protection and hidden rows and columns in the workbook tools: `xlsx_format` takes `merge`
  (true merges, false splits) and `hidden` (whole rows and columns), and `xlsx_manage_sheets` takes `protect` and
  `unprotect` (with `password` and `allow`). A write into a merged area's other cells is refused, naming the area
  and the call that splits it.

### Changed

- The tools' README says how a read pages (whole rows; a row alone wider than a page split, `cut.cells`; a text
  longer than a page in parts, `from` and `length`) and what `describe`'s `more_columns` holds; `xlsx_read`'s
  description says the paging in one sentence (about 45 tokens more).

- Column widths read and set as Excel for Mac counts them: in Calibri 11, a stored 9.33 reads back as 8.5. A
  `width` under one character is stored as Excel stores it (0.5 is stored as 1), and a small stored width reads
  back as Excel reads it (a stored 0.5 reads as 0.27).

- Argument checks cost less CPU: on a made-up workbook, a 5,000-cell `xlsx_write_table` append went from about
  71 to 50 ms and a 5,000-cell `xlsx_set_cells` from about 144 to 102 ms. Refusals, notes and the cells written
  are as before.

### Fixed

- `xlsx_write_table` refuses the table name `RC`, which Excel refuses (it reads as an R1C1 reference), and
  suggests `RC_` instead.

- Appending rows to a table again and again (`xlsx_write_table` at `t:<table>`) no longer grows memory and time
  with the table: on a made-up 100,000 × 8 table grown in 5,000-cell calls, memory went from about 15 KB to 3 KB
  per row, and an append takes about 120 ms however large the table.

- `xlsx_read` gives a cell's whole text, up to Excel's 32,767 characters: a text longer than a page comes in
  parts (`from`, `length`, `cut.continues`), where every read gave the same first 11,500 or so characters before.
  A declared table's rows under a merged group label read the label's value (`merged_cells_filled`).

## 0.2.0 -- v2026.12.10

### Added

- `find_text` on a workbook is served by the Rust core, as 0.1 answered it, in place of refusing as not
  supported.

- `xlsx_trace` of a table's rows is served by the Rust core, as 0.1 answered it, in place of refusing as not
  supported. A dataset's rows (`d:`) are still refused as not supported, until `xlsx_derive` is.

- `xlsx_derive` of a table, name or region is served by the Rust core, as 0.1 answered it, in place of
  refusing as not supported. A dataset as `from`, `coerce`, `where` alone, `bins`, pivots, `join`, `fill` and
  `split` are still refused as not supported.

- `xlsx_derive` of a dataset (`d:`) and with `coerce` is served by the Rust core, as 0.1 answered it, in place
  of refusing as not supported. `where` alone, `bins`, pivots, `join`, `fill` and `split` are still refused as
  not supported.

`save_document` saves a workbook as xlsx, xlsm or xltx, checked before it is handed over: a VBA project refused for a kind without macros, and every cell changed since the open read back from the saved file.

`save_document` refuses a structure issue the workbook did not open with (the structure check's 19 codes), and says the issues in its `validate`.

`xlsx_manage_sheets` adds, renames (every reference to the sheet rewritten), hides and shows sheets, as xlsx-agent 0.1 does; `clear` and `delete` are not supported yet.

`xlsx_manage_sheets` deletes and clears sheets as xlsx-agent 0.1 does: a delete something refers to is refused with each referent listed, or with `force` writes `#REF!` into each, as Excel does; a clear removes every cell and what is on the sheet, and keeps every reference to it.

- **Every workbook tool is served by the Rust core**, as 0.1 answered it: `xlsx_read` (pages, a table's
  held rows, formulas withheld, comments, links and merges, validations, Markdown), `xlsx_profile`,
  `describe`, `xlsx_query`, dataset reads, `xlsx_record_values`, `xlsx_derive` (`where`, `bins`, pivots,
  `join`, `fill`, `split`), `xlsx_trace` of datasets, `xlsx_validate_data`, `xlsx_compare` (and `cells`),
  `xlsx_set_cells` (dates, Markdown, guards, by key), `xlsx_format` (cells and layout), `xlsx_write_table`
  (appended rows, Excel tables, from a dataset) and `undo` with a sheet as its scope. Declared tables,
  redaction, write policies, defined names and detected regions are sources again.

`xlsx_agent.tools.NEW_DOCUMENT`: `new_document` makes a workbook, served by the Rust core as xlsx-agent 0.1 made one: blank
(the parts Excel writes for a new workbook, with the title and author given), or from a template blob (a `.xltx` or
`.xltm` saved as the workbook it makes, any other workbook as it is). A title or author given with a template is
ignored, as 0.1 ignored it, and now said in a warning. An application that offers new workbooks adds it:
`Toolbox([*TOOLS, NEW_DOCUMENT], ...)`.

### Changed

- A declared column's `clean` patterns and a redaction's `re:` terms are matched in linear time: lookaround
  (`(?=`, `(?!`, `(?<=`, `(?<!`) is refused as `bad_pattern`, where 0.1 took it. Patterns 0.1 refused for their
  cost are now accepted. Instead: write the pattern without lookaround, keeping what is wanted in its capture
  group (`Status:\s*(\S.*)$` rather than `(?<=Status:\s*)\S.*$`).
  [regex-without-lookaround-2026-12-02, regex-linear-2026-12-02]

- A workbook's saved formula values that Excel recalculates on open are refused as `stale_saved_values`
  (with the reason, the first cells and their count), where 0.1 served them as `cached_unverified`. Instead:
  open and save the workbook in Excel, then try again. [stale-saved-values-refused-2026-12-02]

- The format's host settings take the font folders of the host's sessions (`settings(font_dirs)`, as ooxml-edit's hosted formats now call them); this format does not read them.

- **A deck's or document's call reads a workbook's table again** (Phase 4, X1): its rows (`from`), one
  of its values (`{{t:...}}`) and a check of numbers are served by the Rust core, as xlsx-agent 0.1's
  `table_dataset` read them -- values, each value's source, the key column, type labels, number
  formats and formula caches -- each table's cells read once per workbook version.
  - Saved formula values are served only where Excel keeps them on open. A table holding a formula
    whose saved value Excel would recalculate (the workbook asks for a full calculation, calculates
    manually, or was not last saved by a current Excel), or a formula with no saved value, is
    `refused`: `details.code` is `stale_saved_values` with the `reason`, the first `cells` and their
    `count`, and the way out is "open and save the workbook in Excel, then try again". 0.1 served
    such values.
  - A defined name, a sheet-scoped name or a detected region (`t:Stock!A1`) is still refused as not
    supported.

### Fixed

- A cell blanked or written over no longer leaves its old text in `xl/sharedStrings.xml` of the saved
  workbook: the shared strings no cell uses are dropped on save, as Excel drops them, and the cells' indices
  renumbered in every sheet (once cell writes are served by the Rust core).

- `xlsx_read`, `xlsx_query` and `xlsx_derive` called without `doc` and naming no `d:` dataset answer
  `invalid_arguments` at `doc` again, "doc names the workbook (only a dataset, d:, needs none)", as 0.1 did,
  instead of `refused` (not supported); the error's `try_call` is the same call with a `doc` to fill.

- A declaration refused when it is set raises `DeclarationError`, and a write policy refused
  raises `PolicyError`, as 0.1 did (both subclasses of `ConfigurationError`), in place of a bare
  `ConfigurationError`.

- `xlsx_set_cells` writes a workbook whose `t="s"` cells name no shared-string item (0.1 refused a write over such a cell), and `save_document` refuses a part its structure check cannot read as `unreadable_part`.

- Opening a workbook no longer reads its calculation chain (`xl/calcChain.xml`); a save reads it once per workbook,
  again only when an edit wrote it. The check's answers are unchanged. A workbook whose calculation chain is not
  well-formed XML now opens, where 0.1 failed the open; a save that checks a changed sheet refuses it as
  `unreadable_part` (decision xlsx-calc-chain-at-open-2026-12-10).

### Removed

- **The Python implementation of workbooks is gone** (Phase 4, S3). Every workbook is held by the
  Rust core through ooxml-edit's `Toolbox`: it opens, holds, undoes and saves the workbook, and runs
  every call of a workbook tool. xlsx-agent is `xlsx_agent.tools`: `TOOLS`, `FORMAT`, `GROUPS`,
  `PROMPT`, `STRICT_FIRST`, `TOOL_HINTS`, `detect`, `format`, `declare`, `policy` and `narrow`. The
  tools' definitions are unchanged, for every provider.
  - Removed: the `Workbook` API and everything under it -- `xlsx_agent.Workbook` and the rest of the
    package's top level (addresses, datasets, `derive`, `compare`, `schema`, `declare`, `redact`...),
    `xlsx_agent.read`, `xlsx_agent.edit` and `xlsx_agent.formula` -- with the Python tool handlers in
    `xlsx_agent.tools` (`tool_error`, `ERRORS`, `QUERY_CODES`, `REGION_CODES`).
  - The application's configuration is checked by the Rust core in 0.1's codes, paths and words:
    `format(grouping=..., local_dates=..., tables=...)`, `declare`, `policy` and `narrow`.
  - The dependencies on lxml and ooxml-common are gone.

  Instead: the tools, through `ooxml_edit.tools.Toolbox` with `xlsx_agent.tools`' `TOOLS` and `FORMAT`.

## 0.1.43 -- v2026.12.01

### Changed

- Each tool in `TOOLS` names its library (`Tool.library`, ooxml-edit's `offered_by`), so a toolbox with
  docx-agent's format refuses this format's tool inside a Word batch in its own words; needs ooxml-edit
  0.130.0.

## 0.1.42 -- v2026.11.25

### Changed

- **Saves and results for a co-authoring client** (the design page's requests 1, 2, 3, 6;
  ooxml-edit, ooxml-common). A save without an edit is the bytes opened; a save after one
  rewrites only the parts that changed, each other entry keeping its local header, data and
  central directory record (its MS-FSSHTTPD chunk); entries keep their order, with no data
  descriptors and no needless ZIP64 (tests/test_saved_zip_layout.py checks every fixture
  with ooxml-common's tests/support/zipchunks.py). Every result lists the zip parts the call
  changed in `changed_parts`, beside `touched`.

## Unreleased

- Tests: a batch deriving from the workbook (a join and a group) then syncing a Word table
  from the dataset runs on a draft of the Word document (ooxml-edit 0.108.0, round 51 R105):
  the same answers, report, workbook and datasets as under both locks; a workbook change
  while it is prepared prepares it again; a short 4-thread run replays serially.
  tests/test_derive_sync_draft.py. No library code changed.

- The loaded core's online budget is now 6,800 tokens as count-tokens counts them (raised
  from 6,500 by the user on 2026-11-05, keeping `read_batch` in the core): round 32, R15
  took the core 6,431 -> 6,678 counted online (claude-sonnet-5-5). Tests only; no tool
  definition changed.
- The online budget is now 7,000 (the user, 2026-11-06: the budget is guidance, clear tools
  first), and `xlsx_derive`'s descriptions that 0.1.16's trim left unclear are restored:
  `join.on` says its first name is the key column of the outer `from` (the rows joined to)
  and the second of this join's table, `join.from` that it is the table to join;
  `pivot_values` reads as sentences again (a listed value without rows still gets its
  column; rows of a value not listed are left out and named in `pivot_unlisted`); `coerce`
  says "Opt in:" again. Also made clear: `fill`'s `from` is the fill's own column, read in
  the same row; `join` adds to each row of the outer `from`; `join.columns` are this join's
  table's; `xlsx_compare`'s, `xlsx_validate_data`'s and `xlsx_query`'s `cursor` is passed back with
  "the same call" (none has a target). Descriptions, tests and docs only; no behaviour
  changed, so no version bump (`tools/check_version.py` asks for none). `xlsx_derive`
  1,182 -> 1,245 estimated, the core 4,783 -> 4,844 (about 6,866 online), every definition
  5,754 -> 5,815 (guards 4,785 -> 4,845 and 5,755 -> 5,820); a reviewer's core 4,629 ->
  4,690.

## 0.1.41 (unreleased) -- a column's text split into a row per part

- **`xlsx_derive`'s `split`:** `{column, by}` makes a column's text one row per part, the
  row's other cells repeated: cut at line breaks (a cell's Alt+Enter; `\r\n` and `\r` too),
  or at `by` (`";"`), each part trimmed, empty parts dropped. It runs after the join and the
  fills and before `where`, so `group_by` on the split column gives one row per part (with
  `count`, `distinct` or any measure over the rows holding it). The result's `split` says how
  many rows it made from how many source rows, the rows cut, the rows kept once with the cell
  blank (blank, or separators only), the cells not text (kept as they are), and the parts
  that came twice in their cell (kept, as Power Query splits a column into rows). No row is
  lost. A part's sources are its cell's. Python: `wb.derive(..., split=...)`,
  `xlsx_agent.split`.
- `xlsx_derive`'s definition +75 estimated tokens; the core 4,920 -> 4,995 estimated (about
  7,090 counted online at the last counted ratio: past the 7,000 guidance); the strict set
  unchanged (`xlsx_derive` is not strict).

## 0.1.40 (unreleased) -- a shared key refuses its value only

- **A shared key no longer refuses the call** (round 55, R118): 0.1.39's
  `xlsx_record_values` refused the whole call when one value named a key two or more rows
  with text hold (`nothing was recorded ...: key held by two or more rows with text to
  judge (1): values[28]`), although its notes and 0.1.39's entry below said that item
  alone was refused. The cause: the per-item check added its `key_shared` problem to the
  call's problem list, and any problem in that list refuses the call. Now that value alone
  is not recorded and the rest are: the result's `refused` lists it as a refusal's
  `details.problems` would (`{"code": "key_shared", "item": 28, "key", "rows":
  ["t:Parts/#54/Ref", "t:Parts/#55/Ref", "t:Parts/#56/Ref"]}`; at most 50, the rest in
  `refused_more`), a warning names its place in `values` and the way out, and the summary
  counts it; `Workbook.record_values` gives it as `Recorded.refused`. Also with
  `add: true` (place in that call's `values`). A call that is refused for another problem
  still names a shared key among its problems (every problem at once), and a call whose
  every value names a shared key is refused (`key_shared`): nothing would be recorded.
  The notes and docstrings that said otherwise are corrected. `not_recorded`'s query names
  a key held by several rows once. No tool definition changed.

## 0.1.39 (unreleased) -- recorded values: repeated keys, adding, numbers

- **Repeated keys** (round 54, R113): `xlsx_record_values` (and `Workbook.record_values`)
  judges duplicate keys among the rows with text in `source` only. A section heading, a
  subtotal or a spacer row repeating an item's reference no longer refuses the call
  (`duplicate_keys`, gone): the key names the one row with text, and the rows without
  text sharing it are left out, counted in a warning. A key named that two rows with text
  hold is refused for that item (`key_shared`, both rows by position, the key in the
  problem); such rows are listed in `shared_keys`. Where a not-recorded key is held by
  another row too, `not_recorded` gives an `xlsx_query` call (key in the keys, source not
  blank) in place of the `xlsx_read` of a key set, which the repeated key makes ambiguous.
- **`add: true`** (`add_to=` in the library): the call's values are added to `d:<id>`
  rather than replacing it (`added`). Same table, key, source, column and type, else
  refused (`add_mismatch`, saying which differs); a key already recorded sent with the
  same value is no error (rule 3), with another value refused naming the key
  (`already_recorded`); `add` to an id not yet kept records it, with a warning; a key
  recorded earlier that no longer names one row with text refuses the call (`add_stale`).
  Replace stays the default.
- **`type: "number"`**: each value a JSON number or text that is a plain number (`3`,
  `"2.5"`, `"-1e3"`; no grouping, no decimal comma), refused per value otherwise
  (`not_number`); kept in a `number` column, so `xlsx_derive` averages it. `value` is a
  string or a number (ooxml-edit 0.113.0's `orNumber`; the provider sees a string).
- **Near-miss keys with their text**: an unknown key's `like` is now
  `[{"row": "t:Shelf/#4/Ref", "key": "S-04"}]` -- the key as its cell holds it, key cells
  only -- in the result the model reads; the message and summary still name places only.
  `valid_options` stay the rows.
- Requires ooxml-edit 0.113.0. The core unchanged (6,981 online); the definition 411 ->
  487 counted online when loaded (claude-sonnet-5-5, 2026-11-12), every definition
  7,373 -> 7,427 estimated (guard 7,430); not strict.

## 0.1.38 (unreleased) -- values judged from text, kept as a traced dataset

- **New tool** (round 53, R108), deferred in its own group `xlsx_record`:
  `xlsx_record_values` {`doc`, `table`, `key`, `source`, `column`, `id`, `values`:
  [{`key`, `value`, `note`?}]} keeps values the caller judged from a column's text (a
  `notes` column worded many ways) as `d:<id>`: one row per key recorded, in the table's
  row order, columns the key column, `column` and `note`; the key's source its own cell,
  the value's and the note's the source cell of its row (by key where the table has a key
  column, else the cell's address), so `xlsx_read` with `sources`, `xlsx_derive`,
  `xlsx_trace` (to the row judged), a document's `{{d:<id>/<key>/<column>}}` and a table
  sync use it as a derive's dataset; it goes stale when the workbook changes. Refused before
  anything is kept, every problem of the call at once by its place in `values` and the row
  by position: a key no row has (keys matched exactly; the rows whose key is loosely equal
  by ooxml-edit's `loose_key` given in `like` and as `valid_options`), a key twice, a value
  whose source cell is empty (blank or white space), an empty value, a key column where two
  rows share a key, an output `column` named as the key column or `note`. The result:
  `recorded`, `counts` per value, `not_recorded` (rows with source text and no value:
  `count`, the first 50 keys and the `xlsx_read` that gives their key and text), `no_key`
  (source text without a key, by position), `replaced` with a warning when the id held a
  dataset; values not echoed. Library: `Workbook.record_values` (`xlsx_agent.record`,
  `Recorded`, `RecordError`). The core unchanged (6,981 counted online); the definition is
  309 estimated, 411 counted online when loaded (claude-sonnet-5-5, 2026-11-12); every
  definition 7,074 -> 7,373 estimated (guard 7,380); not strict.

## 0.1.37 (unreleased) -- a derive with only `where` keeps the matching rows

- **Changed result.** `xlsx_derive` (and `Workbook.derive`) with `where` alone -- no
  `group_by`, `measures`, `bins`, `pivot`, `pivot_values`, `join` or `fill` -- returned one
  row holding the count of the matching rows (the default measure). It now returns the
  matching rows themselves, every column, in the table's order, as a join's or a fill's
  rows are returned: `sort` and `top` apply, `round` is refused (the values are the cells
  as stored), at most 1,000 rows, and each value's sources are its own cell (by key when
  the table has one). A dataset (`d:`) filtered this way keeps its values' sources. The
  count is `measures: [{fn: count}]` (one row, as before), and `matched` gives it in
  either result. A filter of more than 1,000 rows, or more than 50,000 values, is refused
  naming `top`, a narrower `where`, and that count; a table of more than 1,000,000 values
  is refused with `too_many_cells` (filter a derived dataset, or count). No other result
  changes: with `group_by`, `measures`, `bins` or `pivot` the derive is as it was, and so
  is a derive with neither `where` nor any of them (the count of every row).
- `xlsx_derive`'s description says `where` alone gives the rows and how to count them, and
  no longer lists what the rows can be put through (its parameters say so). Counted online
  6,986 -> 6,981 (claude-sonnet-5-5, 2026-11-11); estimated, `xlsx_derive` 1,292 -> 1,288,
  the core 4,924 -> 4,920, every definition 7,078 -> 7,074 (the guards unchanged).

## 0.1.36 (unreleased) -- the loaded core back within its counted budget

- The loaded core counted 7,010 tokens online with 0.1.35's `is_true`/`is_false`
  (claude-sonnet-5-5, 2026-11-10), past the 7,000 budget. `xlsx_read`'s six opt-in flags
  (`formats`, `formulas`, `comments`, `hyperlinks`, `merges`, `validations`) no longer say
  "Default false.": each adds or lists something, and the tool's description says options
  add them. `markdown` and `cells_only`, which change how cells read, keep it. Counted
  online 7,010 -> 6,986; estimated, `xlsx_read` 698 -> 672, the core 4,950 -> 4,924, every
  definition 7,104 -> 7,078 (the guards 4,925 and 7,080). Descriptions only; no behaviour
  changed.

## 0.1.35 (unreleased) -- filters for a TRUE/FALSE column: is_true and is_false

- **`is_true` and `is_false`** (production round 49, R95): two more filter tests in
  `xlsx_query`'s and `xlsx_derive`'s `where` (and the library's `where`), for a TRUE/FALSE
  column: the rows whose cell is TRUE, or FALSE. They take no value -- written as `blank`
  is (`{"column": "Kept", "op": "is_true"}`; `{"Kept": {"is_true": true}}` in the mapping
  form) -- so a caller whose strict schema offers no boolean value needs none; a blank cell
  is neither (`blank` finds those), and a cell of another type is counted in
  `not_compared` as for any comparing test. On another column type they are refused
  (`wrong_type`) with the tests that type takes. `eq` with `"true"`/`"false"` (or Python's
  `True`/`False` in the library) still matches as before. A value given beside them that
  says the same (`"true"` with `is_true`) or `""` changes nothing, said in the result's
  warnings; one that says the other is refused naming the other test, any other refused
  with "drop value".
- **`eq` without a value names the way out** (R95): `eq` given `null`, or no value, is
  refused once the column's type is known: on a TRUE/FALSE column "use is_true or
  is_false (no value), or eq with value "true" or "false"" (`valid_options`: `is_true`,
  `is_false`), on another "for its empty cells use blank". It was refused before the
  column was read, naming neither. A no-value test given a value says which to drop.
- A JSON `true` as a filter's `value` is still refused by the shared argument check
  ("must be a string": the schema's `value` is a string, as the common strict subset has
  no unions); `is_true`/`is_false` are the form that needs none.
- The two tests are values of `where`'s `op` enum (no other schema change; the names say
  it, and a value given beside them is read as above): `xlsx_query` 518 -> 524 and
  `xlsx_derive` 1,286 -> 1,292 estimated, the core 4,938 -> 4,950, every definition 7,092 ->
  7,104 (the guards 4,940 -> 4,950 and 7,095 -> 7,105). Neither tool is strict: the strict
  set is unchanged.

## 0.1.34 (unreleased) -- a rich-text cell read as a dataset's text field comes back as Markdown

- **A cell's lists and emphasis reach a document as lists and emphasis** (production round
  48, R86). A text value of a dataset -- a derive's rows (`xlsx_derive`, `d:<id>`), or a
  table's rows a document tool reads by `t:` -- whose cell holds more than its characters
  now carries its Markdown beside it (ooxml-edit 0.105.0's `Dataset.markdown`): bold,
  italic and strikethrough runs as `**`, `*` and `~~`; each line that is a list item -- as
  the writer writes them (`•`, a number and `.` or `)`) or a bullet typed in Excel (`◦`,
  `▪`, `-`; `markdown.FIELD_BULLETS`) -- a Markdown item, nested by its indentation; a
  further line of an item after a hard break; a paragraph's lines kept by hard breaks only
  where the cell broke them (`markdown.field_markdown`). docx-agent's
  `word_insert_markdown` writes that one field (`from: d:notes/#3/Body`, or a reference
  standing alone) as list items in the template's list styles, nested. The value itself
  stays the cell's text: a reference inside a sentence, a table cell and a check of
  numbers read it. A cell with no marks and no list line has no Markdown: its text is the
  field, as before. Round trip (a property over made-up Markdown): Markdown -> the
  writer's rich text -> dataset field gives the same Markdown, for what the writer holds
  (`tests/test_field_markdown.py`); end to end into a Word document
  (`tests/test_sources_document.py`).
- Which values: one cell's own -- a table's or a join's rows, a group of one row's `first`
  or `last` -- not a measure over several cells; derived from a dataset, the Markdown its
  source holds. **Worked out only when asked for** (`dataset.FieldMarkdown`, a lazy
  mapping): making the dataset names the cells that could have Markdown (the shared
  strings have a rich item, or the value has a line break or starts like a list item) and
  reads nothing more; the first value asked for reads those cells' strings in one pass per
  sheet (`read.strings.RAW`: a shared string's index, nothing worked out), the shared
  strings' rich runs are read then, and each value's Markdown is worked out on its own,
  once. A cell changed since gives none (the value's text is written). Pickled, every
  value is worked out (a plain `dict`). 431-row table, process CPU, best of 5 (before ->
  after): derive plain 97.5 -> 100.6 ms, list lines 100.5 -> 104.0, rich 116.3 -> 120.6;
  table read 16-17 -> 18 ms; on insert, the first field 10 ms (list lines) or 65 ms (rich:
  the second read of the shared strings and the pass), every field of the 431 52 or 101 ms.

## 0.1.33 (unreleased) -- a sheet read from its compressed entry, never held whole

- **Memory per workbook** (production round 46, lane Z): ooxml-edit 0.99.0 keeps every
  part it has not edited as its compressed ZIP entry, and every pass over a sheet
  (`cells`, `values_only`, `scan`, `used_range`, `merges`, `read`, `find_text`...) now reads
  the sheet from it, inflating a piece at a time (`read.stream.SheetBytes`): a pass holds
  a 64 KB window of the part, never the part. What a pass needs of the whole part before
  it starts (`read.stream._Facts`, kept per part as the plans were) is found by one
  streamed look at open (with the sheet's protection) and kept; a pass from the top counts
  the row index's tags as it goes; a read from a checkpoint inflates from ooxml-common's
  last note before it. So the first pass after open inflates the sheet once (a
  damaged sheet is still refused at open, `damaged`, naming the part). Shared strings are
  streamed too; a part whose compressed data a later read finds damaged is refused as
  `damaged` with the part's name. Results identical to the part held whole for every
  read (`tests/test_streamed_parts.py`). Peak memory and CPU seconds per fresh process on
  the made-up 200,000 x 19 sheet formatted to row 1,048,576 (534 MB of sheet XML, 70 MB
  file; a loaded machine; 0.1.31's reading with every part inflated -> this):
  `cells(values_only=True)` 1,248 -> 118 MB at 76 -> 75 s, `cells()` 1,247 -> 118 MB at
  118 -> 117 s, `merges()` 1,248 -> 113 MB at 6.7 -> 4.1 s, `used_range()` 1,248 -> 118 MB
  at 73 -> 73 s, values + merges + used 1,248 -> 118 MB at 75 -> 63 s, open 1,248 -> 112
  MB at 2.8 -> 4.1 s (the sheet is looked at once there now, for what a pass needs).
  openpyxl read-only on the same: 133 MB, 139 s. An edit still parses the whole sheet
  (one `set_cells` on a 200,000-row sheet without style-only rows: 5.6 GB either way).
- No tool definition changed.

## 0.1.32 (unreleased) -- a rule's formula after inserting, deleting or moving columns

- **A data validation's or conditional format's formula is rewritten as Excel rewrites
  it** (round 46, found by the `rearrange_columns` oracle): for each part the rule's cells
  move as, the formula written for the part's first cell is rewritten and the part's other
  cells read relative to it -- the rule is no longer cut cell by cell where a relative
  reference would cross the change. Measured in Excel for Mac on eight cases
  (`tests/golden/structure/set8.json`): a format over C3:D6 reading `C3>A3`, with A moved
  before F, reads `B3>E3` and `C3>F3` (it read `C3>A3` on the second column); with B moved
  before A, A before C, F before A, B inserted or B deleted likewise (deleting B kept the
  second column's part, which was dropped). The rearrangement property test now holds a
  two-column format to this; the oracle's three-move cycle agrees with Excel.
## 0.1.31 (unreleased) -- large formatted sheets read the short way; banners and merged data cells

- **Large sheets** (production round 46, R73; `xlsx_agent.read.stream`): a row that holds
  only styles (style-only `<c r s/>` cells, or a styled empty row: a sheet formatted to row
  1,048,576) is read from the part's bytes instead of parsed, by template when it repeats
  but for its number; a pass that counts values never types a cell with nothing in it.
  `wb.cells(sheet, values_only=True)` gives only the cells with a value or formula.
  `wb.cells()` read to the end also keeps the sheet's scan, so `used_range()` and
  `merges()` after it make no pass. `wb.merges(sheet, within=None)` reads the merges
  without a pass over the cells (the part's header and what follows `sheetData`), and
  `within` keeps those overlapping a range. Results identical to before for every call
  (`tests/test_skim.py`, generated sheets, long way against short). Measured on a
  made-up 200,000 x 19 sheet with 19 style-only cells in every row down to 1,048,576 (534
  MB of sheet XML), CPU seconds per fresh process on a heavily loaded machine (before ->
  after): `cells()` 190 -> 119, `cells(values_only=True)` 68, `merges()` 174 -> 5,
  `merges(within)` 5, `used_range()` 155 -> 61; peak memory unchanged (about 1.25 GB, the
  package's own copy of the part).
- **Regions** (R74; `xlsx_agent.read.regions`): a merged banner over a header row is the
  region's `title` (a caption at its own cell); a merged area of one column in a region's
  data rows fills each of its rows in the region's reading (`FilledSheet`) and is flagged
  `merged_cells_filled`. Other merged areas at the header stay `merged_header`.
- No tool definition changed.

## 0.1.30 (unreleased) -- rearranging columns fixed; a table's columns reordered

- **`rearrange_columns` puts columns that are not next to each other where they were asked
  to go** (production round 46, R70): `{"C": "A", "A": "C"}` gave c, a, b and `["K", "I"]`
  put I at J, while the result reported the swap. Each listed column now takes the place of
  the listed column as many from the left, the others staying; the call makes the fewest
  Cut + "Insert Cut Cells" moves (the longest run of columns already in order stays, each
  other column, with its neighbours in the order when they stand together, is placed before
  the next column that stays), and the result's `columns` is read from the steps made
  (every listed column, and every other column whose letters changed), checked against the
  order before the step closes. Held to a pure model on random sheets, orders, mappings and
  drops (cells, formulas in cells, on other sheets, in names, rules and chart series,
  merged areas, widths); Excel makes the same of the same moves (oracle).
- **A table's columns are reordered as Excel's drag of a table column does** (R75):
  `rearrange_columns` on columns of a table moves them within the table's rows (Cut of the
  table column's cells and "Insert Cut Cells", measured in Excel for Mac 16.106 on 25 made-up
  cases, `tests/golden/table_columns.json`): the table keeps its name, range, style, totals
  row and calculated columns, each column its id, name and formulas; the filter's criteria
  follow their columns (a moved column's own go, as in Excel), the sort state's keys too (a
  key on a moved column goes); references follow the table's cells (a whole column, or a
  range reaching past the table's rows, stays, except as Excel trims one in the columns the
  cut cells were taken from and put before); rules, hyperlinks and notes follow their cells,
  and a moved column takes the rules covering its new neighbour's data rows and a data
  format as Excel does. Column widths and the cells above and below the table stay (the
  result says so). An order that would move a column into or out of a table is refused
  (`table_move`, naming the table and its columns); `move_columns` still refuses whole
  columns of a table, and now says to use `rearrange_columns`.
- **`reshaped`**: every insert, delete or move report (`Restructured`) and the
  rearrangement's result list where a range now covers other cells than it did, moved (a
  move whose block passed one of its ends: `SUM(A1:C1)` with C put first is `SUM(B1:C1)`,
  as in Excel), at most 50 with `reshaped_count` all; `as_dict` carries them only when there
  are any. No tool definition changed.
## 0.1.29 (unreleased) -- unlocked cells of protected sheets, dates and times

- **Protected sheets** (production round 46, R71; `xlsx_agent.edit.protection`): a
  protected sheet's unlocked cells are written by `set_cells`, `write_table` and
  `append_rows`, as Excel lets them be typed into, and its `sheetProtection` -- hash,
  salt, spin count, options -- is never touched; a locked cell is refused (`protected`),
  every one named, with the sheet's unlocked cells listed and the way out. A cell is
  unlocked by its own format's `<protection locked="0"/>`, else by its row's
  (`customFormat`) or its column's format; `applyProtection` and the cell style it is
  based on change nothing. No override: a locked cell needs the sheet unprotected. The
  other calls follow the protection's options as Excel does: notes by `objects` (left out
  is allowed), rows and columns inserted by `insertRows`/`insertColumns`, deleted by
  `deleteRows`/`deleteColumns` and only when every cell of them is unlocked (naming the
  first locked one); no table made or grown, nothing merged, nothing moved (each refusal
  saying so); formatting as before by `formatCells`/`formatColumns`/`formatRows`. A date,
  time or line break gives an unlocked cell its format there, as Excel did on a sheet that
  allows no formatting. Measured, Excel for Mac 16.106, 2026-11-09, through its object
  model on made-up sheets protected with Excel's defaults and with every option allowed:
  values, formulas, clearing, bold, number formats, notes, hyperlinks, merges, inserting
  and deleting rows, columns and cells, tables made, grown and resized. Oracle: a
  protected sheet written in its unlocked cells opens unprompted, and Excel's re-save
  keeps the values, the protection and its hash.
- **Dates and times** (production round 46, R72; `xlsx_agent.edit.cells`): `set_cells`,
  `write_table` and `append_rows` take a date and time (a Python `datetime`, `{"date":
  dt}`, `{"date": "2026-01-05 14:30"}`, ISO with `T`, or the locale's date order with a
  clock) and a time of day alone (`time`, `{"date": "14:30"}`), written as the serials
  Excel stores when they are typed, in either date system, kept to the millisecond and
  rounded half up as Excel rounds; a midnight `datetime` is its date; a time zone and a
  duration (`timedelta`, an hour past 23) are refused with the way out. A General cell
  and the built-in formats Excel replaces get Excel's format: `m/d/yyyy h:mm` (22) for a
  date and time, `h:mm` (20) or `h:mm:ss` (21) for a time, listed in the result's new
  `time_format`; a date format keeps a date and time (its day shown), a time format a
  time; a number format, text, a time-only code for a date and time, or a day-showing
  custom code for a time refuses unless `format` is given, which is checked against the
  value and honoured. `write_table` and `append_rows` give such cells Excel's format
  instead, through `set_cells` itself (`typed`), so protection and policy are asked once.
  Measured, Excel for Mac 16.106, 2026-11-09: 23 texts typed into 33 formats, 1900 and
  1904. Excel gives text typed with a fraction of a second `mm:ss.0` (47), hiding hour and
  day; 22/21 are given here, the fraction kept in the value. Tool `xlsx_set_cells`' `date`
  says so: 525 -> 535 estimated, every definition 7,082 -> 7,092 (guard 7,085 -> 7,095),
  the core unchanged.

## 0.1.28 (unreleased) -- sheet names with outer spaces, column widths read, Windows defaults

- **A sheet's name is taken exactly, spaces too** (production round 46, R69): a sheet called
  `Stock ` (or ` Stock`) is reached by every call that takes a sheet or an address --
  `rename_sheet`, `delete_sheet`, `clear_sheet`, `set_sheet_state`, `sheet_referents`, the
  row and column edits, `merge`/`unmerge`, `set_comment(s)`/`remove_comment`,
  `freeze_panes`, `set_gridlines`, `protect_sheet`, `set_autofilter`/`clear_autofilter`,
  `hide_*`/`show_*`, `write_table`, `append_rows`, the reads -- bare (`"Stock "`) and as an
  address writes it (`"'Stock '!A1"`); before, the bare name lost its spaces and the call
  said "no sheet". Measured (Excel for Mac 16.106, 2026-11-09): Excel keeps leading and
  trailing spaces, and `Stock` and `Stock ` are two sheets of one workbook. One rule for
  every lookup (`xlsx_agent.formula.sheets.pick_sheet`): the name as given (as Excel
  compares names), else the one sheet equal to it with outer spaces aside (rule 1); two such
  sheets are refused naming both (rule 2). `tests/test_sheet_spaces.py` sweeps every call
  against three spaced names beside their twin `Stock`.
- **`wb.column_widths("Stock!A:H")`** (R76; `xlsx_agent.read.widths`): each column's width
  as Excel's Column Width shows it -- the unit `set_column_widths` takes -- with the stored
  width or `default` (the sheet's), and `hidden`; also one column (`Stock!C`), a range's
  columns, or a sheet alone (up to its last used or sized column). Measured in Excel under
  four default fonts: a stored `w` shows as `(round(w * digit) - 5) / digit`; the default is
  `defaultColWidth` so shown, else `baseColWidth` (8 when not given); a hidden column keeps
  its width. `limit` (256, up to 16,384) with `more` and `next` (rule 4).
- **`Workbook.new()` is Excel for Windows' new workbook** (round 46 decision): Aptos Narrow
  11, `defaultRowHeight="15" x14ac:dyDescent="0.25"`, no `baseColWidth`; widths given and
  fitted count in the 11 pt default. Excel for Mac opens it unprompted; its re-save keeps
  the font, the row height and the widths (writing its own descent and base 10 with the same
  8-character default).
- `set_autofilter`'s docstring says each call sets every column's criteria of its range or
  table: pass the columns to filter together.
- Works with ooxml-edit 0.97 and with 0.99's stricter `column_index` (R77) alike: the
  address parser counts a column past `XFD` itself and refuses it in its own words.

## 0.1.27 (unreleased) -- notes on cells, document properties

- **Notes** (production round 44, R57; `xlsx_agent.edit.notes`): `wb.set_comment(cell, text,
  author=None)`, `wb.set_comments({cell: text, ...}, author=None)` (many in one step) and
  `wb.remove_comment(cell or range)` -- Excel's notes (legacy comments) as Excel for Mac
  16.106 wrote its own (measured 2026-11-09 through its object model, on made-up sheets):
  the comments part (`xl/commentsN.xml`, an `Override`), the VML drawing
  (`xl/drawings/vmlDrawingN.vml`, the `vml` `Default`), both related from the sheet, the
  sheet's `legacyDrawing`; comments in reading order with `shapeId="0"`, the text one run
  in Excel's note font (bold Tahoma 10, black); one hidden 104 x 69 pt shape per note in
  Excel's note colours, its id block (`o:idmap`) and ids as Excel numbers them (the highest
  plus one, even after a deletion), and the shape placed and anchored where Excel put it
  -- 15 pt right of the cell, 10 pt above it (2 pt below the top in row 1), hidden rows and
  columns taking no room, to the cell's left in the last column and lifted in the last row:
  every margin and `x:Anchor` equal to Excel's on default, wide, narrow, tall and hidden
  lines and the sheet's edges. Text as an ST_Xstring (`_xHHHH_`, as cells). Replacing keeps
  the shape, `author=None` keeps the author (a new note's is empty); a note already so is
  `changed` false; removing the last note takes the parts, relationships and
  `legacyDrawing` away, as Excel did; authors no note names are dropped. A comment another
  program wrote without a shape, which Excel dropped on saving (measured), is given one on
  the sheets written (`shaped`). A cell holding a threaded comment is refused
  (`threaded_comment`) by both calls; `Workbook.comments` marks such comments `threaded`.
  Inserting, deleting and moving rows and columns move new notes like any (lane M's
  rewrite). The host's write policy and sheet protection guard them. Oracle: notes
  written, replaced and removed, over hidden lines, beside a threaded comment, an
  unshaped comment shaped, moved with rows, all removed: each opens unprompted and Excel's
  re-save keeps every note, author and anchor.
- **Document properties** (production round 44, R62; `xlsx_agent.edit.properties`, on
  ooxml-edit 0.96.0's shared `ooxml_edit.properties`, which docx-agent and pptx-agent can
  move onto): `wb.properties()` (`core` by name, `custom` with value and type) and
  `wb.set_properties(title=..., creator=..., custom={"Run": 42, "Old": None})`, one step,
  `None` removing, every problem listed (`bad_property`), already so `changed` false;
  redacted workbooks read redacted. The modified date is never changed unless set: a save
  writes `docProps/core.xml` as it is. Excel, measured, sets `modified` and
  `lastModifiedBy` on every save; its Comments is `description`, Author `creator`, and
  Manager and Company are extended properties (not set here). Oracle: Excel reads the core
  properties written and keeps the custom ones with their types.
- `ooxml-edit>=0.96.0` (the shared properties).
## 0.1.26 (unreleased) -- AutoFilters, hidden rows and columns, pivot refresh on open

- **AutoFilters** (production round 44, lane A, R55): `wb.set_autofilter(target, ref=None,
  criteria={column: values}, hide=True)` and `wb.clear_autofilter(target, keep=False)`
  (`xlsx_agent.edit.filters`). A sheet's filter (one per sheet: `"Stock"` with `ref`, or
  `"Stock!A1:F8"`) or a table's own (`"t:Orders"`); value lists by header text or column
  letters, `None` for blank cells. Written as Excel for Mac 16.106 wrote the same filters
  (measured through its object model, 2026-11-08): `autoFilter` with `filterColumn`/`filters`
  (values sorted as text, `blank="1"`), `sheetPr filterMode="1"` while there are criteria,
  the hidden `_xlnm._FilterDatabase` name local to the sheet; a table's filter in its part,
  with no name nor `filterMode`. Matching as Excel's: text without regard to case, a number
  by its shown text in the workbook's locale, a formula by its cached value. **Excel does not
  apply a saved filter when it opens a file** (measured, sheet and table filters), so the rows
  a filter excludes are hidden here and the result says so (`hidden_by: "xlsx-agent"`); the
  range's other rows are shown, rows hidden by hand among them, as Excel shows them.
  Refused: a date, boolean or error cell in a filtered column (`filter_unmeasured`: Excel's
  text for them is the region's and language's, not measured), a formula column once any cell
  was written or the file asks to be recalculated (`filter_formulas`); `hide=False` writes the
  criteria and leaves hiding to Excel. Turning a filter off shows the range's rows and drops
  `autoFilter` and `filterMode` (the name stays, as Excel leaves it); `keep=True` is Excel's
  Clear. Hiding or showing rows asks for a recalculation on open when a `SUBTOTAL`,
  `AGGREGATE` or table totals row could read them.
- **Rows and columns hidden by hand**: `wb.hide_rows(sheet, rows)`, `show_rows`,
  `hide_columns(sheet, columns)`, `show_columns` (`5`, `"5:7"`, `"C:D"` or lists); a row made
  for the flag is removed again when shown, a column keeps no width hiding gave it.
- **Pivot caches refreshed on open, opt-in** (R61): `wb.refresh_pivots_on_load(True|False,
  pivots=None)` (`xlsx_agent.edit.pivots`) sets or takes away `refreshOnLoad` on the cache
  definitions (all, or those of the pivot tables or cache ids named) as a targeted edit of
  the part's bytes: every other byte is kept. Measured: Excel for Mac kept the flag but did
  **not** refresh the pivot on open (object-model open, Launch Services open, 8 s waited,
  records left out); a refresh by hand did. Excel for Windows not measured.
- New edit codes: `filter_range`, `filter_column`, `filter_table`, `filter_unmeasured`,
  `filter_formulas`, `no_pivot`, `pivot_part`. No agent tool (the core is at its budget).
  The oracle's `Session.operate` takes another script (`tools/excel_filter.applescript`).

## 0.1.25 (unreleased) -- Aptos Narrow fitted, one sheet-name rule, dates into General cells

- **Fitted widths in Aptos Narrow**, Excel's default body face (production round 44, wave
  2): a fit refused it (`unmeasured_font`). It is measured now with its own advance widths,
  which ooxml-common 0.42.0 adds (`own_metrics`, generated from the face Office installs,
  as Aptos's are; no font file anywhere). Fonts are looked up with `own_metrics`, the very
  face's widths: Calibri Light and Aptos Light, which the renderers measure with a near
  face's widths, now refuse a fit instead of being fitted 1.3% or more off. A workbook
  whose default font has no widths at all (Rockwell) refuses a column width
  (`unmeasured_font`: the width's unit, its widest digit, is unknown) where it failed with
  an `AssertionError`.
- **The fit's padding is the cell font's** (`layout.fit_padding`): 5 px, and 2 more for
  every 4 px of the font's own widest digit past the first -- 7 for Calibri, Aptos and
  Aptos Narrow at 9 to 14 points, as before; 5 at 6 to 8 points, 9 at 18 to 24 (Calibri),
  11 at 28, 13 at 36. Measured (Excel for Mac 16.106, 2026-11-09): Calibri and Aptos at
  6 to 36 points in Calibri 11 and Aptos 11 workbooks, 578 columns, all exact (were 2 to
  6 px off below 9 and above 16 points); Aptos Narrow regular at 8 to 24 points in Aptos
  Narrow 11 and 12 workbooks, and bold Aptos Narrow, Aptos and Calibri at 9 to 18 points:
  exact but for a word with accented letters (1 px) and Aptos Narrow bold 12, which Excel
  measures unrounded (3 px on "Stock level by warehouse", 14 px on 40 letters).
- **`Workbook.new()` names sheets by the measured rules** that `add_sheet` and
  `rename_sheet` apply (`edit.sheets.name_problems`, now with `taken` for a workbook not
  made yet): control characters and text reading as an `_xHHHH_` escape refused, names
  compared as Excel compares them (`Ａ1` is `A1`), a lone space and `History` taken.
  `blank.sheet_name_problems` keeps its name and calls it.
- **A date into a General cell gets the short date** (`set_cells`, and so the tool): a new
  cell, a General one, or one of a built-in format Excel replaces for a typed date --
  currency and accounting (5-8, 44), percentages (9, 10), scientific (11, 48), fractions
  (12, 13), times (18-21, 45-47) -- is given `numFmtId` 14, the rest of its format kept,
  and listed in the result's `short_date`; a number format (1-4, 37-40), text (49) or a
  custom code that shows no day is still refused, saying that the cell would show the
  date's serial number. Measured: "2026-01-05" and "1/5/2026" typed into cells of 46
  formats (Excel for Mac 16.106, 2026-11-09). `xlsx_set_cells`' description says so:
  519 -> 525 estimated tokens (deferred group; the core unchanged at 4,938; every
  definition 7,076 -> 7,082).
- Needs ooxml-common 0.42.0 (`own_metrics`, Aptos Narrow's table).

## 0.1.24 (unreleased) -- edits on large sheets pay for what they touch

- **Each edit step pays for what it touched** (production round 44, lane P: on a sheet of
  50,000 rows by 4 columns with 5,000 formulas, writing one cell took 12 s, every step
  10-36 s). Nothing changes what is written: the bytes after every step, and after undo,
  are those 0.1.23 writes (compared on the test workbooks and the large sheet).
  - The step's structure check (`check_structure(rows=)`) reads, of a sheet whose cells
    alone were written, the cells of the rows written and of its tables' header rows;
    every row is still checked as a row, the `dimension` against the cells read. A sheet
    changed otherwise (formatting, layout, rows and columns) is checked whole, from the
    tree the writer holds, in one in-line pass. `wb.validate()` stays the whole check
    (and is 3-4x faster); an issue in a row a step did not write is validate's to find.
  - The guards read merges, array formulas and validation rules from the sheet's tree
    (`Workbook._layout`), and `write_table`/`append_rows` a block's cells from it
    (`xlsx_agent.edit.content`), typing only the cells inside the block: no step streams
    the sheet to type its values. A sheet's protection is read from its tree once parsed.
  - The parts a step changed come from the history's own states (two fewer copies of
    every edited part per step); the save's read-back types only the cells written.
  - Formulas found directly when rows or columns move (`restructure._formula_cells`).
  - Measured (best of 3, CPU s, before -> after, this machine; `tools/bench_edits.py`):
    one cell 12.2 -> 1.5 (the next steps about 0.5 each), 1,000 cells 13.1 -> 1.4,
    append 1,000 rows 32.7 -> 2.6, write_table 1,000 rows 10.9 -> 1.6, format a column
    12.3 -> 3.4, insert/delete/move rows 10.1-10.7 -> 3.2-3.3, five one-cell steps
    51.5 -> 3.4, `validate()` 5.4 -> 1.6, save 7.4 -> 2.8; undo 0.14, `to_bytes` 0.3
    unchanged; peak memory unchanged (280-340 MB, the parsed sheet).
  - With ooxml-edit 0.95.1 (its PR #112: the shared strings' index no longer counts the
    table at every new string, columns looked up, the dimension measured in line); this
    version works with 0.95.0, more slowly where strings are added.

## 0.1.23 (unreleased) -- formatting and layout from code

- **`wb.format(target, font=, fill=, border=, alignment=, number_format=, protection=,
  like=, style=)`** (production round 44, R53; E7): cells, whole columns or whole rows
  formatted in one step (`xlsx_agent.edit.format`). Only what is asked changes (bold keeps
  the fill, the number format, the borders); a font, fill, border, number format or cell
  format equal to one the workbook has is reused, never copied per cell. What is written is
  what Excel writes (measured, Excel for Mac 16.106, Excel formatting cells itself): a
  font's parts in Excel's order, a solid fill with `bgColor indexed="64"`, a border's
  automatic colour `indexed="64"`, a code that is a built-in format's by its id (`0.00` is
  2), an indent making a `general` cell `left`, and each `apply*` flag `1` exactly where
  that part differs from the cell style the format is based on. `style="Heading 1"` applies
  a named cell style of the workbook as Excel does (measured on five styles: the parts the
  style includes are its, the others the cell's), a built-in one also by its English name
  (a Dutch Excel saves it as `Kop 1`); `like="Stock!D2"` gives the cells another cell's
  whole format, from any sheet. Whole columns and rows as Excel formats them (measured: a
  column's style, a row's `customFormat`, each cell held, none made).
- **`wb.set_column_widths(target, width | "fit" | None)`** (`xlsx_agent.edit.layout`): a
  width in characters stored as Excel stores one typed in (measured: 12 is
  `12.83203125`), and `"fit"`: Excel's AutoFit, measured on 258 columns -- each character's
  advance width at the font's size rounded to whole pixels, one more pixel per five widest
  digits past fifteen, 7 px of padding, over the default font's widest digit
  (`xlsx_agent.edit.fit`). Exact on every probe column in Calibri, Arial, Times New Roman,
  Courier New, Cambria and Aptos at 10 to 16 points; 2 px (a third of a character) off at
  8 and 20 points. A font without measured widths refuses the fit (`unmeasured_font`:
  Aptos Narrow measured 15% narrower than Aptos's widths); cells not measured (merged,
  wrapped, dates, booleans...) are listed apart. **`wb.set_row_heights`** (points, or
  `None`), **`wb.freeze_panes(sheet, rows=, columns=, at=)`** and **`wb.set_gridlines`**
  as Excel writes them (measured), **`wb.protect_sheet(sheet, password=)`** and
  **`wb.unprotect_sheet`**: Excel's `sheetProtection` defaults, a password hashed as Excel
  hashes it (SHA-512, a 16-byte salt, 100,000 rounds: the hash Excel wrote is the one
  computed here, and Excel unprotected a sheet protected here with its password).
- **On a protected sheet, as Excel allows** (measured, Excel for Mac 16.106, AppleScript
  on a sheet protected with Excel's defaults and on one with `formatCells`,
  `formatColumns` and `formatRows` `0`): `freeze_panes` and `set_gridlines` always;
  `format` only where `formatCells="0"` (whole columns and rows also need `formatColumns`
  / `formatRows`), widths only where `formatColumns="0"`, heights only where
  `formatRows="0"` -- with the defaults Excel refused bold and left widths and heights as
  they were. Anything else on a protected sheet is refused (`protected`).
- A column given a style on a sheet without `sheetFormatPr` gets Excel for Mac's default
  width there (`baseColWidth` 10: `10.83203125` with Calibri 11; measured on Mac, Excel
  for Windows not measured); with `sheetFormatPr`, its `defaultColWidth`, else
  `baseColWidth` (default 8).
- Each call is one step, undone to the bytes before it, refused before anything changes
  with every problem listed and what would work (`bad_format`, `bad_target`,
  `no_cell_style`, `too_many_cells`, `unmeasured_font`, `wrong_password`, `protected`,
  `not_writable`); something already so is `changed: 0` with a note. Formatting writes no
  value: the calculation status is kept.
- **`xlsx_format`**, the deferred `xlsx_format` group's one tool (the `edit` role's): the
  formats, `width` or `fit`, `height`, `freeze` and `gridlines` in one call, flat; not
  strict (the strict set stays `xlsx_set_cells`). 499 estimated; every definition 6,578 ->
  about 7,077 (guard 7,080); the core unchanged. Protection is the host's only: no password
  in a tool call.
- Oracle (Excel for Mac 16.106): the shop stock list plain, `r`-less, with inline strings
  and with a table, and a stock list with four named styles applied, each formatted with
  every option, a fitted and a given width, a row height, frozen panes, gridlines off and a
  password: 5 of 5 open without a repair, and Excel's re-save keeps every cell's format,
  the widths, the height, the panes, the gridlines and the password's hash.
- Needs ooxml-edit 0.95.0 (`Worksheet.set_style`, `set_row_height`, `set_row_style`,
  `cells_in`; `Styles.add_format`).

## 0.1.22 (unreleased) -- inserting, deleting and moving rows and columns

- `Workbook.insert_rows`, `insert_columns`, `delete_rows`, `delete_columns`, `move_rows`,
  `move_columns` (round 44, lane M; R52's `delete_rows`): Excel's own operations, one undoable
  step each, every dependent rewritten as measured from Excel for Mac -- formulas on every
  sheet (shared groups kept where they still read alike), defined names, print areas and
  titles, tables (new columns, calculated columns filled, totals rows), merges, data
  validations and conditional formats (split where their cells' formulas part, inherited by
  inserted lines), hyperlinks, comments and their notes, filters, frozen panes, page breaks,
  column widths and row heights, chart series, pivot cache sources, drawing anchors. What
  Excel refuses is refused alike, what is not measured is refused (`not_measured`); new
  `EditError` codes `bad_position`, `array_split`, `off_grid`, `table_header_row`,
  `table_move`, `table_rows`, `merge_split`, `pivot_table`, `not_measured`. The roadmap's
  non-goal is lifted (user, 2026-11-08); what was measured is a table in ROADMAP.md.
- `Workbook.rearrange_columns(sheet, order or mapping, drop=[...])` (R59): deletes and moves
  composed in one step.
- Tests: 108 operations recorded from Excel (`tests/golden/structure`) replayed offline
  (`tests/test_structure.py`); `pytest -m oracle tests/test_structure_oracle.py` asks Excel
  again and opens each result. The oracle drives Excel's own structural edits
  (`Session.operate`, `tools/excel_structure.applescript`). No tool added; host API only.

## 0.1.21 (unreleased) -- sheets, merged cells, text XML cannot carry

- **Sheets** (production round 44, R52; E5): `wb.add_sheet(name, index)`,
  `wb.rename_sheet(sheet, name)`, `wb.delete_sheet(sheet, force=False)`,
  `wb.clear_sheet(sheet, force=False)`, `wb.set_sheet_state(sheet, "visible" | "hidden" |
  "veryHidden")` and `wb.sheet_referents(sheet)` (`xlsx_agent.edit.sheets`): each one
  undoable step, refused before anything changes, as Excel does it (measured, Excel for Mac
  16.106). A rename rewrites every formula, defined name, conditional format and data
  validation (the `x14` ones too), chart series and title (`c:f`), pivot cache source and
  table formula that names the sheet (`rewritten`, by kind and address); a hyperlink's
  location, which Excel leaves, is listed (`not_rewritten`), and a sheet's name inside a
  string is no reference. A delete is refused while anything refers to the sheet
  (`referred`, `SheetError.referents` by address); `force` deletes it as Excel does: each
  reference `#REF!`, a 3-D run ending at it shrunk inward, the names local to it gone, the
  active tab moved. `clear_sheet` is Excel's Clear All on every cell -- cells, row and
  column formats, merges, rules, validations, comments, hyperlinks, tables and pivot tables
  go; widths, custom heights, views, print settings, drawings and every reference to the
  sheet stay -- the way to regenerate a sheet (delete + add breaks every reference).
  Hiding the active sheet moves the active tab right, else left; the last visible sheet is
  never hidden. Names as Excel takes them (1-31 characters, none of `: \ / ? * [ ]`, no
  `'` at an end, unique as Excel compares names); control characters refused. A locked
  structure, a protected sheet (clear) and the host's policy (the sheet covered whole)
  refuse.
- **`xlsx_manage_sheets`** (deferred, `xlsx_edit`; non-strict): `action` add, rename,
  clear, delete (refused with `details.referents`, or `force`), hide, unhide; a no-op is
  `changed: false`; withheld sheets neither reached nor named. 280 estimated tokens (about
  414 counted); the core unchanged.
- **Merged cells** (R56): `wb.merge(range, drop=False)` gives every cell the first cell's
  format, refused while other cells hold content (each listed) unless `drop`, which drops
  them as Excel does (the first value moved into an empty first cell); an overlap with a
  merge (with the union to merge), a table or an array formula is refused.
  `wb.unmerge(range, fill=None | "anchor")`: every merge the range overlaps.
- **Text XML cannot carry** (R63b): `set_cells` writes control characters, a carriage
  return and text that reads as an escape (`_x0041_`) as Excel writes them, `_xHHHH_`
  (`_x005F_x0041_`), in shared and inline strings, rich text and formulas, and names those
  cells (`escaped`); before, it raised lxml's `ValueError`. A formula's string result
  (`t="str"`) and its text are read decoded.
- `xlsx_agent.formula.sheets`: sheet names in references renamed and deleted, structured
  references to a removed table, names folded as Excel compares them.

## 0.1.20 (unreleased) -- new workbooks, tables written, rows appended

- **`Workbook.new()`** (production round 44, R51): a new workbook as Excel makes one, its
  nine parts measured from what Excel for Mac 16.106 writes for a new workbook
  (`xlsx_agent.edit.blank`); `sheets`, `author`, `title`. **`Workbook.from_tables({"Stock":
  {"columns": [...], "rows": [...], "table": True}})`**: a sheet per entry, written by
  `write_table` at A1, in one step.
- **`wb.write_table(sheet, origin, headers, rows, as_table=False|name, style=,
  overwrite=)`** (R54, E4): a block with `set_cells`' values, returning the range written;
  `as_table` makes a real Excel table (its AutoFilter, the workbook's default style banded
  by rows), its part as Excel writes it and its name checked by Excel's rules (measured).
  Refused before anything changes, every problem listed: cells holding values (unless
  `overwrite`), merges, other tables, a bad table name (with one that would do) or style.
- **`wb.append_rows(target, rows)`** (R54): to a table (`t:Orders`: it grows, calculated
  columns filled, the format above each new cell, a totals row moved below unless something
  refers to it by address), or below the last row holding a value in a sheet's or region's
  columns (a formatted empty row does not count).
- A date written by these into a cell that shows no date gets the short date (`numFmtId`
  14), as Excel formats a typed date (measured). A workbook without a shared-string table
  gets one with its first text.
- Tool **`xlsx_write_table`** in the deferred `xlsx_edit` group (`at` a cell, or `t:<table>`
  to append; `headers`, `rows` of typed cells, `from: d:<id>`, `table`, `name`, `style`,
  `overwrite`), non-strict: the core unchanged (4,938 estimated), every definition 5,909 ->
  6,298. The shared `new_document`'s xlsx handler is `xlsx_agent.tools.NEW_DOCUMENT`, which
  an application adds (in the core it would cost 225 estimated tokens, past the budget).
- New edit codes: `not_empty`, `table_overlap`, `bad_table_name`, `bad_table_style`,
  `totals_referenced`. Oracle (`tests/test_oracle_tables.py`): 8 of 8 open without a repair.

## 0.1.19 (unreleased) -- the length of a text in a page

- **`text_chars`** (production round 41, R45) on `xlsx_read` and `xlsx_query`, of a table, a
  sheet's cells or a dataset: the characters a cell's text (a value, a formula, a comment,
  a link) may have in a page before it is cut, by default 2,000 as before (a read of one
  cell: as far as the page holds, unless `text_chars` is given). `max_text_chars` and
  `text_length` are read as it, with a warning. A longer `text_chars` gives fewer cells a
  page, never a bigger one: pages keep `max_chars`/`Limits.max_result_chars` and page with
  `next_cursor` as before.
- **`cut.text` gives the call for the rest** (rule 4): besides `count` and `first`, the
  `longest` cut text's full length and `call`, the call's own arguments (the same page, its
  cursor if any) with `text_chars` that long -- and without a `max_chars` too small for it
  -- which gives every text of the page in full, paged. A text longer than a page holds is
  cut to the page in any read, and a warning says so. A cut cell keeps its full `length`
  (`f_length`, a comment's `length`, `url_length`). A dataset read's `cut.text` and
  `xlsx_derive`'s were a count: they are now this object, `xlsx_derive`'s `call` the
  `xlsx_read` of the new dataset.
- Definitions: `xlsx_read` 690 -> 713 estimated, `xlsx_query` 513 -> 537, the core 4,924 ->
  4,972, every definition 5,896 -> 5,943: counted online 7,024, past the 7,000 budget. So
  `xlsx_query`'s description no longer says "A filter on a column of another type is
  refused, naming the type." (the refusal says so itself, with the tests the type takes):
  `xlsx_query` 537 -> 518, the core 4,972 -> 4,953 (about 6,997 online at the counted
  ratio), every definition 5,943 -> 5,924; counted online 7,006. So `xlsx_read`'s `target`
  no longer says "held_by names them (null: cells read as themselves)" (the result's
  `held_by`, the first such read's warning and `cells_only` say it): `xlsx_read` 713 -> 698,
  the core 4,953 -> 4,938 (about 6,985 online), every definition 5,924 -> 5,909. **The
  online count must be checked again**
  (`test_tools_online.py`, budget 7,000). Neither tool is strict. `xlsx_trace` is unchanged
  (its values are always whole).

## 0.1.18 (unreleased) -- key sets on datasets, any of a list, loose text

- **Key sets on datasets** (production round 40, R42): `d:by_region/{South,North}/total`
  names the rows of its keys in its order, as a table's key set does, in `xlsx_read`
  (paged, `columns`), `xlsx_trace` and `DatasetTable.read`/`select` (`DatasetSelection.order`,
  `positions`). Keys are looked up as a table's are (`KeyIndex`): a missing key names its
  place in the set and the rows like it by position, a shared key the rows by position. A
  dataset's key column is its own when a derive grouped it by one column; otherwise
  `xlsx_read`'s `key` names one (`d:by_rep/{Ann,Bob}` with `key: "Rep"`), and without it the
  read is refused (`no_key_column`) with the columns that can be the key as `valid_options`
  and the call that works in the message and `details.call`. A `key` given for a dataset
  address with no row by key changes nothing and says so. `no_key_set` is no longer raised.
- **Any of a list, and loose text** (R43): the filters' `contains_any` (text holding any of
  `values`, case ignored as `contains`; `contains` given `values` is read as it, said in the
  warnings) and a filter's `loose: true`: `eq`, `in`, `contains` and `contains_any` on a
  text or list column compare both sides with every white space character dropped
  (`str.isspace`, plus U+200B and U+FEFF) and Unicode's full case folding
  (`xlsx_agent.query.loose_text`); accents and punctuation still count. The result's
  `loosened` counts, per column, the matching rows that match only loosely, with their
  first addresses; `loose` where it loosens nothing says so. A query that matches no row
  but would with `loose` says how many and which filters. In `xlsx_query` (tables and
  datasets) and `xlsx_derive`'s `where` alike (`Derived.loosened`, `Derived.notes`).
  `xlsx_query` 473 -> 513 and `xlsx_derive` 1,245 -> 1,286 estimated; the core 4,844 ->
  4,924, every definition 5,815 -> 5,896 (guards 4,925 and 5,900). Neither tool is strict.

## 0.1.17 (unreleased) -- a workbook's values for a check of numbers

- **Numbers in text no value holds** (production round 36, R28; ooxml-edit 0.84.0): the
  xlsx format lists every Excel table and every declared table as a value source
  (`DocumentFormat.value_sources`, `xlsx_agent.tools.docformat.value_sources`), so a
  deck's or document's `check` with `include: ["numbers"]` compares its text with the
  values of every open workbook's tables, read as `from: "t:..."` reads them.
- A table's dataset says each column's number format (`Dataset.formats`, from the cells
  read: the one code a column's numbers and percentages are shown in, `None` for General
  or several), so `2.649` shown `0.00` matches a text's `2.65` and `2.6`. A derived
  dataset says it for the columns that come straight from a source's cells: a `group_by`
  column, a `min`, `max`, `first` or `last` (a pivot's too), a join's or a fill's rows
  (each side's own); computed ones (`sum`, `mean`, `share`...) have none
  (`Derived.formats`, `dataset.column_formats`).
- No tool definition changed: offline tokens and the strict set as before.

## 0.1.16 (unreleased) -- a column's blanks filled from another

Production round 35, R22.

- **`xlsx_derive`'s `fill`** (`xlsx_agent.fill`; `Workbook.derive(fill=...)`):
  `[{"column": "Limit", "from": "Default limit", "coerce": "number"}]` gives each blank
  cell of `column` -- no value, or text of no characters (a formula's `""` counts as blank)
  -- the same row's `from` value,
  after the join and before `where`, the groups and the measures. A fill never overwrites;
  several apply in order (a second fill of the same column fills what the first left
  blank). From a looked-up table: join it, then fill from the joined column.
- **`coerce`** (`number`, `date`; `number_as_text` and `date_as_text` taken for them) reads
  text as the derive's `coerce` does (the reader's `number_as_text`/`date_as_text`, which a
  declared column's cleaned text is flagged as too); a `from` value of another type fills
  nothing. Without it a value is filled as it is.
- **Provenance**: a filled value's sources are the `from` cells (by key when the table has
  a unique key column), and it is marked with that column: `Provenance.filled`, and
  `"filled": "<column>"` on the value in the tool's rows and in an `xlsx_read` of the
  dataset (`DatasetValue.filled`). `Derived.filled` (`filled` in the result) gives per
  fill the cells filled, those `coerced`, and those left blank by reason (`blank`,
  `error`, `no_cached_value`, `wrong_type`), each with first addresses.
- **Intent and refusals**: one fill object is taken as a list of one; a strict call's
  placeholder entry (`column` and `from` empty) is dropped; a fill of a column from itself
  does nothing and says so in its `note` (naming a joined column renamed beside it). A
  fill of the wrong form, or naming no column, is refused (`bad_fill`, field `fill`) with
  the form that works or the table's columns.
- Without `group_by`, `measures`, `bins` or `pivot` the filled rows are the dataset (as a
  join's); `round` is refused for them.
- Definitions: `fill` about +109 estimated; the note that a join alone gives the rows moved
  to the tool's description, now for a fill too. Counted online, the core went 6,678 ->
  6,838, past the 6,800 budget, so `xlsx_derive`'s texts were shortened with their meaning
  kept (`doc` worded as `xlsx_read`'s and `xlsx_query`'s; `join`'s, `pivot_values`', `id`'s,
  `from`'s and `coerce`'s sentences tightened): `xlsx_derive` 1,116 -> 1,182 estimated, the
  core 4,717 -> 4,783 (about 6,780 online), every definition 5,688 -> 5,754 (guards 4,720
  -> 4,785 and 5,690 -> 5,755); a reviewer's core 4,563 -> 4,629. `xlsx_derive` is not
  strict (13 optional parameters): the strict set is unchanged.

## 0.1.15 (unreleased) -- many reads in one call

Production round 32, R15.

- **`read_batch`** (ooxml-edit 0.78.0) is a workbook tool, in the core: many reads --
  records by key, cells, regions, queries, traces, `describe` -- in one call, each answered
  as the call alone (its own `max_result_chars`), the reply within 96,000 characters, and
  what does not fit listed with the call that asks for it. It changes nothing and is the
  `review` role's, so a reader is given it; a change among its ops is refused with the way
  out (`batch`). The prompt's line on the read tools says several reads go in one
  `read_batch`, and ooxml-edit's shared fragment names it.
- Definitions: +184 estimated tokens (`read_batch`), the core 4,533 -> 4,717, every
  definition 5,505 -> 5,688 (guards 4,720 and 5,690); a reviewer's core 4,379 -> 4,563.
  Not strict: the strict set is unchanged.
- `ooxml-edit>=0.78.0` (was 0.72.0): the first with `shared.READ_BATCH`.

## 0.1.14 (unreleased) -- a value after its label, anywhere in the cell

Production round 32, R9. No tool definition changed.

- **A declared extract finds its label anywhere.** Before, an `extract` match had to start
  in a cell's last 256 characters (`EXTRACT_WINDOW`), so a status line followed by a
  justification of 260-350 characters read blank. Now a pattern that begins with a label
  -- literal text of 3 characters or more, or a choice of such texts
  (`(?i)(?:Review state|Next step)\s*:\s*(...)`; `clean.pattern_label`) -- is tried once
  more where that label last occurs, when nothing matched in the window. A cell that
  matched in the window reads as before; one that read blank may now have its value. A
  pattern anchored at the text's start (`^` without `(?m)`, `\A`) is not.
- **`after`**, a new `clean` rule: the label a value follows, literal text or a list of up
  to 16 (`{"after": ["Review state", "Next step"], "extract": "^\\s*:\\s*(\\S[^,.;\\n]*)"}`).
  The labels' last occurrence is found by a plain, case-insensitive string search, never a
  pattern, and `extract` is applied to the text after it as if the cell began there (`^`
  the label's end); where that finds nothing, to the text from the label on, so a pattern
  written for the whole cell works with it too. A match starts within 256 characters of
  the label and is read within 512 (`EXTRACT_REACH`), a match reaching that far tried once
  on the whole text. Refused without an `extract`, with the form that works.
- **A label without a value is counted.** A cell holding the label (`after`'s, or a
  pattern's own) where the pattern found nothing reads blank with
  `issue: "extract_unmatched"`: per column in `xlsx_profile` and `describe` (its count and
  first cell), `Derived.unmatched` and `xlsx_derive`'s `extract_unmatched`, an
  `xlsx_read`/`xlsx_query` page's `extract_unmatched`, and a deck's or document's table
  from `t:` (the dataset's `detail`), each with a warning naming the first cell and that
  `xlsx_read` with `cells_only` shows its text.
- **Bounded**: a label is found by a string search from the end (`str.rfind` on the
  case-folded text); a cell of 100,000 characters costs at most about 15 ms (the worst
  pattern taken, `([^;]*);`, after a label at its start), a label pattern's about 0.2 ms;
  a 5,000-row table of three extract columns reads as fast as before (measured on an Intel
  Core i7-6567U, Python 3.12).

## 0.1.13 (unreleased) -- keys like 4.1: found, addressed, followed in text

Production round 31, R7b. No tool definition changed.

- **A column of dotted numbers is the key** where several columns could be and the others
  hold words: a table of clauses numbered `4`, `4.1`, `4.1.2`, `A.5.1` beside their titles
  is keyed by the numbers (`xlsx_agent.read.regions.is_dotted_key`: digits joined by dots,
  after at most two letters and a dot; at least one key with a dot). So `t:Std/4.1`,
  `t:Std/{4.1,4.2}` and `t:Std/4.1/Title` address its rows in every tool taking an address
  by key (`xlsx_read`, `xlsx_trace`, `find_text`'s `range`, `xlsx_compare`'s pairing,
  `describe`'s key; a write by key still needs the key declared). Beside another column of
  codes or whole numbers (at least half its values without a space and with a digit), or
  another dotted column, nothing is chosen and the lookup is refused, as before. Before,
  `t:Std/4.1` was refused (`no_key_column`, 2 columns unique). A clause number typed as a
  number (4.1, a fraction) is no key, as before: 4.10 would be the same number.
- **`xlsx_trace` follows dotted keys in text** (`see 4.2`) of a table keyed by them
  (declared, or found), never its whole numbers (`4`) nor another table's dotted values.
  Whole only where the dotted number is: not in `4.1.2`, `1.4.1`, `12.05.2026` or `4.10`;
  yes in `4.1.` ending a sentence, `4.1-4.3`, `(4.1)`. A key of digits alone is not found
  as a quantity: after a currency sign, a sign or a comparison (`$4.2`, `-4.2`, `= 4.2`),
  or before a percent, a unit, a word of a quantity or a score (`4.2 kg`, `4.2%`, `4.2 GB`,
  `4.2 days`, `4.2 heures`, `4.2 million`, `4.2/5`, `4.2 out of 5`:
  `xlsx_agent.trace.UNITS`; `4.2 sur la base` still names 4.2).
  Elsewhere it counts as named (`version 4.1` names clause 4.1 when the workbook has
  one). A dotted key with a letter (`A.5.1`) was found before; now it too is whole only
  where the dotted number is (`A.5.1` is not in `A.5.1.2`).
- **Refusals carry the way out** (tool-design rule 2): a key no row has, and a table with
  no one key column, now say the table's data rows and the addresses by position that name
  them (`t:Std has 6 data rows: t:Std/#1 to t:Std/#6 (t:Std/#1:#6)`); the
  latter also how a key is named or declared (`key=`, a declared table's key,
  `Workbook.declare_key`). Never the key itself, as before. A row by position written
  without its table (`#4`, `#1:#8`) is still refused -- it names no table -- now saying so,
  with `t:Products/#5`, `t:Products/#9:#16` and `d:by_category/#2` as the forms.
- Dataset rows by position (`d:x/#4`, `d:x/#1:#8`) read and trace as before; now tested.
- Tokens: no definition changed (the core 4,533 estimated, every definition 5,505).

## 0.1.12 (2026-11-04) -- rows traced to the rows they rest on

Production round 31, R7, and the workbook side of R5e. One tool added, on demand.

- **`xlsx_trace`** (R7), in a deferred group of its own, `xlsx_trace`: rows of a table or
  dataset -- `t:Items/I-4`, a key set, a row range, a whole table, a sheet's cell inside a
  table, `d:by_owner/#2`, a whole dataset -- each with the rows it rests on and why:
  `source` (a dataset row's values came from it: the sources the derive kept, a key set's
  keys each a row, a range the table rows holding it, else the cells), `names` (its text
  names the row's key -- the traced row's, a source row's, or, `depth` steps deep (2
  unless given, at most 4), a named row's; `by` and `column` say whose text and where) and
  `lists` (the row's text names the traced row's key, or a source row's). Every row's
  values in full, once, in `rows` (a declared split's items as a list; blanks left out).
  A reply holds at most `max_chars` (by default and at most 24,000): rows are traced in
  order while their links fit, then the named rows' values in link order; what did not fit
  is listed, never cut -- `left_out` as key sets `xlsx_read` reads, `untraced` as rows to
  pass back (key sets, row ranges) -- and `next` says so. At most 50 rows a call, 200
  links a row (the rest counted). The rows linked are the Excel tables' and the declared
  tables', by key where the table's key is known; a key is found in text whole, case
  counting, and only a key holding a letter and a digit is looked for (numbers and words
  would be found everywhere). `Workbook.trace(rows, depth=...)` in Python
  (`xlsx_agent.trace`: `Link`, `Trace`, `TraceResult`); the index of what each row's text
  names is built once per workbook state. A dataset is traced in its own workbook only
  (`doc`), else refused naming it. Measured on a made-up workbook of 7,000 rows: about
  3.4 s for the first trace of a workbook just opened, 1.2 s after `describe`, then about
  0.2 ms a row.
- **Budget.** `xlsx_trace` is 242 estimated (about 358 counted by the proxy), deferred: the
  core is unchanged (4,533 estimated); every definition 5,274 -> 5,505, the guard 5,275 ->
  5,510. It reads, so it is not strict: the strict set is unchanged (`xlsx_set_cells`).
- **`find_text` on a workbook with a document's `stories` at its default** (R5e,
  ooxml-edit 0.77.0): a toolbox that also serves documents is sent `find_text` with
  `stories`, and a strict decoder writes it; `"body"` and `"all"` (and another kind's empty
  `slides`) are now ignored with a warning instead of refused; `layouts` or `masters` are
  still refused, naming `range`. No change here but a test (skipped on an older
  ooxml-edit); the floor stays 0.72.0.

## 0.1.11 (2026-11-03) -- a dataset's columns picked, the blank cells listed

Production round 28, X7 and X8. Two descriptions changed; no parameter added.

- **`xlsx_read` of a dataset takes `columns`** (X7), as a table's read does:
  `{"target": "d:by_region", "columns": ["total", "Region"]}` reads those columns, in the
  order given, each once, the address's own column first (`d:by_region[total]` with
  `columns: ["Region"]` reads `total`, then `Region`; a row or a value address reads its
  row's columns). A name the dataset has no column of is `not_found` (`field: "columns"`),
  its message and `valid_options` listing the dataset's columns. A cursor belongs to the
  columns asked for. Before, `columns` with a `d:` target was refused; `d:by_region[total]`
  reads as before.
- **`pivot_values: [""]` is the blank cells** (X8), in a pivot column of any type: their
  column is named `(blank)` (`(blank) total` with more measures), as a pivot without
  `pivot_values` names it, and their rows count there instead of in `pivot_unlisted`.
  Before, `""` was read as the empty text, and the column without a name was refused with
  the dataset's generic message. A clash with a text value `"(blank)"` is resolved for the
  blank cells: the blank cells' column is always `(blank)`, the text's `(blank) (text)`,
  whichever comes first (with or without `pivot_values`; before, the one met first kept
  the name). A text cell of no characters (a formula's `""`) is not blank: its column, or
  its `pivot_unlisted` entry, is named `(empty text)` (before, it had no name and the tool
  refused the dataset), and `""` does not list it.
- **A refused pivot value names its place**: `pivot_values[2] is not a number: Size is a
  number column, ...`, `pivot_values[2] repeats pivot_values[1] ...`, `pivot_values[1] is
  no value: ...` (codes and `field` as before; never the value itself).
- Tokens (offline proxy): `xlsx_read` 688 -> 690, `xlsx_derive` 1,110 -> 1,116, the core
  4,525 -> 4,533, every definition 5,266 -> 5,274. Neither tool is strict; the strict set is
  unchanged.

## 0.1.10 (2026-10-30) -- a pivot's columns, listed

Production round 27, X6. One tool parameter added (`xlsx_derive`'s `pivot_values`).

- **Listed pivot values** (`xlsx_agent.derive`; `Workbook.derive(..., pivot_values=[...])`,
  `xlsx_derive`'s `pivot_values`). One column (per measure) for each listed value, in the
  order listed, whether any row holds it or not: a report's fixed columns. A value without
  rows has what a measure of no values has: `count` and `distinct` 0, every other measure
  blank (`None`): a sum, mean, min or max of nothing is not 0, so 0 would be a false
  figure. The values are written as filter values are and read as values of the pivot
  column's type, then matched as `group_by` groups, by type and value: in a number column
  `"5"`, `5` and `5.0` are the number 5, matching cells holding 5 and never the text
  `"5"`; in a text column `"5"` is that text, exactly; a date is its day; `"true"` a bool.
  A value not of the column's type is refused (`wrong_type`), one listed twice (as the
  column reads it) `bad_pivot`, as is `pivot_values` without `pivot`, empty, or longer
  than 100.
- **Values present but not listed** are not columns (there is no option to append them:
  list them, or leave `pivot_values` out). Their rows are left out and counted in
  `left_out` under the pivot column (`not_listed`, a new reason, with the first cells), and
  each value is named in `pivot_unlisted` (`{name, v, t, rows}`, the name its column would
  have, in the order first met; at most 100 values, `left_out` counting every row). A
  blank, and a cell of another type than the column's (the text `"5"` in a number column),
  is such a value. The columns are fixed by the list and the rows by `group_by`: a group
  whose rows all hold unlisted values is still a row, its cells empty (`count` 0, the others
  blank), its rows counted as left out. (Bins keep their behaviour: a row outside them has
  no bin.)
- **A coerced pivot column** reads its text as a `group_by` column does: with
  `coerce: ["date_as_text"]` a date stored as text in a date column is its date, matching a
  listed date and counted in `coerced` under the pivot column. This applies to `pivot`
  without `pivot_values` too (before, a pivot read such text as text).
- Works on derived fields (`from_field`), joined columns and datasets, and composes with
  `sort` (by a listed value's column), `top` and `round`.
- Tokens (offline proxy): `xlsx_derive` 1,045 -> 1,110, the core 4,460 -> 4,525, every
  definition 5,201 -> 5,266. `xlsx_derive` is not strict; the strict set is unchanged.

## 0.1.9 (2026-10-30) -- a value read out of a column, beside it

Production round 26, X4 and X5. No tool definition changes: both are declarations, the
application's configuration.

- **A field derived from another** (X4, `xlsx_agent.declare`). A declared field may read
  another column's cells by rules of its own: `{"id": "part", "from_field": "notes",
  "clean": {"extract": "Part:\\s*(\\S+)$"}}` is a column `part` right after `notes`, in
  the same table, read, queried, profiled, grouped by, joined on and derived from like any
  other. Its values carry the cells they read (`Log!B2`), and so does every source a
  derive gives (by key, `t:jobs/{J-1,J-4}/notes`: the column read). `from_field` names a
  column of the table by id or header; `id` and `clean` are required; `header`, `column`
  and `hidden` are refused. No chains: a field derived from a derived field is refused
  (`bad_source`), so no cycle can be declared; so is one derived from a hidden column (it
  would show what the column hides), and a derived `key` (`derived_key`). A value by key
  in a derived column is refused (`derived_column`), naming the column to write; a write
  policy naming it is refused, and a policy's table without `columns` leaves it out. It
  is one column for hiding: nothing is declared twice, and no second table over the same
  cells (which had to hide the same columns) is needed. `describe` and `xlsx_profile`
  show `derived_from`; `Region.derived` and `Region.source_of` in Python.
- **Rules on numbers as shown** (X5, `xlsx_agent.shown`). A `clean` with `"on": "shown"`
  reads number and percent cells too, each as the text Excel shows it with its number
  format in the workbook's locale, so `{"extract": "^(\\d+)", "on": "shown"}` reads the
  text `"5.1"` and the number 5.2 alike, as `"5"` (flagged `number_as_text`). The default,
  `"text"`, is as before. The text is made only where it is measured: the forms of the 43
  number codes of `ooxml_common.numfmt.MEASURED` (Excel for Mac 16.106, 2026-10-25), each
  of the 36 rendered held to Excel's text in the tests. The seven measured codes those
  forms do not give (a fraction, a fill, two conditions, a numeral system, engineering
  notation), any other form, a negative number, zero with a zero section, a half where
  roundings differ, and a long number in `General` are refused: the cell reads `blank`
  with `issue: "unmeasured_format"`, never a guess. Dates, times, bools and errors are
  never changed.

## 0.1.8 (2026-10-30) -- datasets that match the table an agent shows

Production round 25, X0-X3.  0.1.8, not 0.2.0: the public API grows (a derive's `join`,
`Workbook.rows_holding`, `Joined`, `xlsx_read`'s `cells_only`, the `extract` rule), but
0.2 is the roadmap's edit milestone, and nothing is removed or renamed.

- **A cited cell reads its table row** (X0). `xlsx_read` of a sheet's cell or range that
  lies inside one table's data rows -- in any form a citation writes it: `'Q3 review'!K83`,
  `Review!$K$83`, `'Ann''s list'!B4`, `'Q3 review'!K80:L90` (the address parser's forms,
  its quoting measured in 0.1.6) -- reads the table rows holding it, every column or those
  `columns` names, paged as any read: `target` is their `t:` address (one row by key when
  the table's keys are unique, else by position; a range's rows a row range), `cells` the
  address asked for, `held_by` the table and rows. Declared tables and regions come first
  (one over several sheets counts its rows sheet by sheet), then Excel tables. A header or
  totals cell, one outside every table and a range across a table's edge are read as cells,
  with `"held_by": null`. `cells_only: true` reads the cells as stored (as before) and still
  names the rows. In Python: `Workbook.rows_holding(address)`, `Regions.holding`.
  *Changed*: a read of a single cell inside a table, which gave the cell, now gives its row
  (the cell among it, with its address); `cells_only` gives the cell alone. `held_by.read`
  says which was read (`rows` or `cells`), and the first such row read on a workbook warns
  once that the row was read instead of the cell and that `cells_only: true` reads the cell.
- **Joins** (X1, `xlsx_agent.join`). `xlsx_derive`'s (and `Workbook.derive`'s) `join`,
  `{from, on: [left key, right key], columns}`, adds another table's or dataset's columns to
  each row of `from`, by key, before `where`, the groups, the measures, `sort`, `top` and
  `round`. Keys match by type and value as `group_by` groups; a list key (a declared split,
  or a list in a dataset) matches by any of its items, on either side. Every row is kept,
  unmatched ones blank. When any row matches several right rows, every joined column is a
  list column (each cell the matched rows' values in order): rows are never repeated, so the
  left table's counts, sums and keys stay true and "the issues of each item" is one cell;
  a deck or document shows it one item per line (the dataset holds the lines; reading or
  deriving from it gives the list). A joined name the left side has is renamed
  `Status (Issues)`. Each joined value's sources are the joined rows' cells. Without
  `group_by`, `measures`, `bins` or `pivot` the joined rows are the result (`round`
  refused: they are cells as stored); `joined` says what was matched. At most 1,000,000
  values held (`too_many_cells`), and the result's rows as any derive's. A joined dataset
  goes stale when either side changes -- `from`'s source, the joined dataset's source or
  the joined table's workbook (ooxml-edit 0.72.0, `define_dataset(also=...)`; the floor
  rises to it) -- and undoing the change makes it current again.
- **`extract`, a declared clean rule** (X2). A pattern with exactly one capture group,
  searched for (anchored only as written) in a declared column's text, its match starting
  in the last 256 characters: the value is the captured text, or blank when not found --
  a status line ending a narrative becomes a column, each value's source its cell. Applied
  after `strip`, before `split` and `collapse_space`. Like the other rules it is the
  application's configuration, never a model's: no tool definition changes. Its cost is
  bounded: it is tried at every place of its window, so no repeat may give characters back
  (`\s*(.+)$` refused, `\s*(\S.*)$` taken); the worst forms allowed took about 1 ms a
  cell of 32,767 characters (Python 3.12, an Intel Core i7-6567U, 2026-10-30). The pattern
  check now judges a repeat before only the end of the text (`$`, `\Z`) as one at the end,
  and a repeat at the end of a group by what follows the group (so `([^;]*);` is taken).
- **Dates stored as text through a derived dataset** (X3). A derive's `text` column of ISO
  dates -- a `first` or `last` of dates stored as text, grouped without `coerce` -- keeps
  them `date_as_text` in its dataset, so a derive from it refuses `max` naming the `coerce`
  and takes `coerce: ["date_as_text"]` (a caller's own `text` label is still taken at its
  word). A `group_by` column made a date by `coerce` groups its text by the day, shown ISO
  (counted in `coerced` under its name). A `coerce` that read none of a refused column's
  values says so: `coerce ["date_as_text"] did not apply: none of its values reads as a
  date`.
- **Definitions**: `xlsx_read` 593 -> 688, `xlsx_derive` 801 -> 1,045 estimated; the core
  4,122 -> 4,460 estimated (about 6,601 by the offline proxy; counted online 5,894 ->
  6,334, claude-sonnet-5-5), which the user allows past 6,500 for a good tool:
  the offline core check is now a regression guard (4,465). Every definition 4,862 ->
  5,201, the guard 4,865 -> 5,205. The strict set is unchanged (1 tool, 13 optional).

## 0.1.7 (2026-10-29) -- the shared tools sent with a workbook's parameters only

- **The shared tools without a deck's or document's parameters** (production round 23, V3;
  ooxml-edit 0.70.0, `Tool.kind_fields`): a workbook's toolbox is sent `find_text`
  without `slides` and `stories` (its `range` described for a workbook alone: "Only within
  this sheet, range or table."), `save_document` without a document's `clean`, and
  `undo`'s `scope` described for a sheet. A call that still passes one is answered as
  before: this library's `find_text` refuses `slides` and `stories`, ooxml-edit refuses
  `clean: true`. Offline: the core 4,272 -> 4,122 (about 6,323 -> 6,101 counted), every
  definition 5,013 -> 4,862 (guard 4,865); the strict set is unchanged (1 tool, 13
  optional parameters). The ooxml-edit floor rises to 0.70.0.
- **The Excel oracle is harder to fool** (`tests/oracle.py`,
  `tools/excel_resave.applescript`; tests and tooling only, no package change; listed
  under 0.1.7, the first version after it). Found while measuring sheet-name quoting (0.1.6):
  - *What Excel saved is the input.* Excel can start with a blank workbook ("Map1") that
    stays active after the input is opened, and the script saved the active workbook: a
    blank file, reported `ok`. The script now saves the workbook of the input's file name
    (none open: it prints `wrong workbook:` and saves nothing), and the saved file must
    have the input's sheet names in order: otherwise `mismatch`.
  - *The "hangs" were repair prompts nobody could see.* With the screen locked, System
    Events lists no window of Excel's, so the repair prompt was never found: Excel waited
    on it until the AppleEvent time-out, which looked like a hang with no dialog. Measured
    (Excel for Mac 16.106, 2026-10-28, screen locked, made-up workbooks): the window
    server still lists the prompt (an untitled window, 273 x 274-288 points), and
    ScreenCaptureKit images of it showed Excel's repair prompt for each case below and the
    shared-string control. With the screen locked the oracle now finds it there (JavaScript
    for Automation, `CGWindowListCopyWindowInfo`), stops the call, quits Excel by signal
    and reports `repair` (it cannot be answered; `detail` says so) -- the oracle suite
    took 2 min 11 s where the time-outs took over 4 min. Excel not answering with no
    prompt found is `hang` (the script reports AppleScript's -1712 in any language),
    naming any known cause and that the screen was locked, never a plain `error`.
  - *Known causes, before Excel.* `repair_causes` finds what makes Excel ask to repair a
    workbook, as measured: two sheet names it treats as equal -- case (`R`/`r`), NFKC
    forms (`a¹b`/`a１b`, a no-break space and a space, halfwidth and fullwidth katakana),
    soft hyphen, BOM and zero-width space left out (`a<U+200B>b` equals `ab`) -- and rows
    or cells out of order: `B1` listed before `A1`, row 2 before row 1, a cell or a row
    listed twice. Such a file is not given to Excel (`preflight`, naming the cause) unless
    `resave(preflight=False)`.
  - *Interrupted, Excel is still quit.* The `osascript` runs in its own process group;
    Ctrl-C, `SIGTERM` or `SIGHUP` mid-run kills it, keeps the Excel it started as the
    session's and quits it; signals during the quit are held until Excel is gone; an
    exit hook recovers a session never closed. Against `kill -9`, the session keeps
    the Excel it started (pid and start time) in `excel-started.json` while it runs, and
    the next session quits that Excel only when it is still that process, its run is
    gone and it has no workbook open; any other Excel is "in use", as before. Verified
    with Excel: each of the four signals sent to a run holding Excel on a prompt left no
    Excel running (for `kill -9`, after the next session started).
  - Outcomes are `ok`, `repair`, `mismatch`, `hang`, `preflight` and `error`
    (`oracle.OUTCOMES`); only `ok` and `repair` are cached. Unit tests for the
    pre-flight, the outcome mapping, the window-server check and the interruptions run
    without Excel; one more oracle test gives Excel a known cause and checks the next
    file is saved as itself.

## 0.1.6 (2026-10-27) -- sheet-name quoting measured in Excel

- **Quoting follows Excel, measured** (round 18, follow-up C). Excel for Mac 16.106 on
  macOS, through `tests/oracle.py`: 253 made-up sheet names, each referred to from a
  formula both in a file Excel opened and saved and through Excel's object model. Excel
  read every name quoted (`'Name'!A1`), from a file and through the object model, giving
  the referred cell's value; the bare form of a name Excel quotes was refused, read as
  something else (`a-b!A1` as `a-[2]b!A1`, another workbook) or requoted. `needs_quotes`
  now follows the `<f>` text Excel saves, and the module docstring and README.md say so in
  place of "not a measurement" and "Excel accepts a quoted name wherever it accepts a bare
  one". The measured names are `tests/test_sheet_quoting.py`.
- **Now quoted** (Excel quotes them; 0.1.5 wrote them bare): a name beginning with an
  R1C1 reference that has a row or column (`R1x`, `C1x`, `RC1x`, `R1C1x`, `R2C3D`;
  `R1048576x`), and a `.` Excel quotes: twice (`a.b.c`, `a..b`), in a name starting with
  `_` (`_a.b`), or after a part holding a digit, a boolean or an R1C1 reference
  (`Q3.sales`, `A1.b`, `AB12.c`, `TRUE.x`). Bare, the first
  kind is refused (through the object model; a file holding it did not open), the second
  read and requoted.
- **Now bare** (Excel writes them bare): names of letters of any script (`Überblick`,
  `数据`, `Привет`; combining marks and digits after the first letter: `नमस्ते`, `a٣b`),
  cell-shaped names off the grid (`XFE1`, `AB0`, `A1048577`), and R1C1-shaped names out of
  range (`R0`, `C0`, `R1048577`, `C99999999`).
- **Still quoted where Excel is irregular**: Excel writes many non-ASCII symbols bare
  (`a§b`, `x²`, `a—b`, `a€b`) and quotes others (`a©b`, `a®b`, `a£b`, `a«b`, `€x`, `a，b`),
  so every character that is not a letter, a digit or a combining mark is quoted, as is a
  name starting with one; Excel reads them quoted. Where Excel's object model (`Formula`)
  reads a name back bare that its saved file quotes (`_a.b`, `a..b`, `a，b`), the file is
  followed.
- **Compatibility.** A returned address and `canonical_address` change for the names
  above: `Überblick!B4`, no longer `'Überblick'!B4`; `'R1x'!B4`, no longer `R1x!B4`.
  Parsing is unchanged (either spelling of a name that needs no quotes is read). Callers
  comparing through `canonical_address` see no difference; text kept from 0.1.5 should be
  passed through it again.
- **The formula lexer** (`xlsx_agent.formula.tokens`) reads the bare names Excel writes
  with characters from U+00A1 to U+00BF (`aµb`, `x²`, `a§b`): they raised an internal
  assertion, or `²` started a number. Tool definitions are unchanged.

## 0.1.5 (2026-10-27) -- one canonical form for every address returned

- **The canonical form, documented and in one place** (production feedback, round 18, Q3).
  Excel's own spelling is kept as the canonical one, not always-quoted, so a returned
  address pastes into a formula unchanged: a sheet name bare when it is ASCII letters,
  digits, `_` and `.`, starting with a letter or `_`, and not a cell reference, an R1C1
  reference or a boolean; else quoted, each `'` doubled; column letters upper case, no
  `$`; a range top left to bottom right, one of one cell the cell. Written out in the
  module docstring of `xlsx_agent.address` and README.md's new "Addresses". The quoting
  rule is unchanged, and is still this library's conservative one: which further names
  Excel writes bare is not measured.
- **`canonical_address(text, sheets=None)`**: any spelling parsing accepts in that form
  (`sales!$b$4` is `sales!B4`; `Überblick!a1` is `'Überblick'!A1`); with the workbook's
  sheet names, a sheet spelled as the workbook spells it (`Sales!B4`), matched case aside.
  Exported from `xlsx_agent`.
- **One formatter.** `format_sheet`, `format_cell` and `format_range` in
  `xlsx_agent.address` write every sheet-qualified address; `SheetRef.text`,
  `RangeAddress.text` and `Value.a` use them, as do the places that wrote an address by hand
  (find results, regions, table and header flags, a validation rule's `address`, a
  cell compare's edits, the edit report's and the structure check's problems, edit
  refusals, shared formula anchors). Two of them could differ from the form: the structure
  check's `cell_row` problem gave a cell's `r` as stored (lower-case letters kept), and a
  validation rule's `address` its `sqref`'s first range as stored; both are now
  canonical. `Value.array` (an array formula's range, without its sheet) is now written
  canonically too, as stored only when it does not read as a range. Tool definitions are
  unchanged.

## 0.1.4 (2026-10-26) -- error codes with ooxml-edit's typed refusals

- **The codes, tested** (review, S9). ooxml-edit 0.66.0 raises an `ArgumentError` for a
  value it refuses and a `UnitError` for one out of its range (`ooxml_edit.errors`), and its
  dispatcher says `invalid_arguments` and `unit` for them, in a workbook as in a deck or a
  document. Nothing changes here: `ERRORS` maps the library's own errors as before (none is
  an ooxml-edit `ArgumentError`), each is now tested to keep its code, and nothing mapped an
  ooxml-edit `ValueError` that the typing makes redundant. The tools check what they write
  before ooxml-edit's sheets would refuse it, so no tool's code is known to change. New
  `tests/test_tool_errors.py` (skipped on an ooxml-edit before 0.66.0; the requirement stays
  `>=0.57.0`). Tool definitions are unchanged.

## 0.1.3 (2026-10-26) -- a linter, a type checker and py.typed

- **Linted and type checked in CI** (review, S8): `ruff check .` with a small set of
  bug-finding rules (pyflakes, syntax errors, mutable or call defaults, a return in
  `finally`, a dropped comparison, pylint's errors; no formatting, no import sorting) and
  `mypy`, not strict, over the package, both configured in `pyproject.toml` and run as
  steps of CI's `build` job. The new `dev` extra is the `test` one with both, at the
  versions CI runs. The package ships `py.typed`. What ruff found: unused imports (three
  in the package, none part of its API) and placeholder-less f-strings in tests.
- **What the type checker found**, each fixed rather than silenced:
  - A formula with a name of letters past U+FFFF (`A1+𝐀Rate`) raised `AttributeError`
    from the tokenizer, which took every character from U+00C0 on as starting a name but
    matched names only to U+FFFF. Such a name is now a name.
  - A declared field written `{"header": null}` passed the declaration's checks and
    failed later with `AttributeError`; it is refused, `bad_declaration` at
    `fields[n].header`, as an empty header is.
  - `header_row: null` (and `first_row`/`last_row`) failed with `TypeError` when the
    declaration was read; null is now the row left out, as JSON's `null` usually is (the
    default header row, no first or last row).
  - Everything else was a fact the code already relied on, now written down for the
    checker: an `assert` where a value is known to be there (a region's data rows when a
    row is named in them, a key when an address is by key), a variable no longer reused
    for values of another type, annotations that said less than the code does
    (`Workbook._read`'s `target`, `check_structure`'s `sheets`, `capped`'s mapping). One
    `type: ignore` with its reason (`re._parser`, private and without a stub).

## 0.1.2 (2026-10-25) -- one reading of a number format code

- **Format codes read as the libraries read them** (review, S1): `read.styles.classify_format`
  is now `ooxml_common.numfmt.classify` (same `(kind, elapsed, lcid)`); its own tokenizer is
  gone. The shared reading is held to Excel's answers, measured in Excel for Mac 16.106
  (`numfmt.MEASURED`, 108 codes), and `tests/test_formats.py` runs that table through
  `classify_format`. What changes: a first section with `[$-F800]`/`[$-x-sysdate]` is a
  date and one with `[$-F400]`/`[$-x-systime]` a time (Excel shows the system's long date
  and time there: `[$-x-sysdate]` alone was a number), and `上午/下午` alone is a time;
  every other code Excel opens classifies as before. `set_cells` asks the same reading whether a cell's
  format, or the `format` a date is given, shows a day, instead of ooxml-edit's
  `dates.is_date_code` as well: a Thai or era date code (`[$-th-TH]ว/ด/ปปปป`, `ggge`) is
  accepted, as Excel shows a date in it, and a refused cell format whose code shows no day
  says "give one" (`0;[Red]d` said the format was not known in the workbook's language).
- The ooxml-common floor is raised from 0.15.0 to 0.29.0, the first with `numfmt`.

## 0.1.1 (2026-10-25) -- production feedback and 0.2's edit foundation

What came after 0.1.0: production feedback and 0.2's edit foundation (E1, E3). 0.2 stays
the version that edits (ROADMAP.md).

- **Versions that mean something** (review, N3): this is 0.1.1, the first version tagged
  (`v0.1.1`). The `test` extra asks for `pptx2svg>=0.2.0`, pptx2svg's first tagged
  version. Each version that reaches `main` is tagged by the new tag workflow, and CI's
  `build` job checks that `pyproject.toml`'s version is the one this file's top version
  section names (`tools/check_version.py`). The dependency notes moved from
  `pyproject.toml` to [Dependencies](#dependencies) below. The ooxml-edit floor is raised
  from 0.54.0 to 0.57.0, the first whose `DocumentFormat` takes the `touched` hook the
  workbook format passes (round 13, R2): with 0.56.0 the tools fail to build. Checked by
  running this suite against each: 0.57.0 passes, 0.56.0 does not; ooxml-common 0.15.0
  passes, so its floor stays. No code change.

- **CI runs nightly** (03:27 UTC) and on demand, so a sibling's change that breaks this
  suite shows the next morning; ooxml-edit's own CI now runs this suite on its pull
  requests too. No code change.

- **The shared `save_document` takes `clean`** (ooxml-edit 0.60.0, round 16, F11): what
  Word keeps but never draws taken out of a document's file. A workbook's handler takes
  none, so ooxml-edit refuses `clean: true` for a workbook (`invalid_arguments`, `field:
  "clean"`); no code change here. Workbooks have no rsids or web divisions; orphaned parts
  they can carry (`OpcPackage.drop_orphans`) are not taken out yet. Core 4,230 -> 4,272
  estimated (about 6,323 counted, under 6,500); every definition 4,971 -> 5,013 (guard
  4,975 -> 5,015); strict set's members unchanged.

- **What a call changed, by sheet** (round 13, R2; ooxml-edit 0.57.0): every tool result's
  `touched` (for the application, never in what the model reads) names `{"sheet": name}`
  for each sheet whose part, or a chart or drawing it relates to, changed -- in the
  workbook's order, undo and redo included -- and `{"part": name}` for the rest (the
  workbook part, shared strings, styles, the calculation chain), from the bytes that
  changed (the format's `touched`). Cells are not listed: finding them would compare every
  changed sheet's cells, reading both versions of the sheet. No token change.

- **`xlsx_query` takes a dataset** (round 10, O5; ooxml-edit 0.55.0): `table` may be
  `d:by_region`, no `doc` needed; its rows are filtered and sorted as a table's
  (`xlsx_agent.query.dataset_matches`) over the values as the dataset reports them, each
  with its `d:` address, paged as `xlsx_read` pages a dataset, `dataset` saying where it
  came from. The shared `undo`'s `scope` names a sheet (workbooks) beside a slide (decks).
  Every definition 4,953 -> 4,971 estimated (guard 4,975); strict set unchanged.
- **The contract's gaps closed** (lane X, X6; no ooxml-edit change). *Formula keys*: a
  write by key, a new row or an allocation into a table whose key column holds a formula
  in any data row is refused (`formula_key`: declare a key column of values the
  application supplies); `compare` still pairs such rows by cached keys and says
  `formula_key` on the table (and in `xlsx_compare`). *Explicit allocation*:
  `set_cells(..., allocate={"t:stock/Lamp": 15})` names the free capacity row each new key
  starts in; refused before any change, as `allocate[n]`: `no_capacity`, `capacity_full`,
  `not_capacity`, `data_row`, `not_free` (a formula returning `""` too), `allocated_twice`,
  `existing_key`, `capacity_gap` (the rows allocated continue the data rows, with the next
  free row named). `new_rows=True` (the next free row) stays a Python convenience, refused
  under a policy whose table entry lacks `new_rows` (`not_allocated`). `xlsx_set_cells`:
  each cell's `row` allocates; `new_rows` is gone from the tool. *Structure in the
  integrity compare*: `cells=True` also lists, apart from the cells
  (`CellsDiff.structure`, `StructureChange`, `STRUCTURE_KINDS`), defined names, data
  validations (standard and `x14` as one), merged areas and conditional formats added,
  removed or changed, by name or `sqref` and rule, formulas normalised; bounded (counts,
  first 50); formulas only with `formula_text`; every one outside a write policy
  (`outside`'s `structure`) and counted in `Diff.totals`. The sheet reader keeps conditional
  formats (`SheetReader.conditional_formats`) and the key index the key cells holding
  formulas (`KeyIndex.formulas`). Definitions: `xlsx_set_cells` 533 -> 529, `xlsx_compare`
  395 -> 409; the core 4,198 -> 4,212 (about 6,234 counted by the proxy); every definition
  4,942 -> 4,953 (the guard 4,950 -> 4,960); the strict tool's complexity unchanged (13
  optional parameters, 8 free strings).
- **Formula-aware integrity compare** (lane X, X5; no ooxml-edit change).
  `Workbook.compare(a, b, cells=True)` compares every cell of the sheets both workbooks
  have by address (`Diff.cells`, `xlsx_agent.integrity`, `CellsDiff`, `CellEdit`):
  `formula_changed`, `formula_to_literal`, `literal_to_formula`, `formula_removed`,
  `formula_added`, `value_changed`, and `cache_changed` (the same formula, another cached
  value: counted, never a write) -- a formula changed or turned into its own value is found
  while the cached values agree. Formulas are compared normalised
  (`xlsx_agent.formula.normalise`: names, functions, references and errors case aside,
  ECMA-376 §18.17; whitespace dropped except the intersection operator; string literals
  and structured references as written); a shared formula's member as its expanded text,
  so a group written out cell by cell is no change; an array formula with its block.
  Values as stored (shared, inline and `str` text alike), never through a redaction. With
  `policy` (or `a`'s own write policies) the changes the policy does not allow are listed
  (`outside`: an unwritable cell, a formula under `formulas: false`, a formula replaced
  under `replace_formulas: false`; a sheet added, removed or renamed). `as_dict()` is
  bounded as an edit report: counts, each kind's cells as ranges capped at 50; formula
  text only with `formula_text=True`, withheld for a redacted formula or one reaching
  hidden cells; nothing logged. Tables are compared too only when named.
- **Validation inspection**: `Workbook.validations(sheet)` (`xlsx_agent.validations`,
  `ValidationRule`): each rule `standard` or `x14`, its type, operator (`between` when
  none is written), `allowBlank`, cells, and for a list its source -- `inline`, `range`,
  `name` (followed through names that name names, local before workbook-wide), `table`
  (a table column), `indirect`, `offset`, `formula`, `external` -- whether it resolves,
  where its values are and how many; a dependent or dynamic list is reported unresolved
  by address, with the references it uses, never evaluated. Formulas and values only on
  request. The reader keeps each rule's operator, `allowBlank`, second formula and origin.
  Rules (standard and `x14`) are tested byte for byte through unrelated edits and writes
  into validated cells.
- **A written value checked** (a warning, never a refusal): `Written.invalid` names the
  cells written with a value a resolvable rule does not allow (a resolved list, case and
  surrounding spaces aside; `whole`, `decimal`, `date`, `textLength` with number bounds or
  a bound cell holding a number), `Written.unchecked` those under a rule that cannot be
  read statically; `xlsx_set_cells` returns both and warns of the first.
- **Tools**: `xlsx_compare` takes `cells` and `formula_text` (the session's write policy
  is asked: `cells.outside`); `xlsx_read` takes `validations` (the rules over the target
  as asked, before clipping to the used range, on the first page; their formulas with
  `formulas`). Definitions: `xlsx_compare` 330 -> 395, `xlsx_read` 556 -> 593 estimated;
  the core 4,096 -> 4,198 (about 6,213 counted by the proxy, under 6,500); every
  definition 4,840 -> 4,942 (the guard 4,850 -> 4,950). No strict tool changed.
- **Guarded writes** (lane X, X4; no ooxml-edit change). The host's write policy
  (`xlsx_agent.edit.policy`, `WritePolicy`, `PolicyError`): an immutable allowlist of
  `cells` (cells, ranges, whole sheets) and `tables` (a table's data cells by `columns`;
  `new_rows` its capacity too), with `formulas`/`replace_formulas` ceilings, as plain
  data; `Workbook.open(..., policy=...)` or `xlsx_agent.tools.policy(session, ...)`, only
  narrowed later (`Workbook.narrow_policy`, `tools.narrow`). Without a policy Python writes
  everywhere but protected sheets and a tool session as its `edit` role allows; an empty
  allowlist is read-only. Raw addresses, cells by key, new rows, formulas and batch ops are
  all checked, and `Editor.write` asks again. `describe` shows `writable`. Preconditions:
  any value may carry `expect` (`type` -- `empty`/`blank`, `text`, `number`, `bool`,
  `error`, `formula`; a formula returning `""` is never empty -- and a `value`, `date` or
  `shown` text),
  and `set_cells(revision=)` the workbook's version; an unmet one refuses with the cell's
  current type (`EditError.held`), never its value. A protected sheet (`sheetProtection`)
  is never written (`protected`), unlocked cells included until Excel is measured
  (ROADMAP open question 9); structure protection refuses no cell write.
- **Cells by key and new rows in a capacity** (`xlsx_agent.edit.keys`):
  `t:<table>/<key>/<column>` writes the cell of the row holding the key now, in any region
  whose key column is declared; a duplicate or missing key, a row by place, a key set or a
  wildcard refuses -- no positional fallback -- each named `cells[n]`, never by its key.
  Declared tables take `capacity` (the most data rows; one sheet; the rows below the data
  empty, or `capacity_not_empty`); `set_cells(new_rows=True)` starts each new key's row in
  the first free one (`capacity_full` past it, `no_capacity` without one), and a free
  capacity row is never written by address (`capacity_row`). The table's rows follow the
  cells after every write, rollback, undo and redo; `describe` shows `capacity` and
  `free`. `Written.new_rows` lists the new rows' key cells.
- **`xlsx_set_cells`** takes an address by key, each cell's `expect` (its type now) and
  `expect_value` (its value now as read, as text: a number's digits, `true`/`false`, a
  date `YYYY-MM-DD`; Python's `{"shown": ...}`), `new_rows` and `revision`; a refusal's
  `details` carry `held`. Flat fields: a nested `expect` object made Claude refuse the
  strict schema ("Schema is too complex"); `tests/test_tools_schema.py` now holds the
  strict tools to the complexity Claude compiled (two object levels, 13 optional
  parameters, 8 free strings). Definitions: `xlsx_set_cells` 378 -> 533 estimated, every
  definition 4,686 -> 4,840 (the guard 4,690 -> 4,850); the core unchanged. Excel oracle: rows written
  by key into a capacity, plain, `r`-less and inline-string, open without a repair.
- **Markdown rich text in cells** (lane X, X3b; ooxml-edit 0.54.0): `wb.set_cells({address:
  {"markdown": "**Total** due *now*"}})` writes a shared string of runs (`<si><r><rPr>`)
  -- `**bold**`, `*italic*`/`_italic_`, `***both***`, `~~strike~~`, backslash escapes, code
  spans as text, by ooxml-edit's `ooxml_edit.markdown` (CommonMark's delimiter rules;
  links, HTML and every other block stay text). Each run's `rPr` is the cell's whole font
  with its marks (measured in Excel for Mac 16.106: a run with only `<b/>` shows in
  Excel's default font, not the cell's; ROADMAP *X3b*). Markdown without marks is plain
  text; text values never read Markdown. Each line given is a line of the cell (not
  CommonMark's paragraph joining); one empty line kept between lines; `-`/`*`/`+` items
  show as `• `, `1.`/`1)` items as their number renumbered from the list's first, nested
  items 4 spaces further in per level (`xlsx_agent.markdown`). Text with a line break
  gives the cell its format with `wrapText` (reused or appended); a row with
  `customHeight` keeps its height and the cell is listed in `Written.fixed_height`
  (measured: Excel grows every other row to its wrapped lines on open). Every guard and
  the call's atomicity apply; the footprint is shared strings and cell formats appended.
- **Markdown reads**: `wb.read(..., markdown=True)` (and `cell`, `cells`) give every text
  value as Markdown (`Value.markdown`): rich runs as `**`, `*`, `~~`, `•` and numbered
  lines as list items, every other character escaped, so that `{"markdown": ...}` writes
  the same cell back; plain text stays plain by default; with a redaction each run is
  redacted (a term across runs: the item's redacted text, unmarked). `xlsx_read` takes
  `markdown`; `xlsx_set_cells` a `markdown` value field and says `fixed_height` with a
  warning. Definitions: `xlsx_read` 528 -> 556, the core 4,069 -> 4,096 estimated (about
  6,022 -> 6,062 counted by the proxy); `xlsx_set_cells` 347 -> 378; every definition
  4,627 -> 4,686 (the guard 4,650 -> 4,690).
- **Typed, guarded cell writes** (0.2's E3; lane X, X3; ooxml-edit 0.53.0):
  `wb.set_cells({address: value, ...}, replace_formulas=False)` (`xlsx_agent.edit.cells`),
  replacing the internal hook `Workbook._write`. Text is always literal (`"=x"` too);
  `int`/`float` finite, a whole number past 2^53 refused (write it as text); `bool`;
  `None` a blank that keeps the cell's format (empty text refused: never a 0 or a "");
  `{"formula": "=..."}` (or a `Formula`) the only formula, written with no cached value;
  `{"value": v}`; dates as `{"date": "YYYY-MM-DD"}` or a Python `date` in the workbook's
  1900 or 1904 system, a date string otherwise in the workbook locale's date order with a
  four-digit year (ambiguous ones refused), into a cell whose format shows a day (its
  own, or a new cell's row or column format, ECMA-376 18.3.1.73/18.3.1.13; ooxml-edit's
  `Styles.is_date` and the reader's language-dependent built-in ids), else refused unless
  the call gives `"format"`; a time zone, a time of day, a `time` or a `timedelta`
  refused (a midnight `datetime` is its date). Text over 32,767 characters refused,
  never cut. Guards: a formula cell written over only with `replace_formulas`; a cell of
  an array formula or a data table, a merged area's cell other than its first, an Excel
  table's header cell, a cell named twice refused. A shared formula group's master
  written over hands the group to its next member not written in the same call (its
  formula moved by the new lexer; the group's `ref` the rest), so every other member keeps
  its formula; a master whose formula cannot be moved safely is refused
  (`shared_formula`). Every refusal is checked before anything changes, every refused
  cell listed (`EditError.problems`, the first code's cells in `addresses`), and the
  writes are one step (a refusal caught inside a batch still rolls it back). Returns
  `Written`: the cells, their old types, the groups handed on, the calculation status.
- **`xlsx_set_cells`** in a deferred `xlsx_edit` group, the `edit` role's: `doc`, `cells`
  (an `address` and exactly one of `text`, `number`, `bool`, `date` (with `format`),
  `formula`, `blank` -- typed fields, since the definitions' common subset has no type
  union), `replace_formulas`; at most 5,000 cells a call; a column the application
  withholds from the model refused (`withheld`). The result: `written`, `changed`, each
  cell's `old` type (at most 50 listed), `released`, `calculation`; refusals with every
  problem by code and address in `details`; never a value. Definitions: the core
  unchanged (4,069 estimated, about 6,022 counted by the proxy), every definition 4,280
  -> 4,627 (the guard 4,300 -> 4,650). The prompt's values line says what `cache`
  `invalidated` means (one sentence).
- **Formula freshness** (P0-4): every formula value read carries `cache`:
  `cached_unverified` (as last saved, no known invalidation, never checked to be current),
  `invalidated` (the workbook was written since it was opened -- every formula, workbook
  wide -- or arrived with `fullCalcOnLoad` or manual calculation) or `absent` (no cached
  value); and `external` when it refers to another workbook (`[1]Prices!B2`, `[1]!Rate`,
  or a defined name that does). In `xlsx_read` and `xlsx_query` per value; `xlsx_compare`'s
  cells; `xlsx_derive`'s result and `xlsx_validate_data`'s report and `xlsx_profile`'s
  columns as counts by status (`cache`); `describe`'s workbook `cache: "invalidated"`,
  and `external_formula` among the problems and a column's flags (beside the existing
  `external_links` count). A dataset or a `t:` source read from an invalidated cache is
  stale from the start (ooxml-edit's `Dataset.cache`), whatever the versions say: the deck
  and Word tools place it `stale`, with the counts in their `from`; a dataset derived
  before an edit is current again once it is undone. No evaluator: nothing is
  recalculated.
- Formula references (a part of E2): `xlsx_agent.formula`, a lexer of references only --
  strings, quoted and unquoted sheets, workbook indexes, cells and ranges with `$`, whole
  columns and rows, structured references, errors, functions and names -- with `shift`
  (the relative parts moved; names, structured references and strings untouched; off the
  grid or unreadable refused) and `is_external`.
- Tests: `tests/test_set_cells.py`; the shop fixture gains `array`, `external` and `calc`
  variants. Oracle: see the ROADMAP's E3 row.

- **The edit foundation** (0.2's E1; lane X, X2; ooxml-edit 0.51.0): `xlsx_agent.edit`.
  `with wb.batch() as edit:` is one step of ooxml-edit's `History` over the workbook's
  package: an error anywhere in it rolls everything back -- cells, shared strings, styles,
  `calcPr`, the calculation chain with its relationship and content-type entry -- and keeps
  the version (datasets stay current); an error caught inside it still rolls it back
  (`EditError` `rolled_back`); `wb.savepoint()` rolls back one part (the tool batch's ops).
  `wb.undo()` / `wb.redo()`: undo to the start is the bytes opened, redo the edited bytes;
  `wb.version` (`wb.revision`). The first write drops the calculation chain and sets
  `fullCalcOnLoad`; `wb.calculation_status` is `invalidated` then (`cached_unverified`
  before), read from the package, so an undo restores it. Each step closes with the
  shared strings' counts brought up to date and leaves an `EditReport` (`edit.report`,
  `wb.last_edit`): the cells written as ranges (capped at 50), the parts changed, the
  calculation status and the structure issues; never a value or formula, nor in the
  `xlsx_agent.edit` logger. `wb.validate()`: the structure check by code and address
  (`xlsx_agent.edit.structure`). `wb.save(target, kind=None)` and `wb.to_bytes(kind)`:
  the kind's main content type; `.xlsx`/`.xltx` refused while the workbook holds a VBA
  project; the saved bytes reopened and every written cell read back first (`readback`).
  The writes themselves are E3's; until then the internal hook `Workbook._write` writes
  one cell. Imports moved from `ooxml_edit.charts.workbook` to `ooxml_edit.sheets`
  (requires ooxml-edit 0.51.0).
- The shared `save_document`, `undo` and `batch` serve workbooks, in the core (E1):
  `save_document`'s `format` is `xlsx`, `xlsm` or `xltx`, its validation report the
  structure check against the one at open (a new issue refuses the save), its `saved` the
  cells read back and the calculation status; `undo`'s `scope` a sheet's name (a step that
  changed the parts every sheet shares is taken back by a plain undo only). The format's
  `problems` (what `open_document`'s `baseline_problems` counts) are now the structure
  issues; the cell facts stay `describe`'s. Definitions: the core 3,523 -> 4,069
  estimated (about 5,214 -> 6,022 counted by the proxy), every definition 3,746 -> 4,291
  (the guard 3,750 -> 4,300).
- The Excel oracle (E1): `pytest -m oracle` (never under xdist) drives Excel for Mac
  through `tests/oracle.py` and `tools/excel_resave.applescript`: one machine-wide lock in
  the Office group container, skipped when Excel runs or the lock is held, a repair prompt
  answered No and reported, only an Excel it started quit, results cached by content.
  The shop fixture (`tests/shop.py`, made in code) in five variants, as made, edited and
  undone: 15 of 15 open in Excel for Mac 16.106 without a repair; the control (a
  shared-string index out of range) is asked to repair.

- What a name that is no workbook tool means (round 9, N5; ooxml-edit 0.47.0): "no tool
  'xlsx_pivot': use xlsx_derive", with the best few tools in `valid_options` instead of
  every one. ooxml-edit reads the tools' names; `TOOL_HINTS` (`FORMAT.tool_hints`) adds the
  names it misses or settles wrongly: listing sheets or tables is `describe` (not
  `xlsx_read`), filtering or looking up rows `xlsx_query`, pivoting, grouping or
  aggregating `xlsx_derive`, statistics `xlsx_profile`, a diff `xlsx_compare`, validating
  `xlsx_validate_data`. No workbook tool runs in a batch, so a batch op's comment (N4) does
  not arise here. Data and tests only: definitions unchanged.
- Agents sharing one session (round 8, M1; ooxml-edit 0.46.0): views of one session
  (`session.view(roles=..., context=...)`) share the workbook and its datasets, each held
  to its own roles. Tests and the tools README only: no workbook tool or definition
  changed.
- Tool roles (round 7, item 9; ooxml-edit 0.45.0): every workbook tool is `review`'s, so a
  reviewer (`Toolbox(roles=["review"])`, `toolbox.session(roles=...)`; with `resolve` or
  `accept` alike: no workbook tool has comments or tracked changes) is sent the
  default's definitions unchanged (core 3,523, every definition 3,746 estimated; no strict
  tool) and runs every tool; a role set without `review` is sent only the session's tools
  and every read is refused naming the role. A reviewer's prompt has the role line, not
  told it may comment. Tests in `tests/test_tools_roles.py`; definitions unchanged.

- The loaded core's budget is now 6,500 tokens as count-tokens counts them (raised from 6,000
  by the user on 2026-10-17); the offline proxy and the online check use it.

- **`xlsx_read` names a row by key one way** (L8): the row is the target
  (`t:Parts/BX-17`); `key_column` is now `key`, as `xlsx_compare` names it, and
  `columns` picks a `t:` target's columns in order (`["Bin", "Count"]`). `key_column` and
  `row` are still read (as `key` and `target`, with a warning). A misread `key` works
  where it can only mean one thing -- a column that does not hold the key is read as a
  column to read, the row's key itself as the row -- with a warning, else is refused with
  what to do; several key columns are refused with the ones holding the key; a key not
  found names the key column that has it, or the rows with a key like it by position
  (`KeyIndex.near`). Definitions: the core 3,496 -> 3,523 estimated, every definition
  3,718 -> 3,746 (the guard 3,720 -> 3,750); the strict set unchanged.
- From ooxml-edit 0.36.0 (round 6, R5, R6): a text fact with a suffix that is no number
  format (`{{d:x/#1/avg:0.20}}`) says so and lists the forms; find_text's `slides` (decks
  only) takes slide ids: the core 3,490 -> 3,496 estimated, every definition 3,712 ->
  3,718 (the guard 3,716 -> 3,720).

- **Row ranges** (T3): `t:Products/#9:#16` names data rows 9 to 16 by position (from 1,
  the last included, as `#5` names one), `t:Products/#9:` row 9 to the last;
  `/#9:#16/Price` their one column, `/#9:#16/*` every column; `d:by_region/#2:#5` the
  same in a dataset. `#16:#9` is the same rows, `#9:#9` is `#9`, `#9:16` reads as
  `#9:#16`. `xlsx_read`, `find_text`'s `range`, `Workbook.read`/`resolve`/`expand`/
  `dataset` and a deck or document tool's `from` take them -- a slide table of rows 1-9 of
  a long table is `from: "t:Products/#1:#9"` -- with the withholding as before. A row
  past the last is refused (`position_out_of_range`, the range there is as the option):
  nothing is cut. `TableAddress.row_range` and `DatasetAddress.row_range`. The tool
  definitions are unchanged; the prompt fragment names the form.
- **Terms redacted from every text** (T15): `{"redact": ["Acme Corp", "re:Project\\s+\\w+"],
  "with": "[redacted]"}` in the declarations replaces each match -- literal terms case and
  white space aside (`whole_words` optional), or bounded regular expressions -- in every
  text the workbook gives: cells however stored, headers, comments, links, drop-down
  lists, number formats, an Excel table's column names, sheet names (shown and addressed
  redacted; declarations still name them as stored). A formula holding a match keeps its
  value, not its text; an Excel table or defined name whose name holds one is not listed;
  `find_text` never finds a term. The model sees only the replacement; `Workbook.redact`,
  `Workbook.redaction` and `Sheet.stored_name` for a program. No definition changes.
- **A hidden column ends at the next declared section**: a declared table's hidden
  column is hidden to just above the next table declared below it on the sheet, not to
  the sheet's last row, so a later section may show that column (was `hidden_elsewhere`).
- **Whole sheets hidden from the model** (T14): `{"sheets": "Notes", "hidden": true}` in
  the declarations withholds a sheet entirely -- it is no sheet of the workbook for
  `describe`, `open_document`'s count, reads by name or id, its Excel tables, the defined
  names on it, local to it or whose formula names it, `find_text`, the problems, a
  comparison, a drop-down drawn from it, a link to it and a declared table's glob; each
  refused exactly as a sheet, table or name the workbook does not have, the name never
  offered or listed. A formula elsewhere that reaches it keeps its value, not its text.
  `Workbook.withhold_sheets` and `withheld_sheets` for a program. No definition changes.
- **A declared table's header found by its text** (T16): `"header_row": {"match": ["Ref",
  "Item"], "rows": "8:40"}` finds the one row holding every text given (case and spaces
  aside), on each sheet, within `rows` or below the tables declared before it there; its
  rows run to the first blank row or the next match. None or several rows are refused
  (`no_header`, `ambiguous_header`) by row number. No definition changes.

- **`describe` lists the session's datasets** (T11; ooxml-edit 0.30.0, which it now
  needs): every `describe` -- of a workbook, a deck or a document -- gives `datasets`, each
  with id, columns, `types`, `rows` (a count) and `from`: `d1/t:Sales` for an
  `xlsx_derive` from a workbook (`define_dataset(..., origin=)`), `d:by_rep` for one from
  a dataset. Never a value. A derive from a declared table cannot take its hidden columns,
  and `table_dataset` leaves them out, so no listed dataset names one (tested). No
  definition changes.
- **Each compared row named by its label** (T19b): `xlsx_compare`'s row and cell
  differences carry the row's `label` -- its text in the table's first text column other
  than the key (named in the table's entry as `label`), visible cells only, at most 60
  characters -- so an answer names a row by what it is, not by its key alone. A column
  hidden from the model is never the label. Golden g2 is not re-recorded: its replay adds
  the labels to the recorded result. No definition changes.
- **Clearer descriptions** (T19): `xlsx_read`'s `key_column` says it is the column holding
  the key, `sources` that it is for `d:` only (its refusal on a `t:` or cell read says
  where it works and what to do instead), and `xlsx_derive`'s `sort` that it names output
  columns; a sort by another name is refused as "sort names an output column: one of
  ...", with the measure's column for an input column it reads, else a did-you-mean.
  Every definition 3,696 → 3,712 estimated (guard 3,700 → 3,716); the loaded core 3,474 →
  3,490.

- **A sheet's dates placed in the locale** (T18b): a date column's ISO text from `t:`, a
  derive's dates and a dataset labelled `date`/`datetime`/`time` are written in a deck or
  document in the session locale's day order, as a Python date is (`1/5/2026` en-US,
  `5/1/2026` nl-BE), and a chart's categories match them written ISO or in the locale
  (ooxml-edit 0.29.0). The workbook's own results and provenance keep ISO 8601; no cell's
  display text is produced, so the locale's writing is the only one. No definition
  changes.

- **Dates in a dataset made in Python** (T18): a Python `date`, `datetime` or `time` in a
  dataset is that type with no label (it was `text`, so `min` and `max` refused it), read
  as ISO 8601 text as a cell's date is; mixed with other values, the column takes the
  majority type as before. ISO text in an unlabelled column stays text (a column of codes
  that look like dates is not read as dates on its own) and is flagged `date_as_text`, so
  a refused `min` names the way out: the `date` label or `coerce: ["date_as_text"]`. Build
  one with ooxml-edit 0.28's `Dataset.from_records(rows, types={"opened": "date"})`; the
  labels are its `TYPE_LABELS` (`number`, `percent`, `date`, `time`, `datetime`, `text`,
  `bool`, `error`), now in the docs. In a deck or document a Python date is written in the
  session locale's day order (ooxml-edit); a derived date stays ISO text. Needs ooxml-edit
  0.28.0. No definition changes.

- **Golden g2 re-recorded** on the current `xlsx_compare` result (summary first, differences
  by key): the test no longer converts the replay back to the pre-X10 shape.
  `tools/record_goldens.py` writes the day it ran as the recording date.
- **Formulas over a hidden column** (T17's gaps): a visible cell's formula that reaches a
  cell a declared table hides -- by reference (`=D2`, `=SUM(Log!D:D)`), structured
  reference (`ChecksTable[Note]`, `[@Note]`, the whole table), a defined name over it or
  reaching it, `INDIRECT` or `OFFSET` -- is read with its cached value and without its text:
  `Value.formula_withheld`, and `"formula_withheld": true` in place of `f` in `xlsx_read`
  with `formulas`. A hidden column is now hidden from its header row to the sheet's end,
  below its table's rows too (cells above the header stay visible). `open_document`'s
  `tables` counts the declared tables. No definition changes.
- **A hidden column stays hidden, every way in** (T17): a declared table over an Excel
  table replaces it -- `describe` lists the declared table once, and `t:<the Excel table>`
  (with a column, row, key set or wildcard, in every tool) is refused as `declared` with
  the declared table as `valid_options` -- so a column the declaration hides is no longer
  shown through the Excel table's entry (its name, values and sample rows) or address. A
  defined name over hidden cells is refused and not listed or searched; a validation list
  drawn from them is not read (`reason: "withheld"`); `Workbook.read` gives them blank;
  another declared table that shows them is refused (`hidden_elsewhere`).
  `Workbook.tables` leaves a replaced Excel table out (`Regions.excel_tables` has all).
  No definition changes.
- **A title is no region**: a lone cell with nothing under it (a title, a caption, a lone
  number or date) is no longer listed by `describe` as a detected region with no rows, over
  a declared table or not; it stays a cell for `find_text` and reads. Text two rows above a
  detected region's header (a blank row between) is that region's `title`
  (`Region.title`, `Region.caption`). On the end-to-end workbook `describe` drops from 694
  to 552 estimated tokens. No definition changes.
- **Comparisons by key, summarised per column** (X10): `xlsx_compare` names every cell
  changed by key, `t:Products/SKU-2/Price` (in `at`, in place of `table`, `key` and
  `column`; the values keep their sheet addresses), and every row added or removed by key,
  `t:Products/SKU-6` (its `at` was its position). Each table's entry opens the result with
  a summary on the first page: per column the cells changed, and for numbers, percents,
  dates and times how many went up and down and the largest move each way by key
  (`"max_up": "t:checks/A190/rating +2.5"`, a date's in days, `+7d`); text and lists count
  as changed only; the rows added and removed by key (ten each, the rest counted). In
  Python, `CellChange.at`, `CellChange.delta`, `RowChange.at`, `TableDiff.by_column()`
  (`ColumnSummary`). No new parameter; the description grows by 12 estimated tokens.
- **Cleaning text** (X6): a declared field takes `clean` -- `strip` (a leading label, a
  pattern matched at the start within the cell's first 256 characters), `collapse_space`
  and `split` (a literal separator: the value becomes a `list`, a new value type; a tuple
  in Python, a list in JSON). The caller's configuration, so no definition changes;
  applied once, where the table is read (reads through it, describe, query, profile,
  derive, compare, checks, a deck's or document's `from`), never to the header, a hidden
  column or the key column (`clean_key`). A changed value says `cleaned` and keeps
  `original`; `xlsx_read`/`xlsx_query` pages count them (`cleaned`), `xlsx_profile` and
  `describe` flag them, `xlsx_derive` counts them per column (`Derived.cleaned`), and a
  `t:` source warns (`CleanedWarning`, among the deck tool's warnings) and places a list
  as one cell with a line per item. Lists: `eq`, `in`, `contains` pass when any item does;
  `count` counts them; other functions, `group_by` and `pivot` refuse them; validation
  checks their items as text. Patterns are compiled when declared and refused
  (`bad_pattern`) when their backtracking could grow past the square of what they see.
- **Declared tables** (X3) and **key-value tables** (X7): the application declares its own
  tables from its configuration, as plain data -- `Workbook.declare_tables`, the format
  (`xlsx_agent.tools.format(tables=...)`) or a session (`xlsx_agent.tools.declare`); no tool
  takes them, so no definition changes. Sheets by name or glob; a table over several
  sheets with one header, read as one, every value keeping its own cell's address and keys
  found on any sheet; header row, first and last data rows, columns; a key checked unique
  across the sheets; column ids (the header still finds the column) and descriptions,
  shown by `describe` (`about`) and `xlsx_profile`; columns hidden from the model, left out
  of every tool's results and refused when named, their cells `withheld` from reads of the
  sheet and from `find_text`. The sheet is not a column (no `_sheet`). Key-value tables,
  `t:run/<field>/value`, shown compactly by `describe`; a two-column block of facts with no
  header is detected as one -- so `describe` of a workbook with no declarations changes
  where such a block was listed as `header_unclear` (`header_not_text`): it is now a
  region, with its fields. Problems met only in a hidden column's cells are not listed;
  one met there too is counted and placed at its other cells only. A declaration that does not fit is refused naming the entry
  (`DeclarationError`: code, path, valid options), before any table is kept; at
  `open_document`, `refused`. `Value.origin` and `Value.place` give a value's own cell;
  `Region.where` its table's range on the sheets.
- **Tables as sources** (X1; ooxml-edit's O3, whose 0.22.0 is now the floor): the xlsx
  format registers a `t:` resolver and `merge_sources`, so pptx-agent's `ppt_add_table` and
  `ppt_edit_table` and the shared `edit_chart` take a workbook's table as their rows
  (`from: "t:Products"`, `t:Products[Price]`, `t:Products/*/Price`, a key set's rows). Values
  typed as `xlsx_read` gives them, nothing coerced; each value's source is its cell by key
  where the table has a key column (as a derive's), else its cell address, and a placed
  column's are merged into ranges or one key set. One value is refused
  (`invalid_arguments`, `not_rows`), and a table over `Limits.max_dataset_cells` before a
  cell is read (`limit`). The workbook is only read. In the library:
  `Workbook.dataset(address)` (`table_dataset`) and `merge_sources`. No tool definition
  changes; the workbook prompt says that a slide or document table takes `t:` or `d:`.
  Tests fill a deck's table and chart from a workbook in one session (pptx-agent and
  pptx2svg join the `test` extra).
- **Dates** (X4): `xlsx_derive`'s `first` and `last` (row order, any column);
  `coerce=["date_as_text"]`; a refusal of a column of dates or numbers stored as text names
  the issue, its count and first cells, and the coercion that reads them; `date_as_text`
  is its own reason for a cell left out; `xlsx_profile` gives the range of dates stored as
  text (`date_text`).
- **Addresses by key** (X2): `*` for every row or column (`t:Products/*/Price`,
  `t:Products/SKU-0042/*`) and key sets (`t:Products/{SKU-0042,SKU-0043}/Price`) in
  `xlsx_read` and the library; `Workbook.expand` gives what an address covers one cell at
  a time, by key (a coverage selector); `Workbook.declare_key` names a table's key column.
  A derived value's sources are written by key when its table has a key column, and so
  still name the same cells after rows are inserted or sorted (ranges otherwise, as
  before); results count sources in units (a range, or one key). A key that is `*` or
  begins with `{` is now quoted: a bare one no longer parses as a key.
- **Text lengths** (X5): `xlsx_profile` gives median and max words beside characters and
  the address of the longest text; the `words_gt` filter finds text over a word limit.

Requires Python 3.11-3.15, lxml, ooxml-edit 0.57.0 and ooxml-common 0.15.0 (neither on
PyPI yet: install them from source first).

## 0.1.0 (2026-10-13) -- read and derive

The first version: workbooks as a source an agent can describe, query and derive from,
every derived figure traceable to its cells. Nothing is edited or saved yet (0.2).

- **Open** (R1): `Workbook.open` from a path, bytes, a binary file or an `OpcPackage`;
  `.xlsx`, `.xlsm`, `.xltx`, `.xltm`; `.xls`, `.xlsb` and encrypted workbooks refused with
  an `OpenError` code; ooxml-edit's zip limits checked before unpacking; `to_bytes`
  byte-identical.
- **Addresses** (R2, R4): cells, ranges, whole sheets (`Stock!`), quoted sheets, sheets by
  id (`#3!`), tables and names (`t:Products`, `t:Stock!Prices`), detected regions
  (`t:Stock!A1`), columns, values by key, rows by position, datasets (`d:by_region`).
- **Cell reader** (R3): a streaming pass with shared strings indexed once; typed values
  (number, percent, date, time, datetime, text, bool, error, blank) in both date systems;
  cached formula values and `no_cached_value`; merges, arrays, comments, hyperlinks;
  `r`-less rows; numbers and dates stored as text recognised in the caller's locale.
- **Tables, names and regions** (R4): ListObjects, defined names over ranges,
  `declare_region` for merged or multi-row headers, single-row header detection, key
  columns.
- **Profile and catalogue** (R5, R6): per-column type and mix, fill, min/max/mean,
  distinct values, text lengths, formula share, validation lists and flags; a catalogue of
  the workbook within a token target.
- **Query, find** (R8, R9): filtered, sorted, paged rows; text found by address and kind.
- **Derive and datasets** (R10, R11): count, sum, mean, median, min, max, share and
  distinct, with `where`, `group_by`, `bins`, `pivot`, `sort`, `top` and `round` (half away
  from zero); every value with its source cells and the cells left out by reason; kept as
  ooxml-edit datasets (`d:<id>`), read back by address and derived from again.
- **Compare** (R12): two workbooks by sheet id, table name, row key and cell type.
- **Validate** (R13): a declared schema -- sheets, tables, keys, column types, required,
  unique, ranges, steps, enums, validation lists, patterns -- with problems by code and
  address, never cell text.
- **Tools** (R6-R13): `xlsx_agent.tools` for ooxml-edit's `Toolbox`: the shared
  `open_document`, `close_document`, `read_blob`, `describe` and `find_text`, and
  `xlsx_read`, `xlsx_profile`, `xlsx_query`, `xlsx_derive`, `xlsx_compare`,
  `xlsx_validate_data`. The locale is the session's (`Toolbox(locale=...)`); the reader's
  `grouping` and `local_dates` are `xlsx_agent.tools.format(...)`'s.
- **Performance** (P1): a row index so a later page starts near its rows, passes that type
  only the columns they look at, a one-pass `describe`, `find_text` reading only what may
  match.
- **Release** (R14): the loaded core counts 4,958 tokens on Claude (claude-sonnet-5-5's
  count-tokens; budget 6,000), checked by `tests/test_tools_online.py` (marked
  `provider`); the tools README per provider (`src/xlsx_agent/tools/README.md`);
  `docs/api-tour.md`; golden transcripts of three read-and-derive tasks recorded on
  Claude and replayed offline (`tests/test_golden.py`).

Requires Python 3.11-3.15, lxml, ooxml-edit 0.20.0 and ooxml-common 0.15.0 (neither on
PyPI yet: install them from source first).

## Dependencies

lxml, ooxml-edit and ooxml-common, and nothing else at runtime (ROADMAP.md, "Decisions
already made", 6). Neither sibling is on PyPI yet: install them first from sibling checkouts
(`pip install -e ../ooxml-common -e ../ooxml-edit`) or from their repositories, as CI does.
`pyproject.toml` names versions, never URLs, since PyPI refuses a distribution whose
dependencies name one. Each floor is the first version with what this package uses; what
each earlier version added is in that package's CHANGELOG. `pyproject.toml`'s version is
the one this file's top version section names, and `xlsx_agent.__version__` the same
(`tools/check_version.py`, run by CI's `build` job).

- `ooxml-edit>=0.113.0`: the format-neutral editing core the siblings share (the OPC
  package with parts as their original bytes, the safe parser, the history, the tool
  layer with workbooks a kind of the shared tools, the session's locale and datasets, the
  sources resolver hook, and `ooxml_edit.sheets`, the lossless cell writer the edits and
  addresses are built on). 0.54.0 carries `ooxml_edit.markdown` and `sheets.RichText`,
  the Markdown cells (X3b); 0.57.0 the format's `touched` hook, by which a result names
  the sheets a call changed (round 13, R2); 0.70.0 the shared tools sent with a workbook's
  parameters only (round 23, V3); 0.72.0 `define_dataset(also=...)`, by which a joined
  dataset goes stale when the joined side changes (round 25, X1); 0.78.0
  `shared.READ_BATCH`, many reads in one call (round 32, R15); 0.84.0 a check of numbers
  in a deck's or document's text against the open workbooks (`value_sources`,
  `Dataset.formats`; round 36, R28); 0.95.0 a cell's format and a row's height and format
  set on their own (`Worksheet.set_style`, `set_row_height`, `set_row_style`, `cells_in`,
  `Styles.add_format`; round 44, R53); 0.96.0 the shared document properties
  (`ooxml_edit.properties`; round 44, R62); 0.99.0 parts kept as their compressed ZIP
  entries until edited (`OpcPackage.part_entry`; round 46); 0.105.0 `Dataset.markdown`, a
  text value's Markdown beside it (round 48, R86); 0.113.0 `orNumber`, a string parameter
  that takes a number too (`xlsx_record_values`' `value`, round 54) -- the floor.
- `ooxml-common>=0.44.0`: standard library only, named for what is imported from it
  directly: the package kinds (`xlsx`, `xlsm`, `xltx`, `xltm`), themes and measured text
  widths, from 0.15.0 the shared locale (`locales.Locale`), the reader's locale, from
  0.29.0 the shared reading of a number format code (`numfmt`), and from 0.42.0 a face's
  own advance widths (`text.fontmap.own_metrics`) with Aptos Narrow's, and from 0.44.0 a
  part's compressed entry read whole or streamed (`zipparts.ZipPart`) -- the floor.
- `lxml>=4.9`: the XML tree every part is read and written in.
- `pptx-agent` and `pptx2svg>=0.2.0` (`test` extra only): a deck filled from a workbook's
  table in one session (`tests/test_sources_deck.py`), and a deck's text checked against a
  workbook's values (`tests/test_numbers_deck.py`, pptx-agent 0.1.17); 0.2.0 is pptx2svg's
  first tagged version.
- `docx-agent` (`test` extra only): a workbook's rich-text cell written into a Word
  document by reference, as list items in its list styles (`tests/test_sources_document.py`,
  docx-agent 0.1.81).
- `ruff==0.17.2` and `mypy==2.4.0` (`dev` extra only, with the `test` requirements):
  pinned, as CI's `build` job installs them, so a new release changes nothing until both
  are raised together.

