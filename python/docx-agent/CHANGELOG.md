# Changelog

docx-agent has not been released to PyPI. Each version that reaches `main` is tagged
`v<version>`, from 0.1.0, the first tagged. The public repository starts from a single
snapshot commit; the development history before it is summarised here.
[`ROADMAP.md`](ROADMAP.md) has the detail of every phase.

## 0.4.15 -- v2027.01.01

### Fixed

- `edit_chart` (`text`, `labels`, a rename's `text`) and `set_properties` (`title`, `subject`)
  fill in a reference to a value (`{{d:x/#1/y}}`), as the text tools do. Until now the code
  itself was written. A reference that names no value is refused; `\{{` writes the braces as text.

## 0.4.14 -- v2026.12.30

### Added

- The logger `ooxml_core.fonts` warns once about each font file in your folders that cannot be used, and says at level `INFO`, one line per
  family, which file and version each face comes from.

### Changed

- **Your own fonts now go before installed ones.** A font in a folder you name (`font_dirs`, else `OOXML_FONT_DIRS`) is used before a copy that
  happens to be installed on the computer, for line breaks and for pictures, face by face. Until now the installed copy was used. Text in
  charts and drawings follows. Nothing changes where you name no folder.
- One limit in Word documents: a variable font whose default is not its regular, such as Raleway, is not found by its family name in your
  folder. An installed copy is then used, as before. Give the static files of such a font instead.

- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send, and a toolbox made of some of `TOOLS` follows the tools it has. For the core
  tools (`groups="core"`) the text goes from 1,015 to 843 tokens.

  - Without a tool that reads a document, one line says that its state is in the task and in the replies.
  - Without `save_document`, an agent that edits and has `check` is told to run it before it finishes.
  - Nothing tells an agent that only reads to change or save.
  - A writer without the `accept` role (`roles=["review", "edit"]`) is told that `word_changes` lists tracked changes, no longer that it
    accepts and rejects them.

  With all the tools the text is the one you have, byte for byte, and so is a reviewer's given by `roles=["review"]` alone. If your model
  searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with names the line about searching is
  left out.

### Fixed

- `font_dirs=[]` now means no folder for Word documents too. The environment variable `OOXML_FONT_DIRS` was still read.

- A chart's negative values are drawn as Word draws them. A bar under the axis is white with a thin black line where the file does not say
  `c:invertIfNegative`, or says yes, for the series and for each point of its own (a file by Office 2007 or older means no by saying nothing);
  its gradient runs the other way, its pattern swaps its colours, and a colour named for it is used. The names stand beside the axis line on
  the side of the lower values, at the right of lying bars too, and take room only where they stand outside the plot. A value's label follows
  the way its bar runs.
- An axis crossed at a stated value (`c:crossesAt`) is drawn at that value, and bars and areas start from it, in charts of positive values too.
  Before, it was drawn at zero. Scatter charts still do not read the value.
- Bars in three dimensions start where their axis crosses, and the names under a plot crossed at its minimum are no longer cut off.
- A bar's label is moved in where it would pass the chart's edge, and one by the end or in the middle of a bar shorter than it starts at the
  bar's foot. This also moves labels of positive values.
- In Word documents the first and the last number under a chart of lying bars stand half outside the plot, as Word draws them. The plot of
  such a chart, of positive values too, moves by up to half a number's width.
- Turning a line back into columns (`edit_chart`, `set_series_type`) no longer leaves out `c:invertIfNegative` on the points that were
  formatted one by one. A negative one of those columns was white in Office, whatever colour it had been given.

- A picture could be lost from a Word document that several writers edit at once: copied from another document that shows the same
  picture, while another change took away the only other place that showed it. The saved document then pointed at a file that was
  not in it. The copy is worked out again now.

- Pictures and charts in a Word document edited here and in Word at once, when the version saved in Word came in: one shown there from a
  file taken away here had no file; one taken away here left a link to a missing file; and one shown there could silently show another,
  added here since under the same file name. Each keeps its own file now. A link added here also stays when the only other link to that
  address was taken away there.

- A picture or a link could stop working in a Word document that several writers edit at once: added in a place that already had the same
  picture or address, while another change took that one away. The new picture or link then pointed at nothing. The change is
  worked out again now, for pictures, links and links in Markdown. Such a change, undone past another editor's version, can no longer be
  redone once something else changed after the undo: the refusal says to make the change again instead.

- A chart title of several formats keeps them by words when `edit_chart` changes it: bold no longer ends inside a word.

## 0.4.13 -- v2026.12.28.2

### Changed

`render`'s definition no longer has `fast`: it promised a quicker image with approximate pixels, and the image has been exact all along. A call that gives it is still answered.

## 0.4.12 -- v2026.12.28.1

### Fixed

- A chart's automatic value axis leaves zero where Word does. Columns of 90 and 95 stand on an axis from 87 to 96, not from 0 to 100, so their
  difference shows. It is so for every chart type where the values lie within a sixth of the farthest one. State a minimum of 0 to keep
  zero. With only a maximum stated the steps are counted down from it, and values that are all 0 have an axis from 0 to 1 by 0.1.

- The names along a chart's axis and in its legend end their lines where Word (measured on a Mac) draws them ending, and
  keep their spaces. Two spaces stay two. A narrow no-break space (U+202F, as in French numbers: 10 000) and a figure space hold a
  name together, where they broke it. A long name may break after a dash (2019-/2020). A name with its own line break is cut at that
  break. In a legend, a word wider than the legend is broken, where it ran on.

- A chart's value axis is drawn as Word draws it where its minimum, maximum or major unit is stated. The numbers, tick marks and
  gridlines stop at the stated maximum: from 0 to 37 by 10 ends at 30, where a 40 was written outside the chart. What is not stated
  fits what is: from 3 by 10 for values up to 41 ends at 43, and with a minimum of 50 for values up to 95 the step is 5.

- A number placed from a source without a format is written as people read it: with the digits it was written with, in plain
  decimals (0.00001, not 1e-05), and a calculated one shorter (0.333333333, not 0.333333333333333; 123456789012, not
  123456789012.345). An exponent is written only from 1E+15 and under 0.000000001. This holds for table cells, chart categories
  and references; a calculated value of a percent column has at most two decimals (33.33%), and a very small one two
  significant digits (0.0033%).
- A number that is not finite is refused as a table cell, a chart category or a reference, and the message says so.
- A reference with a number format rounds as Excel does: 0.285 * 100 through `0` is 29, not 28.
- `edit_chart` finds the rows of categories that were made from logical values (TRUE) or fractions (1/3), which it refused.
- `word_edit_table` `sync` leaves a number written the earlier way as it is: only a changed value is a change.

## 0.4.11 -- v2026.12.28

### Fixed

- Charts write their numbers as Word does: `General` in full in labels (1234.5678, not 1234.57) and in nine characters along an
  axis, dates in labels as dates, and an axis of shares in its own number format where it has one.

- A character a page's face does not have is drawn, in pictures and in text as outlines, in a face
  chosen by Word's fallback order, then by the text's style and weight, not in the first face that
  has it (which could be a slanted one). In a chart's or a text box's line only that character
  changes face.
- Text as outlines keeps its size where one line mixes faces with other units per em.

## 0.4.10 -- v2026.12.26.1

### Added

- `edit_chart add` takes `connector` for a dot chart: a line from the axis to each dot, or from a category's lowest dot to
  its highest.

- A row named by a key that differs from the record's by leading zeros or a letter prefix alone (`7` for `007`,
  `12` for `R-12`) is found, in `{{...}}` and in `from`, where exactly one record matches; a warning names the key
  asked for and the key used, and the document keeps the key used. Several matches are refused with their keys or
  rows. A table's `sync` still matches keys as its `match` and `loose` say.

### Changed

- `word_find_asset` takes several searches in one call: `queries`, at most 12, each answered under its own
  query. `query` stays as it was.
- `word_find_asset` takes a `style`, such as `line` or `solid`, read from the catalogue's folder names, or from ids, file
  names and keywords. A style the catalogue does not have is said, and the search goes on without it.
- `word_find_asset` lists assets that match only some of the words after those that match all, with the words that
  matched, and counts the matches its limit left out (`more`). Words such as icon, outline or logo no longer
  have to match. An empty answer names the closest words in the catalogue.

### Fixed

- The legend of a chart with one series lists its categories, each in its point's colour and marker, where
  a point has a look of its own or the colours vary, as in PowerPoint. Until now it named the series.
- A chart with plots on two pairs of axes is drawn whole: a scatter over bars, lines or areas too, with
  the second pair's axes where they cross the plot, and on one scale where a value axis is deleted.
- Error bars are drawn: fixed, percentage, standard deviation, standard error and their own numbers, one
  side or both, with and without caps. An automatic axis reaches their ends.
- The x in a scatter point's label is written in the label's own number format.

- The names along a chart's axis are drawn as Word draws them where they do not fit: wrapped,
  turned by 45 or 90 degrees, every second or third left out, and cut at a word with an ellipsis.
  Until now they were turned by 45 degrees at most, none was left out, and one was cut inside a word.
- Long names down the side of lying bars wrap to half the chart's width; until now they took the
  plot's place.
- A rotation (`bodyPr rot`) or a label skip (`tickLblSkip`) an axis states is followed.

## 0.4.9 -- v2026.12.26

### Changed

- `edit_chart` `set_values`: a series whose every value is the same as the chart's to 15 significant digits (those Excel shows) is not changed; where one value is another, all are written exactly as given.

- A table or chart filled from a workbook takes a formula's calculated value where the workbook has no saved value Excel would keep, without a warning. One that is not calculated is placed with its saved value, or blank, as before; the warning now also says why.

- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (they were 3.10 and
  2.17; glibc for ooxml-core's wheels, which this package installs).

### Fixed

- A regular expression with a back reference now ignores case where the search does, as in Python: `(?i)(\w+) \1`
  finds "The the".

- A table nested in a shaded cell keeps its borders when rendered: before, the cell's shading was drawn over them. Its borders and shading now stop at the edges of its cell, as on Word's screen; its text is still drawn whole.
- A cell under a border thinner than its neighbour's is shaded up to its own border, and the borders below a table's last row all start at the same height.
- A paragraph with borders or shading that wraps beside a drawing, or goes on in another text column, keeps its bottom border and has its own box in each column.

- A paragraph's borders and shading are drawn in table cells too when rendered, cut off at the cell's edges as Word cuts them: before, they were missing, and white text on a dark shaded paragraph in a cell could not be seen.
- Neighbouring paragraphs that share one box keep it over the space between them, and the border between them lies inside the side borders. Shaded neighbours without borders are shaded over that space too.
- The box of a paragraph with a hanging indent, such as a list item, starts at its first line.

- A table beside a drawing, or going on into a text column of another width, no longer renders with its text overlapping, repeated or missing: it is placed and broken as Word does it. Page counts of documents with such tables may change.

- `undo` with `redo` and no caller named, refused because the same text changed since, replies `entangled`, names the paragraph and says what to do next. Before, it replied `internal`. A named caller's undo through the session's own call (`session.view(context=...).undo(doc)`) changes its error code the same way, from `internal` to `entangled`.

## 0.4.8 -- v2026.12.25

### Fixed

- `word_find_asset` runs inside `read_batch` and `batch`.

## 0.4.7 -- v2026.12.24

### Fixed

- `check` with `include: ["contrast"]` is refused saying that `contrast` is an argument of its own, with an example (4.5), beside the allowed values; so for any argument given as a value of another.

## 0.4.6 -- v2026.12.23

### Changed

- Opening a report allocates about a quarter of what it did (139 MB against 591 MB for a made-up report of 50,000 paragraphs) and keeps less than half as much. The problems a report opened with, and its paragraphs' texts, are read by the first call that needs them, not at open. Ids, replies, renders and saves are unchanged. Efficiency E11.

### Fixed

- A document whose header or footer holds a frame (`w:framePr`, often around the page number) is laid out and rendered, with the frame where Word puts it. Before, such a document was refused. Some frames are still refused, with the paragraph and the reason named: one that reaches the body's text, one that an inside or outside alignment gives another height on every other page, one with a table that would go beside it, and one with a floating drawing in it.

- A document with a floating table nested in a table's cell renders all its pages: the table is placed, wrapped and split across pages as Word does it. Before, the render stopped at that table.

## 0.4.5 -- v2026.12.20.3

### Added

- `open_docx`'s converter has a public `counters()`: what the last reading to its end met and held at most, as a dict, `None` before one (docs/convert.md lists the keys). Round 72.

### Changed

- Cells copied from a workbook show fraction number formats as Excel does (measured): `# ??/??` shows `26/43` for 0.6045, not `55/91`, and `?/10` shows tenths (`5/10`, not `1/2`).

## 0.4.4 -- v2026.12.20.2

### Added

- `markdown()` and `write_markdown()` take `cell_descriptions`: `"inline"` (the default, unchanged), `"after_table"` or `"auto"`, where a table cell's picture or embedded-object description is written: in the cell, or after the table as a note `[^picture-N]:` the cell points to (see docs/convert.md). Round 72.

- `markdown()` and `write_markdown()` take `before_chars`: a describer callable is then given the request too, with the record as read so far and the Markdown before the marker (see docs/convert.md). Round 72.

### Changed

- `word_read`'s `total` comes on the last page only. A page with a `next_cursor` no longer says the Markdown's length, because the page read no longer reaches the end of the document. The last page (no `next_cursor`) gives `total`, the Markdown's length in characters, as before. To learn the length, read on to the last page. Page text and `next_cursor` are unchanged. Efficiency step E6.

- Cells copied from a workbook show built-in number format ids as Excel shows them in the locale (en-US, nl-BE, fr-BE measured): a date in built-in format 14 is `1/15/24` in en-US, not `01-15-24`.
- Dates written for the fr-BE locale use Excel's French (Belgium) short day names, without a dot (`lun`, not `lun.`).

- `prepare()` reads a lossless JPEG (grey or RGB, 2 to 16 bits a sample): decoded whole within the 512 MiB whole-decode budget (checked from its header before decoding: about 64 Mpx grey or 14 Mpx RGB at 8 bits), each sample shown at 8 bits as round(v × 255 / (2^bits − 1)), as libjpeg-turbo and Pillow show it. Before, it was a `ValueError`. Arithmetic-coded and 12-bit JPEGs are still refused, and the refusal now names which ("an arithmetic-coded JPEG", "a 12-bit JPEG"). Round 72, r72-r4a.

- `prepare()` reads a TIFF (its first page); before, it was a `ValueError`. It is read one band at a time (a strip, or a row of tiles), so a large one never sits in memory whole: uncompressed, PackBits, LZW and Deflate (with or without the predictor), CCITT fax (Modified Huffman, Group 3 1-D, Group 4, either bit order) and JPEG; 1 to 16 bits a sample, grey, RGB, palette or CMYK, with or without alpha, in strips or tiles, chunky or planar. `format` is `"tiff"`; `notes` says when there is more than one page. A band over 512 MiB, and kinds not read (floating-point samples, CIE L*a*b*, 2-D Group 3, old-style JPEG...), are refused before anything is decoded, naming which. Round 72, r72-r4b.

### Fixed

- `word_read` reads only the page it returns. It used to write the whole document as Markdown before cutting out the page: on a made-up report of 50,000 paragraphs the first page took 12.4 s of CPU, and now takes 0.16 s. Now it reads the story's blocks a chunk at a time until the page is full, and keeps where it stopped with the version, so the next page goes on from there. List numbers, the list marker after another list and the blank lines between blocks are carried along; footnote definitions are written by the last page, as before. `word_inspect`'s pages no longer copy the story's block index on every chunk. Page text and `next_cursor` are unchanged, byte for byte. A read with `stories: "all"`, and a range that is not the body or a span of blocks (a section, a cell or row, a bookmark or text range, a content control), is still read whole. Efficiency step E6.

## 0.4.3 -- v2026.12.20

### Added

- `word_inspect` takes two new arguments, `detail` and `cursor`.
  - `detail: "outline"` gives, for each block, its id, style, construct and level, and the first 48 characters of its text. A table gives its shape, and a content control gives the outlines of its blocks. Formatting is left out. On the made-up 5,000-paragraph reports the outline is 0.10 of the full reply, and 0.18 of it on the version without tables. `full`, the default, is the reply as before.
  - With `cursor` (`""` for the first page, then `next_cursor`), a long target comes in pages. Each page holds whole top-level blocks within the reply's budget, with the styles, notes, comments and revisions those blocks reference. The pages joined are the reply unpaged.
- The body, or a span of blocks, is read one page at a time, so a page costs about the same anywhere in the document. Paging all of the 5,000-paragraph report took about 11 s of CPU over 240 pages, about 45 ms a page; the outline took about 3 s over 33 pages. Any other target is read whole on each call and then paged.
- A cursor from another version of the document is refused, with the call for the first page.
- Without the new arguments every reply is unchanged, byte for byte, with one exception. When a reply is over the budget, the envelope that cuts it now carries a `try_call`: the same call with `cursor: ""`.
- The definition grows by 203 characters, 47 o200k tokens. Round 70.

- `docx_agent.convert`: each picture's record now says what it shows and where it sits. New fields:
  - `caption`: the caption paragraph directly after the picture (else the one directly before it, in the same story or table cell). A caption paragraph has the Caption style, under any localised style id, or holds a `SEQ` field. For a floating picture, a caption in a text box anchored beside it counts first.
  - `heading`: the text of the body heading the picture comes under.
  - `sha256`: the digest of the picture part's bytes. The same picture gives the same key in any document.
  - `pixels`, `format` and `content_type` of the picture part.

  Embedded objects gain `sha256` and `heading`; `media()` gains `sha256`. `pictures()`, `embedded()` and `media()` take `hash=False` to skip the digests. Otherwise each part is hashed once, on the first call, and the digest is kept. A picture in a table written as HTML now has an `offset`, where its `<img` starts. The records are now `ooxml_edit.convert`'s, shared by every format's converter.

- `docx_agent.convert`: `markdown()` and `write_markdown()` take `picture_text` and `embedded_text`, a mapping or a callable giving a description for each picture or embedded object, by ordinal. The description is written after the block that holds the marker (indented in a list item, quoted in a quote), or inline after the marker in a table cell, and the records' offsets follow it. A callable may return a future: the reading goes on while answers are outstanding, within `ahead` (64) answers and `max_held_bytes` (8 MiB) of held text, so the caller decides how many run at once. Without either argument the Markdown is unchanged.

- `docx_agent.convert`: `Converter.prepare(target, *, max_side=2048, tile=1536, min_shrink=2.0, overlap=0, formats=("jpeg", "png"), quality=85, max_tiles=64, min_detail=None)` makes a picture ready for a vision model. `target` is a `Picture` or `Media` record or a part name; an external picture is refused (never fetched).
  - The overview's long side is at most `max_side`. A picture the overview shrinks by more than `min_shrink` also gets tiles at source resolution, halved as often as `max_tiles` needs (said in `tile_scale` and `notes`), each with its detail; `min_detail` lists blank tiles in `skipped` instead of making them. `tiles()` makes them one at a time as the decode reaches them, holding rows only.
  - Formats: a JPEG picture stays JPEG; a picture with alpha, a palette or vector content (EMF, WMF, SVG) is PNG; any other opaque picture (a PNG, WebP or BMP), with both formats allowed, is written in the format that is smaller at its overview, and `notes` says which and by how much. A photo comes out JPEG; a drawing, chart or screenshot comes out PNG (a made-up 100 MP plan's tiles: 742 KB as PNG, 10.7 MB as JPEG). `formats="png"` or `formats="jpeg"` forces one (transparency flattened onto white for JPEG, and noted). `quality` (1 to 100) is JPEG's. An empty `formats` or a `quality` outside 1 to 100 is a `ValueError` saying what to send.
  - JPEG pictures, baseline and progressive, are read with our own decoder, whose output equals libjpeg-turbo's. A baseline JPEG is read row by row: a made-up 96 MP photo's overview and all 48 tiles peak at about 19 MB. A progressive JPEG is read once a pass: the same photo's overview and tiles peak at about 71 MB and take about 10 s of CPU, and `notes` says how many passes were made. An arithmetic-coded, lossless or 12-bit JPEG is refused with a `ValueError` saying to send a baseline JPEG or a PNG. PNG is read row by row; an interlaced PNG, a GIF, a WebP and a BMP are decoded whole within the rendering budgets; TIFF is refused, naming the formats that are prepared.
  - Every call releases the interpreter: threads may prepare many pictures at once.

### Changed

- `docx_agent.convert.Converter` is ooxml-edit's converter (`ooxml_edit.convert.Converter`), shared with pptx-agent's `open_pptx`; nothing changes for a caller. `NotAWordPackageError` is now a subclass of `NotAPackageError`, the refusal every format's converter gives.

### Fixed

- A chart with two value axes of the same XML (a duplicate axis) finds its value axis, and an axis edit lands on the axis it names.

- Blocks of the same XML in one document are always told apart, even before they have ids of their own: two equal content controls are each named as themselves in `touched`; an alternate-content branch repeated as two equal choices is read once; the second of two equal text boxes in one run has its own path; a merged pair of equal cells in a row reads its own cell; a repeated paragraph no longer takes the first one's key; and a formatting check or a table's row keeps of an equal paragraph or nested table in another cell is read for that cell. A list copy that continues the list before the place reads every paragraph up to the place.

- `word_inspect` resolves each table once for all its cells. Before, the whole table was resolved again for every cell, so a body with tables took time that grew with the square of each table's cells: on a made-up 5,000-paragraph report with 40 tables of 25 × 6 cells, `word_inspect` of the body took 9.0 s of CPU and now takes 1.9–2.1 s. The reply is unchanged, byte for byte. Round 70.

- `word_inspect` writes its reply once, straight from what it reads, instead of building it as a JSON tree, copying that tree into the reply and writing the copy out. A paragraph's effective formatting is written once per call for each style and direct formatting, and a cell paragraph's place in its table is looked up once instead of three times. A reply over the size budget is no longer held whole before it is cut. The reply is unchanged, byte for byte. Round 70.

## 0.4.2 -- v2026.12.18

### Added

- `docx_agent.convert`: a Word document's body read as Markdown where the file lies, with memory that does not grow with the document (`open_docx(source)`, then `markdown()` in chunks or `write_markdown(sink)`); the pictures and embedded objects met, the package's pictures described, a part streamed as it is inflated; typed refusals `EncryptedDocumentError`, `NotAWordPackageError` and `PackageLimitError`, and limits set by name instead of a size cap. docs/convert.md lists what it reads and where it differs from a whole reading.

- `docx_agent.convert.open_docx(source, comments=True)` lists the document's comments after the other stories, each a quote naming its author with the text it is anchored to (`> Comment (Ann): Source?` then `> On: "grew by half"`), where it raised `ValueError` before. The converter also reads tables, headers and footers, footnotes and endnotes now (docs/convert.md).

- A co-authoring refresh (`HostedSession.refresh`) can name the document version another editor's save was made from by that file's bytes (`base_data`) instead of a token: a file this session saved, a version it keeps with new `docProps` stamps, or a version it never had, merged three ways (the answer's `base` and `history_from` say which).

### Changed

- Italic and bold-italic text in charts, metafiles and text effects is measured with the italic cut's own advances (Calibri, Cambria, Times New Roman, Lato, Open Sans and the other Office faces with an italic cut), where it was measured upright. `render` and `check`'s layout facts follow. Body text is unchanged.

### Fixed

- Reading a long table in a table style with banded rows no longer keeps formatting for each row until the document is closed: memory stays flat with the table's length. What is read and drawn is unchanged.

## 0.4.1 -- v2026.12.16.1

### Fixed

- Word co-editing: when one writer undoes the deletion of a paragraph while another writer inserts a paragraph next to it, the second writer's edit is now prepared again on the document as the undo left it. Before, it could be based on a stale view: the result differed from running the same edits one after the other, which could change whether a later undo was refused or how a tracked deletion was joined. Present before v2026.12.14; a known issue of v2026.12.16.

- Word co-editing: taking back an older step (`undo_step`) under later steps no longer gives the paragraphs those later steps inserted new ids. Before, a later undo or redo could bring such a paragraph back under a new id, or, after an undo and a redo, put the same paragraph in the document twice with one id (a check then failed with "a textId repeated"). Each step now keeps the ids it first drew, so a paragraph keeps its identity across any undo. Present before v2026.12.14; a known issue of v2026.12.16.

- Word pages lay out more of Word's documents as Word does (measured in Word; `render`, the live view, `check`'s layout facts and page counts follow; the text that reading, outlines and search return does not change):
  - a field whose instruction is empty or absent, or begins with a digit or with punctuation other than `_`, `"` and `=`, draws nothing of its cached result, and a paragraph mark inside that result goes with it: the text before the field joins the text after it;
  - the text after a right, centre or decimal tab leaves the pen where it ends, so a later tab goes to the next stop past it and the line wraps where Word wraps it (a legal-style numbered paragraph with a right tab before its hanging indent no longer runs past the right margin);
  - a custom tab stop at the hanging indent's position wins over the hanging stop;
  - in compatibility mode 15, a tab stop past the right margin is held at the margin: a right, centre or decimal one aligns its text to the margin, and a left one ends its line. Documents in earlier modes keep stops past the margin, as Word does.

## 0.4.0 -- v2026.12.16

### Changed

- Case-insensitive matching (style, bookmark and field names, built-in style names by language, hyphenation and language detection) folds as Python's `str.casefold` everywhere. Messages quote names and values as Python writes them (`repr`, `%g`), and numbers in attributes and table widths are read as Python's `int()` and `float()` read them.
- A `batch` or `read_batch` op is admitted as the same call on its own: its refusal is the call's own refusal, at its field in the op.

### Fixed

- Word pages lay out more of Word's documents as Word does (measured in Word; `render`, the live view, `check`'s layout facts and page counts follow):
  - a measure written as a decimal number without a unit (`w:gridCol w:w="4514.5"`) is read cut toward zero instead of as absent;
  - HTML-style autospacing in table cells gives the cell's first block no space before and its last none after;
  - a hidden paragraph (mark and text hidden) takes no room; `check`'s `empty_paragraphs` passes over it, and counts a paragraph with only hidden text before a shown mark;
  - a face the machine lacks is laid out in Calibri (Carlito), or Cambria (Caladea) for a roman face, or the font table's installed `w:altName`; a symbol bullet in a missing symbol face is drawn as the Unicode character it stands for;
  - table rows at the page's foot break where Word breaks them (page breaks in cells, exact and at-least heights, `w:keepLines` in mode 15);
  - floating tables (`w:tblpPr`) taller than the room left are split at the page's foot; `render` no longer reports the `pagination` approximation for a floating table reaching below the bottom margin;
  - tables nested in a cell are split at the page's foot instead of moving the outer row whole;
  - a fonts folder's bold cut that names itself regular no longer stands in for the regular face;
  - text around drawings wrapped top and bottom moves with its space before, and drawings in multi-column sections are placed after the drawings above them.
- A `batch` op that shows images (a render, or a read after a change) has its images in the batch's reply, in op order; before, a batch dropped them.

### Removed

- The module `docx_agent.tools.positions` is removed. Its place aliases had no effect any more: every Word tool runs on the Rust host, which reads a place said in another placing tool's words itself (`ooxml_tools::places`). Tool definitions are unchanged (phase 5, Python inventory PR 4).
  Instead: send the call to the toolbox; the host reads `after`, `target`, `position` and the other names for a place, or refuses them with the call that works.

## 0.3.3 -- v2026.12.13

### Changed

- A Word table `from` a workbook region places formula values Excel may recalculate (a workbook
  the tools wrote and saved, among others) instead of refusing them with `stale_saved_values`.
  The reply warns once, counting the cells by state as `xlsx_read` marks them and naming the
  first 10; a formula with no saved value is placed blank and named `absent` (round 63, R1).

## 0.3.2 -- v2026.12.12

### Changed

- `describe`'s `doc` is optional: without it, `describe` lists the session's open documents (id and kind), datasets and exports. With a `doc`, the reply is unchanged.

## 0.3.1 -- v2026.12.10

### Added

- `edit_chart` `from` on a Word chart on the Rust core (the deck's engine): `add`, `set_values` and `add_series`
  take rows of a `d:` dataset or an open workbook's `t:` table, saved values only, with the chart's source record
  kept in `prov:source`. `word_edit_table`'s `from` naming one value of a workbook's table (not a dataset) is
  refused as rows, as 0.1 refused it; its `cells[].from` and `word_insert_markdown`'s `from` still read one value.

- `check` on a document takes `contrast` (a ratio; 4.5 is WCAG's), which a deck's check already took.
  - It lists text below that ratio with what is behind it under `layout`: one entry per paragraph, at its worst,
    lowest first, capped at 20 (`contrast_left_out`), with `contrast_note`.
  - Each entry gives the paragraph, its first words, the colour as drawn (`source`: automatic or run), what is
    behind it (`over`: highlight, run shading, paragraph shading, cell shading, text box or page) and the ratio.
    Large text (18 pt, 14 pt bold) is held to two thirds of the ratio. Text over a drawing behind the text is
    listed last, behind `unknown`.
  - Before, `contrast` was refused as a deck's argument.
- Page renders draw automatic text as Word does: white on a dark run or paragraph shading too, and on a highlight
  over a dark shading; a text box's fill and a cell's shading turn it white by Word's measured rule.

- `word_drawings` `insert_picture` takes `color` on an SVG again (a theme colour or `RRGGBB`), as 0.1 did.

### Changed

- `docx_agent.tools.hosting.WordHosting` gives its settings (`settings()`) and its `kind` to
  ooxml-edit's one host per toolbox (`ooxml_edit.tools.hosted.HostMakers`), which every hosted
  format's settings make; it no longer makes the host itself (`make`, `held_kinds` and `refused` are
  gone). `docx_agent.tools.specs.tool_of` is ooxml-edit's `tool_of` with Word's place aliases. The
  replies are unchanged.

- Undoing your own change past someone else's later change now leaves their change as if yours had never been made, as 0.1 did: the states after it get 0.1's numbers, and who made each change is still known under its new number.

- The format's host settings take the font folders of the host's sessions (`settings(font_dirs)`, as ooxml-edit's hosted formats now call them); this format does not read them.

### Fixed

- An undo of one step under later ones (`undo` with a step) no longer gives two paragraphs the same `w14:textId`.
  The later steps' states it rewrites drew their textIds again from the ledger as it was before the step, so a later
  undo restoring one of those states could repeat a textId the document already held. They now draw from the
  document's ledger as it stands.

- `Limits.image_cache_bytes` bounds the rendered images each open document keeps again (it had no effect), now per
  document rather than one budget for the whole toolbox as in 0.1 (sessions can live in separate worker processes):
  at most that many bytes, each image its PNG and 256 bytes as 0.1 counted, least recently used let go first; an
  image larger than the bound is returned but not kept.

- A version that cannot be read is refused by the save gate with the problem `unreadable_part`.

- `edit_chart` `set_legend` moves a shown legend as PowerPoint and Word do: the new position, the legend's
  manual layout dropped, not over the plot. An `edit_chart` that finds the chart as asked makes no version:
  `changed` is `[]`, and the summary starts "Nothing to change". [chart-legend-moves-2026-12-10]

- Concurrent Word edits: a tracked removal that reaps a picture (of one's own insertion, a comment, note, control
  or table) prepares again when another writer adds a picture of the same image or kind beside it, so no
  relationship points at a removed part and no picture is left without a content type.

## 0.3.0 -- v2026.12.01

### Added

- **The changes feed for the live view** (`docx_agent.liveview.changes`, `FeedClient`,
  `embed_pictures`; the protocol is in docs/liveview.md):
  - Only what changed is sent: on each changed page, the groups whose content changed, and an
    offset alone for a group that only moved.
    - A group is a paragraph, a table row's rules, or a drawing, named by its block's durable id
      and drawn in its own coordinates.
  - Removed groups are sent by id, and the page list only when it changed.
  - Pictures go by content address, their bytes sent once per session.
  - A `FeedClient` applies each answer and writes every page byte for byte as the session does.
  - An undo sends only the pages it changed.
  - A stale `since` gets a full answer.
  - `view` and `page_svg` stay as they were.
  - Measured through the Python facade (machine fonts, load about 13–15), feed against today's view plus
    `page_svg`:
    - **One letter:** 1.1 KB against 76 KB (report-fields), and 4.5 KB against 33 KB (long-61, 2,880 pages).
    - **A paragraph inserted near the start:** 251 KB against 530 KB, and 48 KB against 661 KB, at
      0.65–0.76 s against 2.2–2.6 s on report-fields.
    - **The undo of that insert:** 0.6–1.6 s against 2.9 s (report-fields), and 7.3–8.3 s against 10.7–25 s
      (long-61).

- A Word document open in a hosted session takes in another editor's version
  (`HostedSession.refresh`, co-authoring): their blocks with their ids, the steps here that
  touched them handed back and named, the rest kept; unchanged here, it saves as their file.

- **Icons and pictures from the application's asset catalogue** (round 60, R136):
  `docx_format(assets=...)` takes the catalogue's folder (its `index.json` or `index.csv`) or an
  ooxml-edit `FolderCatalogue`; the toolbox then offers `word_find_asset` (ids, names and keywords
  by words, as pptx-agent's `ppt_find_asset`) and `word_drawings` `insert_picture` takes `asset`, an
  id, in place of `image` (its text for screen readers its id's last part in words, unless given).
  An asset's bytes are kept once per content in the session.
- `word_drawings` `insert_picture` of an SVG (from a blob or the catalogue): stored as Word stores
  one it inserts -- the SVG behind the picture's `asvg:svgBlip` extension, the picture a PNG
  fallback drawn at twice the SVG's own size, placed at its own size and named "Graphic N" -- the
  fallback drawn once per SVG in a session.
- `word_drawings` `ref` names the picture, text box or shape an insert made, for `$name` later.

- **Pictures in `word_insert_markdown`** (round 60, R136): `![alt](src "title")` places a picture
  with its text in one call, as docx-agent 0.1 did -- `src` an image blob's handle or name (or a
  `data:` URI) -- at its natural size capped to the text width, named by its title or "Picture N".
  New beyond 0.1: `![alt](asset:<id>)` places an asset of the application's catalogue, and an SVG
  (from a blob or the catalogue) is stored with its PNG fallback as `word_drawings` stores one.

- `word_insert_markdown` writes a table from data again, as 0.1 did (R138): `from` names a
  dataset (`d:<id>`, or a run of its rows `d:<id>/#2:#9`) or another open document's table
  (`t:<name>`, `d2/t:<name>`), `from_columns` picks and orders the columns (`columns` read as
  it), `header` gives the header row's texts (`[]`: none) and `date_format` writes the dates
  in an Excel date pattern. The values are written exactly as the source holds them, in the
  document's table styles, tracked when tracking is on, with the table's record of where
  they came from kept in the file; a block bigger than a table takes is refused, never cut.

### Changed

- The live view after an insert near a document's start redraws only the pages it changed: 49.6 s to
  4.25 s on a 2,880-page document, and 6.85 s to 0.95 s on report-fields.

- **`docx_format(assets=...)` takes a folder or a `FolderCatalogue`, nothing else** (R136): the Rust
  host reads the catalogue's folder and index itself and calls no application object, so an
  application's own catalogue class (any object with `search` and `get`, which docx-agent 0.1 took)
  is refused with a `ValueError` naming what is taken. Instead: write the catalogue as a folder with
  an `index.json` or `index.csv` (`ooxml_edit.tools.assets`' format) and pass its path.
- An SVG picture's PNG fallback is drawn with the faces the session's pages are drawn with; it no
  longer reads the system's fonts (an icon with no text is drawn the same).
  - Still refused as not supported: `word_drawings` `insert_picture` of an SVG with `color` (a
    tinted icon); the refusal's `try_call` is the same call without `color`, which inserts the icon
    untinted.

- A `limit` refusal says its numbers in `details` as well as in its message (user decision 2026-11-25,
  limits in details; round 60, R142): `{"limit": the most the call may hold, "given": what it held}`, a
  fact count its `limit` alone. This covers check's and render's ranges, check's copies, render's pages
  and images per call, a sheet's tiles, `word_set_cells`' cells, a chart's values, a table placed from a
  source (rows, columns, cells), `batch` and `read_batch` ops, the datasets a session keeps, and a
  dataset's or a source's values.

- A `batch` on one document runs optimistically (user decision 2026-11-25, optimistic batches): it holds
  the document for no other call, and where another call's change conflicts with it, it runs again. A
  `check` that lays the document out between the batch's changes now says "check laid the document out
  between the batch's changes, and lays it out again each time the batch runs again. Put check after the
  batch's last change (or call it alone)". A batch over several documents, or one run behind the gate,
  still says it held the document and other calls waited.

- **A tool the application registered itself is refused inside a `batch` or `read_batch`**, with the way
  out: "<tool> is the application's own tool, which cannot run inside a batch: call it alone" (user decision
  2026-11-25, D1). The batch's other ops run as before. Call the tool on its own, before or after the batch.
  Before, a toolbox with such a tool ran its batches on the Python host, and the tool ran as one of their ops.

- Every reply says a validation problem in one shape, `{code, part, element, message, severity}` (user
  decision 2026-11-25, structured problems). `element` is the problem's detail, `message` the text replies
  gave before, and `severity` is `warning` for what Word repairs the same way each time, else `problem`:
  - an edit's `checks.validate` (`new`, `fixed`): the problems it added and fixed;
  - `check`'s `validate` (`new`, `fixed`, `problems`, `warnings`) and `validation` (`new`, `fixed`);
  - a save the gate refuses, in `details.validate` (its `valid_options` still list each new problem by
    its words), and a save's `validate`, in its reply and in its output (`Output.validate`);
  - `describe`'s `problems`, those the document opened with.

- **Where a call's time went is said in the Rust host's keys.**
  - `word_edit_table`'s `data.timing` (`resolve`, `check`, `rows`, `cells`, `record`, `result`) has no
    `validate`. The checks after the edit, validation among them, are in the result's own `Result.timing`.
  - A `word_fields` update gives no `data.timing`. Its time is in `Result.timing` (`total`, `lock_wait`,
    `work`, `cpu`, `held`).

- **A batch that changes a Word document and a workbook or deck at once is refused** (user decision
  2026-11-25, D2).
  - The way out is "send them as two batches": `details.batches` lists each batch's op numbers, in
    the order the ops came, and `try_call` is the first batch.
  - A `read_batch` reading both still runs, each op where its document is held.
  - Before, such a batch ran on the Python host.
- **In a toolbox with xlsx-agent's or pptx-agent's format beside docx-agent's, Word documents are
  the Rust host's too.** Their calls read a workbook's `t:` rows and `{{t:...}}` references as
  before, and their replies are the Rust host's. Three answers differ from the Python host's:
  - a `word_insert_markdown` `from` that names rows is read as a source first. An unknown one is
    `not_found`, naming the sources there are, where before it was refused as not supported yet
    (until R138).
  - a workbook's refusal of the one value a `from` names is said at its argument (`field: "from"`).
- **A workbook's or deck's own tool inside a Word batch is refused, naming its format**: "`xlsx_query`
  is a tool of xlsx documents, which another host runs, so it cannot run inside this batch: send it
  as its own call or in its own batch". An application's own tool there is still refused with "call
  it alone". A batch of only a workbook's or deck's tools runs on the Python host, as before.

- Every paragraph, table and row of a Word document has a durable id from the first read (user decision
  2026-11-26, stamp on open): one without a valid, unique id is given one when the document is opened,
  and the file gets it with the first edit. Names by place (`p@body/3`, `t@body/0`) are no longer handed
  out, and a reply's `renamed` lists only a command's own renames. A call that changes nothing writes
  nothing.
- Repeated or invalid paragraph ids are no longer reported as problems: the library repairs them, and the
  file gets the repaired ids at the first edit.
- `word_format` on a paragraph's range or span now formats only that range in documents that had no
  paragraph ids; before, the first edit's renaming could make it format the whole paragraph.
- `word_fields` inserting a field `before` a paragraph puts it at the paragraph's start in documents that
  had no paragraph ids; before, a paragraph named by place put it at the paragraph's end.

- A name by place -- `p@body/3`, `t@body/0` for a table with rows, a row's `t:<id>/r1`, a repeated
  paraId's `p:<paraId>#1`, a section's `s@body/3` -- is refused (`invalid_arguments`) with the way on:
  every paragraph, table and row has a durable id (`p:`, `t:`, `tr:`); read the ids first (`word_inspect`
  or `word_read`) and pass one of those. Before, such a name held from before stamp on open was not
  found. (stamp-on-open-2026-11-26, decision 4)
- `word_inspect`'s `volatile` field and `word_read`'s ` volatile` mark are gone: since stamp on open they
  could only mark a table without rows, whose `t@` name still names it.
- One paraId written two ways (`1A`, `0000001A`) is a repeat: the first keeps it and the second gets
  an id of its own when the document is opened, as Word keeps only the first.
- `touched` of a document's first edit names only the blocks the edit changed, and lists plain each part the edit
  wrote ids into: for example `set_properties` on a file without paragraph ids now gives `{"part":
  "word/document.xml"}` where it gave a section of body blocks whose content did not change.
- word_follow_sample: a copy named by a row's tr: id now follows its table, as a cell does; it was refused before.

- A scoped undo no longer takes back or refuses over an earlier tracked edit just because that edit
  declared the root's namespaces or listed its author, and a `replace_text` of every match is tied only
  to blocks where its find is met.

### Fixed

- **`checks.reflow.changed` lists every page whose drawing changed.** That now includes a page
  whose chart, picture or other drawn part changed, not only one whose text changed.

- **A table's grid in the final view is the one Word writes.**
  - Grid columns that no cell edge divides, once the pending changes are accepted, are one
    column. `word_read`'s Markdown counts spans in those columns, render draws them as one,
    and `word_inspect` and `edit_table` count positions over them. A note says so: "grid
    columns 0 and 1 are one column in this view (no cell divides them)".
  - The grid spans to the widest row. A table written with rows past its `w:tblGrid` counts
    their columns (the outline's table `columns`), and a grid column past every row goes.
  - A vertical merge that only the recorded side of a pending cell properties change has
    stays merged in the final view, as it does in Word.
  - The original view (`view: original`) gives a cell with a pending properties change its old
    properties (span, width and vertical merge) and rebuilds the grid from them. Where Word's
    Review > Original shows the row's unchanged cells as slivers, this view does not follow it.

- **A table's grid as accepted follows Word where pending cell deletions do not line up across rows.**
  - Word's Accept All merges a deleted cell that keeps something (text, or its paragraph mark)
    into the cell before it in its row, or the cell after it when it is the first; a deleted
    cell that keeps nothing goes, and the cells after it move left. Only then is the grid
    rebuilt. `word_read`'s Markdown, `word_inspect` and `word_edit_table`'s `columns` follow.
  - A cell named by row and column is that row's own cell there (a note says which grid
    column, where it moved). A whole column that is no one grid column in every row --
    `delete_column`, `insert_column`, a merge's rectangle, a column's format or fill, `sync`,
    `set_from` -- is refused as not supported, naming the rows that differ.
  - Reject All likewise removes a row whose cells are all pending insertions.

- `render` of a Strict Open XML document draws its inline pictures (their relationship is named in
  strict's relationships namespace, which was not read, so they were left out), and reads a run's text
  scale written as a percentage (`150%`, which Word writes in a strict document) and DrawingML
  coordinates written as universal measures (`1in`, `-2.3pt`) as Word 16.106 reads them.

- `render` of a Strict Open XML document draws its picture bullets: Word writes a bullet's picture in
  strict's relationships namespace (its VML in a Choice requiring `v:`, its DrawingML picture in the
  Fallback), which was not read, so the labels showed no picture.

- Where values came from is said as the source's format writes a run of its addresses again, as
  0.1 did: a table from data (`word_insert_markdown` `from`, `word_edit_table` `set_cells` `from`
  and `sync`) and a value by reference say a workbook's cells `G!A2`, `G!A3`, `G!A4` as
  `G!A2:A4`, for workbooks the application's own host holds too (R138).

- A Strict Open XML document (Word's Save As "Strict Open XML Document") is refused by every tool but
  `render` (`not_supported`; the way on: save it as a Word Document (.docx) in Word first). Before, the
  reading tools answered as if the document were empty, and an edit wrote into it what Word refuses to
  open (the insert went after the body and added a second styles part; Word 16.106 asks to repair the
  file). `render` draws it as it draws the same document saved as a Word Document, strict's measures
  (`35.40pt`) read as Word reads them; before, its headers, footers and notes were left out and its
  page size, margins, indents and spacing were read as absent.

- `word_read` and `word_inspect` in the final view no longer refuse tables whose deleted cells
  aren't real cell ends. A deleted cell (`w:cellDel`) is removed when the changes are accepted, or
  widens the cell before it, so it is no longer counted as a cell end that Accept All takes away.
  A cell whose last block is a content control holding a paragraph whose mark is deleted now counts
  as one: Word joins it with the next cell. A row with no cell left after Accept All (every cell
  deleted, or the cells left gone with their ends) is no longer counted in a table's rows as
  accepted, because Word removes it (Word 16.106, `crates/ooxml-oracle/word/observations/view-word.json`).

- **References on the Rust host work as they did on the Python host.**
  - A reference standing alone as a paragraph (`{{d:notes/Roof/body}}`, or a workbook cell's
    `{{t:...}}`) writes the value's own Markdown (its list items, its emphasis) as blocks.
  - A call that wrote values by reference lists them in `data.facts` where its tool says none
    itself, `replace_text` among them.
  - A source's refusal of the one value a `from` names keeps its `details`
    (`{"code": "no_key_column"}`).

- A tracked deletion of a table keeps the paragraph between it and a table after it (without it Word
  joins the two tables) and a paragraph that holds text; taking out a content control keeps a bookmark's
  `displacedByCustomXml` where the control before it stays.

- An edit sent beside other callers on one document no longer acts on a neighbouring block, a control
  named by place, or a relationship that another caller changed meanwhile: it is prepared again on their
  version. A paragraph's textId is kept or renewed as the same edits made one after another would.

### Removed

- **`ooxml_core` is internal** (decision D6, Phase 3 E2). docx-agent, xlsx-agent and pptx-agent import
  nothing from it; applications use ooxml-edit's facade and the libraries' own APIs. The module keeps
  its name, as the engine ooxml-edit and docx2svg are built on; nothing outside them may rely on it.
  Instead: check's `problems` and each edit's `checks.validate` (in place of `ooxml_core` problems and
  `baseline_problems`); `chunk_file` through `ooxml_edit.chunks`. Every public name, with its
  replacement:
  - `Session` (`open`, `open_state`, `call`, `edit`, `save`, `close`, `undo`, `redo`, `validation`,
    `numbers`, `retired`, `documents`, `version`, `head`, `store_stats`, ...): gone. Instead:
    `Toolbox(TOOLS, formats=[FORMAT]).session()` and its `open`, `save`, `close`, `undo`, `redo`,
    with `toolbox.dispatch(session, tool, arguments)` for every tool; a document's problems are
    `check`'s `problems` (include `validate`) and each edit's `checks.validate`.
  - `Session.open_group`, `StepGroup`, `GroupMark`: gone. Instead: the `batch` tool.
  - `Session.view`, `Session.page_svg`, `CallLayout`: gone. Instead: `docx_agent.liveview.view`
    and `page_svg` (`HostedSession.live_view` and `page_svg` underneath); `UnknownToken` is
    `docx_agent.liveview.UnknownToken`, and `ViewRefused` is raised as the tool layer's `ToolError`.
  - `CallOptions`, `CallDocuments`, `CallWriting`, `CallContext`, `CancelToken`, `Limits`: gone.
    Instead: `Toolbox(limits=ooxml_edit.tools.Limits(...))` and a session view's `context`.
  - `Host`, `HostSession`, `OpenRefused`, `Version`: internal. Instead: the `Toolbox` and its
    sessions; a refused open raises the tool layer's `StateRefused` or `ArgumentError`;
    `docx_agent.tools.block_of` and `blocks_between` read a document's blocks.
  - `tool_specs`: internal. Instead: `toolbox.definitions(provider)`, or for a format library
    `ooxml_edit.tools.hosted.tool_specs(kind)`.
  - `new_document`: internal. Instead: the `new_document` tool.
  - `chunk_file`, `FileChunks`, `FileChunk`, `ChunkDelta`: internal. Instead: `ooxml_edit.chunks`.
  - `WordFonts`, `WordPages`, `LaidPages`, `LayoutSummary`, `PageSetup`, `PageRaster`,
    `MemoryBudget`, `BudgetAccount`, `drawing_plan`, `element_path`: internal (docx2svg's engine).
    Instead: docx2svg's own API, and `render` and `check` for a session's document.
  - `StateRefused`, `NotWordPackage`: internal. Instead: `ooxml_edit.tools.StateRefused` and the
    open's `ArgumentError`, which the Toolbox raises.

- **The Python host of Word documents is gone** (Phase 3 E2). Every call of a Word tool runs on
  the Rust host through ooxml-edit's `Toolbox`, as it has by default since the Rust host's switch;
  nothing could route one elsewhere but a test seam.
  - `docx_agent.rust` is removed: the owner and its process-wide session (`RustOwner`, `OWNER`),
    the document's mirror, the served adapters, `RustTools` and `RustResult`. Instead: the
    `Toolbox`, `Session` and `Result` of `ooxml_edit.tools` with docx-agent's `TOOLS` and `FORMAT`.
  - `TemplateOpened` is `docx_agent.tools.TemplateOpened` (it was `docx_agent.rust.owner`'s).
  - docx-agent's `FORMAT` keeps its definitions, prompt, strict set, tool hints, withdrawn tools
    and its host. Its Python hooks (`summary`, `problems`, `validation`, `checks`, `state`,
    `own_source`, `source_hint`, `own_facts`, `number_texts`, `scale_values`, `read_provenance`,
    `owner`, `serve`) are gone: the Rust host answers each.
  - `block_of` and `blocks_between` take `(session, doc, ...)` only. Their in-handler form
    `(call, ...)` served docx-agent's own Python handlers, which are gone.
- **A toolbox holding docx-agent's format beside a Python-held format of a kind the Rust session
  cannot name is refused when it is made** (`ValueError`). The message names the kinds the Rust
  session can name (`xlsx`, `pptx`) and the way out: give that format a toolbox of its own. Before,
  such a toolbox kept its Word documents on the Python host.

## 0.2.4 -- v2026.11.27

### Added

- `replace_text` takes `range` and `regex` again (round 60, R139), alone or together:
  - `range` replaces only in the paragraphs the range holds: a block or a span (`p:A..t:B`, `p:A..`,
    `..t:B`), a table cell (`t:X/c1,1`), a row, a section (`s:2`, `s:body`), a bookmark, a text range, the
    same forms as the other Word tools. `expect: "one"` counts the matches in the range alone. A range
    that names nothing, or a reversed span, is refused as the block tools refuse it.
  - `regex` is Python's regular expression, as `find_text`'s: a pattern whose meaning here could differ
    from Python's `re` is refused with the call that finds the text as written. In `replace`, `\1` and
    `\g<name>` are the match's groups.
  - Tracked, each match is recorded as Word's own Find and Replace records one: the match deleted and
    the replacement inserted after it, the rest of the paragraph untouched (measured in Word 16.106).
    With `regex`, the match is deleted whole and its expansion inserted whole. Accept All then gives
    the text Word's own replace by wildcards gives untracked. Word 16.106 for Mac records a tracked
    wildcard replace piece by piece, and those pieces accepted do not read as the replacement.
  - Still refused as not supported: an empty `find`, and styled text in `replace` (`**`, `*`,
    `[text]{Style}`, escapes).

- `word_insert_markdown` takes `at: "replace:<id>"` and `"replace:<id>..<id>"` again (round 60, R141): the
  blocks named are replaced in one call and one version.
  - Untracked, they are deleted. Tracked, each is a tracked deletion and the new blocks are tracked
    insertions after them, in Word's form for a paragraph deleted whole and one inserted whole (measured in
    Word 16.106; its Accept All gives the new text, its Reject All the old).
  - The new paragraphs keep the replaced ones' paragraph settings, as docx-agent 0.1 did (round 42): by
    kind (heading of its level, bullet or numbered item at its level, paragraph) and position. Kept are the
    style, the list (items join the replaced list and count on in it), indents, spacing, alignment, keeps,
    the page break (once), widow control, tabs, borders, shading and the mark's formatting. A numbered list
    starting past 1, or a construct the style map names a style for, keeps Markdown's style and numbering
    and takes only the keeps, page break and widow control. The list instances the Markdown made that no
    paragraph names any more are removed.
  - The result says what each new paragraph kept (`data.kept`: `block`, `from`, `settings`; at most 30,
    the rest counted in `kept_left_out`), and the summary counts them.

- `word_insert_markdown` takes `like` for list items again (round 60, R141), as docx-agent 0.1 did
  (round 42):
  - `like` gives a paragraph per Markdown list level (`like: ["p:A", "p:B"]`, the first for the top level;
    `""` gives a level none). The items at that level take the paragraph's style, its list at its level
    (they count on from it, with its marker), its own indents and its keeps, page break and widow control.
    Their text and run formatting are the Markdown's.
  - A level below the given ones is the nearest given level's list one level deeper per level, as Word's
    Tab demotes an item: the same style, the next level and that level's own indent.
  - A style map whose list role (`bullet`, `bullet2`, `number`...) names a paragraph instead of a style is
    read as `like` for that role, with a note.
  - The result warns where a sample is in no list (the items get no marker), is a list of the other kind,
    has no level that deep, or where a numbered list starting past 1 continues the sample's numbering.
  - Each `like` names one paragraph; an address holding several is refused with them.
  - At `replace:`, items given a look take it, not the replaced paragraphs' settings.
  - Still refused as not supported: `like` naming a table, whose frame new tables would take.

### Changed

- `word_insert_markdown` `like`: an item a level below the sample in a one-level list (Word's built-in
  List Bullet, List Number and the like: a single-level definition) now follows Word, not docx-agent 0.1.
  It keeps the sample's style and list and is moved as Word's list indent moves it: its number to the next
  stop -- the next default tab stop, its own text position, or the first line of the paragraph after the
  new items, whichever comes first -- the text at the level's hanging, with a `num` tab stop there.
  0.1 wrote the Markdown's List Bullet 2 (or List Number 2) and warned "has no level 1 below"; that
  warning stays only for a list whose definition has several levels but not that one, and for a sample
  with an indent of its own.

### Fixed

- The first edit of a large document whose paragraphs had no ids no longer takes minutes: ids are drawn in
  bulk. An 80,922-block document's first `set_text` went from over 20 minutes to about 4 s; the saved bytes
  are unchanged.

## 0.2.3 -- v2026.11.26

### Fixed

- A `word_*` edit beside other writers on the same document no longer fails with an internal
  `TypeError: 'None' is not an instance of 'Version'` when they make 50 or more steps between its
  edit and its reply; the edit was kept, only its reply failed (ooxml-edit's fix; the session hands
  back the version the step went from, held).

## 0.2.2 -- v2026.11.25.1

### Fixed

- `word_format_table`, `word_edit_table` (row and column actions, merge and split, `set_cells` with its fills, `set_cells`
  from rows and `sync`), `edit_chart`'s data and style actions and `word_controls` `fill` work out their plan in their
  own edit, on the version it is applied to, and read what it comes from: the table's rows, cells, merges and pending
  changes; the chart's series and categories (and the styles part its new text's language comes from); the control's
  kind. A row, column, series or control another caller changes at the same time is now a conflict, and the call is
  planned again on the newer version, as if the two had run one at a time. Before, the plan was read from the head
  before the edit began, so a call could apply row indices, a fill's range, a sync's matches or a series index worked
  out from the version before the other caller's change. The reply after such a call now reads the version the call
  made, not a later caller's. No reply or refusal changes otherwise.

- The tools that plan an edit from what the document holds now make that plan in the edit's own transaction, on the
  version the edit is applied to, and read what it depends on there: the place a `find` names in `word_controls`,
  `word_drawings`, `word_links`, `word_notes`, `word_fields` and `word_comments`; `word_format`'s `find` ranges
  and its `like` sample's look; `replace_text`'s "exactly one match" check; `word_lists`' check of paragraphs
  their style numbers; a heading's section in `word_move` and `word_copy_from`, and `word_move`'s
  `after_section`; and `after: "end"` in `word_move`, `word_sections` and `word_fields`. An edit by another caller
  at the same time that moves the found text, makes a second match, changes the sample, puts a block into the
  section or at the end is now a conflict, and the call is planned again on the newer version, with the result
  of the two calls made one after the other. Before, the plan was made on the head before the edit began, so the
  edit could apply offsets, ids or a last block from the version before the other edit. `word_delete`'s report
  on the file's original text now reads the version the delete made, not a later one. No reply or refusal
  changes.

- `word_inspect` lists a paragraph whose mark is a pending deletion as `joins` on the next block, whatever
  that block is. Before, `joins` was only on a following paragraph. When the next block was a table or a
  content control, the paragraph was listed only inside it, on the first cell's or the control's first
  paragraph, and not among the body's blocks. A host that maps the body's blocks to sections could not
  place it. Now:
  - a table lists it in `joins` (Accept All joins it into the first cell);
  - a content control lists it in `joins` (Accept All joins it into the control's first paragraph);
  - an empty control passes it on to the block after the control.

  The paragraph that takes the text in keeps its own `joins`. The final view is unchanged: as in Word's Accept
  All (Word 16.106, measured), a deleted paragraph before a table or a control goes, and the next block keeps
  its text.

- `word_format_table` with `width_of: "body"` works the body's lines out in its own edit, on the version it is
  applied to, and reads what they come from: the blocks from the paragraph beside the table to the table, the
  styles and numbering parts, and the section or the cell the table sits in. A paragraph put between the table and
  the paragraph before it by another caller at the same time is now a conflict, and the format is prepared again
  with the new paragraph's indents. Before, the lines were read from the head before the edit began, so the edit
  could commit a width worked out from the version before the insert. The room a width in percent or AutoFit to
  Window reads is now read by key too. No reply or refusal changes.

## 0.2.1 -- v2026.11.25

### Changed

- `check` with the layout is faster on long documents: the coverage reads pages only until every substituted
  face has been drawn, and a drawn line's paragraph is found by its path at once (each long parent's children
  counted once per version, not once per paragraph). On a 2,814-page report (a slow Mac): 68 s -> 21 s.
  Results are unchanged.

- **Saves and results for a co-authoring client** (the design page's requests 1, 2, 3, 6;
  ooxml-edit, ooxml-common). A save without an edit is the bytes opened; a save after one
  rewrites only the parts that changed, each other entry keeping its local header, data and
  central directory record (its MS-FSSHTTPD chunk); entries keep their order, with no data
  descriptors and no needless ZIP64 (tests/test_saved_zip_layout.py checks every fixture
  with ooxml-common's tests/support/zipchunks.py). Every result lists the zip parts the call
  changed in `changed_parts`, beside `touched`.

- An edit that adds or removes blocks near the start of a long document (a paragraph inserted on page 1, a
  table of contents inserted or grown by `word_fields`) no longer has every later paragraph and table
  measured again: a paragraph the edit only moved keeps its measure, and the pages are laid out again only
  where the content changed or flows otherwise. On a 2,814-page report (a slow Mac): `word_fields update`
  20.7 s -> 9.3 s, `insert_toc` 28.3 s -> 8.8 s, the layout after a paragraph inserted on page 1 8.9 s ->
  1.5 s. Results are unchanged (each equal to a whole layout).

- `word_fields update` and `insert_toc` on a long document are faster: after an edit that moves every page, the
  layout finds each paragraph's first page in one pass over the pages instead of one pass per paragraph (on a
  2,814-page report, 71 s -> 21 s for an update of every field on a slow Mac). Results are unchanged.

- A document the Word layout cannot lay out yet is refused as not supported yet, with a way out, by `render`,
  the live view, `check` (with `reflow` or `layout`, or numbers or a scale on `pages`: the way out is the
  check without `pages`) and `word_inspect` with `layout`, naming what it holds:
  `<tool>: a footnote or endnote | a header or footer | a text box | a drop cap | a block the layout cannot lay
  out` (`details.not_supported`). Before, only a footnote or endnote had such a form; the rest were plain
  refusals ("render does not draw this document yet", "check: the layout falls back"). A layout that stops at
  a footnote is now the footnote form too.

- `word_comments add` and `reply` write no comment into a header or footer: Word drops such comments when it
  saves (Word 16.106, trial `w2-review-comments`). The item is refused (`refused`) with the body as the way
  out; a reply to a comment anchored in a header or footer is refused likewise. Comments already there are
  read as before and never deleted.
- A call of several items no longer fails whole when one item is refused where it is planned (its place,
  its comment, a header or footer): the others are written as one step, the refused item is `null` in
  `data.comments` and listed in `data.refused` (`item`, code, message, way out), a warning names it, and the
  summary says `N of M comment(s), K refused` (tool rule 5). With no item written the call is refused as its
  first item was.

- The table grid works out a row's trailing columns itself, the columns it leaves of `w:tblGrid`, and no
  longer reads `w:gridAfter` for coverage. Word does not read `w:gridAfter` either: it fills those columns
  and writes back the count (grid values probe, the `after-` cases). As a result:
  - a row that ends within its grid is on the grid whatever its `w:gridAfter` says, so `grid-row-mismatch`
    and check's `table_grid_mismatch` "off grid" entries are now only for rows whose cells reach past the
    grid. A short row is now listed as ragged where its cells do not line up.
    A table holding tracked cell or grid records (such as a `w:tblGridChange` widening the grid) is still
    read as written, so check keeps naming the change that leaves its rows short, and the reject that
    settles it (R128).
  - validate reports a written `w:gridAfter` that differs from the columns the row leaves, including a
    short row with none, as the new warning `grid-after-differs`.
  - Warnings are listed apart from problems: check's `validate` gives new ones under `warnings`, and they
    are not in `new`, `fixed`, `baseline` or `problems`. The save gate does not refuse a document for a
    new warning.
- `word_edit_table`'s "is off its grid now" warning, and the call it records for check's `made_by`, use the
  same rule as check's `table_grid_mismatch`. An edit that leaves a row short of its grid, in a table with
  no tracked cell or grid records, no longer warns: Word fills that row's trailing columns. A row reaching
  past the grid still warns, and tables holding tracked cell or grid records are read as before.

- A `check` after an edit reads less again: each table's cells are kept across the document's versions by the
  table element (a version that shares the table reads it as before), each paragraph text's detected language
  is kept across the document's checks, and the layout facts find a table by its path at once. On a
  2,814-page report (a slow Mac), a check through the session after a one-letter edit: 6.7 s -> 4.1 s.
  Results are unchanged.

- A `check` with the layout after a local edit reads again only the pages the edit changed: each page's read is
  kept across versions (within the session's memory budget) by what it depends on -- the page as laid out,
  its number, counts, section and header texts, and the places of the blocks it draws. On a 2,814-page report
  (a slow Mac), a check after one paragraph's text changed in place: 30 s -> 7.5 s. Results are unchanged.

- **Word's recorded answers and the probes that measured them have one home again** (lane
  ph1-evidence): the 21 Word probes the cut deleted are back, under
  `crates/ooxml-oracle/word/probes`, their documents built from committed files and the tools'
  calls (no Python document API); the observations moved from `tests/observations` to
  `crates/ooxml-oracle/word/observations`, and the probes' made-up documents (`rows_cases`,
  `probe_package`, ...) to `crates/ooxml-oracle/word/cases`. A recorded-Word tier
  (`crates/ooxml-oracle/word/tests`, run with docx-agent's suite) makes each probe's edit through
  the tools on the probe's document and compares the result with what Word wrote;
  `crates/ooxml-oracle/word/index.py` names every observation's readers, or why a case has none.
  Nothing the package does changes.

Architecture review phase 1 (lane ph1-seams, R2 #6): the tracking mode is the Rust session's
alone. docx-agent no longer keeps a copy (`entry.tracking`, the mirror's) nor makes an
extra `word_set_tracking` edit before a call to bring the session to it; a step group's
revert leaves the mode to the session, which restores it. `describe`'s `tracking` is the
session's answer (`{"author": ...}` or `null`, as before).

Architecture review phase 1 (lane ph1-seams): the owner of Word documents drops the view
protocol's refusing stubs (`open`, `follow`, `bridge`, `reader`) and the "not served by the
Rust session" check: every Word tool is the session's. `docx_agent.rust.served.Hosting`
lists every exported tool (`tools`) instead of the served ones, and `laid` no longer holds
`render` (its page engine is handed to it by `reads.serve_render`).
`docx_agent.rust.reads.last_check` is gone (nothing read it).

- Laying out a version no longer makes its layout facts (every page's line geometry): they are made when a
  check first asks, from the last version whose facts were made. A field update reads the page each
  paragraph is first drawn on without placing a line. On a 2,814-page report (a shared Mac), with the other
  ph1-speed changes: `word_fields update` 9.9-10.5 s -> 7.0-7.9 s, `insert_toc` 9.0-9.6 s -> 6.7-6.9 s.
  Results are unchanged.

- `check` with the layout no longer names every block of the body for each version: a block's id is found
  from its path when a fact reports it. Results are unchanged.

- The page engine finds the parts an edit changed by comparing the trees, not the bytes they would write:
  on long documents every layout after an edit no longer writes the edited part twice (two 20 MB
  serialisations on a 2,814-page report). Results are unchanged.

- An EMF or WMF picture is drawn once while its part is unchanged, not again for every page that shows it
  (a logo in a header) or every version laid out. Results are unchanged.

- A part's relationships are read once per version and found by id at once: Markdown reads of documents
  with many hyperlinks, diagrams or sections no longer read them again (and scan them) for each one.
  Results are unchanged.

`edit_smartart`, `style_by_value` and `word_find_asset`, out of the tools since 0.2.0, are
refused as withdrawn with what to call instead (`word_drawings`; `check` with `scale` and
`word_format_table` or `word_format`; an image blob to `word_drawings` `insert_picture`), no
longer as unknown tools.

- Laying out a version after an edit takes the pages each paragraph is first drawn on (what the page-number
  fields' warnings read) from the version before for the pages it kept, instead of walking every page again
  (lane ph2-cache). Results unchanged.

- `check`'s `text_language` keeps each paragraph's judgement across a document's checks, by the paragraph,
  its table's properties and the styles part (lane ph2-cache): a check after a local edit judges only the
  paragraphs it changed. Results unchanged.

- `check`'s layout facts after a local edit read the text sizes from each page's kept contribution
  (architecture review Phase 2 #7, lane ph2-cache): a page laid out as before is no longer read again
  for them, and a paragraph is named only where its text is below the minimum. Results unchanged.

- What a document keeps of its tables' readings across versions is counted on its memory account and held
  within it, the least recently used let go first (lane ph2-cache). Results unchanged.

- `check`'s table facts (`column_fit`, `past_margins`, header rows) take each table as the layout resolved it,
  from the page engine's kept tables, instead of resolving every table again on every check; a table's
  paragraphs find their cells without counting its rows again for each (lane ph2-cache). Results unchanged.

- `check`'s layout facts name a top-level block's id only when an entry reports it (architecture review Phase 2 #7,
  lane ph2-cache2): reading the body's blocks no longer names every block. Results unchanged.

- `check`'s `direct_formatting` keeps each paragraph's finding across the document's versions in the block tier
  (architecture review Phase 2 #7, lane ph2-cache2): a paragraph no edit touched, in a table no edit touched, is
  not read again; the rows kept together come from the tables' kept rows' keeps. Results unchanged.

- `check`'s layout facts ask whether the version names a line's paragraph without naming it (architecture
  review Phase 2 #7, lane ph2-cache2): ids are named only for the entries a check reports. Results unchanged.

- `check`'s keep facts (`keep_with_next_at_foot`, `table_parted`, `settings.keep_together`) and the table keep
  tools read each table's rows' keeps from what the document keeps across its versions (architecture review
  Phase 2 #7, lane ph2-cache2): a table no edit touched is not read again. Results unchanged.

- `check`'s `column_fit` after a local edit reads each page's body cells from that page's kept contribution
  (architecture review Phase 2 #7, lane ph2-cache2): a page laid out as before is not measured again, and a
  table none of whose paragraphs wraps onto three lines is not resolved or named. Results unchanged.

- `check`'s `table_grid_mismatch` keeps each table's shape across a document's versions (the block tier), so a check
  after an edit reads again only the tables the edit changed; the block tier reads a kept fact without copying its
  entry (architecture review Phase 2 #7, lane ph2-cache3). Results unchanged.

- A relayout's layout facts share each page they keep with the version before instead of copying it, and `check`'s
  facts map a paragraph's lines on a page at once (architecture review Phase 2 #7, lane ph2-cache3). Results unchanged.

- `check`'s `text_language`, `punctuation_spacing`, `numbering_skips_level`, `table_grid_mismatch` and
  `empty_paragraphs` name a paragraph's or table's id only when an entry reports it, and find a table's rows among
  the blocks below it only (architecture review Phase 2 #7, lane ph2-cache3). Results unchanged.

- A memo hit costs a hash lookup and a clock stamp: the least recently used order is kept lazily, and the memos keyed
  by an element's address (block facts, table cells, rows' keeps, language judgements) hash it without SipHash
  (architecture review Phase 2 #7, lane ph2-cache4). Results unchanged.

- `check`'s `spacers`, `keep_with_next_at_foot`, `split_rows`, `header_not_repeated` and `past_margins` are folds over
  each page's contribution, kept in the page tier across a document's versions (the page's read, or its layout facts
  for what needs no paint), so a check after an edit makes them again only for the pages the edit changed
  (architecture review Phase 2 #7, lane ph2-cache4). Results unchanged.

- `check` names a table without naming its rows where it needs only the table's id, place or element (its keeps,
  `accept_loses_text`, the facts' keep filter, the id of a path), and names only the tables kept together when it
  looks for them (architecture review Phase 2 #7, lane ph2-cache4). Results unchanged.

- `check`'s `empty_paragraphs` reads a table's cells once across versions: the block tier keeps each table's runs of
  blank lines (by places below the table) while the table, the outermost table holding it and the formatting parts
  are unchanged, and names their ids per check (architecture review Phase 2, lane ph2-cache5). Results unchanged.

- An unscoped `check` of every page no longer names each paragraph's id to ask whether `text_language` keeps it: it
  keeps every paragraph (architecture review Phase 2, lane ph2-cache5). Results unchanged.

- `check`'s `accept_loses_text` finds a table's cells Accept All removes once across versions: the block tier keeps
  them (by places below the table) while the table is unchanged (architecture review Phase 2, lane ph2-cache5).
  Results unchanged.

- A check asks which of a version's paragraphs the tool names all at once: the long parents' index is locked once,
  one place is reused, and nothing is remembered per path (architecture review Phase 2, lane ph2-cache5). Results
  unchanged.

- `check`'s `numbering_skips_level` reads which list a numbered paragraph is in once across versions: the block tier
  keeps it while the paragraph, the styles and the numbering are unchanged; each instance's definition is found once
  per check (architecture review Phase 2, lane ph2-cache5). Results unchanged.

- A warm `check` does less per version (architecture review Phase 2, lane ph2-close1s): each page's context is
  digested field by field instead of through its debug text; `punctuation_spacing` passes over a paragraph without
  marks on its texts in place, before its place or table is read; `accept_loses_original` does not walk a body that
  holds no deletion record (the part's kept facts say so). The texts' detected languages and the tables' shapes as
  Accept All leaves them are now kept on the document's budget (the shapes per document, no longer for the
  process). Results unchanged.

- Chart edits and the DrawingML/chart views insert children by the child orders generated from the ECMA-376 XML
  schemas (`ooxml_schema::orders::local`), no longer by ooxml-chart's hand-kept copies (lane ph2-types2,
  architecture review R1 #3). The orders are the same; an axis title is now placed by its axis' whole sequence
  rather than its first seven steps, which puts it in the same place. The 5th edition Transitional `pml.xsd` is
  vendored for `p:sp`. No reply changes.

- One table grid in the Rust core (`ooxml_word_model::docx::tables::Grid`, lane ph2-types2): the model, Markdown
  reading, addresses, tracked-change joins, `word_inspect`, the table reads, the originals watch and the layout's
  column facts place cells by one value rule and one cell walk instead of seven. Word 16.106 measured the rule
  (`grid-values-word.json`): `w:gridSpan`/`w:gridBefore`/`w:gridAfter` are decimal numbers with no white space
  (Word does not open a span of ` 2`, `1_0` or `-1`), a span of `0` is one column, a negative `w:gridAfter` none,
  and cells inside row-level content controls and custom XML take their grid columns. Documents Word opens read as
  before, except where a reader skipped wrapped cells or took a span of `0` as no column; see the PR.

- The editing core's table readers use the one table grid too (`GridSource`, lane ph2-types3): setting cells,
  a table's shape, deleting, adding and splitting columns, the row look, `validate`'s grid check, the
  `table_grid_mismatch` fact and Accept All / Reject All's grid tidying place cells by Word's value rule and cell
  walk. Documents Word opens read as before, except: a review's grid tidying takes a span of `0` as one column and
  `+2` as two, as Word does; and `validate` reports `grid-span-invalid` for every span that is not a decimal number of 1 or more
  (Word does not open `x` or ` 2`, and reads an empty one as `0`), not only for those below 1. See the PR.

- The child orders edits insert by and validation checks are generated from the published ECMA-376 XML schemas
  (1st edition, completed by the 5th edition Transitional; `crates/ooxml-schema/xsd`), no longer from the frozen
  Python's table (lane ph2-types, architecture review R1 #3). The orders are the same, step for step: the 15
  parents the schemas do not give as the table has them keep the table's order as an overlay, each marked
  "frozen Python, unmeasured" with its cause, until Word measures them. No reply changes.

- The editing core names parts and block ids by their own types (lane ph2-types6, architecture review R1 #3,
  step 6): a store key's part is a `PartName` (ooxml-opc) and its block a `BlockId` (word-model), and an edit's
  outcome gives its block, its part and the ids it renamed (`Renames`) typed, turned into text only where a
  reply is written. No reply changes.

- An address is read once where a tool takes it (lane ph2-types6, architecture review R1 #3, step 7): an
  `Address` keeps the text as given, the form it is written in and every form its text could also be read as,
  and a `Place` reads `end`, `end:<story>`, `after:`, `before:`, `replace:` or a bare address. `insert_markdown`
  and `copy_from` take their place as a `Place`; inserting and deleting text, placed edits and hyperlinks take
  their range as an `Address`; the reads (`word_read`, `word_inspect`, `find_text`, review listings, `check`)
  resolve an `Address`, and a heading's range expands to the `Address` of its span. Refusals keep their wording
  and order: a test resolves every address of the gates' cases both ways and finds them the same. No reply
  changes.

- The rest of the editing commands take addresses read at the tool's edge (lane ph2-types8b, architecture review
  R1 #3, step 8): `word_set_text`, `word_delete` blocks, `word_format`, `word_lists`, styled text and paragraph
  styles, the table tools' `table`, `word_sections` and `word_headers_footers`' `section`, `word_move` and the
  table of contents' and section breaks' `after`/`before`, and the place of a picture, chart, shape, text box,
  content control, field, cross-reference or note (and a note moved). The core asks a read address what form it
  has rather than checking its text for `..`, `s:` or `cc:`. No reply or refusal changes.

- A header's or footer's name and a section's start are typed from the tool to the editing core (lane
  ph2-types6, architecture review R1 #3, step 8, first part): `word_headers_footers` hands the core a
  `HeaderFooter` (header or footer, default, first or even page), `word_sections`' `insert_break` a
  `SectionBreakKind`, no longer their names as text. No reply changes.

- Lengths reach the editing core in the units it writes (lane ph2-types8b, architecture review R1 #3, step 8):
  the tools turn the points they are given into EMU (`word_drawings` sizes and offsets, shapes and text boxes)
  or twips (`word_format_table` widths, indents and row heights, `word_lists` positions, section page setup)
  where they read them, rounded as before. A chart's size and a picture's width stay in points, since the core
  still checks or scales them in points. No reply or refusal changes.

- `tools/SUPPORTED.md` no longer lists as supported what the tools refuse at this release:
  `word_insert_markdown`'s table from a dataset's or another document's rows (`from`), `like`,
  and `at` a `replace:` place are named under what is not supported yet.

- A `check` with the layout after an edit that changes the page count (a page added or removed) no longer
  paints every page again: each page whose body is laid out as before keeps its read and has only its header,
  footer and notes painted again (they show the new count). Results are unchanged.

The `png` extra no longer installs resvg-py through docx2svg's (lane svg-thin): PNG is drawn by ooxml-core,
a dependency. The extra installs nothing extra and is removed in the next release.

### Fixed

- A table whose `w:gridSpan` or `w:gridBefore` holds billions of columns (up to 2147483645, the largest Word
  opens, and larger) no longer takes tens of gigabytes in `set_cells`, a cell split or their "no cell at"
  refusal: a table's grid places are kept as one run of columns per cell, not one place per grid column.
  The refusal counts the places no cell covers instead of listing each, so it names the first ten and the
  rest's count as before. Normal tables read and refuse as before.

- `word_controls fill` of a date control takes the date as the control shows one, typed in its own picture
  (`5-10-2026` in `d-M-yyyy`), as Word takes it, besides ISO 8601; the reply's warning says how it was read.
  Text neither form reads is refused with both forms named.
- A data-bound plain text control whose cached text is not its custom XML node's opens showing the node, as
  Word opens it: `word_controls list`, the reads and the saved document show the node's text (no history
  step). Measured in Word 16.106 (`e5-word.json`, `controls-saved`); only a content of plain text runs is
  refreshed (a revision, mark or other object in it leaves it as it is).

- `word_changes` accept or reject that empties a content control leaves it showing its placeholder, as Word
  16.106's Accept All and Reject All do: `w:showingPlcHdr` set and one run in the control's own run
  formatting, holding the text of the glossary placeholder the control names, else five spaces. A
  block-level control gets the run in the paragraph the review emptied. Before, the control was left
  empty, and the reject view differed from Word's on every edit of `controls.docx` (Word suite, control 309).

- `word_notes insert` and `move` refuse a place in a text box, as Word 16.106 puts no note reference there;
  the refusal's options are the places beside the text box in the paragraph anchoring it (before the text
  box, the paragraph's end). Before, a reference moved there went into the text box's drawing and its VML
  fallback both, and Word did not open the file (Word suite, `chart-places.docx`).

- `word_sections insert_break` with tracking on gives the split section's header and footer references to
  the new section, as it already did untracked and as Word 16.106 writes a tracked break: the section after
  the break names none and inherits them. Before, both sections named the same header and footer; where
  that header held a chart, Word showed an alert and did not open the file (Word suite, `chart-places.docx`).
- `word_changes` reject of a tracked section break (and accept of a tracked removal) hands the gone section's
  header and footer references on to the section after it where that names none of its own, as Word 16.106's
  Reject All does: the section left shows its header again. Before, the references went with the break.
  The tracked break's result now also lists `{"part": "word/document.xml"}` without a section next to the
  break's heading section, as the untracked one always has: the last section's properties changed (a change
  in no block, round 16 F12).

- `word_copy_from` and `word_move` refuse to put blocks holding a footnote or endnote reference in a text
  box, as Word 16.106 has no note reference there (its Insert Footnote is off in a text box, and its paste
  there loses the reference): the refusal's options are the places before and after the paragraph
  anchoring the text box, as `word_notes` refuses a reference there. Before, the reference went into the
  text box (`word_move`: into its drawing and its VML fallback both, as `word_notes move` did before #354).
  Blocks without a note reference still go into a text box.

- A list paragraph at a level its list's definition lacks reads as Word shows it: Word 16.106 fills a
  multi-level definition's missing levels when it opens the file, each a decimal level with no text (no
  label), so `word_read` reads such a paragraph as Word's numbered level rather than a bullet from its
  style. `word_lists level` writes what Word's own tracked level change writes (the paragraph's `w:numPr`
  and a `w:pPrChange`, nothing in the numbering part), as it did (Word suite, `style-document.docx`).

- `word_lists level` refuses a level past 0 for a paragraph whose list has a single-level definition
  (`w:multiLevelType="singleLevel"`), as Word 16.106 refuses to set one (measured); the refusal's option is
  level 0. Before, the tools wrote a level the definition does not have.
  A target holding a paragraph in no list still gets the "not in a list" refusal first, since level 0 would not
  get past that paragraph.

- `word_fields insert_cross_reference` refuses a text cross-reference inside the bookmark it shows, as Word
  16.106's update of a `REF` inside its own bookmark gives an error result ("Invalid bookmark reference"),
  whether the bookmark stands around a content control or in a plain paragraph. The refusal's options are
  the end of the last paragraph before the bookmark and the start of the first after it; a page
  cross-reference (`kind: page`) there is not refused, as Word resolves it. Before, the tools wrote the
  bookmark's first line as the result (Word suite, `controls.docx`).

- The table tools (`word_edit_table`, `word_format_table`, `set_cells`, table sync and fills) read
  `w:gridSpan`, `w:gridBefore` and `w:gridAfter` by the one grid value rule, as Word reads them. Before,
  they parsed the value on their own. Replies change for odd values only, and now match Word:
  - `2.0` and `2.5` are two columns (they were one), so two values for both positions of such a cell are
    refused as one merged cell, with the split.
  - `" 2"` is one column (it was two).
  - `99999999999999999999` wraps to 1661992959 columns (it was one), and `4294967298` is two.
  - A `w:gridBefore` or `w:gridAfter` of `1.0` is one column (it was none), so such a row is no longer
    counted as off its grid.
- A table whose cell spans billions of columns no longer takes gigabytes in these tools or in a table's
  accepted view: the positions a cell taken into the one before it covers are kept as one run per cell.

- A table whose row reaches past both its `w:tblGrid` and the 63 columns a Word table takes, such as a
  `w:gridSpan` of 2147483645, is no longer widened to one grid column per column. That widening took tens of
  gigabytes:
  - Layout and render now report the table as not laid out: "row N reaches M grid columns, past the 63 a
    Word table takes".
  - Accepting or rejecting a change in such a table leaves its `w:tblGrid` as it is and warns about it.
  - Reading such a table's pending column deletions also no longer counts one entry per column.
  - Rows that reach past their grid by less are widened as before.

- Three replies that copied docx-agent's wording now follow the tool rules (lane ph1-quirks, architecture
  review R4 #5): `word_edit_table` given a workbook's table (`t:stock`) where a table of the document is
  meant offers the call that keeps a table here in step with it as the way out's `try_call`
  (`action: sync`, `from`), no longer as a Python dict in the message; `check`'s `scale` tells a target of
  another kind that values by reference are written `{{d:...}}`, as a target naming nothing is told; and
  `word_format_table` on a table addressed by position names it once in `changed`, by the id its stamping
  gave it (the rename in `renamed`), as the toolbox's result already did.

- A check or render after an edit that both changed a paragraph and removed another, in a document whose
  content repeats, could keep stale blank pages at the end (the page count then counted them): the
  relayout now lines a new page up with an old one by the shift of the last change it is past.

- An edit whose core finds its own model and tree disagreeing is answered as an `internal` failure, a bug,
  never as a refusal of the call's input (lane ph2-types, architecture review R1 #7): XML the edit core makes
  itself that does not read back (a header or footer part, a chart's frame, a template's `docProps/app.xml`)
  was answered as `refused`. A control bound to a custom XML part whose relationship names a part the
  package lacks is refused as the missing part it is ("the custom XML part ... the control is bound to is
  missing"), no longer as an `internal` "no part". The session counts the calls of each tool answered as
  `internal` (`Session.internal()`, and `internal` in `stats()`).

- Table grid values are read as Word 16.106 reads them (lane ph2-types4, measured by the grid probe): a
  `w:gridSpan` or `w:gridBefore` with a fraction counts its whole part (`2.0`, `2.9` and `2.` are 2, `.5` is 0), a
  number past 32 bits wraps as it does in Word (`99999999999999999999` is 1661992959, `4294967298` is 2), and an
  empty value, `+`, `-` or `.` is 0. `validate` no longer reports `grid-span-invalid` for spans Word opens (`2.0`,
  `99999999999999999999`); it does report spans Word refuses that it used to pass (`1e1`, `2147483646` and up, or a
  wrapped value below 0 such as `4294967295`), and `.` or `-0.5`, which Word reads as 0, like `0`. A row a wrapped
  span takes past the grid is reported as `grid-row-mismatch`. Rejecting a row-property revision now also drops a
  `w:gridBefore`/`w:gridAfter` of ``, `.` or `-0.5`, which Word reads as 0.

## 0.2.0 -- v2026.11.23

### Added

- **`check`'s `copies` in Rust** (lane CP1): each copy compared with the reference it was
  made from -- its blocks paired with the reference's, `word_compare_blocks`' differences,
  the list items and page settings as Word applies them (level, label, where a numbered
  item starts, indents, keeps; `run_on` runs), the reference's example text left in the
  copy, `fix` and `list_fix` within the reply's budget, and the comparisons a document's
  checks keep -- is answered by the Rust session, its refusals as docx-agent's.
- **An empty `include` is the default** in the Rust `check` too (validate, reflow, fields),
  as docx-agent reads it.

Lane E1b: `word_edit_table` `sync` is served by the Rust session: the table kept in step with a
source's rows by a key column (`key`, `remove`, `loose`, `match`, `from_columns`, `date_format`)
in one command -- rows of new keys added beside the data rows (key order or the source's), the
cells that differ rewritten, the rows of keys gone listed or deleted, the table's record of its
source kept or dropped with each cell's source kept instead -- with docx-agent's replies and
refusals.

Lane E1: `word_edit_table` `set_cells` from a source (`from: d:<id>` or a table of another
open document, with `from_columns`, `header`, `date_format`, `index` and `grow`) is served by
the Rust session: the host resolves the source as its dispatcher does and hands the rows over
with the call (`CallDocuments(sources=...)`); the table's record of the source is kept as
before. A served reply that says where its time went (`data.timing`) gets the checks' parts
added, as the Python path's does.

Lane E1c: `word_edit_table` on a table placed from a source is served by the Rust session: a row
or column inserted, copied or deleted, cells merged or split, or cells written without a source
keep the table's record of where its values came from true as docx-agent's `_Kept` does (moved,
narrowed or dropped, under the table's id after the change). `sync`'s record now counts a tracked
deletion of a row that is the author's own pending insertion as Word makes it: the row removed
outright. New fixture `tables-placed.docx`.

Lane E1d: `word_edit_table` `set_cells` with values by reference is served by the Rust session: a
cell's `from`, a top-level `from` naming one value (read as each cell's without its own, said in a
warning; alone, refused with the call that works) and `{{...}}` references in a cell's text, said in
the reply's `facts` and kept where they went as docx-agent does (a column fill's in every cell). The
adapter resolves each cell's value with `call.fact` and hands the session the values, and the
refusal of a row or column a dataset lacks, which the session gives where the handler does.

Lane L1: `set_properties` is served by the Rust session (`ooxml_tools_word::SetProperties`,
the edit core's `SetCoreProperties`): the title, author, language and subject set in
`docProps/core.xml` as docx-agent writes them -- a new element where Word writes it, the part
made with its relationship and content type when the package has none, no step when every
value already is the one given -- and the four read back.

Lane LC1: `new_document` without a template makes the document with the Rust core
(`ooxml_core.new_document`) and opens it; from a template it is made as before.

Lane LC1: `save_document` is served by the Rust session for a document it owns: the session
writes the file, which comes back beside the reply; the output and its id state, the save gate
and the coverage stay the host's, and the host hands the session its layout's pages and lines
when the body changed. A refusal is answered by the Python path, as for the other served reads.

Lane LF6: a table of contents over numbered headings is rebuilt by the Rust field update
too: each numbered heading's entry shows its list number -- then a tab, with a left stop after
the number measured with the layout's fonts, or a space -- as `_TocLooks.number_stop` writes
it; it was left to the Python handler. A generated fixture, `toc-numbered.docx`
(`tools/make_toc_fixtures.py`), holds headings numbered every way.

Phase P2, lane P2d3: `word_insert_markdown` given references in `markdown` or `from`
naming one field of one row is served: the session writes a value whose source holds
Markdown of its own as it (the host hands that Markdown over with the value), names the
blocks each value standing alone made in `data.facts` (with the note where they do not line
up), and keeps them as docx-agent's `_fields_placed` and `keep_written` do
(`rust.edits.KEEPS_WRITTEN`, `rust.edits.Adapted`). `from` a table of rows stays with the
Python handler.

Phase P2, lane P2e2: `word_delete` with `find` and `within` (or `find` with a `target`,
searched within it, said in a warning) and `word_insert_text` with `find` and `within` are
served by the Rust session: the find searches the paragraphs a block, span, heading's range
or other scope holds, as `Document.anchor(text, within=)`; `within` and `target` naming other
blocks is refused as docx-agent refuses it. Before, the session answered them `unported`.

Phase P2, lane P2c17: the last editing group runs in the Rust session (each declared
`Hosting::SERVED` in Rust):
`word_changes`, `word_comments`, `word_controls`, `word_set_tracking` (the document's
tracking mode set in the session and on the entry together), `word_copy_from` (a source in
the same session) and `word_edit_table` for the actions that write no rows; set_cells,
insert_row, copy_row and sync stay with the Python handler (round 58's row look, R126, is
Python's).

Lane RD1: `render` is served by the Rust session for a document it owns, outside a batch. The
session lays the document out with the document's page engine and draws the pages in Rust,
the same pixels as today's renderer, rasterised at once on threads with the interpreter lock
let go and no worker processes. It keeps each page's image for the next call and gives the
images back as files, which the host makes the reply's images. `fast` draws the exact image:
in Rust that costs less than today's approximate one. A refusal is answered by the Python
path, as for the other served reads.

### Changed

Lane CUT1: `word_follow_sample` with a sample in another open document is served by the Rust
session (its arguments name the documents as the host does), no longer by the Python handler.
The tests that meet a form whose port is deferred until after the release are strict xfails
naming the form (`tests/deferred_forms.py`); the tests of docx2svg's Python layout
(`python_layout`) are skipped.

Lane CUT1: a form the Rust session does not support yet is its refusal (`refused`, with
`details.not_supported` and a way out), not a fallback to the Python handler: the `unported`
fallbacks (edits and reads) are gone.

Lane E2: `word_format` `keep_together` true is served by the Rust session (no fallback to the
Python handler); `word_format_table` is handed the document's page engine, so its
`keep_together` is served too.
Inside a `batch`, `word_format_table` `keep_together` is measured once the batch's last op ran
(round 28, W8): the adapter defers it and asks the session `block_pages` for the table's pages,
with the call's writing settings, and places docx-agent's "taller than a page" warning in the
op's warnings.

Lane E3: `word_edit_table`'s rows, columns, merges and splits of a table with pending tracked
structure (a cell deleted, inserted or merged, a row deleted) are served by the Rust session,
no longer left to the Python path ("pending tracked structure", "split tracked"): a new row's
cells follow the pending column changes beside them, a tracked row or column deletion gives
back the text a pending merge took from its cells, a tracked merge takes in a pending merge
whole (counted as made) and leaves out a row or cell whose deletion is pending, a tracked
split's new rows lose their cells under a pending column deletion; a tracked reshape that
would move a pending merge to another cell is refused naming the changes to settle first, by
id. A change that leaves the table ragged (as Accept All leaves it) says so, as docx-agent
said it.

Lane G8: the editing tools the Rust session serves, and what their edits read from the host
(blobs, the page engine, values written by reference), come from the registry's export
(`ooxml_core.tool_hosting`, declared by each Rust tool), not from lists in `rust/edits.py`
(`SERVED`, `BLOBS`, `LAID`, `KEEPS_WRITTEN` are gone: `docx_agent.rust.served.hosting()`).
A tool whose arguments need the host first has an adapter registered with
`@adapter("<tool>")` in its group's module of `docx_agent.rust.served`; the others go as
given. The same tools are served as before (`tests/test_served_hosting.py`).

Lane GS1 (tests): the golden transcripts pin a saved document by its parts, not its zip bytes.
`output.parts_sha256` (`tests/goldens_replay.py`, `package_digest`) hashes each part's name and
uncompressed bytes, by name; `save_document`'s `size` stays in the reply and in `data_keys` but
is out of `data_sha` (`ENCODING_FIELDS`). The same parts deflated by zlib (the Python save) and
zlib-rs (the Rust session's) differ in size, and the two write some parts in another order;
Word sees neither, so the goldens now hold on both paths. `tools/refresh_goldens.py` compares
the parts the same way.

Lane H1: the ops of a `batch` are served by the Rust session (the "batch op" fallback is
gone). The batch is one step group of the session's (`ooxml_core.Session.open_group`): one
undo step, all or none where atomic, and a failed op taken back alone where not. Its reads
read what its earlier ops made, and a Python op's change is in the session before the next
op runs. Every session version of a step made of several is numbered as the step
(`rust.reads.Mirror.keep(first=...)`), so the ids its earlier versions retired are in the
record (`retired_ids`).

Lane H2: no "a draft" or "a document with a draft" fallback for a served edit. ooxml-edit
prepares no call of a document the Rust session owns on a draft, so those conditions never
held; they are gone from `rust/edits`. Another document that a call holds as a reader of a
committed version of an owned document now names that document in the session, instead of
falling back as "a document the session does not own".

Lane H2: a call with a ref name the tool layer folds (camelCase, hyphenated) is served by the
Rust session (the "a ref name to fold" fallback is gone): the name is folded -- or refused,
changing nothing -- before the edit, and the reply's refs and warning are the Python
handler's. A tracking mode the session refuses (never so: the host keeps only a mode
`word_set_tracking` took) is the call's refusal instead of a fallback.

Lane H4: `word_changes`' reading actions, `list` and `preview`, are answered by the Rust
session on the version the call reads (they were docx-agent's own handlers), paged by the
application's `max_list_items`. A preview on a document the session owns counts the records
this session wrote from the document as the session opened it: docx-agent's handler counted
none of them once its view had been read again from the session's version (`this_session`
0 where every record was this session's).

Lane H7a: for a document the Rust session owns, the format's `summary`, `problems`, `state`,
`closed` and `restored` hooks no longer read the Python view. They get ooxml-edit's
`OwnedDocument` and answer from the session's reading of the version
(`docx_agent.rust.hooks`): the same summary and problems as before, and the same id-state
record. `closed` and `restored` let go only of what was kept for a view made in this process.

Lane H7b: a document the Rust session owns is laid out by the session's own engine
(`ooxml_core.Session.pages`), set to the document's font folders and locale (its own, as
`docx_agent.layout.layout_options` resolves them: another language or other folders lay it out
with those) -- not by an engine docx-agent made in this process. `check`'s reflow, `render`, the
edits that read the pages and the edits whose checks take the session's reflow (these only with
an engine the document has already) use it, and `word_inspect`'s `layout: true` places the blocks
in Rust from that layout (no Python callback onto the Python layout any more). Where docx-agent's
Rust layout is off (`docx_agent.pages.available`), no document gets an engine.

Lane H7c: a Word document opened in a toolbox session (`Session.open`, `open_document`) is opened by the Rust session alone. No Python `Document` is parsed: `RustOwner.open_data` opens the bytes, and the id state with them (retired ids, who retired them, the versions). The refusals are `Document.open`'s: `IdStateError` for a wrong state, "not a Word package" for a package without a main part. A template warns `TemplateOpened`. A blank `new_document` is the Rust core's bytes, opened the same way. An edit's locale and render's font folders come from the entry. The tools that still read the Python view of such a document fail until the cut (lane CUT1) lands.

Lane H7d: for a document the Rust session owns, the format's `own_source`, `source_hint` and
`read_provenance` hooks read only the session (`docx_agent.rust.hooks`). What a source value
names there (a table, a paragraph, a content control, or part of one), whether a `d:N` drawing
is there, and the records of placed values come from the session's reading of the version, with
the same replies as before. `store_provenance` refuses the owner's handle as `internal`: the
session's tools keep their own records. A handler of docx-agent's that places values (a table
from data) hands it the document it edits, as before.

Lane H7e: for a document the Rust session owns, the format's `number_texts` and `scale_values`
hooks no longer read the Python view. They read the call's subject (ooxml-edit's
`OwnedDocument`) through the session (`docx_agent.rust.hooks`): the texts a check of numbers
reads and the values a scale's targets hold, each with the step it is styled as now, as the
session reads the version, placed on their pages by the session's own engine for the document.
`tools._base.refs_resolved` resolves refs in an address without reading a heading's range.
The engine is set to the document's own font folders and locale. A check of ranges the
document's Rust owner (lane F) would answer goes to docx-agent's handler where the last check
was the session's, so its `since_last_check` is measured from what that check saw.

- **The live view is the Rust session's (lane LV3).** `docx_agent.liveview.view(session,
  doc)` and `page_svg(session, doc, page, token)` keep their names and answers (`View`,
  `ViewPage`, `PageSvg`, `UnknownToken`) and call `ooxml_core.Session.view` / `page_svg`
  with the document's page engine: a token is `<session>-<doc>-<state number>`, the last
  four versions are kept within the session's memory budget, a page of an older version is
  drawn from its own layout. `ooxml_core.UnknownToken` is raised as `UnknownToken`, a
  version the session does not lay out yet (and `text="outlines"`, not drawn in Rust yet:
  the way out `text="text"`) as the session's refusal (`ToolError`). `externalise_images`
  and `embed_images` are unchanged. `view(document)` / `page_svg(document, ...)` on a
  document outside a session raise `TypeError` naming the way out (open it in a session).
  The worker tasks `view_bytes` / `page_bytes`, the token list kept in Python, the lock
  handling and their layouts kept with the shared layout (`extra["views"]`) are gone.

Phase P2, lane P2d3: the Rust session's calls and edits are given their options as one
`ooxml_core.CallOptions` (`rust.owner.options`): context, the open documents the call names
(`rust.owner.documents`, a `CallDocuments`: versions read and the host's names for them),
placer, page engine, blobs, values written by reference.

Phase P2, lane P2e1: a refusal is not a fallback. A served edit or read the Rust session
refuses answers with that refusal -- docx-agent's code, message and field, with the session's
way out (`valid_options`, `try_call`) -- no longer handed to the Python handler for its
wording (`docx_agent.rust.refusals`).
An id a change removed is refused as docx-agent's view refuses it (which change removed it,
and the way on), from the session's retired-id record.
The served refusals answer as docx-agent does where they differed: a cell the table lacks
(its rows, columns and merged cells), a cell given where a block is wanted (`word_delete`), a
section named by a cell (its table's; a bookmark, range, note or other held id is left to the
Python handler), `word_set_text`'s styles (an empty `paragraph_style` names none; an unknown
one `not_found` at its item's field with the styles there are, a span's at its text).

Phase P2, lane P2e1: an id a change removed is refused by the Rust session in docx-agent's
words (which change removed it, the version as the tool layer numbers it, who made it, and the
way on; a block one block replaced is said replaced with that block, and the way on names
it), the host only passing the refusal through; the tool layer gives the session each
version's number as it numbers it (`Session.number_version`). A served call's writes (a
tracked edit's revision, a comment) are dated by the session's clock to the second
(`CallContext(date=...)`), so a session with its own clock is served by the Rust session, no
longer answered by the Python handler. `word_inspect` of a place id a stamping renamed is no longer left to the host (`unported`
"a place id renamed"): the session follows the renames or refuses it.

Phase P2, lane P2c18: served comments and content controls placed by id no longer read
the whole document: concurrent writers elsewhere commit past them instead of queueing
behind them (the review mix at ~3k pages).

Phase P2, lane P2c19: `word_edit_table` set_cells, insert_row and copy_row run in the Rust
session, round 58's R126 step with them (the rows written kept for check's
`row_text_format`, the column's formatting taken into a cell that was empty, the warning for
a row unlike the rows around it). The rows written are the session's record for a document
it owns (`rust.owner.SessionRows`): rows the Python handler writes (sync, `from`) go into it
too.

- **`edit_chart`'s `read` is answered by the Rust session** (lane P4c16) where it answers it
  whole: the reply is today's key for key, the embedded workbook included. A chart part or
  workbook the Rust core cannot read as ooxml-edit words it, a deleted or renamed id, and
  every other action stay docx-agent's own.

- **`edit_chart`'s `set_values`, `set_value`, `rename_series` and `rename_category` are
  answered by the Rust session** (lane P4c17): the chart's caches and its embedded workbook
  changed as ooxml-edit changes them (a cell's value, its shared string, the sheet's
  dimension and its tables' column names), or the cache only with today's warning. Values
  given `from` a table, a name compared beyond ASCII, a cell holding a formula, a workbook
  the Rust core cannot read, and every other action stay docx-agent's own.

- **`edit_chart`'s `add_category`, `remove_category`, `add_series`, `remove_series`,
  `set_legend`, `show_data_labels`, `hide_data_labels` and `set_gap_width` are answered by
  the Rust session** (lane P4c18): the chart's caches changed as ooxml-edit changes them
  (points renumbered, per-point formats kept on their points, a new series copied from the
  last with its own unique id) and the embedded workbook kept in step (cells moved, cleared
  and written, formulas grown and shrunk, tables shifted and their columns named again), or
  the cache only with today's warning. `set_title` and `set_axis_title`, value labels in a
  document whose defaults name no language, a table reference that is not a plain area,
  and clearing a cell holding a formula stay docx-agent's own.

- **`edit_chart`'s `set_title` and `set_axis_title` are answered by the Rust session**
  (lane P4c18, part b2): a title made in order or taken away, its text written into its
  rich text with the formatting kept character by character as ooxml-edit's
  `replace_body_text` keeps it (the same `difflib` opcodes, now in `ooxml_base::difflib`),
  a title drawn from a cell written in its cache and its workbook cell, and the chart's
  `autoTitleDeleted` kept true. New title text in a document whose defaults name no
  language stays docx-agent's own.

- **`edit_chart`'s style actions are answered by the Rust session** (lane P4c19, part 1a):
  `set_axis_scale` (bounds, units, number format, reversed with the crossing axis moved,
  `auto`, the axis a scale without one is for), `set_gridlines`, `format_series`,
  `format_point` (a point made from its series' look) and `set_text_style` (each part, or
  all of the text and the chart's default), checked in ooxml-edit's order and words.
  `set_series_type` and `set_point_labels` stay docx-agent's own, as does text styling that
  makes new text properties in a document whose defaults name no language.
- **Series and category names that only NFKC matches are served too**: the loose comparison
  folds with NFKC and Python's `casefold` as Python 3.12 (Unicode 15.0) does
  (`unicode-normalization` 0.1.26); a name holding a character newer than Unicode 15.0 that
  the newer data changes stays docx-agent's own.

- **`edit_chart`'s `set_series_type` and `set_point_labels` are answered by the Rust
  session** (lane P4c21, part 1): a column chart's series drawn as a line, on the secondary
  axes (a value axis at the right and its hidden category axis made as PowerPoint makes
  them) or back as a column, an emptied plot taken out with the axes no other plot uses;
  a label per point at a position its plot takes, in the series' label style, and with
  `cells` written into the embedded workbook too (Value From Cells), or taken away --
  checked in ooxml-edit's order and words. Point labels in a document whose defaults name
  no language stay docx-agent's own (the session's locale decides them).

- **`edit_chart`'s `add` is answered by the Rust session** (lanes P4c22, P4c23): a new
  inline chart in a paragraph of its own after the target (a heading's, title's or
  subtitle's followed by `Normal`) or at a position in a paragraph, as Word inserts one --
  the chart part in Word's look and the document's theme, the embedded workbook holding the
  same numbers, their relationships and content types -- with its scale, minor gridlines,
  value labels, colours and text style in the same undo step; checked in docx-agent's and
  ooxml-edit's order and words. Values `from` a table, category dates and a document whose
  defaults name no language stay docx-agent's own.

Lane P5k: `check` with the layout's facts is answered by the Rust session (`include: ["layout"]`,
`range`, `min_size`, `styles`, `pages`, and the application's `min_text_size` given as one number):
the facts read from the pages and from the document alone, in the same order, kept to the
ranges' blocks and pages, each range's extent, keeps and what its keep does; past the call's
limit on laying out, the facts read from the document alone. A document whose rows this session
wrote with `word_edit_table` here (or made ragged), a refused range and `pages` holding none of
the ranges' blocks are still checked here.
A header's, footer's or note's paragraph is placed on each page asked for that draws it (its
`pages`, and whether `pages` keeps it), as here.
A changing call measured against the version before it (`word_format`'s `keep_together` saying
a span cannot be kept on one page, the reflow after an edit) reads the pages the session's last
check laid out, a check of the layout or of ranges alone too.

Lane P5m: an edit the Rust session serves without the document's lock reports the reflow the
session measured after it, where the document's page engine is at hand and laid out the version
before (or the session's last check saw it). Where docx-agent's own layout before compares, the
edit is Python's under the lock, as before.

Lane U3: the Rust session numbers an owned document's states; docx-agent reads them
(`Version.state`) for its versions, its kept versions and the record of retired ids, and its
owner answers the tool layer's history from the session (`Session.numbers`, `numbered`,
`highest`, `continue_numbers`). Calls the session serves side by side no longer wait for one
another to be numbered.

Lane U4: `undo` on a Word document is answered by the Rust session's `undo` tool, with today's
replies; who made each step is the session's record. The caller's context goes to the session in
the order given (`CallContext(context=...)`).
Lane U5: "nothing (of yours) to undo/redo" now lists the document's steps and who made each in
`valid_options`, and the undo or redo the other way in `try_call` where that one works. A session
with its own clock undoes through the same tool.

Lane Z2 (P4e): the Word fixtures moved to `crates/ooxml-oracle/fixtures`, apart from docx-agent's
tests (they are the gates' documents too, and the gates' reference is frozen at a commit), and
the made-up documents the oracle's fact cases share with the tests (`facts_documents.py`,
`shelf_tables.py`) to `crates/ooxml-oracle/python`. The tests' `conftest.py` names the fixtures
(`FIXTURE_DIR`) and puts that folder last on the path; the fixture writers in `tools/` write
there. No change to the library.

### Fixed

- **`edit_chart`'s data actions answered by the Rust session keep the chart's record of where
  its values came from true** (lane C1), as ooxml-edit's `RECORD_ACTIONS` do: `add_category`
  and `remove_category` drop the record; `rename_category` drops its categories; `set_values`
  and `set_value` drop the changed series' entry; `rename_series` renames it and
  `remove_series` drops it -- in the chart part's own record and in the document's records,
  in the edit's undo step.

- A read the Rust session lays out or draws for (`check`, `render`, `describe`, `word_inspect`'s layout) runs with
  the document's lock let go outside a batch again: an edit made meanwhile no longer waits for it. A `check` that
  lays the document out between a batch's changes says so again (`ops[n]: check laid the document out between the
  batch's changes, holding it: ...`).

Lane H3: an application's own `Limits` (`max_result_chars`, `max_list_items`) no longer send
every read to the Python path (the fallback "limits"): the Rust session is handed them per
call, reads and edits alike. A served `word_comments` list pages by `max_list_items` (it
paged by 50 whatever the limit) and keeps its page's `next_cursor` and `total` (they were
dropped).

Lane LT1: `layout().where` (and `page_of`) of a layout made in Rust places a paragraph in a
text box on the page that draws it, as for docx2svg's Python layout; it said `not-drawn`,
and `ids_on_page` left it out, though the page's SVG drew it (docx2svg's text boxes' lines,
lane LT1).

- A Python tool's step bridged to the Rust session hands over the view's id ledger too
  (`ooxml_core.HostIds`): the session's next edit draws the paraId docx-agent's own next draw
  gives (an id the tool drew and did not write is not drawn again), and a block the tool stamped
  is found by its old id (`t@body/0/c2,2` after a row insert) (lane P2e6).
- `docx_format(typography=False)`: a writing call is served by the session, its context saying
  the text is written as given (`ooxml_core.CallContext(typography=False)`); no
  `edit_fallbacks{reason="typography off"}` any more (lane P2e7).
- A served write whose text got its language's spacing says how many spaces it wrote as no-break
  spaces, as docx-agent's handler does (`word_controls` `fill` among them) (lane P2e7).
- A served `word_insert_markdown` whose `table_cell` style's indents run its text past the cell's
  edge, or leave it no width, says so with the style and where the indent comes from, as
  docx-agent's handler does (round 21, T4) (lane P2e7).
- **Served refusals as docx-agent words them (lane P2e8).** A served `word_edit_table` naming a
  workbook's table (`t:stock`, `d2/t:stock`) says it is a table of that document (round 56,
  R120); a served `word_insert_text` whose `ref` holds an address gives the call that places
  it (`details.call`) or the item (`details.item`).
- **A served edit stops laying out at the host's `layout_timeout` (lane TA).** An edit the
  Rust session serves (a table of contents, a field's page numbers) lays the document out
  within `Limits.layout_timeout`, as a served read does: past it the call is a timeout that
  changes nothing (was: the session's own limit).

Phase P2, lane P2e2: a served `word_inspect` follows the renames the session's edits made: an
id by place (`p@body/1`, `t@body/0` and its rows and cells) stamping renamed names the block it
named before, as docx-agent's view reads it (`Ids.follow_address`).

- **`edit_chart`'s messages write a number from the arguments as docx-agent does** (lane
  P4c20): a bound, unit, line width or text size given as `9.0` reads `9.0` in the refusal
  (`the minimum (9.0) must be below the maximum (3.0)`), one given as `9` reads `9`. A null
  key inside `scale` or `style` is left out on both paths, as the validator drops it.

Lane P5a5: `check` with a `range` that names a table lists that table's own grid problems
(a row past its grid, a vertical merge off its column) in the range, not in `elsewhere`:
`validate.problems_in` reads a table given as a block as the whole check reads the tables
below a part's root.

**The document's locale reaches the Rust session (lane P5q).** A served `word_fields` call
passes the document's `locale` in its `CallContext`, so a table of contents' `\t` styles are
read as `_list_separator` and `_field_language` read them (the locale's list separator and
language, else the document's own language) instead of from `w:themeFontLang` alone.

Lane P5t: `check(range=[...])` answered by the Rust session refuses a range as docx-agent does
(`not_found` for one that names nothing or holds no paragraph, with the body's headings as the
ways in) instead of handing it back; names a heading's range as the span it is
(`h:p:A` -> `p:A..p:C`); counts a text box's lines in its paragraph's extent; and reports
`one_page`, `kept`, `breaks` and `fix` for a paragraph of a table's cell given alone, and for a
span of paragraphs holding text boxes.

- **Train 12's objects differences** (lane X12): `edit_chart`'s `add` on a row or cell id is
  refused as docx-agent refuses it (`invalid_arguments` naming the table and the cell's
  paragraphs), not charted in the cell's first paragraph; `word_edit_table`'s ragged warning
  reads the table's shape as docx-agent's `ragged_rows` does, a table off its grid too, so a
  change on a table already ragged no longer says it made it so.

### Removed

**docx-agent 0.2.0: the Python view and the public `Document` API are gone (P4e, lane CUT-C).**
A Word document is opened, edited, checked, laid out and saved by the Rust session
(`ooxml_core`) alone; docx-agent is the tool layer on it (`docx_agent.tools`: `TOOLS`,
`FORMAT`, `GROUPS`, `block_of`, `blocks_between`) and the live view
(`docx_agent.liveview`). Nothing falls back to Python: a form the Rust session does not
have yet is refused `not_supported`, with the way out.

Removed from the package (`from docx_agent import ...`): `AmbiguousAnchor`,
`AnchorNotFound`, `Bookmark`, `Cell`, `Change`, `Chart`, `ChartDataWarning`,
`ChartEditError`, `Comment`, `ContentControl`, `DEFAULT_STYLE_MAP`, `DeletedId`,
`Diagram`, `DiagramDrawingDropped`, `Document`, `Drawing`, `EditError`, `EditResult`,
`Field`, `Hyperlink`, `ListMembership`, `Member`, `Note`, `Paragraph`, `Picture`,
`Revision`, `Row`, `Rule`, `Run`, `Section`, `Story`, `StyleMap`, `Table`, `TextRange`,
`Tracking`, `UntrackedChartEdit` and `copy_blocks`. `__version__` stays.

Removed modules: `docx_agent.edit` (every submodule: the document, its stories, tables,
drawings, charts and SmartArt, fields, notes, sections, styles, numbering, properties,
importing, the blank document and Word's built-in styles), `docx_agent.markdown` (the
Markdown reader and writer, `StyleMap`), `docx_agent.revisions` (tracked changes, review,
stamping), `docx_agent.oxml`, `docx_agent.samples` (with `accept_loses_text.docx`),
`docx_agent.layout`, `docx_agent.layout_facts`, `docx_agent.blocks`,
`docx_agent.revalidate`, `docx_agent.validate`, `docx_agent.state`, `docx_agent.scope`,
`docx_agent.pages`, `docx_agent.incremental` and `docx_agent.bodyscan`. In the library that means `Document.open/new/to_markdown/layout/
validate/provenance/...`, `doc.layout().coverage_facts()` and
`docx_agent.layout_facts.layout_facts` are gone: the tools' `describe`, `word_read`,
`check` and `save_document` answer the same questions through the Rust session.

The tool layer (lane CUT-A2): `edit_smartart`, `style_by_value` and `word_find_asset` are out
of `TOOLS` until the Rust session has them; `docx_format(assets=...)` raises `ValueError`
(give `word_drawings` a picture as an image blob); `FORMAT.errors` is empty (no Python
exception is mapped to a refusal any more); `docx_agent.tools.shared.render_pages`,
`serialise` and `check_plan`, `docx_agent.tools.read.heading_tree` and the module
`docx_agent.tools.text` are gone, and `docx_agent.tools.objects`, `structure` and `style`
lose their Python handlers and constants (`ROWS_WRITTEN`, `STYLE_KEYS`, ...).

`word_insert_markdown`'s note on small text written (the application's `min_text_size`
setting) is gone: `min_text_size` is refused at release (user decision, 2026-11-22).
`check`'s `small_text`, with `min_size`, still reports text below a size.

The dependencies on `lxml` (ooxml-edit still brings it), `markdown-it-py` and `mdit-py-plugins` go with them (pyproject.toml);
`docx2svg` stays, for the page engine's font folders and the live view.

Removed from the repository: `docs/api-tour.md` and `docs/common-tasks.md` (the library's
tour and recipes), `examples/review_comments.py`, and the probes under `tools/`
(`chart_parts`, `charts_probe`, `e1_probe` to `e6_probe`, `language_accuracy`,
`language_probe`, `merged_rows_probe`, `paraid_probe`, `row_format_probe`, `rows_probe`,
`select_commonmark_examples`, `separator_probe`, `styleref_probe`, `table_regions_probe`,
`theme_tint_probe`, `toc_numbers_probe`, `toc_probe`, `tracked_report`,
`tracked_report_bench`, `tracking_probe`, `trial_probe`, `typography_probe`). Their
measurements stay recorded in the tests' observations and the CHANGELOG. The fixture
makers (`tools/make_*.py`, `make_samples.py`) stay as the record of how the fixtures were
made; they run against the frozen reference (crates/ooxml-oracle/reference.toml).

Lane CUT2: the Rust owner of lane F is gone (`docx_agent.rust.check`, `mirror`, `parser`,
`records`, `exporter`, `fields`, `classes`) with the `DOCX_AGENT_RUST` and
`DOCX_AGENT_RUST_FIELDS` switches: checks and fields updates are the Rust session's, and the
host no longer numbers the session's versions (`Session.number_version`).

## 0.1.140 -- unreleased

Phase P2, lane P2c17: a call the Rust session answers names documents as the host does
(`Session.edit`/`Session.call` `names`): from the second session of a process on, a served
reply named the Rust session's id of the document (an undo call `{"doc": "d3"}` for the
host's `d1`, a way-out call, a summary).

Phase P2, lane P2d3: a value written by reference right beside a vulgar fraction or a Roman
numeral is kept by the Rust session as docx-agent keeps it: the digit beside a value is
Python's `str.isdigit`, exactly (`ooxml_base::pystr`, a table generated from CPython 3.12),
no longer Rust's `char::is_numeric` (Python's `isnumeric`).

Phase P2, lane P2d2: values written by reference are kept by the Rust session. A
`word_set_text`, `word_insert_text` or `replace_text` call whose arguments hold references
(`{{d:scores/Alpha/rating}}`) is served: the dispatcher's `call.facts` go to `Session.edit`
(`written`), and the session keeps each value on the paragraph it went into as
`textfacts.keep_written` and `word_set_text`'s whole values do, in the call's own versions --
making the records' custom XML item (with its properties, relationships and content types,
`itemID` from `uuid5`) where the document has none. `word_set_text` lists the facts with the
paragraphs a whole value went into (`data.facts`). Other served tools given a reference
still go to the Python handler (`rust.edits.KEEPS_WRITTEN`).

Phase P2, lane P2c14: `word_drawings` runs in the Rust session, an inserted picture's bytes
asked of the session's blobs (`Session.edit(blobs=...)`); a catalogue `asset` stays with the
Python handler.

Phase P2, lane P2c14: `word_move`, `word_sections`, `word_notes` and `word_links` run in the
Rust session (`rust.edits.SERVED`; a ref after a side, `after: "before:$x"`, resolved);
`word_compare_blocks` and `word_design_facts` are read there, a reference in another open
document at the version the call reads (`rust.reads.serve(..., others=...)`).

Phase P2, lane P2c13: an edit the Rust session serves starts the relayout on commit while
the document's checks ask, as docx-agent's own edits do (it left the layout stale before).

Phase P2, lane P2c13: `word_fields`, `word_headers_footers` and `word_template` run in the
Rust session (`rust.edits.SERVED`), which lays the versions out with the document's page
engine (`pages.word_pages`, `Session.edit(layout=...)`); their work ahead in Python is
skipped when the session is asked first. A served fields update's `timing` has `update` and
the checks' `validate`.

Phase P4, lane P4b6: a text box's fallback is synced when the box's content changed, and
where its namespaces are declared is not content. Moving the block that holds a box made
lxml declare namespaces on the moved block, so the box looked changed and its fallback was
rewritten with the stamped paraIds; `_box_content` now compares the content in exclusive
canonical form, so a moved block leaves its box's fallback as it was.

Phase P2, lane P2c4: the Rust session is the only owner. docx-agent keeps no working copy
of a Word document the session owns: its versions, steps, ids and saved bytes are the
session's, and the `Document` is a view made current from the session's head only when Python
reads it (`docx_agent.rust.view`).

- `word_set_text` and `replace_text` run in the session ahead of the Python handler
  (`docx_agent.rust.edits.SERVED`); the Python document is not read, the result's `touched`
  is the session's and the checks read the session's validation (`rust.owner.owned_checks`).
- Every other tool runs on the view; the parts it changed are committed through
  `Session.bridge` as its step. Undo and redo are the session's.
- `Document.take_parts` and `owner.disagreements()` are gone (nothing is mirrored back).

Phase P2, lane P2c3: the switch. A Word document open in a toolbox session is owned by the
process's Rust session (`ooxml_core.Session`): its versions, its history and its saved bytes
are the session's, and the `Document` the tool layer holds is the bridge's working copy, kept
at the session's head (`docx_agent.rust.owner`).

- `word_set_text` and `replace_text` run in the Rust session (`docx_agent.rust.edits`); the
  parts the edit changed are written into the working copy as the call's step
  (`Document.take_parts`). A call the session leaves to the host (its `unported`: styled
  text, French spacing, regex, ...), a refusal, an op of a `batch`, a call prepared on a
  draft, values written by reference and an address naming a renamed or deleted id run the
  Python handler, counted (`edits.fallbacks()`, `edit_fallbacks{tool,reason}`).
- Every other tool runs on the working copy, and the version it made is committed in the
  session through `Session.bridge` as that tool's and caller's step (`bridge_calls{tool}`).
- Undo and redo are made in the session step for step with the working copy's, with the same
  caller; a disagreement is logged, counted (`owner.disagreements()`) and brought back
  through the bridge.
- `Session.save` returns the session's bytes.
- Reads of a version find it in the session, committed when it was made.

Phase PL, lane L4b: the Rust layout's memory. One engine per document, in the process that
owns the document, and none in the workers; a version kept costs what it changed; what can
be made again is bounded by one memory budget per process.

- **Fixed: a text box's VML fallback after a tool call** (lane P2c2). A tool call is a
  batch, and a batch did not sync the fallback of a text box an edit inside changed, as a
  lone edit does: the fallback kept the old text and got no paraIds. A batch now syncs it
  when it ends, as the Rust session does.
- **Changed: the ids stamping gives are no change to a text box** (lane P2b6). A lone edit
  or a batch syncs a text box's VML fallback only when the box's content changed; the
  paraIds, textIds, anchorIds and editIds stamping gave its paragraphs and drawings, alone,
  leave the fallback as it was (Word reads `mc:Choice` and writes the fallback again on
  saving; older readers ignore these ids). The Rust core's commands keep the same rule.
- **Fixed: a deadlock when a document is collected during a layout** (seen on 3.15t). A
  document's finalizers forgot its engines, layouts and Rust owners themselves; the collector
  can run them anywhere, also inside `pages.lay_out` on the thread that held the engines'
  lock, which then waited for itself. Finalizers now only hand their work over
  (`docx_agent.finalizers`, a `queue.SimpleQueue`), done at the start of the next layout,
  engine read, release or Rust open, with no layout lock held. Whether an engine fits the
  options is no longer asked under the engines' lock.
- **No Rust layout in a worker.** A check's facts (`reflow`, `layout`, ranges, keeps,
  `where`, extents, page references), `describe`'s pages, the layout owner's flight, the
  live view and a render's layout are made in the calling process for a version the Rust
  layout lays out -- by the document's engine, the interpreter lock let go, the facts read
  from the layout mapped to the caller's own copy of the version -- and only the PNGs are
  rasterised in the workers. A worker makes no engine (`docx_agent.pages.lay_out(...,
  make=False)`): what it still lays out are docx2svg's Python layouts of the versions the
  Rust layout falls back on, as before, until phase P2.
- **One engine per document.** The live view's versions and a check's keep trials are laid
  out by the document's own engine, not engines of their own.
- **Kept layouts by weight, within the process's budget.** A document keeps its newest
  layout and as many before it as its account of the process's memory budget
  (`docx_agent.pages.account()`, `LAYOUT_MEMORY`, shared with every engine's pages' paint)
  has room for, each at what it alone holds now (`layout_cost`: the Rust version's `weight`
  and its Python side); no count of eight. `docx_agent.pages.memory()` says the budget's
  limit, what it holds and what the engines' memos hold.
- **What a check reads of a Rust layout comes from Rust.** Each body line's id (no path
  resolved here), the layout summary and its comparison (no line of it a Python object;
  `canon_of` carries the aliases it follows), and the text facts of `layout` (smallest text,
  empty paragraphs, column fit, a table's ink past the margins: `line_texts`, no span read
  into Python). A check's facts map the version's layout once, kept alone; a version the
  document's engine laid out already is read without letting the document's lock go.

## 0.1.139 -- unreleased

Phase P1, lane P1c: the reading tools answered by the Rust session by default. `describe`,
`word_read`, `word_inspect` (its `layout` too), `find_text` and, through them, `read_batch`'s
ops read the version their read copy is of in the process's Rust session
(`docx_agent.rust.reads`), with the interpreter lock let go: a read no longer waits for the
writers' Python edits. The answers are today's (`tests/test_rust_reads_on.py`).

- **Each version handed over as what changed.** The first read of a document opens it in the
  session from its version's bytes; each later version is handed over as the parts whose
  bytes differ (a part as read is told by its compressed bytes' digest, an edited one by its
  bytes'), and Rust parses only those, sharing every unchanged block with the version before.
  The latest four versions are kept for the reads of them.
- **What Python holds stays Python's**: `describe`'s `name`, `pages` (the layout's, as
  before), `tracking`, `problems` and `memory`; `word_inspect`'s placements, asked of the
  document's layout as before (`state.placement_keys`).
- **Where Rust's answer is not the same yet, the Python path answers**, counted by tool and
  reason (`docx_agent.rust.reads.fallbacks()`, `read_fallbacks{tool,reason}`;
  `served()` counts the others): no session; a call on the document itself rather than a
  committed version (a batch's reads of its own changes); limits other than the defaults;
  an address naming an id this session renamed or deleted; a regular expression whose
  meaning Rust could read otherwise (one that can match nothing, the flags `x`, `a`, `L`,
  `u`, octal escapes, `\N{...}`, conditionals); a chart's or SmartArt diagram's summary
  (phase P3); a final view where Accept All takes a cell's end away; a refusal (Rust's carries
  its own way out, today's does not).
- `docx_agent.rust.reads.use_session(session)` answers the reads in an application's own
  `ooxml_core.Session` (`None`: by the Python path).
- `RustTools.dispatch` reads `ooxml_core.Session.call`'s new third item.

## 0.1.138 -- unreleased

Phase PL/P3, lane L4d: SmartArt, VML shapes and VML text paths (a watermark) are painted in
Rust, and a document holding a chart is laid out in Rust in any locale; the fallbacks
`SmartArt`, `VML shape` and `chart in another locale` are gone. Answers are docx2svg's.
A chart's and a SmartArt diagram's text is rendered in its own faces: their files are handed
to the rasteriser (docx2svg's `drawn_faces`), where before a page whose body named no such face
drew them in the generic family's face, or not at all.

## 0.1.137 -- unreleased

Phase PL/P3, lane L4c: a document's drawings painted in Rust. A version holding floating or
inline pictures, shapes, groups or charts is laid out and drawn by the Rust engine (it fell
back to docx2svg's Python layout before, reason `drawing`); its pages' SVG and its layout
warnings are docx2svg's, byte for byte. Text boxes, SmartArt and VML shapes still fall back,
each under a reason of its own (`text box`, `SmartArt`, `VML shape`).

- `tools/tracked_report.py --figures` and `tools/tracked_report_bench.py --figures`: the
  made-up report with a bar chart, a picture and a shape floating behind the heading in each
  chapter.

## 0.1.136 -- unreleased

Phase PL, lane L4: the Word layout in Rust. Every layout docx-agent makes of a version -- a
check's facts, `describe`'s pages, `render`'s SVG and PNG, a fields update's page numbers
and page cross-references, the live view -- is first asked of the document's Rust engine
(`docx_agent.pages`, over `ooxml_core.WordPages`): one per document in each process that
lays it out, laying each version out from the one before with the interpreter lock let go,
and holding it in Rust. Nothing of the layout is a Python object but the pages a reader
reads (a few kept painted), nothing is pickled, and no worker holds a Python layout for it.
Answers are docx2svg's: the same pages, signatures, facts and SVG (`tests/test_rust_layout.py`).

- **Where the Rust layout does not lay a version out as docx2svg does yet** (a floating
  table, text beside a drawing, a drawing in a table cell -- one text wraps around there
  under a reason of its own --, a text box, a frame or drop cap, STYLEREF, footnotes in
  columns or beneath the text, endnotes continued, line numbers, column separators,
  unequal columns, a table in a document of columns, a floating drawing or an inline one
  that is not a picture -- what its painter says is phase P3's; `ooxml_word_pages::support`), docx2svg's Python layout lays it
  out as before -- frozen as that fallback -- and the reason is counted
  (`docx_agent.pages.fallbacks()`, `layout_fallbacks{reason}`). A page whose drawings wait
  for their painters (phase P3) is drawn by docx2svg, counted the same way.
- The layout's warnings (`reflow.layout_warnings`: `table-grid-mismatch`,
  `field-not-computed:*`, `field-cached:*`, `vertical-alignment-not-drawn`...), its
  approximations, the faces' substitutions and glyph fallbacks, and the render's `relaid`
  cause are docx2svg's, in its order, computed in Rust (`ooxml_word_pages::warnings`).
- A check reads only the pages its facts need: the index of where blocks are drawn comes
  from the Rust layout's body lines, a page is painted when its spans are read, and the
  summary a reflow compares is digested in Rust.
- The tests of the Python layout's own mechanisms (layouts handed between versions and
  workers, held by token) pin it with the `python_layout` fixture.

- With `DOCX_AGENT_FULL_VALIDATE` (the test runs), the story a span read alone is compared
  with is read once per `Reader`, not once per span: the corpus round trip in every fixture,
  reading each of its 500-odd insertions back through one reader, took 2-4 minutes per
  fixture on CI, now about 15 s.

## 0.1.135 -- unreleased

Round 59 (R135): many writers on one long tracked document. Measured on macOS (Python 3.12)
with `tools/tracked_report_bench.py --mix full`: 11 writers on the made-up 340-page report,
80 changing calls, a check of the writer's chapter after each change and a read every few
turns, before (v2026.11.17) and after. The calls themselves do not grow over a run: the
same kind of call early and late runs the same code at the same cost when nothing runs
beside it (profiled). They slow down because they queue for the document's lock behind
other writers' changes, and each change holds it longer while other threads' work takes
the interpreter lock: reads that worked through the whole document after every change, and
Python's garbage collector collecting what they made. Reads now cost what they read.

- **`word_read` of a span reads the span.** A chapter's read read the whole body after
  every change (each paragraph's effective formatting included), then cut the chapter out:
  13 s of the calling process's CPU per read on the 340-page report. Now only the span's
  blocks are read, and of the blocks before it only the list items are counted, when the span
  numbers one (`markdown.read.Reader.span`, as a table read alone already was); with
  `DOCX_AGENT_FULL_VALIDATE` every span read so is compared with the story's. Identical
  output in the three views; 1.6 s → 0.24 s per read on an 85-page report.
- **A read copy parses with its document's kept blocks.** The read copy of each committed
  version, and each draft, parsed the document's effective formatting whole (7.4 s at 340
  pages); it now takes the blocks its version shares with those parsed before
  (`edit.effective._kept_blocks`: docx2svg's `KeptBlocks`, kept by bytes and context). A
  chapter's read at 340 pages, after a change: 13 s → 1 s.
- **`describe` finds the comments' records once**, not three times per comment (4.7 s of a
  340-page describe, more with each comment).
- **Page references read their page in the worker** holding the document's layouts
  (`layout.page_infos_of`, the check worker's `page_infos`) where the Rust owner cannot
  serve: a batch of page references brought the whole layout to the calling process once
  per reference (a batch of 5 on 85 pages: 11 s of its CPU → 2 s, the same results). The work
  ahead of one page reference lays out in that worker with the lock let go.
- The 11-writer run, after the fields were set up: 677 s → 463 s for the 80 changes; the
  calling process's CPU 606 s → 396 s; the garbage collector 205 s → 55 s over the whole
  run (gen 2: 159 s → 36 s); `read_batch` 13 s → 2 s of its CPU per call, `describe` 11.6 s
  → 9.1 s. The last fifth's median against the first fifth's: `word_format` 6.2× → 3.9×,
  `word_edit_table` 2.2× both, `batch` 2.0× → 2.6× (two calls), `check` 1.0× → 0.5×.
- `tools/tracked_report.py --fields`: a table of contents, a bookmark on each chapter's
  heading and a page reference to it. `tools/tracked_report_bench.py --mix full`: every kind
  of writer call (`word_edit_table`, `word_format`, `batch`, `word_insert_text`, an occasional
  `word_fields` update, `describe`, `read_batch`), a check after each change; per call kind
  the median and slowest of the first and last `--window` of the changing calls; this
  process's CPU, the garbage collector's time (`gc.callbacks`), the sizes of what the session
  keeps per document, worker memory; `--profile` (one call at a time), `--add-fields`.

## 0.1.134 -- unreleased

Round 59 (Q4): what the workers keep after a document closes, the close's wait for them,
and two bugs. Measured on macOS on `tools/tracked_report.py`'s made-up 340-page report, 12
writers, 2 readers and a live view, 150 changing calls, 2 workers.

- **The close does not wait for the workers.** `release_document` tells them to drop the
  document's layouts with ooxml-edit 0.124.0's `broadcast(..., wait=False)`: the close
  returns while they collect, and none takes a task before it has dropped them. `Session.close`
  took 6.6 s, now 1.4 s.
- **What a worker keeps after the close is the allocators' free space, not the document's.**
  Measured item by item in the worker: no layout, lineage, measurement, body, document or
  layout object of it is left, and Python's objects are back to the count the warm worker
  had. The worker that held the layouts (warm: 70 MB resident, 58 MB physical footprint) was
  at 1,515 MB after the run and 909 MB after the close; of that, 593 MB is pages the C
  allocator gave back that macOS counts as resident until it needs them (`footprint`:
  reclaimable), and the footprint is 319 MB -- 280 MB of it Python's 1 MB arenas (287
  arenas holding 33 MB of objects; 33 arenas, 31 MB warm), kept while any object in them
  lives.
- A worker's drop (`layout.drop_lineage`) and `layout.clear_caches` forget the ids read
  (`edit.ids.valid_long_hex`'s memo, up to 65,536 strings of every document read): they
  kept arenas of the closed document's after the close.
- `check` with `scale` and `pages` raised a TypeError (`scales` asked for the layout without
  the ids whose pages it needs): the values are read first, then their pages asked for at
  once.
- `describe` failed on a document with a chart in a group (`'Member' object has no attribute
  'alt_text'`): a group member answers `alt_text` from its `cNvPr`, as a drawing does from
  `wp:docPr`. The Rust `describe` test compares every fixture now (none expected to fail).

## 0.1.133 -- unreleased

Round 59 (R136): rows in tables with cells merged down. A row copied in such a table, or a
table made `like` one, was refused ("a copy would cut the merge"); writers then took
another route at minutes per call.

- **Where Word puts a row beside a merge down, measured** (`tools/merged_rows_probe.py`,
  `tests/observations/merged-rows-word.json`, Word 16.106 for Mac): Insert Rows inside a
  merge (below its first row, above or below a middle row, above its last) gives a row whose
  cell there continues the merge (`w:vMerge` without `restart`, an empty paragraph); above
  the merge's first row and below its last row (also at the table's end) the new row has a
  cell of its own. With the insertion point in the merged cell, Insert Rows Below puts the
  row below the merge's first row. Tracked: the row and each cell's mark inserted, no cell
  revision records. A whole row copied and pasted carries no merge: a merge's first row's
  cell keeps its text, a continuing row's is empty. `insert_row` already did each of these;
  every case is now a test against what Word saved.
- **`copy_row` copies a row with a cell merged down.** Inside the merge the copy's cell joins
  it (continuing, empty: the merge's text stays in its first row); above the first row or
  below the last it is a cell of its own with the text it had, as Word's paste gives.
  Tracked, an insertion as before, one undo step. Its other refusals (a note reference, a
  pending deletion, tracked cell changes) stay, with the calls that work.
- **A row added right beside a merge says so.** `insert_row` and `copy_row` (not `grow` or
  `sync`) name the merge a new row sits just above or below without joining, and the
  `word_edit_table` `merge` call that joins it (rule 2).
- **Frames keep merges** (`word_insert_markdown` `like` a table, round 58's frame copy): a
  sample merged down in its body rows is no longer refused. The header and total rows take
  the sample's merges; in the body, in each column the sample merges down, a cell the
  Markdown leaves empty under another joins its merge and a cell with text starts one, so
  the Markdown's own rows say how long each group is, more or fewer than the sample's (as rows
  Word inserts inside a merge join it). A merge of one row is a cell of its own. The result
  names the merges made, by column. Kept refusals, each with its way out: another column
  count, text in a cell spanned across, text in a header or total cell merged into the one
  above. The `like` description says it: +5 tokens to every definition (16,199 -> 16,204),
  none to the core.

## 0.1.130 -- unreleased

Round 58 follow-up (Q3): what the calling process gives back when a document closes.
Measured on macOS on `tools/tracked_report.py`'s made-up 340-page report, 12 writers, 2
readers and a live view (`tools/tracked_report_bench.py`, 150 changing calls).

- **A document is collected again.** The Rust owner's finalizer (`rust.check`, round 58) was
  `weakref.finalize(document, owner.close)`: the bound method held the owner, its mirror, the
  read copy the mirror was made from and, through that copy, the document -- so the finalizer
  never ran and the document, its undo history, its read copies and the mirror stayed for as
  long as the process ran, closed or not (and one more owner's mirror and copy each time an
  owner was made again). The finalizer now holds the owner's key alone (`_close_owner`);
  closing the owner takes it back. Before: the calling process (74-92 MB before the document
  was opened) at 1,330 MB at the end and 1,329 MB after `Session.close`; after: 1,193 MB at
  the end, 959 MB after the close. What stays is the allocators' free space, not the
  document's: the C allocator's bytes in use fall from 575 MB to 30 MB (13 MB before the
  document was opened) and Python's objects to the count they had once it was opened, but
  Python's own allocator keeps its 1 MB arenas while any object in them lives (388 arenas
  holding 35 MB): 414 MB of physical footprint against 41 MB before opening (macOS `vmmap`).
  The close takes 2.6-6.9 s, most of it the workers' (`layout.drop_lineage`, 1.2-6.0 s) and
  0.8-1.6 s the collection here.
- **Closing a document lets go of the rest** (with ooxml-edit 0.123.0's `Session.close`: the
  entry's history, read copy, bytes and caches, the joined bytes of its parts' states, then a
  collection and `malloc_trim`/`malloc_zone_pressure_relief`): also the bodies read of its
  versions (`blocks.forget_bodies`; kept by their bytes, every document's, up to 64 MB: 88 MB
  of the C allocator's memory at 60 edits). `layout.release_free_memory` is ooxml-edit's
  `tools.memory.release_free_memory`.
- A document's layout state is published whole (`layout._keeper` sets the lock last): a
  thread that found the lock while another was still setting the rest up met a document
  without `_layout_runners` or `_layout_failures` (seen once in `test_liveview`'s views,
  checks and edits together).
- `tools/tracked_report_bench.py`: `before_open` (this process before the document was
  opened), `close_s`, and with `--close` its own references to the document dropped first and
  the three seconds sampled after the close returns.
- README: "Memory on Linux" (`MALLOC_ARENA_MAX=2`).

## 0.1.129 -- unreleased

Round 59 (R134): no whole layout in the calling process for `word_inspect`'s layout and
the other paths that still fetched one; each table cell's fill and drawn text colour.

- **Answered where the layout is held.** A check's worker task (`check_bytes`) takes two
  more requests: `where` (lists of ids: each block's placements, the joined paragraphs'
  fallback included, `layout.placements_of`) and `extents` (`{name: ids}`: each group's
  `DocumentLayout.extent`). `layout.held_answers` asks them of the worker of the toolbox
  that laid the document out, the ids followed through the document's aliases first; a
  document no toolbox's worker lays out (or one on an in-process runner) keeps the
  in-process path. Moved there: `word_inspect` with `layout` (all blocks placed in one
  request, each block's keys in their old order), `word_format_table` `keep_together`'s
  taller-than-a-page warning, `word_format` `keep_together`'s span measured before the
  change (no longer `cached_layout(fetch=True)`), a change's reflow (`checks`: the worker's
  `LayoutSummary`), and -- in a batch, holding the document -- `check`, `save`'s coverage,
  `describe`'s page count, `render`'s range pages and `check` numbers' pages
  (`tools._base.held_facts`). `check_facts` with an `unlocked` that lets nothing go
  (`layout.holding`, a batch's `Call.unlocked`) never waits for another's layout in
  progress (round 34's rule). Answers are the same as laid out here: tests compare each
  path through a worker, with nothing converted in this process, against a toolbox
  without workers. Measured on `tools/tracked_report.py`'s made-up 340-page report through
  two workers, after a check (before -> after): `word_inspect` of one table with `layout`
  23.2 s -> 1.7 s, caller RSS +1,208 MB -> +44 MB, tracemalloc kept 197 MB (132.6 MB in
  `layout.py`, 3.0M objects; 55.6 MB of fractions) -> 8.6 MB (13 `layout.py` objects);
  `word_format_table` `keep_together` 90.3 s -> 54.6 s, +606 MB -> +311 MB (the change's own:
  no layout objects left, 0.2 MB in `layout.py` against 133 MB); a span's `keep_together`
  36.6 s -> 14.0 s; `word_inspect` again after those edits 29.5 s -> 9.5 s, +485 MB -> -32 MB.
  The caller ends at 653 MB against 2,301 MB. Every answer is the same (digests of each
  call's data, colours aside). Still laid out in the caller: `word_fields` update and a page
  cross-reference's work ahead (they read whole pages), `upgrade_to_modern` (the Python
  API's `before`/`after`).
- **`word_inspect` gives each table cell `fill` and `text_color`.** `fill`: the fill
  docx2svg draws (`docx2svg.table.resolve_table`: the style's regions under the look, the
  style's own shading, direct shading, theme colours with tint or shade), `RRGGBB` or
  `null`. `text_color`: each run's colour as drawn, automatic text white on a fill whose
  Rec. 601 luma is below 60 (round 58's measured rule, docx2svg's `automatic_text_on_cell`)
  where neither the paragraph nor the run has a background, else black; runs of several
  colours give `"mixed"` and `text_colors`; a cell with no text the colour new text there
  gets. Every cell of the round-58 regions document is as docx2svg draws it (331 cells),
  and theme tints, shades, direct fills and mixed runs too. word_inspect's description
  +13 tokens to every definition, none to the core; no parameter.

## 0.1.127 -- unreleased

Round 58 follow-up (R133): the live view, and what is let go of when a document closes.
Measured on `tools/tracked_report.py`'s made-up 340-page report.

- **The live view lays out where the document's layouts are** (`docx_agent.liveview`). `view`
  and `page_svg` run as tasks (`view_bytes`, `page_bytes`) in the worker of the toolbox that
  laid the document out (`layout.remember_runner`, the pool's affinity, as `check`'s facts
  do); the versions a view was given are kept there with the document's newest layout (each
  laid out again from it where the worker no longer has it). This process keeps per token
  the version's bytes and pages, never a layout. On the report through two workers, a check,
  then three views each with its changed pages drawn: the caller's RSS 211, 266, 276 MB
  (edits between views), against 1,240, 1,527, 1,664 MB before; the caller's CPU per view
  0.01-0.1 s against 14-41 s; tracemalloc peak in the caller per view and its pages 1.4-2.1
  MB. Blocks, sizes, changed pages and every page's SVG are byte for byte as before (the
  same run on both code versions, three versions), and a test compares them, through a
  worker, with the version laid out here (`render_svg`, `blocks_on`, docx2svg's
  `changed_pages`). A document no toolbox laid out is laid out in this process, by the same
  tasks.
- **A closed document's layouts leave the workers at once.** `Session.close` (the format's
  `closed`, `layout.release_document`) tells every worker of the runners that laid it out
  to drop them (`layout.drop_lineage` through ooxml-edit's `broadcast`): the idle ones at
  once, the busy ones as their task ends. A collected document's note is queued (a finalizer
  takes no lock) and runs as the workers come back. Dropping a lineage drops what its layouts
  measured too (docx2svg's `MeasureStore.forget`), collects and hands the allocator's free
  pages back (`layout.release_free_memory`: macOS `malloc_zone_pressure_relief`, glibc
  `malloc_trim`). In one process laying the report out (a worker's tasks): 50 MB, 778 MB
  laid out and viewed, 283 MB after the drop; what stays is the allocators' (131 pymalloc
  arenas with 30 MB of blocks in them, 104 MB held by malloc with 29 MB in use), not the
  document's (tracemalloc: 16.5 MB left, the font index).
- **`docx_agent.rust.session.RustTools`** (lane P0d): Word documents in an
  `ooxml_core.Session`, tools defined in Rust (`tool_specs`) as `Tool`s and their replies as
  `RustResult`s, rendered by the unchanged provider adapters. Its `describe` gives the name,
  compatibility mode, core properties, comments, notes and content controls, equal to
  today's on every fixture (`tests/test_rust_describe.py`). Nothing uses it by default.
  Found on the way: today's `describe` fails on `tests/fixtures/generated/charts/chart-places.docx`
  (`'Member' object has no attribute 'alt_text'`); left as it is, and marked in the test.
- `Engine.of(runner, timeout, document)` makes a layout engine of a pool and remembers it
  for the document; `Engine.task` runs any layout task there. `layout.opened_layout` (was
  `check_worker._opened`).
- `tools/tracked_report_bench.py --views` (a live view per committed version) and `--close`
  (the workers' memory after the document is closed).

## 0.1.126 -- unreleased

Round 58 (R132, R133): a long report with many tracked changes and comments, several writers
and reviewers on it. Measured on `tools/tracked_report.py`'s made-up 340-page report (3,636
revisions, 264 comments) with `tools/tracked_report_bench.py`.

- **Tracked formatting costs what it formats, not what the document holds.** With tracking
  on, every formatting edit (`word_format` paragraph style or run formatting, `like`,
  `word_follow_sample`, a cell's formatting, keeps) read and compared every paragraph and run
  of the main part, once per target: 12 cells styled took 84 s, a batch of six table ops
  155 s. It now reads only the elements it formats (`_track_properties(within=...)`); the
  bytes are the same edit for edit (tested against the whole-part reading). Alone, on the
  same report: 12 cells 1.4-1.9 s, the batch of six 5.0-5.5 s.
- **A revision's id and its author's listing find the annotations through lxml** (`iter` by
  tag), not every element of every story in Python: once per tracked step.
- **`describe` of a long document no longer reads its whole layout here.** Its page count
  comes from the worker holding the layout, as `check`'s facts do (`check_facts`); so do
  `render`'s range pages and `save_document`'s coverage. Before, each version's whole layout
  (about 330 MB at 340 pages) was read into the calling process for a number and kept (eight
  per document): 2.3 GB after five versions, against 0.8 GB now. Its styles in use and
  revision authors are counted in one pass (a revision's author found its record among
  all of them, for every revision): 120-175 s -> 11-21 s on the report.
- **What this process keeps of layouts is bounded by what it costs.** A document's kept
  layouts and a live view's tokens are kept within a quarter of `LAYOUT_MEMORY` each (the
  newest, and a view's last two, whatever they cost), no longer by count alone; the bodies
  read for drafts (`blocks.read_body`) within 64 MB.
- **A layout past `layout_timeout` is finished and kept by its worker**, not stopped with it
  (the pool's `overrun`, as a render's layout already was): the call reports `timeout`, and
  the next one finds the layout. Before, a long document's first layout that passed the
  deadline was lost with its worker, and the next call laid it out whole again.
- **Closing a document lets go of what was kept for it** (`docx_agent.layout.
  release_document`, ooxml-edit's `DocumentFormat.closed`): its layouts, its live view's
  tokens, the layouts this process holds of it, and its Rust owner; a collected document's
  go too. `docx_agent.layout.clear_caches()` lets go of every document's, between runs.
- `describe`'s result carries `Result.memory` for the application (never the model): the
  document's undo history and layouts kept here, and the process's resident memory.
- `tools/tracked_report.py` (the made-up report) and `tools/tracked_report_bench.py` (writers
  and reviewers through `Toolbox.dispatch`, per call wait, work, hold and CPU, memory over
  time).

## 0.1.125 -- unreleased

- **Many writers on one document under free-threaded Python (3.15t, lxml 7).** A free-threaded
  stress (`block_stress`, plain, `--more`, `--more --tracked`, 4 to 24 threads on one
  document, edits on drafts) found one way the results differed from the same calls one at
  a time in commit order, now fixed: a draft that stopped using a relationship in its blocks
  (a link's) kept it because another block of its version used it; when that block's use
  went meanwhile (undone or replaced), the change applied left a relationship no block uses
  where the call run in its turn lets it go. Now a conflict ("a relationship it kept is used
  by no block now"): the call is prepared again on the version committed meanwhile. (The
  reverse case was lane J's, 0.1.120.)
- Classes that were made per call (the Rust mirror's and parser's models, the Rust check's
  scope, small shims) are made once (`docx_agent.rust.classes`) or at module level. A
  free-threaded CPython 3.15.2 can hang for good when several threads make classes at once
  (round 47 found it); with many writers every call made them. Also faster: attribute
  lookups on those classes now stay in the type cache.
- Two failures on 3.15t are lxml 7.0.0b1's, not docx-agent's, and remain: an `_Element`'s
  finalizer drops references while it holds its document's (non-reentrant) proxy lock, so
  when CPython 3.15 frees another element of the same document right there -- it merges a
  waiting thread's queued objects on that thread's behalf (`_Py_brc_queue_object`) -- the
  thread waits for itself, holding the document's lock (a hang: native stacks of 6 hangs in
  CI all show it); and an `AssertionError: invalid Element proxy` in a read (5 seen), most
  likely the same finalizer invalidating a proxy another thread obtained meanwhile. Both
  need lxml's finalizer fixed, or every lxml tree used by one thread only.
- A free-threaded-only test runs 8 to 24 writers on one document
  (`tests/test_block_edits_ft.py`); with the interpreter lock it is skipped.
## 0.1.124 -- unreleased

- **A table style's formatting by region** (round 58, R129). `word_styles` `add` (`kind:
  "table"`; `regions` alone says a table style) and `modify` take `regions`: per Table Design
  region -- `whole_table` (the style's own properties), `header_row`, `total_row`,
  `first_column`, `last_column`, `banded_rows`, `even_banded_rows`, `banded_columns`,
  `even_banded_columns`, `top_left_cell`, `top_right_cell`, `bottom_left_cell`,
  `bottom_right_cell` -- its `shading`, text `color`, `bold`, `italic`, `size`, `alignment`,
  `borders` (`{style, sides, color, width}`, `inside_h` / `inside_v` between the region's
  cells) and `band_size`; `clear` first removes what the region states. A new table style is
  written as Word writes one (custom, based on Normal Table, the whole table's shading in its
  own cell properties, a band size wherever bands are formatted: Word draws no band without
  one). `describe` reads the regions back, the look options they show under
  (`shown_with_look`) and the tables in the style with those options off, each with the
  `word_format_table` call that turns them on; `modify` and `word_format_table` (setting a
  style or look) say the same as a warning. A change that leaves the style as it was is no
  change, said. Writers see:
  `word_styles {"action": "add", "name": "Ledger", "kind": "table", "regions": [{"region":
  "header_row", "shading": "1F3864", "color": "FFFFFF", "bold": true, "borders": {"style":
  "single", "sides": ["bottom"], "width": 1.5}}, {"region": "banded_rows", "shading":
  "F2F2F2"}]}` -> `Added style Ledger`, the regions as read back, "rows banded one at a time
  (band_size 1)". Measured in Word for Mac (`tools/table_regions_probe.py`,
  `tests/observations/table-regions-word.json`, made-up tables): which region wins where they
  overlap (row band, then column band, first/last column, header/total row, corner), header
  rows, band sizes, region borders, the whole table, automatic text on dark fills -- and
  docx2svg 0.13.0 now draws them so; `word_inspect`'s effective formatting reads them
  through it.
- **A style cannot single out a middle column; a table's frame can.** A table style's
  columns are the first, the last and the bands (measured: no other region exists), as the
  tool description and docs say. `word_insert_markdown` `like` now takes a table (beside the
  paragraphs list items look like): the Markdown's tables take its frame -- its table, row
  and cell properties (shading, borders, widths, merges across, vertical alignment), each
  cell's paragraph properties and text formatting (its first run's, as Word's Insert Rows
  gives a new row), its header rows first, its body rows repeated in their order, its total
  row last, none of its text; an empty Markdown table gives an empty frame. Tracked as an
  insertion when tracking is on; one undo step. Refused, with the sample's shape and a
  Markdown table that fits it, where a frame cannot be copied faithfully: body rows merged
  down, nested tables, content controls around rows or cells, rows off the grid, pending
  cell changes, another column count, text in a cell a merge covers.
- Depends on docx2svg 0.13.0 and ooxml-core 0.8.1 (the conditional formats said the same
  way by both).

## 0.1.123 -- unreleased

- **The work each version costs is now in proportion to the change, most of it in Rust with
  the interpreter's lock let go.** The same results -- every tool result, the saved bytes,
  every version undo, redo and `read_version` give, the ids, validation, checks -- but the
  passes each edit, undo or redo ran over the whole body now read only the blocks that
  changed:
  - the body's top-level blocks are read from the version's bytes once, in Rust
    (`ooxml-core` 0.8.0's `BodySpans`), and the step from the version before (the bytes
    alike at the start and the end, the blocks kept on either side) is made once and
    shared by the touched sections, revalidate's body facts, the ids note, the body's
    index, the Rust owner's change set and an undo's restore (`docx_agent.bodyscan`);
  - the body's index compares the blocks it keeps by a digest of each block's walk
    (`index_walks`), not by walking the body in Python;
  - the ids note hands the ledger only the ids gone and come;
  - revalidate finds the body's other children (the last section's properties) in Rust,
    keeps the paraIds counted more than once as the counts change, and no longer looks
    through every block's facts or the body's children's order;
  - a version is written from the last one's bytes in Rust (`write_plan`,
    `write_assemble`), the bytes filled with the lock let go;
  - the Rust owner's change set counts list labels from the change on, stopping where the
    counters are as they were, keeps its blocks' keys and `REF` targets counted per change,
    and takes a block kept within the change whole where the fields around it are as they
    were (a batch's two edits far apart no longer read every block between them again).
  Python allocates far fewer objects per version: on the made-up report of about 3,000
  pages an edit runs about 10 young and 1 middle collection (was about 170 and 16). One
  writer, wall p50 (295 / ~1,000 / ~3,000 pages): Markdown insert 0.06 / 0.10 / 0.18 s (was
  0.08 / 0.22 / 0.81), `set_text` 0.05 / 0.10 / 0.19 s (0.09 / 0.17 / 0.55), `set_cells`
  0.15 / 0.24 / 0.50 s (0.13 / 0.33 / 1.03), undo 0.04 / 0.08 / 0.16 s (0.06 / 0.17 / 0.49),
  a batch of a Markdown insert and a `set_text` 0.19 / 0.24 / 0.50 s (0.20 / 0.42 / 1.08).
  24 writers on one document (a batch and a check each, three turns), ~3,000 pages: edit
  p50 23 s and p99 27 s (was 39 and 46 s), CPU 121 s (171 s), memory 2.6 GB (2.4 GB); at
  295 pages edit p99 4.5 s (5.7 s).
- `DOCX_AGENT_INCREMENTAL=0` turns these off with the other per-change passes;
  `DOCX_AGENT_FULL_VALIDATE=1` (the tests set it) runs each pass made per change beside the
  whole one -- in Python and in Rust -- and raises where they differ.
- Needs ooxml-core 0.8.0.

## 0.1.122 -- unreleased

- **A row added to a table looks like its table.** A row `word_edit_table` adds with
  `insert_row`, with `set_cells` `grow` or with `sync` now takes, in each cell, the formatting
  of the text in the cell beside it: its empty paragraph's mark is formatted as that cell's
  first run of text, as Word's Insert Rows Above and Below do (measured in Word for Mac
  16.106: the new mark takes the first run's font, size, colour and bold even where the old
  mark said otherwise, and text typed there takes the mark's). So `set_cells` text written
  into the new row looks like the rows around it -- before, it came out in the document's
  default font where the table's text was formatted run by run (the cells' marks bare).
  `tools/row_format_probe.py`, `tests/observations/row-format-word.json`.
- **Text written into an empty cell takes its column's formatting** (a departure from
  Word, on the writers' ask). Where `set_cells` (or `sync`, `grow`) writes into a cell that
  was empty with an unformatted paragraph mark, and the same column's text in the nearest
  rows above and below that the session did not write agree on a font, size or colour
  other than what the text got, the text takes that cell's formatting (a copy of its first
  run's), and the result says which and from which row: "t:…/c3,0: written in its column's
  formatting, row 2's (Arial 8 pt colour 1F4E79); Word would give it the document default
  (Calibri 11 pt colour auto)". Word itself types into such a cell in the document default
  (measured). The rows taken from follow `row_text_format`'s rule below (header and total
  rows, columns whose rows above and below differ, banded looks and empty cells left out);
  where they do not agree, the text keeps the default. Tracked, the formatting is part of
  the insertion. Before, such text came out in the document's default font.
- Where text written still leaves a row unlike the rows around it (a row whose own runs
  carry other formatting, kept by `set_cells`), `word_edit_table` warns, naming the row and
  the `word_format` call that makes it match.
- **`check` says a row that looks unlike its table:** `layout`'s new `row_text_format` lists
  each table row this session added or wrote into whose text is in another font, size or
  colour than the same column's text in the nearest rows above and below that the session
  did not write, with the cells, what they have, what the rows around have, and the
  `word_format` calls (`fix`) that make them match. Rows that legitimately differ are not
  compared: header rows (repeating, or the first row), a total row (the table's look), a
  column where the rows above and below differ, a look rows nearby have (banded or
  alternating rows), empty cells.
- **`word_edit_table` `copy_row`:** a copy of row `index` (default the last) with its
  content, after it or before it (`side`): its properties, cells and text as shown (pending
  insertions kept, deletions dropped), every id fresh; bookmarks and comments stay on the row
  copied (said). Tracked, the copy is an insertion (the row, every mark and run), as Word's
  tracked paste. A row with a cell merged down, a note reference, a pending deletion or
  tracked cell changes is refused, with the `insert_row` and `set_cells` calls that make
  such a row instead. Python: `Document.copy_row`, `Table.copy_row`.
- `word_inspect`'s paragraphs say `new_text`: the font, size, colour, bold and italic that
  text written over the paragraph gets (its first run's, else its mark's) where that differs
  from `effective` (which is what the paragraph's style gives).
- **`table_grid_mismatch` no longer suggests accepting the whole table.** A tracked table
  off its grid names the tracked changes that put it there (`changes`: the cell and row
  records of the rows off the grid, and the grid's own) and its `fix` settles only those:
  their reject where that leaves every row on the grid and lined up (tried on a copy), else
  their accept. Accepting every change within the table -- other authors' too -- is still
  there on request (`word_changes` `accept` `within`), but never the suggested fix. A
  `word_edit_table` call that puts a table off its grid says so, with its undo, and the fact
  names it (`made_by`).
- `word_edit_table`'s definition +9 estimated tokens (the `copy_row` action named in `index`
  and `side`); the core and the strict set unchanged.

## 0.1.120 -- unreleased

- **An edit writes out only the blocks it changed.** The same results -- every tool result,
  the saved bytes, every version undo, redo and `read_version` give, the ids -- but a
  version's main part is written from the version before's bytes: each top-level block of
  the body (with the text after it) is read as a digest of everything Word's XML writer
  writes of it (`ooxml-core` 0.7.0's `tree_digests`, read from the tree itself, in Rust), and
  only the blocks whose digests are new are written again, in place; the rest are the last
  bytes'. The whole part is written where anything outside the blocks changed (the
  document's or the body's start, the last section's properties), a block declares a
  namespace of its own, the body holds something not an element (a comment), or the core
  is missing. On the made-up report of about 3,000 pages (body 20 MB) a version is
  written in 50-80 ms instead of 0.2 s. One writer, wall p50 (295 / ~1,000 / ~3,000 pages):
  Markdown insert 0.08 / 0.26 / 0.57 s (was 0.11 / 0.27 / 0.77), `set_text` 0.08 / 0.18 /
  0.43 s (0.09 / 0.27 / 0.80), `set_cells` 0.13 / 0.31 / 0.67 s (0.15 / 0.39 / 1.42), undo
  0.06 / 0.16 / 0.35 s (0.07 / 0.17 / 0.51).
- **A batch's ops after the first no longer index the body whole**: between ops the body's
  bytes are written from the last ones and the index is made from the last one where it
  changed. A batch of a Markdown insert and a `set_text`: 0.19 / 0.37 / 0.82 s
  (was 0.33 / 0.74 / 1.95), no more than the two as separate calls at ~1,000 and ~3,000
  pages.
- **The body's index is told unchanged in Rust** (`index_walk`: the paragraphs, rows and
  tables, their paraIds and rows' tables, as a digest), milliseconds instead of a walk in
  Python; and an edit's stamping does not look through an index already found stamped.
- **Edits beside other edits of their document no longer go on drafts where the interpreter
  has its lock** (`block_edits="auto"`; `docx_agent.blocks.drafts_on`): each call takes the
  document's lock in turn instead. With the lock, the calls' Python runs one at a time
  either way, and a draft repeats the call's work (a copy of the document read and indexed,
  the per-version passes run on both, the call prepared again after a conflict), so drafts
  made the same edits cost more and wait longer. On the made-up report of 295 pages with
  24 writers (a batch and a check each, three turns): edit p99 6.0 s instead of 58-65 s,
  CPU 23 s instead of 121-128 s, memory 0.4 GB instead of 1.7 GB. The results are the
  same either way (the calls one at a time, in the order their changes were made). Where
  the interpreter runs without its lock (a free-threaded build) edits go on drafts as
  before; `DOCX_AGENT_DRAFTS=1` drafts with the lock too, `DOCX_AGENT_DRAFTS=0` never.
- **A change made on a draft no longer takes away a relationship another call's change
  uses.** A call that removed the last link to an address (a tracked `word_set_text` over
  the only paragraph linking there) let the link's relationship go on its draft; when
  another call, meanwhile, linked another paragraph to the same address (taking that very
  relationship), the first call's change applied anyway, and the version named a
  relationship that was gone (`relationship-id-unknown`; the stress on free-threaded
  Python, about one run in a hundred, also on 0.1.119). Such a change is now a conflict,
  prepared again on the version committed (`Blocks.check`), as is a change that let a
  part go while others added relationships. Present since drafts merged relationships
  others added (round 48).
- **A table's width "of the body" made on a draft reads the paragraph before the table**:
  `word_format_table` with `width_of: "body"` sizes the table to the lines of the nearest
  paragraph before it (its indents); the draft now records every block from the table to
  that paragraph as read, so a paragraph put between them, or that paragraph changed,
  meanwhile is a conflict, prepared again (the stress found the table indented as the list
  item that was no longer before it). With no paragraph before the table, the call takes
  the document's lock.
- **A check of a range served by the Rust owner says the faces of the version it checks.**
  Its `reflow` (`coverage.substituted_fonts`, the `font-substituted` warnings) was read from
  the owner's mirror as it was when the check got its version's layout, so an edit
  committed meanwhile -- a paragraph in another substituted face -- showed in the check of
  the version before it, and the faces' order could be a later state's (the free-threaded
  stress: two writers' checks of one version differed). Each state handed to the owner now
  keeps what its faces are (`RustDoc.faces`); a check reads its version's, and checks the
  Python way where that is no longer kept.
- Needs docx2svg 0.12.1: a check's substituted faces said in the order a full layout says
  them, whichever layout it was made from.
- What a call that ran on a draft (beside other edits of its document) held the document's
  lock for to check and apply its change is in `Result.block["held"]` (ooxml-edit 0.120.0).
- `DOCX_AGENT_INCREMENTAL=0` turns these off with the other per-change passes;
  `OOXML_EDIT_VERIFY_SERIALIZED=1` compares every write with the tree written out whole,
  `DOCX_AGENT_FULL_VALIDATE=1` the index's walk with the walk in Python (the tests set both).
- Needs ooxml-edit 0.120.0 and ooxml-core 0.7.0.

## 0.1.119 -- unreleased

- **The Rust owner's input is made by a Rust parser of the body.** The same results -- every
  check, every `word_fields` update, the saved bytes and every tool result -- but the body
  is read in Rust (ooxml-core 0.6.0's `Parser`): paragraphs, tables, runs, fields threaded
  through the body, bookmarks, `REF` fields, list labels, cells' autofit widths, and most
  paragraphs' check records; what formatting resolves to is asked of docx2svg once per
  distinct style input, not per paragraph. After an edit, the change set handed to the
  owner is made in Rust from the elements the edit changed (the Python mirror of the body
  is no longer kept for such documents). Every text handed to the owner is the mirror's,
  byte for byte (`tests/test_rust_parser.py`: every sample of the tests and recorded edit
  sequences, and on the made-up reports of about 1,000 and 3,000 pages). The first check
  of a range on the made-up reports (the owner opened): 4.2-4.5 s instead of 10.8 s at 295
  pages, 9.1-9.8 s instead of 34.7 s at about 1,000, 27.3-27.5 s instead of 108-110 s at
  about 3,000; `word_fields` update after a heading added 1.3-2.7 s instead of 1.7-3.2 s,
  5.8-11.1 s instead of 7.7-15.2 s, 14.5-33.3 s instead of 20.6-39.8 s. Edits as before.
  What is left of the open is Python's: each table's record and grid, the language of
  long paragraphs, and records of paragraphs with direct formatting.
  - A document the parser does not read (content controls, tracked changes, drawings,
    notes, merged cells, fields other than page numbers, `REF` and contents, ...) is
    mirrored in Python as before, counted (`docx_agent.rust.parser.STATS`).
  - `DOCX_AGENT_RUST_PARSER=0` turns it off.
- Needs ooxml-core 0.6.0.

## 0.1.118 -- unreleased

- **An edit, an undo and a redo on a long document cost less again, with the same
  results** -- field for field and byte for byte (tool results, saved bytes, id state,
  validation, checks). What changed is the work each call did over the whole document:
  - the body is written out once per version (it was twice: the state before the edit
    and after), and not at all for an undo or a redo: the blocks put back tell the bytes
    (ooxml-edit 0.119.0);
  - the touched heading sections compare the version's blocks with the version before by
    difflib's own algorithm ported to Rust (ooxml-core 0.5.0's `opcodes`: the same
    opcodes, milliseconds instead of a tenth of a second or more at 30,000 blocks);
    difflib itself without ooxml-core;
  - the stretch an edit changed is found by bisection, and the counts of paraIds and ids
    are changed where the blocks changed, not looked through again;
  - validation's body moves with an undo or a redo, so the next edit's is read from the
    stretch that edit changed, not from every block between it and the version last read;
  - within a call, after a change that leaves every paragraph, row and table where it was
    with its paraId (a cell's or a paragraph's text), the body's index is the one before,
    not made again;
  - a table's reading (`word_edit_table`'s result) reads the paragraphs just before it,
    and the blocks before only when it numbers a list item.
  - `DOCX_AGENT_INCREMENTAL=0` turns these off with the others (the whole passes, as
    before); `DOCX_AGENT_FULL_VALIDATE=1` runs the whole pass beside each and compares.

## 0.1.117 -- unreleased

- **`word_fields` update no longer lays the document out in Python.** The same results --
  every field's result, the contents' entries, the dirty flags, the saved bytes and the
  call's result, `checks.reflow` included -- but each round of the update (it lays out
  again until the page numbers hold) reads its pages from the document's Rust owner, the
  one a check of a range reads: the document as the round left it is handed to the owner
  as a change set and its pages read back (ooxml-core 0.4.0's `field_pages`). A document
  with no owner yet gets one opened by the update, as a check of a range opens it. On the
  made-up reports measured (a contents of 381 / 1,270 / 3,873 entries, "page X of Y"), one
  update after a heading was added took 1.7-3.6 s instead of 37-62 s at 295 pages,
  7.8-18.5 s instead of 145-239 s at about 1,000 pages, and 23-55 s at about 3,000 pages,
  where docx-agent's own update had not ended after 18 minutes. What is left is the
  update's own Python: the contents rebuilt, and each rebuilt entry handed to the owner.
  - What is updated as before, counted (`docx_agent.rust.fields.STATS`): a document of 20
    pages or fewer (the next change's reflow compares the layout the update keeps),
    `SECTIONPAGES` and `STYLEREF` fields, a page number format or switch other than
    decimal, a document with more than one section, and a document the owner does not
    model (notes, drawings, captions' `SEQ`, ...: `docx_agent.rust.check`).
  - `DOCX_AGENT_RUST_FIELDS=0` turns it off (`DOCX_AGENT_RUST=0` turns every Rust path
    off).
- **The update's own passes cost less, either way:** a bookmark's markers are read once
  per round rather than once per cross-reference, the fields of a round are looked up at
  once rather than each against every other, a contents' entries are not rebuilt in a
  later round that would write the very same entries, list numbers are counted only where
  a listed heading is numbered, and a section's page number format is read once per round.
- Needs ooxml-core 0.4.0.

## 0.1.116 -- unreleased

- **The rest of an edit's whole-document passes cost what the edit changed.** The same
  results, field for field and byte for byte (tool results, saved bytes, id state, checks);
  what changes is the time an edit, an undo or a redo takes on a long document.
  - **The ids.** The ledger's reading of each version (which block ids an edit removed, by
    the version that removed them) reads only the top-level blocks whose bytes changed, each
    block's ids kept; the ids in use are no longer read again from every part before an
    edit that writes one (the pool already holds every id of every version and every one
    generated or copied in).
  - **The body's index** (every paragraph's and table's id) is made from the last one where
    only some top-level blocks changed: the others' entries are kept, the later ones moved.
  - **What a call touched** (`touched`'s heading sections) reads the changed blocks' ids
    only, the others' kept from the state before.
  - **Undo and redo put back only the body's blocks that differ** and keep the other
    elements (the tree is written out and compared with the version's bytes; where it does
    not write out the same, the part is parsed whole, as before) -- so what is kept per block
    stays after an undo too.
  - **`word_edit_table`'s table as Markdown** costs the table's reading: the list items
    before it are counted only when the table numbers one, and its paragraphs' formatting
    is read from docx2svg's model of that table alone (the styles, numbering, theme and
    settings parsed once until they change), not from a parse of the whole document; a
    deleted paragraph mark in or just before the table reads the whole document, as before.
  - **The Rust owner's change sets** count list labels from the last marked state before the
    change and stop where the counters are as before (not every list item of the document
    after every edit), and a table's record reads the index made per change.
  - **Opening for the Rust path** resolves each distinct character of a run once (not each
    character).
  - `DOCX_AGENT_INCREMENTAL=0` runs every pass whole, as 0.1.115 did (the switch the
    validation per change reads too); `DOCX_AGENT_FULL_VALIDATE=1` runs the whole pass
    beside each one and fails where they differ (docx-agent's tests set it). What each pass
    did is counted in `docx_agent.incremental.STATS`.
- **Memory per version.** A snapshot of the Rust owner's that is no longer the latest lets
  go of the key maps a check made of it (ooxml-core 0.3.0); the kept snapshots no longer
  each hold their own.

## 0.1.115 -- unreleased

- **Edits cost what they change, not the document's size.** The same results, field for
  field and byte for byte; what changes is how long an edit takes on a long document and
  what several writers on one document wait for.
  - **Validation per change.** Every changing call's `validate`, `check`'s `validation` and
    the save gate find the same problems as before (`Document.validate()`, which stays the
    whole check), but from facts kept per top-level block of the body and per other part,
    each found again only where its bytes changed (`docx_agent.revalidate`; its module
    documentation says, rule by rule, how each is found). A version's problems are found
    once, as it is committed, under the document's lock; the checks after an edit, which run
    on the version's read copy, read them there without reading the copy's parts.
    Anything the per-change path cannot read (a body not written as `w:` blocks, a part
    that is not well formed, complex fields outside the blocks, a move range started twice
    at the body's level) is checked whole, as before.
  - **Read copies and versions share what did not change.** A version's read copy opens
    from the version's parts -- the edited ones as the bytes its history already wrote them
    out as, every other one shared with the document -- and its bytes are made only when
    something asks for them (a worker's layout, a draft); before, every version was written
    out, compressed and parsed again whole. With ooxml-edit 0.117.0 the history writes each
    version out once (not once for its undo step, once for its commit and once more for its
    checks) and keeps a long part's versions as pieces shared from one to the next.
  - **Checks never wait for an edit's lock.** A check that comes while an edit holds the
    document reads the version that edit commits (or a later one), waiting for the commit,
    not for the lock (ooxml-edit 0.117.0).
  - **What the profile showed next:** `word_edit_table`'s table as Markdown reads its
    list counts with the lists listed once and its formatting from docx2svg's parse kept from
    the last one (docx2svg's `KeptBlocks` and segments, the same model); a paragraph index
    rebuilt in a fraction of the time; `check`'s `accept_loses_original` answered at once
    when the version's body holds no deletion record; nothing written out to look for a
    layout when none was made; and a document whose body is over 4 MB (about 600 pages) is
    edited under its lock rather than on a draft, which copied the whole document.
- **The Rust owner no longer keeps every version's bytes.** Each version's body summary it
  kept held the one before (0.1.114), so a document's owner held the body of every version
  it had followed: memory grew by the body's size with every edit (about 30 MB an edit on a
  3,000-page report).
- `DOCX_AGENT_INCREMENTAL=0` in the environment turns docx-agent's part of this off: the
  whole check at every call, each version's bytes made at its commit and its read copy
  parsed from them, the table's parse made whole, drafts at any size, as 0.1.114 did
  (ooxml-edit's one serialization per call and shared pieces stay: the same bytes). `DOCX_AGENT_FULL_VALIDATE=1`
  runs the whole check beside the per-change one at every call and raises when they differ
  (docx-agent's own tests set it); `DOCX_AGENT_VALIDATE_STATS=<file>` adds each process's
  count of per-change, served and whole validations to that file when it ends.
- Tests: `tests/test_edit_per_change.py` runs made-up sequences (Markdown inserts, text set,
  table rows and cells, fields updated, undo and redo, tracked edits, batches, several
  writers) with the per-change path on and off and compares every result, the document's
  bytes and validation after every step; and problems made by hand in a block, edited and
  undone. Every test of the suite compares the per-change validation with the whole check.

## 0.1.114 -- unreleased

- **A check of some ranges is answered by the Rust core** (needs ooxml-core 0.2.0, now a
  dependency). The results are the same, field for field; what changes is how long a check
  takes and what it costs. The first check of a range in a document makes the document's
  Rust owner: docx2svg's model of the body, each block's measuring input and what the facts
  read of it (`docx_agent.rust`), laid out in Rust. From then on each committed version is
  handed to the owner as the blocks that changed, under the document's lock as the version is
  committed, and laid out there in milliseconds; a check of a range resolves its ranges,
  reads `validate` as before, and asks the owner once -- the interpreter lock let go -- for
  the range's pages, extent, breaks and keeps, `reflow` (its `since_last_check` too), every
  `layout` fact and the `fields` facts, which it puts together from the range's pages and
  blocks (and, for the few facts that count over the document, from what each block keeps,
  never by reading the document again). A check of numbers reads its texts' pages there too.
  `data.timing` keeps its parts: `layout` is the owner's answer, `facts` the wording.
- **Everything else is checked as before, whole.** A request without a range, with `pages`,
  `copies`, `min_size` (or the application's `min_text_size`), `styles` or a deck's
  arguments, or in a batch; a range of parts of blocks (a cell, a text range); a document
  the Rust layout does not model (notes, drawings, frames, text boxes, columns, more than one
  section, hyphenation, merged or nested cells, cells' vertical alignment, floating tables,
  page numbers other than decimal, SEQ, SECTIONPAGES and STYLEREF fields, a block without a
  unique paraId); a change the owner does not follow (a style or list changed rather than
  added, other settings, a REF field's bookmark edited: the owner is made again at the next
  check of a range); a range whose keep a check would try (`if_kept`, `if_released`), a table
  whose columns may fit otherwise (`column_fit`) or that may reach past the margins
  (`past_margins`). Such a check runs docx-agent's own way, exactly as 0.1.113 did.
- **`DOCX_AGENT_RUST=0`** in the environment turns the Rust path off. Where ooxml-core
  cannot be imported, docx-agent says so once in its log (`docx_agent.rust`) and checks its
  own way; never in a tool's result.
- `edit.typography.paragraph_problems`, `layout_facts.table_empty_runs`,
  `table_accept_loses` and `header_look`: one paragraph's or table's entries, read alone
  (the whole-document functions call them, as before).

## 0.1.113 -- unreleased

- **A check after an undo reads the document as the undo left it** (needs ooxml-edit
  0.116.1). The document's layout owner (0.1.112) took a version with a higher number for a
  newer one: an undo brings an earlier number back, so a check called after undoing an edit
  whose version a check had laid out was served that version -- the edit the undo took out
  -- and said it was "1 commit(s) newer". Versions are now placed by commit order
  (ooxml-edit's `Committed.seq`), the owner hands ooxml-edit the committed version at the
  call (its note counts the commits between), and such a check reads the undone document.
  A version committed again with other refs or tracking (no new version: ooxml-edit's
  `Committed.with_refs`) is read as committed last -- the copy, lock and refs every other
  read of it has -- not as the owner laid it out before.
- **A relayout on commit never raises out of its thread** (it met a test's skip there, said
  as an unhandled thread exception), and `tools.owner.wait_for_relayouts()` waits for those
  running; the tests wait for them before the next test.
- **The serial-replay stresses place and compare a check served a later version.** Such a
  check was placed after the commit that made the version it describes, as any read, but its
  note (`of version V: N commit(s) newer than at the call (version v)`), which a call run
  alone never has, made it differ. `block_stress` now compares the whole result but that
  note, and checks the note against the commits it recorded instead (V is the result's
  version; v is the version the call began at or a later one; V was first committed N
  commits after v was); it also checks that every read (`check`, `word_read`, `describe`)
  saw the version it began at or one committed while it ran (the undo above broke that),
  and that no call run alone has the note.

## 0.1.112 -- unreleased

- **Many writers on one long document: a check costs about one layout, not one per writer**
  (performance architecture, step 1; needs ooxml-edit 0.116.0). Measured on a made-up
  295-page report (six chapters, contents, page X of Y), six writers editing their own
  chapter and checking it three times, two layout workers, one machine (Intel, 2026-11-14):
  a check's median 44.8 s before, 14.1-14.5 s now; the slowest 72.4 s before, 19.1-21.3 s
  now; the layout workers' CPU for the run 306 s before, 128-129 s now; the run 221 s
  before, 121-124 s now; the main process's peak memory 0.95 GB before, 0.97-0.99 GB now.
  Two such reports with three writers each: median 22.8 s before, 10.2 s now; workers' CPU
  234 s before, 203 s now. One writer: 6.1-7.7 s before, 5.2-6.7 s now (most of it the
  relayout itself). Every check's result, replayed version by version through 0.1.111 (both
  made-up reports), is the same, apart from its timing and the notes on versions.
  - **One layout owner per document** (`layout.Owner`, `tools/owner.py`). A check that needs
    the layout waits, before it reads anything, for the document's next layout: at most one
    is in flight, of the newest committed version, and every check waiting meanwhile is
    served by it (ooxml-edit's `read_version`). The check then reads *that* version -- its
    validation, fields, numbers and layout facts are all of it -- and its result is the one a
    check of that version alone gives; a version newer than at the call is said in a
    warning (`of version 13: 1 commit(s) newer than at the call (version 12), ...`), and a
    document that moved on after it as before (`changed while this call read it`).
    `timing` says the wait: `layout` and `facts` (the worker's, where this check laid the
    version out), `worker_wait` (the rest: another's layout, the checks reading the last).
  - **One trip per check.** A check with `numbers` asked the worker twice -- the texts'
    pages, then the check's own facts -- and the second queued behind other work; now the
    texts' pages go in the check's own request (`shared.check_plan`), whose facts are kept
    for the handler.
  - **The worker keeps the document.** The checks reading a version have their facts made
    before the next layout takes the worker's layout on (`Owner.readers`); a task of the
    very bytes its worker holds waits for that worker instead of laying the document out
    whole on the other one; a fields update waits for the owner's layout before its work
    ahead.
  - **Facts made once per layout** (`layout_facts`): the line index, the body's blocks, the
    document's own facts (empty paragraphs, skipped list levels, text lost on accept,
    punctuation spacing) and each table's rows, not once per check; tables and rows off the
    pages asked for are skipped before the work. A chapter's layout facts: 1.84 s CPU the
    first time on a layout and 1.39 s after, before; 1.16 s and 0.50 s now; the same facts.
  - **Relayout on commit**: a change committed within 30 s of a check of its document lays
    its version out at once, when nothing is laid out then -- once per check asking (of a
    run of edits between two checks, the first), so the next check finds it made or in
    flight. `DOCX_AGENT_COMMIT_RELAYOUT` sets the seconds; `0` turns it off.

## 0.1.111 -- unreleased

- **A range-scoped check of a long report costs less, and says where every second went**
  (round 57, R124; ooxml-edit 0.115.0). Measured on a made-up 295-page report (six
  chapters of headings, lists, tables, a contents, cross references, page X of Y), a check
  of one chapter with `include: ["validate", "layout", "numbers", "reflow", "fields"]`:
  - `numbers` named each text's page by laying the whole document out *in the caller's
    process* (the layout pickled over from the worker, read and mapped to ids there: about
    7 s of the interpreter every call shares, and 1 GB more in it). Now it asks the worker
    holding the layout for those texts' pages alone (`pages_of`), as the check's own facts
    are made there (round 38). The main process's CPU for three edit-and-check rounds:
    26.6 s before, 13.0 s after.
  - `layout`'s facts: `numbering_skips_level` listed the numbering part's lists and read
    the styles again for every numbered paragraph (4 s of 8 on such a report); now once per
    check. `column_fit` resolved every body table's path for each table it measured; now
    by the table's own. A range's `kept` stops at the first block not kept. The facts of
    one chapter (48 pages): 8.0 s CPU before, 2.4 s after; of the whole report 18.0 s
    before, 4.7 s after. Same facts.
  - `table_grid_mismatch`'s ragged-after-accept read (0.1.110: an accepted copy of each table
    with tracked structural records, 20-60 ms a table) reads only the tables of the range or
    pages asked for, and keeps each accepted table's shape by its bytes, so a table no edit
    touched is not accepted again by the next check (a worker's copy of the next version
    too).
  - `data.timing` now also says `numbers` and `validation` (the save gate's comparison,
    found once per version): the parts that ran outside the Word handler, so a check's
    timing accounts for all of it (a few more numbers; nothing else in the result changes).

## 0.1.110 -- unreleased

- **A table with a cell over several columns keeps a cell per value** (round 57, R125). On a
  made-up 4-column table whose last row is `[Totals | one cell over columns 1-3]`, five calls
  each did what was asked and left a ragged table: a row inserted beside that row copied its
  span; four values written into it left one (the last) without a warning; a block `from` a
  dataset over it was refused with "split it first"; the split, given no count, added a fifth
  grid column (the header cell made to span two); two tracked column deletions and Accept All
  left rows of three columns beside one of four, and `check` said nothing. Now:
  - `insert_row` beside a row with a cell over several grid columns takes the cells of the
    nearest row without one (else a cell per grid column) and says so: "row 4 has a cell over
    several columns: the new row has row 3's cells, one per column (merge cells for a span
    like row 4's)". Word's Insert Rows Above and Below copy the span (measured); the new row is
    a row for values. A vertical merge the new row falls inside is carried on, as before.
    `set_cells` `grow` and `sync` add their rows the same way. The library's
    `Document.insert_row` keeps Word's form unless given `plain=True` (what the tools pass).
  - `set_cells` giving different values to positions of one merged cell is refused, nothing
    written: "(4, 1), (4, 2), (4, 3) are one merged cell of t:...: it holds one text, so of
    'Pim', 'Q3', 'new' only the last would stay", each such cell in `details.merged` with its
    positions, values and the `split` into its own grid that gives each value a cell
    (`insert_row` the other way). One value repeated down a merged cell is written once.
  - `set_cells` `from` over a row with a merged cell offers first the way that leaves that row
    as it is: `insert_row` that index `side: before`, as many times as the block needs from
    there, then the call again (`details.calls`), and the split second. Said before the
    missing rows' `grow` advice, which would add the rows past it.
  - `split` of a cell over several grid columns defaults to its own columns (each a cell
    again, the grid kept); Word's Split Cells dialog offers 2 for any cell (measured) and adds
    a grid column. Into fewer cells than it spans it divides along the grid's lines (the
    first cells a column more) and says where Word, dividing the width evenly, would have
    added grid columns; into more is refused with the counts that keep the grid (2 to its
    span) and the split into its span, then a split of one of its cells. A plain cell still
    splits in two by default.
  - A tracked `delete_column` through a cell a tracked split inserted deletes its inserted
    paragraph mark too: Accept All then leaves rows of one width, Reject All the table as it
    was -- Word's Accept All of the old form gave the row a column more (measured).
  - A column this session inserted with tracking on, deleted again, goes outright, as one's own
    pending rows do (round 51): it was marked `w:cellDel`, a later `insert_row` copied the
    deleted cell (its mark kept, so Accept All gave it to the cell before it) and `delete_row`
    of that row was refused as "the first cell of a pending tracked merge". A new row's cell
    in a column whose deletion is pending is now deleted with it, its mark too (Word's Accept
    All leaves rows of one width, Reject All the table as it was, measured).
  - `check`'s `table_grid_mismatch` also lists a table ragged as Accept All leaves it --
    rows whose cells start or end on other grid columns than the widest rows', which
    `w:gridAfter` keeps on the grid -- as `drawn: "ragged"` with `grid`, `rows` (`row`,
    `covers`: first and last grid column) and `after_accept` (pending tracked changes make
    the shape; read from a copy with them accepted). Where a `word_edit_table` call of this
    session left it so, `made_by` names the call, and that call's result said so.
## 0.1.109 -- unreleased

- **Deleting what the file held says so** (round 57, R122). A column rebuilt -- a new one
  inserted and filled, the old one deleted -- took the old values out of the final view, and
  `delete_column on t:60D6847F` was all the result said. Now `word_edit_table`'s
  `delete_row`, `delete_column` and `sync` with `remove`, and `word_delete` of a paragraph, a
  table or a span, say when what they removed held text the document had when it was opened:
  `delete_column on t:60D6847F; 3 cells holding text the file had when opened left the final
  view (t:60D6847F/c0,3 'Note', t:60D6847F/c1,3 'Pump check', t:60D6847F/c3,3 'Fence
  repair'): undo takes the call back, or word_changes reject ids ['rev:1'] keeps them`, and
  `data.original_removed` has `cells`, `paragraphs`, a `sample` of 5 places with their text
  (`sample_left_out` the rest), the `undo` call and, tracked, the `reject` call. The file's
  text is what its paragraphs held when opened (`package.opened()`), followed by id through
  the stamping and renames since (a file without paraIds too), less what this session
  inserted as tracked changes: removing this session's own rows, columns or the text it wrote
  into an empty cell says nothing (`tools/originals.py`).
- **`check`'s `accept_loses_original`** (round 57, R122): with `layout`, per listed change and
  table (or the body's paragraphs), the text the file held when opened that a pending
  deletion made this session takes out of the final view -- cells and paragraphs counted, a
  sample, `fix` the `word_changes` reject that keeps them. Capped at 20; read beside the file
  as opened, so not per page. A deletion pending when the document was opened is not listed.
- **No comment describes a tracked structure change** (round 57, R123). A tracked column
  deletion, merge or split wrote "Tracked structural change: column 4 deleted; Word does not
  track deleting a column, so it is written as deleted cells." on the table: noise, and it
  read as if something had gone wrong. `word_changes` list's `structure` says what each change
  is; no comment is written now. A document holding such a comment keeps it until its
  table's changes are settled, as before. Deleting a row or column that holds a comment's or
  note's reference is still refused (the comment would be orphaned), now naming it and the
  way out: `row 0 holds comment c:76FCC91F (docx-agent's note on a tracked structure change,
  from before round 57): deleting it would orphan it; word_comments {action: 'delete', items:
  [{comment: 'c:76FCC91F'}]} deletes it first; or word_changes accept or reject within
  t:60D6847F settles the table's tracked changes, which removes docx-agent's note`. Without
  the comment, the header row it was anchored in -- and the column beside a deleted one --
  can be deleted again.

## 0.1.107 -- unreleased

- **`from` given the document's own table says so, and lists the rows there are** (round 56,
  R120; ooxml-edit 0.114.0). A sync whose `from` was the report's own table id was refused as
  "no table, name or region t:60D6847F; there are ['t:stock']" (bare: no dataset listed,
  nothing said of the table being the report's) or "d1 (docx) takes no t: addresses" with
  `d2/t:60D6847F` offered (with `d1/`: an address that does not exist). Now the docx format
  says what such a value names (`own_source`: a table, a paragraph, a content control, part
  of a table), and every `from` of the document -- sync, set_cells, a cell's, a new table's,
  a reference in a text -- is refused as `invalid_arguments`: `t:60D6847F is a table of d1,
  the document this call edits, not rows to take: from takes a dataset (d:<id>) or rows of
  an open xlsx document (t:<name>); there are datasets d:counts and tables t:stock; e.g.
  from: "d:counts"`, the datasets and workbook tables as `valid_options`, and with one
  source alone the call that works in `details.call`. Every address a `from` refusal offers
  resolves (ooxml-edit's `sources.refusal`), tested option by option.
- **`key` and `table` refusals of `word_edit_table` offer what resolves** (round 56). A sync's
  `key` naming no column taken offered `"0: code"`, which `key` does not take: now the
  labels (`code`), or the index where a label is not one column's alone. A `table` the
  document does not have offered nothing: now its tables (the first 12), and a workbook's
  table given as `table` (`t:stock`, `d2/t:stock`) is said to be one, with the sync that
  writes its rows into a table of the document.

## 0.1.106 -- unreleased

- **An accept or reject names every block it removed** (round 56, R121). `word_changes` reject
  all of a tracked inserted table said "Rejected 19 revision record(s)" and listed paragraph ids
  only; now, on every path (ids, author, kind, within, all; accept and reject; the library's
  `Document.accept`/`reject` too, `EditResult.removed_blocks`), the summary names the table by
  its `t:` id -- "removed table t:60D6847F (3 rows, 6 paragraphs)" -- rows removed from a table
  that stays (with that table's id), paragraphs (one whose mark went: the paragraph it merged
  into), content controls; at most six named, the rest counted ("and 3 more (data.removed)").
  `data.removed` has them by kind (`tables` with rows and paragraphs counted, `rows`,
  `paragraphs`, `merged`, `controls`); the envelope's `removed` lists every id, the rows and
  paragraphs inside a removed table too, as the caller had them (before any stamping). A table
  that gets its old name back (a tracked row at the top rejected) is in `renamed`, and both
  names find it.
- **Whose changes a broad call settled** (R121). `data.this_session` counts the records settled
  that were written since the document was opened -- told apart by author and date against the
  file as read, so an earlier session's records by the same tracking author are not counted, and
  a record an edit split keeps its earlier author and date; a call by author, kind, within or
  all says it in the summary: "Rejected 21 revision record(s) (2 written this session, since the
  document was opened)".
- **`word_changes` `preview`** (R121): what accept and what reject would settle and remove (the
  same selection and refusals as accept and reject), worked out on copies: nothing changes, no
  undo step. An action value, not a parameter: word_changes is strict and the strict set is
  full (24 optional parameters). Accept's role, as accept and reject.
- Tool definitions: +2 estimated tokens to every definition (15,735 -> 15,737) and to
  the review role's core with accept (2,999 -> 3,001 estimated; 4,374 -> 4,377 counted online);
  Word core 4,671 online unchanged.

## 0.1.104 -- unreleased

- **A tracked merge or split over pending tracked structure changes, whatever the order**
  (round 55, R115). Before, with a tracked column deletion, merge or split pending in a
  table, a tracked merge or split was refused ("Word does not track a merge", the fix
  accepting every change within the table), while merge-then-delete went through and
  accepted to another table than delete-then-merge would mean (the deleted column's text
  left in the merged cell). Now, measured with Word 16.106 for Mac on a made-up report table
  (Accept All and Reject All saved by Word, against docx-agent's own): a merge leaves a cell a
  pending column deletion removes out (it keeps its deletion; the cells merged away beyond it
  go to the merge's first cell) -- the deleted column left of, right of or inside the merge,
  a header row, a rectangle, merged down beside it; merged down over a row whose deletion is
  pending, that row is passed over; a merge reaching a pending merge takes it in whole (two
  merges in a row, one grown, one taking in another's first cell, across then down); a split
  down beside a pending column deletion writes the new row's cell under it deleted too (before,
  Word's Accept All kept that cell: a row one cell too long). Delete-then-merge and
  merge-then-delete give the same accepted and rejected tables: deleting a column or row a
  pending merge took a cell from takes that cell's text out of the merged cell again. Each
  case: Word's Accept All and Reject All give the cells, spans, merges and text docx-agent's
  give, in all 30 cases (widths aside: Word re-saves the grid its own way). A column or row holding a pending merge's first cell is refused, the
  fix accepting that merge alone by id (`word_changes accept ids [rev:N]`), never `within`
  the table. A split of a cell a pending merge makes likewise.
- **A tracked text replacement marks whole words** (R117). `set_cells`, `set_text` and the other
  text-rewriting edits recorded "Quarterly" -> "Half-yearly" as "Quarte" deleted, "Half-yea"
  inserted around a kept "rly"; now "Quarterly" deleted and "Half-yearly" inserted, unchanged
  words kept -- as Word 16.106's Compare marks it (measured, 13 made-up sentences: the same
  stretches in each; a word is letters and digits, a hyphen, comma or full stop its own piece,
  the space between two changed words part of the change). The deletion comes before the
  insertion (as typing over a selection writes it; Word's Compare writes the insertion first,
  which accepts and rejects the same); at a paragraph's end it came after. The new text takes
  per character the formatting the untracked edit gives it, so Accept All is the untracked
  edit. Untracked edits are unchanged.
- The describing comment of a tracked merge or split says what was written ("merged as deleted
  cells: Accept All merges them, Reject All keeps them apart"); "Word does not track a merge"
  is gone from messages and docstrings.
- Tool definitions and Word core unchanged (definitions sha 7a8d751ed0151521).

## 0.1.103 -- unreleased

- **`word_changes` list gives one change per edit as it was made** (round 55, R116). A
  tracked column deletion, a merge and a cell's new text by one author in one minute were
  listed as one `replacement` holding all their records: every record in a table joined
  every row, cell and grid record there made at the same date (minutes). Now a table's
  records group by the edit: a column deletion (the column's `w:cellDel` cells and the text
  and marks deleted in them), a column insertion (new cells, `w:cellIns` or a last mark
  inserted, down one grid column), a merge (a merged-away cell keeping its text with the
  copy inserted in the cell it went into; a vertical merge's `w:cellMerge` records, the text
  deleted below and inserted above), a split (its row, cell and grid property records, the
  new cell beside the split cell, the row it inserts), a row inserted or deleted (with the
  text of the same sign in it; rows side by side, a table inserted whole, one change). A
  cell's last paragraph mark no longer runs on into the next cell. Each change says what it
  was: `structure` in the list (`Change.structure`), `column deletion` `column insertion`
  `merge` `split` `row deletion` `row insertion`; a merge and a split are `table` changes,
  a column deletion a `deletion`, a column insertion an `insertion`. Accepting or rejecting
  one by its id takes only its records (accept and reject took every record of the table made
  with it) and the others stay pending; one by one in any order gives the same document as
  accepting all, a valid file each step.
  Before: delete column + set_cells -> one `replacement` (`'Phase draft done open' ->
  'North'`, 13 records); now `deletion` (`column deletion`, 12 records) and `insertion`
  (`'North'`). With a merge too: one `replacement`, 16 records -> three changes.
- Fixed: two records with one `w:id` are listed `rev:95` and `rev:95#1`; `word_changes`
  accept or reject of several ids accepted them one after the other, and the first renamed
  the second (`no revision 'rev:95#2'`, with no options) (round 54 lane A, open 4). The ids
  are now resolved first and settled in one undo step; an id that is not there is refused
  before anything changes, naming the listed change ids (`valid_options`, at most 50) and
  the list call.
- **A sample with the `accept_loses_text` shape** (round 55, R119):
  `docx_agent.samples.read("accept_loses_text")` (or `.path(...)`) is a made-up document,
  installed with the package (`samples/*.docx`, package data), with a row's last cell and a
  table's last cell whose last paragraph mark is a pending tracked deletion -- a shape
  docx-agent's own edits never make. docs/common-tasks.md says what check, accept and reject
  give on it and how to make the shape; `tools/make_samples.py` writes it.
- Tool definitions unchanged; Word core 4,671 online unchanged. `word_changes` list entries
  of table edits carry `structure` (about 4 tokens each).

## 0.1.102 -- unreleased

- **Our accept gives Word's Accept All at a table's edge, in a clean file** (round 54
  follow-up, lane A; user decision 2026-11-13). `word_changes` accept (all, by id, or
  `within`) of a deleted paragraph mark at a table's edge now does what `word_read`'s final
  view and render already show (lane R, lane J): a paragraph before a table joins the first
  paragraph of the table's first cell (a nested table's; before a block-level content
  control, the first paragraph of its content), under the cell paragraph's properties; a
  cell whose last mark is deleted takes in the next cell of its row -- its last paragraph
  joined to that cell's first, the rest after, the cell keeping its own width; a row's
  first cell's other paragraphs leave the table before the row, the table split there in a
  later row, each part with its own grid; the row ends short (`w:gridAfter`, `w:wAfter`)
  where another row keeps the column, as Word saves it, and a grid column only the cell
  taken in covered goes. Before, our accept kept Word's *No Markup* form (the paragraph
  before the table, the cells apart).
- **A row's last cell**: Word's Accept All takes the cell and its text out of view and saves
  the text in a broken table (a zero-span cell) after the row. Ours removes the cell and
  moves its text after the row in paragraphs of its own -- the table split there, both parts
  keeping the grid, the row ending short as Word saves it -- and the result says so (`a
  row's last cell whose last paragraph mark was deleted went; its text ('Kept. Last.') is
  now after the row in p:..., p:..., the table split there ...`). check's
  `accept_loses_text`, `word_edit_table`'s warning and refusal say what each accept does.
- Measured: Word 16.106 for Mac drew docx-agent's accepted files of lane R's five edge
  shapes; where Word's own result is clean (before a table, a first cell's end, a later
  row's first cell) its drawing is Word's Accept All export -- every rule pixel, glyph
  positions within 0.03 px (Word's own run splits) -- and the row's-end case's first part
  is Word's saved table. docx2svg's revision probe (79 cases, three compatibility modes),
  accepted by docx-agent and rendered, against Word's recorded Accept All: mark family 24
  of 41 cases before, 39 now (the other two the row's-last-cell cases, by design).
  `word_read` after our accept against before it, the 79 cases and lane R's eight shapes:
  61 of 87 agreed, now 83 (the four row's-last-cell readings, by design).
- `word_read`'s final view reads a cell merged down by a pending tracked merge
  (`w:cellMerge`) as merged, as render draws it and accepting leaves it.
- `style_by_value`'s column target (`t:X/colN`) counts the rows as accepted: a row whose
  tracked deletion is pending is not among the values.
- Fixed: `word_changes` `within` a table's volatile id (`t@body/0`, a table whose first row
  has no paraId) was refused as "a table, not text"; accepting numbered paragraphs in a
  document with no numbering part failed.
- Tool definitions unchanged (sha 7a8d751ed0151521); Word core 4,671 online unchanged.

## 0.1.101 -- unreleased

- **Row positions count the table as accepted** (round 54 follow-up, lane R; as lane M did
  for columns). `word_edit_table`'s `row`, `row_label`, `index` (insert/delete row),
  `first`/`last`, a column fill's `rows`, a `from` block's rows (`index`, `grow`) -- and
  `word_format_table`'s `row` and a column's cells -- skip a row whose tracked deletion is
  pending, as `word_read`'s final view and render leave it out; the deletion is reached
  through `word_changes`. `rows` in results (and `word_describe`'s tables, `sync`'s result)
  is the accepted count; `rows_deleted_pending` lists the document's rows a pending
  deletion removes. A warning names the row a position skipped (`row positions count t:...
  as accepted: document row 2 ('Orchard') has a tracked deletion not yet accepted ...`); a
  row past the last is refused with the accepted shape. A row inserted beside a pending
  deleted one goes beside the row named, the deleted one on its other side. Measured with
  Word 16.106 for Mac (made-up report table; after, before and the default last, the insert
  tracked and untracked): Word's Accept All and Reject All and docx-agent's give the same
  table, every rule pixel and glyph position (only Word's PDF ligatures fi/ff differ), and
  render's final view is Word's Accept All.
  Untracked, a merge reaching over a pending deleted row is refused with the accept that
  settles it. **Cell ids stay on the document's grid** (`t:X/cR,C`, `data-id`, word_drawings
  `at`), rows and columns (user decision): stable, and they reach deleted cells.
- **The final view at a table's edge as Word's Accept All leaves it** (lane R; what docx2svg
  0.11.13 draws, measured by lane J with Word 16.106). A paragraph whose mark is deleted just
  before a table joins the first paragraph of the table's first cell (a nested table's,
  where the cell begins with one); a cell whose last paragraph mark is deleted takes in the
  next cell of its row (its last paragraph joined to the next cell's first); a row's first
  cell's other paragraphs leave the table before that row -- in a later row the table is
  split there, its second part read as the same table (`<!-- t:... continued from row N
  -->`); a row's last cell whose last mark is deleted goes with its text. Before, `word_read`
  showed Word's No Markup screen for these, so `word_read` and render disagreed: of the 79
  cases of docx2svg's revision probe read block by block against docx2svg's own parse, 62
  agreed, now 78 (the other differs only in how a vertical merge is modelled). Positions
  follow: a cell Accept All takes in answers as the cell taking it in (`columns` counts it
  so), and writing into a cell Accept All removes is refused with the way out.
- **check: `accept_loses_text`** (lane R, user decision). A table cell with no next cell in
  its row (a row's last cell, the table's last) whose last paragraph mark is a pending
  deletion: Word's Accept All removes it with its text. The entry names the cell (its id on
  the document's grid), the text (shortened to 80), the change (`rev:`) and its author, and
  `fix`, the `word_changes` reject that keeps the text; `word_edit_table` says it in a
  warning when its table holds one. Read from the document, so listed where the layout
  failed too. docx-agent's own tracked edits do not make the shape (deleting a cell's last
  paragraph deletes the mark before it). Measured again (Word 16.106): Word's Accept All
  draws the row without the cell and its text, as render does (exact); the document Word
  then saves still holds the text -- the cell's paragraphs split off after the row, its last
  in a table of its own with a zero-span cell -- which Word draws once reopened. Either way
  the text is no longer where it was; rejecting the mark's deletion keeps it there.
- Tool definitions unchanged (sha 7a8d751ed0151521); `check`'s layout facts carry one more
  list (`"accept_loses_text": []`, about 7 tokens, an entry about 50 plus its text).

## 0.1.100 -- unreleased

- **A tracked merge in the form Word accepts and rejects exactly** (round 54 follow-up, lane M). Measured
  with Word 16.106 for Mac on a made-up four-column report table: Word's Accept All gives a
  deleted cell (`w:cellDel`) that keeps content *or a paragraph mark* to the cell before it
  (its columns and width; its content goes) -- an empty cell, or one whose text alone is
  deleted, too -- and removes only a cell whose content and marks are all deleted. A tracked
  merge now keeps each row's first cell as it is and makes the other cells `w:cellDel` with
  their content and marks kept (their text inserted at the end of the first cell, as before;
  merged down, `w:cellMerge` as before); no grid or cell-property records. docx-agent's
  accept gives a kept deleted cell to the cell before it, as Word does. Scored against Word's
  Accept All and Reject All (render of docx-agent's accepted or rejected document against Word's PDF of
  its own): a body row merged across, before 54 px off, now exact; a rectangle, before 6 px,
  now exact; header row, down, an empty cell, a spanned cell, the last two cells, two lines,
  a comment in the merged cell: exact (a fixed-width table: 1 px, Word re-distributing its
  widths). The pending table stays on its grid: `table_grid_mismatch` was raised for 9 of 10
  pending merges, now none. A comment in a cell merged away keeps its reference once: Word's
  and docx-agent's Accept All keep it, both Reject Alls drop it (measured).
- **`col` positions count the table as accepted** (lane M). `word_edit_table`'s `col`,
  `col_label`, `row_label`, `index` (insert/delete column), `first`/`last`, a column fill's
  `rows`, a `from` block's columns and `sync`'s columns -- and `word_format_table`'s `column` --
  skip a column whose tracked deletion is pending, as `word_read`'s final view and render
  leave it out; the deletion is reached through `word_changes`. A position in a cell a
  pending tracked merge takes in is that merged cell's. The result says when a position
  skipped a pending deleted column (`col positions count t:... as accepted: grid column 1
  ('Lead') ...`) and `columns` is the accepted count (`columns_deleted_pending` stays, the
  document's grid columns, as information); a position past the last is refused with the
  accepted shape. A column inserted beside a pending deleted one goes beside the column
  named, the deleted one on its other side (Word's Accept All then has it there: measured).
  Untracked, a merge or split reaching over a pending deleted column or merged cell is
  refused with the accept that settles it. Before: a `set_cells` at col 1 of a table whose
  column 1 was deleted (pending) wrote into the deleted cell, and the final view then showed
  the row's first cell spanning two columns.
- **Fixed: `word_changes` accept within a table missed deleted cells** whose paragraphs the
  final view joins into another (a document arriving with a tracked merge off its grid: the
  `table_grid_mismatch` fix accepted 0 records). Changes are now matched by their records
  inside the table too.
- Tool definitions and Word core unchanged (definitions sha 7a8d751ed0151521).

## 0.1.99 -- unreleased

- **A table's tracked structure changes read and render as accepted** (round 54, R110-R112;
  needs docx2svg 0.11.12). Measured with Word 16.106 for Mac: Word tracks neither a column's
  deletion (its `delete column` removes the column and its content at once, recording only the
  table's old properties; cutting it records nothing) nor a merge or split; docx-agent's
  form -- the column's cells `w:cellDel`, their content deleted -- is what Word's
  Accept All and Reject All handle correctly, so it stays. What changed:
  - **R110: the final view leaves the deleted column out.** `word_read` (and the Markdown in
    `word_edit_table`'s result) leave out a cell with a pending deletion (`w:cellDel`), the
    original view one with a pending insertion (`w:cellIns`); render draws the table as
    Accept All leaves it (docx2svg 0.11.12: the column gone, the others keeping their widths,
    as Word does), where Word's *No Markup* screen still draws the empty column until it is
    accepted. The markup view keeps the cells, marked deleted. A tracked `delete_column`
    warns that col positions count the deleted column until it is accepted, and the table's
    result gives `columns_deleted_pending`.
  - **R111: a merge or split over a pending structure change is refused**, with tracking on:
    a column deleted, cells inserted, merged down or a grid change not yet accepted in the
    table. Over one, positions and the grid disagree, and Word's own Accept All of such a
    merge leaves a broken table (measured: a header cell spanning a column no other row has).
    The refusal names the pending changes and gives the way out, `{"tool": "word_changes",
    "calls": [{"action": "accept", "within": "t:..."}]}` (also as a ready `call`); after it
    the merge works and is listed under its author. Untracked merges are unchanged.
  - **R112: every tracked change is listed under its author.** A table's grid change
    (`w:tblGridChange`) has no author in the schema, nor in Word's own writing; `word_changes`
    lists it with the change to the same table that recorded it (its `w:tblPrChange`, or the
    latest of its row and cell records), not as a change of its own with author `null`. A
    sweep of every tracked table edit (rows, columns, merges, splits, cells, formatting)
    holds every listed change to its author and every record written to its author and date.
    A grid change arriving in a document with no partner is listed as found.
  - **A tracked merge writes a comment's or note's reference once.** Merging a cell holding
    a comment (docx-agent's own describing comment of a tracked column deletion among them)
    wrote the reference twice -- in the deleted original and the inserted copy -- and Word
    did not open the document without a dialog (measured). A comment wholly in the
    paragraph moves to the copy with its range, a note's reference too; accepting keeps them.

## 0.1.98 -- unreleased

- **The serial replay of concurrent tracked edits no longer fails now and then** (needs
  ooxml-edit 0.112.1). `test_concurrent_tracked_edits_equal_their_commit_order_run_alone[0]`
  failed twice on CI (Linux, Python 3.11). The cause was a real error in what a result said,
  not in the edits. A batch that draws ids and then fails runs again under the document's
  lock, where the ids it drew are spent. Its result's `version` was read only after the lock
  was let go, so it could name another caller's change made just after it. The replay
  therefore ran it after that change, which then drew other paragraph ids. ooxml-edit now
  reads the version under the lock. With a pause forced between the lock being let go and
  the result being made, the replay failed 6 times in 18 runs before and 0 in 12 after.
  `tests/test_block_edits_serial.py` keeps the case.
- **Markdown parses are safe in threads from the first one.** markdown-it compiles its rule
  chains on the first parse and publishes each chain's list before it fills it. A second
  thread parsing at that moment could run with some rules or none: a table or heading read
  as a paragraph, "none of the block rules matched", or a `KeyError`. The first Markdown
  calls of a process made from several threads at once were exposed. The shared parsers
  (`markdown.parse.parser`, the inline one for styled text) are now compiled before they are
  shared (`markdown.parse.compiled`); `tests/test_markdown_threads.py` covers it. This was
  found while looking into the flake but did not cause it.

## 0.1.97 -- unreleased

- **A table whose row reaches past its grid no longer stops the layout** (round 53, R107;
  needs docx2svg 0.11.11 and ooxml-edit 0.112.0). A merge or column deletion tracked as Word
  tracks one keeps the cells merged away (`w:cellDel`) until it is accepted, so a merged row
  covers more grid columns than `w:tblGrid` has: a merge across three columns stopped every
  layout with an `IndexError` -- `render` and `check` failed as `not_found`, and an
  application's live view failed on every refresh. docx2svg now lays such a table out as Word
  does (measured), and here:
  - **`check` says it**: `layout`'s `table_grid_mismatch` -- `{"table", "grid", "rows":
    [{"row", "reaches"}], "drawn", "pages"}`, with `tracked` and a `fix` (`word_changes`
    accept within the table) where tracked cell changes are why; read from the document,
    so listed where the layout failed too. Validation's `grid-row-mismatch` is as before.
  - **A layout that fails is `layout_failed`**, never `not_found`: `LayoutFailed` (an
    `ooxml_edit` `ToolError`) names the block it failed at (a table's `t:` id, from
    docx2svg's `LayoutError`), in `render`, `check` (its `reflow.error`, the other facts still
    there), an edit's reflow and the live view. A version whose layout docx2svg itself failed
    (its `LayoutError`, or raised inside it) fails again at once from the failure kept for it,
    logged once (`docx_agent.layout`): not laid out and logged again on every refresh; any
    other failure (a worker lost) is laid out again next time. `LayoutFailed` is also a
    `RuntimeError`.
  - **The edits keep the grid in step.** A sweep of every table edit, tracked and not, over
    made-up tables with merges (246 single edits and 140 random sequences of eight, tracked and not, each
    accepted and rejected) found three ways to leave a table off its grid, each fixed and tested: a row
    inserted (`insert_row`, `sync`, `set_cells` `grow`) beside a column whose tracked deletion
    or insertion is pending now goes with that change (a copy of its `w:cellDel`, or of the
    column's inserted mark), so accepting or rejecting it leaves the row as the others; a
    review that sets a recorded grid back under cells it no longer fits (a tracked split,
    which records no grid, then another tracked change of the table) rebuilds the grid from
    the cells' widths; and a review leaves every table it touched fitting its grid once no
    structure change of it is left (`edit.tables.fit_grid`: the grid as Word writes it when it
    saves such a table -- columns added for a row reaching past it, `w:gridAfter` on shorter
    rows). A table the review did not touch is left as it is.
## 0.1.96 -- unreleased

- **`check` lists what saving would refuse** (round 53, R109; needs ooxml-edit 0.111.0).
  Every `check` result carries ooxml-edit's `validation` -- the problems `save_document`
  would refuse as new, the count the document opened with -- whatever its `include` or
  `range`; a check with `include: ["layout"]`, or scoped to blocks the problems are not in,
  said nothing of them before. `validate`'s delta (in `check` and in every changing call's
  `checks`) is read through ooxml-edit's `validation`, the gate's own comparison, and the
  problems are found once per document version: a check after an edit reuses those the
  edit's checks found. Made-up "Shelf" document edited into 3 style-missing problems:
  before, `check` with `include: ["layout"]` or `range` was silent and the save refused 3;
  after, both list the 3 as `validation.new`, `word_format` fixes them, the save passes. No
  tool definition changed.

## 0.1.94 -- unreleased

- **`sync` matches keys spelled differently** (round 52, R106; needs ooxml-edit 0.110.0). A
  table's keys and an uploaded workbook's often differ in spelling only -- `K7-12.3` and
  `k7-12.03`, `DOC-4.2` and `DOC-004.2` -- and `word_edit_table`'s `sync`, matching exactly,
  made each such row a deleted row plus an identical added one (tracked, when tracking is
  on). `loose` (`"table"` or `"data"`) matches the keys left after the exact matches by
  `ooxml_edit.tools.loose_key`, the one rule shared by every tool: case, white space and
  invisible characters, the separators `. - _ /` between runs, and leading zeros (numbers
  compared as numbers) aside; a boundary is kept (`03-1` is not `031`) and nothing else is
  guessed. A loosely matched row keeps the table's spelling (`"table"`) or takes the
  source's (`"data"`: the key cell rewritten, tracked like any value). `match` pairs keys no
  rule should guess (`[{table, data}]`, or one object `{table key: data key}`), applied
  first; a key it names that is not one is refused with the keys there are, loosely equal
  ones first, and a pair written the other way round is read as meant, with a note. A key
  that would loosely match more than one key on the other side is refused before any
  change, naming them, with `match` as the way out. Exact matches always win. The result's
  `loose_matches` lists the pairs (table key: source key, 20 at most, then a count);
  `paired` counts `match`'s. Without `loose`, a note names the keys that would match
  loosely (it said only keys differing by case before). Still drafted, as any sync from a
  dataset. On a made-up 126-row table whose data spells 5 keys differently (a separator, a
  leading zero, case, spacing): 5 removed + 5 added before, 5 loose matches and 0 removed or
  added with `loose`. Not strict for Claude (the strict set is unchanged); +107 estimated
  tokens to every definition, none to the core. xlsx-agent's filter `loose` (white space and
  case in a cell's text) is a different rule, for text.
  tests/test_table_sync_loose.py.

## 0.1.93 -- unreleased

- **A table one inserted, deleted, takes the paragraph it came with.** docx-agent keeps two
  tables apart with an empty paragraph (inserted, when tracked); deleting the table one
  inserted left that paragraph behind as a pending insertion. Word puts a new table right
  beside a table, and deleting it leaves no trace (measured, `tools/separator_probe.py`,
  `tests/observations/separator-word.json`); now the empty paragraph -- one's own insertion
  between the table and a table beside it -- goes with the table, unless it still keeps two
  tables apart. (A table Word inserts at the end of a paragraph's text splits the
  paragraph, and deleting the table leaves the split: docx-agent inserts after the
  paragraph, without a split.)
- **The first tracked call after tracking is switched drafts at once** (needs ooxml-edit
  0.109.0). Switching tracking makes no new version, so the version drafts are made from
  kept the old tracking: the next call that could run on a draft found "tracking was
  switched" three times and then took the document's lock.

## 0.1.92 -- unreleased

- **A sync repeated with the same key column runs again** (round 51, found while measuring
  R105). `word_edit_table`'s `key` -- the column a `sync` matches rows by -- was read by the
  dispatcher as a retry key, so a second sync with the same key column, of any table of the
  document, answered "already done with key 'Product': nothing new was made" and changed
  nothing (inside a batch it ran). It is declared not a retry key (`retry_key=False`,
  ooxml-edit 0.108.0's `Tool.retry_key`); needs ooxml-edit 0.108.0.
  tests/test_table_sync.py.
- **A sync on a draft names only its own table** (round 51). After a sync, finding the
  table again by its element read every table before it, and on a draft each read counted
  as named by the call -- so a sync of another table before it, meanwhile, was a conflict
  ("a block near t:... changed"), prepared again, up to running under the lock. The scan is
  no longer recorded (`blocks.unrecorded`); the table found is. 4 threads syncing 4 tables of
  one report, 16 syncs: 6-13 such conflicts and 2 runs under the lock per run before, none
  after.
  tests/test_table_sync.py.
- With ooxml-edit 0.108.0 (R105), a batch that derives a dataset from a workbook and then
  syncs a table from it runs on a draft (measured in ooxml-edit's CHANGELOG).

## 0.1.91 -- unreleased

- **A tracked deletion of one's own pending row removes it** (production round 51, R103: a
  row inserted and then deleted with tracking on stayed, marked inserted and deleted; a
  `sync` with `remove: true` of rows it had added earlier left them in the document, more
  rows than the final view has). Measured in Word for Mac (`tools/rows_probe.py`,
  `tests/observations/rows-word.json`) and written as Word writes it, by `delete_row`,
  `sync` removals, `word_delete` of a table or span, a Markdown replacement and a block
  control deleted with its content: a row wholly one's own pending insertion (its row
  mark, every cell's paragraph mark, every run) goes outright -- no change left, its ids
  reported removed -- and a table goes with its last such row; another author's pending
  row is marked deleted, now with each cell's mark deleted beside their insertion as Word
  records it; one's own row holding another author's insertion goes, their text staying
  theirs, deleted, at the start of the next paragraph; one's own row holding what was there
  before keeps its insertion, its content and marks deleted. A table whose first row goes
  takes the next row's id; its old id resolves to it. Accepting a row in that last form
  (every cell's only mark deleted, nothing left in it) removes it, as Word's Accept All
  does. Before, a table inside a block control deleted with it, tracked, was left as it
  was: its rows are now deleted.

## 0.1.90 -- unreleased

- **Tracked edits run side by side** (production round 50, R97: with tracking on, 7 of 8
  edits waited for the document's lock, "tracked"). An edit of known blocks with tracking
  on now runs on a draft like an untracked one. The revision ids it writes are provisional
  on the draft and drawn again when its change applies -- one above the largest annotation
  id the document has then, in the order drawn, renamed in what it wrote (as bookmark ids
  are since round 48), so every revision id stays unique after concurrent commits; in a
  batch, each op's blocks are read under those ids. `w:date` is the session clock when the
  call ran on the draft (the edit's time, as under the lock), `w:author` the tracking's.
  What tracking writes outside the blocks: the people part (the author listed by the first
  tracked edit) is the call's own change -- made meanwhile by another call's first tracked
  edit, a conflict, and the call prepared again finds the author listed; an author dropped
  from it (their last change gone) and `w16du` declared on the document (its first
  tracked edit, in a document without it) keep the lock. Tracking switched meanwhile is a
  conflict (ooxml-edit, as before).
- **Two guards found by the tracked stress on 3.15t** (both reach bookmarks too, since round
  48). A call that first removes what holds the document's largest annotation id (a
  paragraph with the last bookmark, say) and then draws one draws below its version's ids:
  it keeps the lock (before: its ids were shifted even with no other change meanwhile, and
  it conflicted with itself three times). A draft whose patch applied otherwise than it
  made it (ids drawn again, relationships given others' ids, parts merged) is no longer
  kept to reuse as the new version: the next call could have drafted on a copy that was
  not the document (seen as a check reporting an unknown relationship id, and `touched`
  differing from one call at a time).
- **A tracked property change leaves other paragraphs as they were.** Recording one read
  every paragraph of the part and removed any empty `w:pPr` it found, in paragraphs the
  edit never changed -- a change outside the call's blocks, which a draft cannot carry in
  step (found by the tracked stress on 3.15t as `touched` differing from one call at a
  time). Now only a `w:pPr` the recording made or emptied goes.
- **A revision record a tool call repeated gets an id of its own.** Every tool call is one
  batch, and a batch did not do what a single library edit does at its end: a run with a
  property change split by a tracked text change kept two records with one `w:id` (seen in
  the stress run under the lock as well). `Document.batch` now gives each repeated record
  an id of its own at its end, as `Document._edit` does; repeats a document had before
  are left alone.
- `tests/block_stress.py --tracked`: the serial-replay stress with every edit tracked, and
  every run checks that no annotation id is written twice. No tool definition changed:
  token delta 0.

## 0.1.89 -- unreleased

- **Sections appended at the end, tracked, no longer leave a formatting change on each**
  (production round 50, R98). Measured first (`tools/tracking_probe.py`,
  `tests/observations/tracking-word.json`, Word 16.106 for Mac): Word *does* record a
  `w:pPrChange` / `w:rPrChange` when a later edit formats a paragraph or run that is the
  same author's pending insertion (a style, an alignment, bold, through the object model or
  the selection; by another author too), and records none for formatting the text is typed
  with. What it does not keep is the change on every paragraph typed at the end: each Enter
  gives the paragraph before a new, inserted mark, and the document's old mark -- with the
  change recorded on it -- passes on to the new last paragraph, so three styled paragraphs
  typed at the end carry one `w:pPrChange`, on the last. docx-agent's form for a paragraph
  inserted last in its container (`insert_paragraph`, Markdown inserts, imported blocks)
  now does the same: the paragraph before gets the inserted mark and gives up its recorded
  change, which the new last paragraph's records from the same old properties. Ten
  `word_insert_markdown` calls at the end, each ending in a heading or list item: 10
  `w:pPrChange` before, 1 now (Word: 1). A made-up build of 30 paragraphs (headings,
  lists, a quote, a table) in eight calls: 4 before, 0 now; 61 `w:ins` either way. Accept
  All and Reject All give what they gave. Formatting of existing text, and a later call's
  formatting of one's own insertion, are recorded as before -- as Word records them.
- **The final view names joined paragraphs as Word keeps them** (R99). Measured: accepting a
  deleted paragraph mark keeps the *last* paragraph -- its element, paraId and properties
  (Word, tracking the deletion, gave it the first one's beforehand; a deleted mark with no
  `w:pPrChange` keeps the last one's own), and the final view (No Markup) draws the same.
  The final view already showed the last paragraph's properties; it now names the joined
  paragraph by the last one's id too, `joins` listing the ones before it, in order -- in
  `state` blocks, `word_inspect`, and the Markdown id comment (`<!-- p:B joins p:A -->`,
  was `<!-- p:A joins p:B -->`); the original view's joins the same way (Word's Reject All
  keeps the last paragraph too). Any of the ids still finds the block (`range`), and
  `layout=True` places it. A paragraph wholly deleted (its text and mark) is now named by
  the paragraph whose text the view shows, not by the deleted one.
- **`Document.blocks()` says `deleted: True`** for a block wholly pending a tracked deletion:
  a paragraph whose mark and all of whose text are deleted (or moved away), a table whose
  rows are all deleted; left out when false. No tool definition changed: token delta 0.

## 0.1.88 -- unreleased

- **Edits that read a workbook table draft** (production round 50, R100: with block edits on,
  inserts from `t:` -- a whole table, or values in text -- ran under the document's lock;
  only `d:` datasets drafted). `word_insert_markdown`, `word_set_text`, `word_edit_table`
  (`set_cells`, `sync`) and `replace_text` in a range admit `from: "t:..."` (also `d2/t:...`)
  and `{{t:...}}` as they admit `d:`; a fill from a table is worth a draft alone, as one
  from a dataset (`blocks.alone`). ooxml-edit 0.107.0 reads the table at its committed
  version and applies the change only while the workbook is at that version still (else
  prepared again). tests/test_block_sources.py: what is admitted; off and on a draft the
  same results and bytes; a table changed while a draft is held is read again; a short
  threaded run (three writers by reference, one changing the table) replays serially to
  the same results and bytes.
- **A paragraph's provenance entry written anew lands where the call puts it** (found by
  that replay; datasets too). When another call changed the provenance item while a draft
  was prepared, an entry the draft rewrote whole (no value of it outlived the new text)
  was merged in its old place, where the call run on the document drops it and adds it
  after the others: the same entries, in another order, so the bytes differed from the
  serial run (2 of 3 short `d:` runs before, 0 of 15 after).
- **Braces shaped like a reference are refused, naming the one meant** (R101; ooxml-edit
  0.107.0): `{{rows/#1/name}}` without `d:` was inserted as text; now "did you mean
  {{d:rows/#1/name}}?", with `\{{...}}` to keep braces as text. A document's own
  `{{name}}`, `{{TODO: a/b}}` stay text, and `replace_text` finds them as before.
- **`replace_text` in a batch without `expect`** (R102) is `expect: "one"`, as a call alone
  now is, with a warning; before, both were refused. No definition changed (0 tokens).

## 0.1.87 -- unreleased

- **A cell's own `from` beside a top-level one-value `from`** (production round 49, R96: 2
  of 3 such calls failed "from replaces cells: give one", naming neither form).
  `word_edit_table` `set_cells` with a top-level `from` naming one value and `cells` that
  give their own `from` or `text`: each such cell keeps its own, and the top-level value
  fills the cells that give none -- a `rows` entry (a column's rows) included; `""` is a
  strict decoder's placeholder for none. The warning says how many cells it filled and how
  many kept their own (or that it filled none). Before, any cell with its own value had the
  whole call refused ("from ... is one value: set_cells from fills rows").
- **A top-level `from` naming rows beside `cells` names what to drop** (R96): still refused
  -- a whole dataset or table, or a run of its rows, fills the table from `index`, which
  cells cannot say -- now with "to fill the table from d:notes, drop cells; to set single
  cells, drop the top-level from and give each cell its own value (cells: [{row: 1, col: 2,
  from: 'd:notes/#1/<column>'}])", the two calls as `valid_options` (it said "from replaces
  cells: give one"). No definition changed: token delta 0.

## 0.1.86 -- unreleased

- **A bookmark over blocks, tables included** (round 49, R91): `add_bookmark` (and
  `word_links` `add_bookmark`'s `target`) takes a table, a block-level content control, a
  span of blocks (`p:A..t:B`) or a heading's range, where it refused "is a span of blocks,
  not text". The markers go where Word's Insert > Bookmark puts them for a selection of
  those blocks (Word 16.106: 20 selections measured, 15 spans written and compared): the
  start before the first block's text -- a table's in its first cell; a content control's before `w:sdt`, with
  `w:displacedByCustomXml="next"`; the end after the last paragraph's text -- after a table
  that ends the span when text follows it, inside the table after its last row when an
  empty paragraph does; after a control, or in the first cell of a table that follows it.
  Word reads each back to the character range of its own bookmark and re-saves it
  unchanged. A span ending on a paragraph writes what `p:A@0..p:B@<length>` wrote. The
  bookmark then addresses its blocks (`word_read`, `within`, `to_markdown`). Tracking on or
  off: the same markers (Word tracks no bookmark). `tests/test_block_bookmarks.py`.
- **`Document.block_text(id)`** (round 49, R92): any block's plain text -- a paragraph's; a
  table's rows one per line, cells separated by a tab; a content control's content (block
  or line); a cell or row; a span, heading's range, section or story, blocks one per line;
  a text range or bookmark -- in the current, original or markup view. `paragraph()` and
  `table()` on an id of another kind (a table, a paragraph, a content control) raise a
  `KeyError` naming its kind, the call that reads it and `block_text` (a paragraph in a
  table given as a table: its table), where `paragraph()` on a table returned an object that
  failed later. `to_markdown(range=cc:...)` of a block control now holds its content, not
  the opening comment alone. `tests/test_block_text.py`.
- Tokens: `word_links`' `target` description says `add_bookmark` takes blocks: +12 to every
  definition (15,616 -> 15,628) and to a reviewer's (8,346 -> 8,358), none to the core.

## 0.1.85 -- unreleased

- **`check` says when the words are another language than their tag** (round 49, R94): the
  layout fact `text_language` (`include: ["layout"]`; read from the document, so there where
  the layout failed too). `document`: the default paragraph style's tag next to the
  language most of the text is in by its words; where they differ, the paragraphs that
  follow that are counted (`mismatched`), not listed, and `fix` sets the document's
  language (`word_styles` `set_language`). `mismatched`: the other paragraphs in another
  language than the tag most of their text has (`source`: `default`, `style:<name>`,
  `run`), consecutive top-level ones as one `range`, with `confidence` and `words`; at most
  20, the rest counted. A check of pages or a range says `checked` (its words), with no
  document fix. The detector is new and has no dependency: function-word profiles and
  spelling cues written for it (English, French, Dutch, German, Spanish, Italian,
  Portuguese), scoring a paragraph of at least 8 words with function words among them
  (names, placeholder Latin: `unclear`, counted). Measured on made-up text written for it
  (`tools/language_accuracy.py`, three sets, 126 paragraphs, windows cut anywhere): at 8
  words 97.3% of the windows judged are right and none is listed as another language
  (wrong and sure); from 15 words 99.6%; every whole paragraph right. 9 ms for a
  127-paragraph document. Tool definitions unchanged. tests/test_text_language.py.

## 0.1.84 -- unreleased

- **A table kept in step with a dataset by key** (round 49, R90: a 127-row table had every row
  rewritten, the dropped row deleted separately, the new one put as a second line in a cell).
  `word_edit_table` `sync` with `from: d:<id>`: the key column (`key`: a header label, an
  index or the source column; default the first column taken), the columns taken
  (`from_columns`: one source column per table column, `""` for one left as it is; by default
  each column whose header label is a source column's name, the case aside). A new key's row
  is added as `insert_row` makes one beside a data row (its formatting; a header row's
  likeness made a body row), in key order where the table's keys are (digit runs compared as
  numbers), else in the source's order; matched rows' cells that differ are rewritten as
  `set_cells` writes them, equal cells and the key cell never; keys gone are listed
  (`missing`), or deleted with `remove: true`. Header rows, total rows (the look's last row;
  any row holding a formula field such as `=SUM(ABOVE)`), rows with no key and rows deleted
  as tracked changes are left as they are. Tracked when tracking is on. Keys are compared with
  their case; a table and a source key that differ only by case are said in a note. Duplicate
  keys in the table or the source are refused naming them; rows to add like a row whose one
  cell spans two columns taken are refused before any change, with the `from_columns` that
  takes one of them. Values
  keep their source: the table's record when every data row is a source row afterwards, else
  each cell written (a table record made untrue dropped, with a note). The result counts
  `added`, `changed` (keys and the columns changed) and `missing` / `removed`, 20 keys listed
  each, the rest counted; nothing to change is no change (rule 3). Rows are added in one pass
  where nothing needs stamping (`Document._rows_beside`, the bytes of one by one). On drafts
  when its source is a dataset. The 127-row case (one added, one gone, three changed): one call,
  about 0.2 s and 0.9k characters of result, against 0.3 s and 14.8k for `set_cells from`
  rewriting every row. tests/test_table_sync.py; `block_stress --sync`. +68 tokens to every
  definition, none to the core.

## 0.1.83 -- unreleased

- **Edits of known blocks run on drafts too** (round 48, R83: 66 of 81 edit calls took the
  whole lock, batches mixing these tools). `replace_text` with a `range`, `word_format` of
  blocks, runs, spans or text found `within` them, `word_format_table`, `word_delete` of a
  block, span or text found `within` one, and `word_links` `add_hyperlink` / `add_bookmark`
  on a range -- alone, or mixed in a batch with the edits drafted before -- run on a draft
  beside other callers. What they read is recorded on the draft: every block of a span, a
  text range's paragraphs, an address's paragraphs; a bookmark's name (a link to one, one
  added: taken or not); the sections (page and margins) are compared too. A link's new
  relationship merges with those others added meanwhile (an address linked already: its
  relationship; else the next `rIdN` free, its `r:id` renamed), a style made on first use
  with those others made, a bookmark's id is drawn again from the document's largest. The
  whole lock stays for what reads or changes the whole document: text found anywhere, a
  story other than the body, a section, a heading's range or a bookmark as an address
  (named, or a ref found to be one on the draft), a style given by name that has to be made,
  a style or list definition changed, the settings. tests/test_block_edits.py (each kind and
  their batch on a draft as on the document; links, bookmarks and spans meanwhile);
  `block_stress` plans these edits in both shapes.
- R85 checked: a table from a dataset put in alone after side-by-side edits is prepared once
  (since 0.1.77); a test of the team's shape.

## 0.1.82 -- unreleased

- **A comment on a content control** (round 48, R87): `word_comments` add takes a control
  (`cc:...`) as its target and covers the whole control as Word anchors a comment on a
  selected control (measured with Word 16.106; `tests/test_control_comments.py`). In the
  line: the range's start right before `w:sdt` -- before the paragraph when the control
  opens it (with `w:displacedByCustomXml="prev"` first in a block control's content) -- its
  end right after, then the reference. A block, row or cell control: the start before
  `w:sdt` with `w:displacedByCustomXml="next"`, the end and the reference at the end of the
  text of its last paragraph, one character sooner when that paragraph is empty. Word
  re-saves it unchanged. An unknown control is refused naming the document's controls.
  Removing a control drops the `w:displacedByCustomXml` of marks no longer beside one.
- **A table fitted to the window** (round 48, R88): `word_format_table` `width_of: "window"`
  (and `Document.fit_table_to_window`) writes what Word's AutoFit to Window writes
  (measured with Word 16.106; `tests/test_table_window.py`): `w:tblW` 5000 `pct`, no
  indent (`w:tblInd` 0 where the style indents), autofit layout, the cells' `w:tcW` in
  percent, and the grid that comes to -- the section's text width, one column's in a
  section of columns, the cell's text width for a nested table; in mode 15 less the outer
  halves of the outer borders, below it with the first and last cells' margins. A
  517.4 pt text width gives a 517.4 pt table at the margin, in docx2svg as in Word.
  `width_percent` is a share of the window. The columns keep their proportions (Word's
  command also shares them again by their content).

## 0.1.81 -- unreleased

- **A text field with Markdown is written as its Markdown** (production round 48, R86: a
  workbook's notes, written from Markdown with nested bullets, came in as Normal paragraphs).
  A dataset's text value whose source holds more than its characters carries its Markdown
  (ooxml-edit 0.105.0's `Dataset.markdown`; xlsx-agent 0.1.34 fills it from a cell's bold
  and italic runs and its list lines). `word_insert_markdown` writes that Markdown for the
  one field `from` names, and for a reference standing alone between blank lines in
  `markdown`: list items in the template's list styles at their levels, emphasis in its
  character styles, as the same Markdown typed in the call (`field_text.with_markdown`). A
  reference inside a sentence writes the value's text on one line, every character as text
  (a list's lines joined by spaces). A value without Markdown is written as before, and a
  table's cells from rows take each value's text. The facts name the blocks each made and
  count the Markdown's characters. With an ooxml-edit before 0.105.0 nothing changes.
  tests/test_dataset_markdown.py; no tool definition changed (0 tokens).

## 0.1.80 -- unreleased

- **A column at once** (round 48, R89). `word_edit_table` `set_cells` takes one entry for a
  column's rows: `{col: 2, rows: "*", text: "Yes"}` -- or `from` (one value), or a reference
  in the text -- read once and written in every cell. `rows` is `*` (every row below the
  header rows: those marked to repeat, else the first where the table's look has its header
  row on) or a range from 0 as `row` counts (`1..40`, `5..`, `..9`, `7`); a range naming a
  header row writes it, with a note. The column is `col` or `col_label`; a merged cell is
  written once, a row with no cell at that column is left and said, a range past the last row
  is refused with the table's rows. The cells are written exactly as that many one-cell
  entries write them (same bytes); a value by reference is kept on every cell. The result
  says per entry the column, rows, cells and how many changed (`filled`), not the table's
  Markdown or each paragraph's id (`changed` names the table). No new top-level parameter:
  `cells[].rows` (+28 tokens to every definition, none to the core); word_edit_table is not
  strict for Claude, so the strict set is unchanged (6 tools, 24 optional parameters).
- **Values kept in many cells in one edit.** A value written by reference into many cells
  (`cells[].from`) was kept one edit per cell, each following every value kept so far again:
  431 cells took about 15 s CPU, now about 2 s, the same bytes
  (`Document.keep_text_facts_in`).

## 0.1.79 -- unreleased

- **The application's own edits under `session.lock` are committed** (round 48, R84;
  ooxml-edit 0.104.0). An application that edits a document through `Document` while holding
  `session.lock` no longer sends the next edit on a draft through three conflicts ("the
  document changed outside the tools") to the whole-document lock: letting the lock go
  commits the change (by the parts it changed), and `session.commit(doc)` does it without
  letting go. The serial-replay stress gains such edits (`tests/host_stress.py`: a paragraph
  added, a block's text set, both in one `batch()`, or the lock held with nothing changed);
  `python tests/host_stress.py --seeds 0-19 --threads 8 --calls 16` replays every run the same.

## 0.1.78 -- unreleased

- Tests: the check-timing test that tells the wait for the layout's worker from the layout
  stretches both by sleeps far apart (0.3 s before the task, 2 s in the layout), so a
  loaded runner's slack no longer fails it; it proves the same thing (round 47, R82). Its
  lower bounds allow 10 ms for a clock that reads a sleep short (Windows: 0.2 s as 0.199).

## 0.1.77 -- unreleased

- **An edit conflicts only with changes to what it depends on** (round 47, R78:
  callers writing into neighbouring, all but empty parts of one document ended on the lock).
  A draft's windows are what its change depends on, no longer two blocks of context either
  side: blocks changed under their own ids are their own window; blocks put between two are
  placed by the block the call named (`before:X` depends on X, `after:P` on P) -- unless they
  hold a table, which reads both neighbours -- and blocks removed or replaced keep their
  neighbours; a block named, alone. The provenance item (values' sources) is merged entry by
  entry with the document's, where two calls' entries differ, instead of a conflict; an id
  the call made itself is not looked for in the document -- which, alone, made every insert
  or fill writing text by reference (`from: d:notes/#1/body`) conflict three times with
  itself ("p:... is gone") and run under the lock, one caller or many. And a call that adds
  the provenance item while its ids are drawn again names the item again from its renamed
  first key (its properties' `itemID` is a hash of it): 0.1.74 kept the hash of the draft's
  key, so the bytes differed from the calls run one at a time (found by the stress). A call
  that drew ids on its draft and then failed (an atomic batch whose last op fails) runs
  under the lock, where its ids are spent as before (`Blocks.drew`; ooxml-edit 0.103.0);
  the stress plans such late failures. On the round's stress shape (ten
  callers, one all but empty part each, tables from a dataset, checks between), 0.1.74
  ended 24-28 of about 90 drafts on the lock after 100+ conflicts; now none, 0-3 conflicts.
  `tests/block_stress.py --shape short`; the serial replay holds for both shapes.
- **"changed while this call read it" only when the change touched what was read** (round
  47): a ranged `check` or `render` says the blocks it read (`docx_agent.scope.ReadScope`,
  ooxml-edit's `Call.read_scope`), and `docx_agent.blocks.touches` says whether a change
  made meanwhile touched them -- changed or removed one, put blocks between two, or changed
  a part a read of blocks shows (not the registrations, the document's properties, the
  provenance item, or lists only added to the numbering); and since both report pages, any
  change at or before the range's last block, or to the last section, too -- a change after
  the range never. A read of the whole document still
  hears of any change.

## 0.1.76 -- unreleased

- **Refs at the committed version, and refs by caller** (round 47, R79 R80; ooxml-edit
  0.102.0). `Session.read_refs` and `Session.read_resolve_ref` read a document's refs at its
  committed version, never waiting for an edit in flight; a call that only names something is
  committed at once. A ref belongs to the agent (call context) that defined it: another agent
  giving the same `ref` to what it makes is refused before anything is made, with a free name
  to use instead (`table_2`); using another agent's `$name` works, and a ref defined with no
  context is shared, as before. The serial-replay stress gains refs by several callers
  (`tests/ref_stress.py`: own names, names every thread gives, names nobody gave yet, as
  `ref`, `at` and `target`); `python tests/ref_stress.py --seeds 0-19 --threads 8 --calls 16`
  replays every run the same (seeds 0-19, Python 3.12 and 3.15t).

## 0.1.75 -- unreleased

- **`check` says where its time went** (production round 47, R82), as an edit does:
  `data.timing`, seconds per part that ran -- `resolve` (the ranges), `validate`, `copies`,
  `layout` (laying the version out, in the worker holding its layout), `facts` (the layout's
  facts read there and here, the comparison with the last check), `fields` -- and the waits
  apart, named: `worker_wait` (the worker's queue, a layout of the document in progress
  there, the bytes there and the facts back) and `document_wait` (taking the document back
  after laying out with it let go). The wait before the call ran is the result's duration
  less these. A check in a batch, which holds the document, times its `layout` where it
  is made. No new parameters; everything else in the result is as before (the same calls'
  results byte for byte, the timing taken out), and the timing costs no measurable time.
- **`markdown_from` is no longer read as `from`** (R81): `word_insert_markdown`'s `from` is
  the one name, as its definition says. A call sending `markdown_from` is refused as an
  unknown argument, with the tool's arguments, naming `from` (the nearest spelling,
  `markdown`, would write the reference as text).

## 0.1.74 -- unreleased

- **Edits of different blocks of one document at the same time** (production round 45, R64
  stage 3; ooxml-edit 0.100.0, `DocumentFormat.blocks`; `docx_agent.blocks`). With another
  edit of the document in flight (and a fill from a dataset always: it may run long),
  `word_set_text`, `word_insert_markdown` (`end`, `before:`,
  `after:`; no pictures or footnotes), `word_edit_table` `set_cells` and batches of them --
  text by reference only from datasets -- run on a *draft*: an editable copy of the last
  committed version (`layout.read_copy`'s `make.draft`), no lock of the document held. The
  draft records what the call does: the blocks its ids named, every id it drew, the facts of
  the whole document it used (the table style the tables use most, the list definition the
  lists use most, a body of one empty paragraph), and anything a patch cannot carry (ids
  stamped or renamed, tracked changes, annotation ids, revision ids repeated, ids kept from a
  copy, drawing numbers, media, a layout), which runs the call under the lock instead. Its
  patch: the body's blocks before and after, by their bytes; each run that differs, and each
  block it named, with two blocks either side, is a window (more after a paragraph written
  in several lines). Under the lock, briefly: every other part unchanged since its version;
  the body's namespaces and last section as they were; each window found by its first id and
  byte for byte as it was; the facts the same; then the windows replaced, other parts
  replaced, ids drawn again where another call drew them first (the result renamed with
  them, never text), the ledger read at the new version, the reflow measured from the
  document as it was just before. Another call's change first: prepared again, at most
  three times (once only after a preparation of more than 2 s of CPU), then under the lock;
  a call that takes the lock (a fields update, a style change) waits for a draft in flight
  that long to apply first, so the team's slow fill runs once. Ids another call drew first
  are drawn again and renamed in every XML part the call changed or added -- the provenance
  item a document's first fill adds too -- so a first fill beside other edits runs once. Serializable: a randomized run of eight callers (their
  chapters and each other's, batches with reads after their change, fills, values by
  reference, formatting and undo under the lock) gives the same results, bytes and id state
  as its commit order run alone (tests/block_stress.py; tests/test_block_edits_serial.py
  small, `--run-slow` longer). Any other call with no other edit in flight runs as before
  (ooxml-edit's `block_edits="auto"`). tests/test_block_edits.py: what a draft takes, a draft's result and
  bytes those of the document's, edits beside a held call, ids drawn again, the same and
  neighbouring blocks prepared again, past the tries, and each rule of the shared-state
  inventory in `docx_agent/blocks.py`. A body is read for its blocks once per state, and
  from the state read last only between the first and last byte that differ (as `touched`
  reads a change).
- A table cell's `from: ""` (a strict decoder's placeholder beside its text) and
  `word_edit_table`'s own `from: ""` are no source (round 45, lane D's find; ooxml-edit
  0.100.0 no longer refuses it either).

## 0.1.73 -- unreleased

- **Checks, renders and reads never wait for an edit in flight; an edit's checks run after
  it lets the document go** (production round 45, R64 stages 1 and 2; ooxml-edit 0.97.0).
  The Word format copies documents for ooxml-edit's reads of the committed version
  (`DocumentFormat.read_copy`: `docx_agent.layout.read_copy`): under the lock, when a
  changing call ends, it copies the id ledger, the renames, the version numbers and the
  settings (font folders, locale, stamping, how a gone id is described); the copy is opened
  later from the version's bytes, with no lock held. It answers every reading call as the
  document did at that version -- the same ids, refusals, facts and pages -- and its
  layouts are the document's own (the layouts, their summaries, the facts of checks, the
  layout the last check saw, all keyed by the bytes laid out), so a check of the copy lays
  out where the document's layouts are held, and the next version is laid out from it. Its
  bytes are those it was opened from (no second serialization). A changing call's checks --
  the validation delta (seconds on a long document) and the reflow -- run on the copy of
  the version it made, with the call's own layout engine, after the lock is let go; a
  change's reflow is measured from the bytes its version kept rather than serialized
  again. On the made-up 60-page report with twelve writers and two layout workers (round
  45 harness), the checks' wait for the lock fell from 5,138 s in all to 156 s. Results and
  bytes are 0.1.70's for the same calls one after another (tests/test_committed_reads.py
  compares every read and edit with the copies on and off; the harness's ordered run gives
  the same results and final bytes as 0.1.70).

## 0.1.72 -- unreleased

- **A table filled from a dataset in one pass** (production round 45, R67). `word_edit_table`
  `set_cells` `from` wrote its block as one edit per row added and one or more per cell, each
  throwing every index away, so the next read the whole document again: 431 rows in a long
  report took minutes (821 CPU-s on a made-up 212-page report; now 3.4). The rows added and
  the cells written are the same edits in the same order, made in one pass
  (`Document._rows_after_last`, `Document._fill_cells`): the ids in use read once, the
  table's grid once, the index rebuilt only where an edit changes the blocks. The bytes,
  ids, results and undo are 0.1.71's; where something still needs stamping the edits are
  made one by one as before. `set_cells` with `cells` that all name their cell by position
  takes the same pass (a thousand cells: about 80 s before); a label is still read cell by
  cell. `Cell.paragraphs` looks its own paragraphs up rather than testing every paragraph of
  the story, and a result's ids are gathered in linear time.
- **`word_fields` update reads less** (R67): a field's result is read from its start onward,
  not from the part's root; where a block is drawn comes from an index of the layout's lines
  (made again when the aliases change), not a search of every line per heading; the
  numbering part is listed once for a table of contents' labels; the toc styles' looks are
  kept by the content of the styles, numbering, settings and theme parts they are resolved
  from, not parsed from the whole package each pass; a layout's paths resolve each parent's
  children once. The same bytes and results (6.95 -> 3.2 CPU-s for an update with nothing
  to lay out on a 62-page report). An update after a large change is still mostly docx2svg's
  layout.
- **Where a long call's time went**: `set_cells` `from` and `word_fields` update say it in
  `data.timing`, seconds per part (`resolve`, `check`, `rows`, `cells`, `record`, `result`,
  `spacing`, `validate`, `reflow`; `ahead`, `update`), the wait for the document's lock in
  none. Tool definitions unchanged.
- The spacing of written text is not looked for a second time at a batch's end when nothing
  changed since the tool layer applied it.

## 0.1.71 -- unreleased

- **A dataset's text field written as Markdown, by reference** (production round 45, R65).
  `word_insert_markdown`'s `from` names one field of one row too -- `d:notes/#12/body`, a
  row by key `d:notes/Doors/body`, another document's `t:checks/Alpha/note` -- and writes
  its text as `markdown` would, verbatim: its paragraphs, its lists as lists in the
  template's styles with nested items at their level, its emphasis (the same document as
  typing it). `markdown_from` is read as `from`. Several fields go in one call as
  references each standing alone between blank lines in `markdown`, with headings or text
  around them. The result's `data.facts` names the blocks each field made (`blocks`) and
  gives a long or several-line value's length (`chars`) instead of echoing it; a figure
  inside a sentence is listed as before. Each paragraph a field made keeps it as its
  source in the file (`Document.text_facts`), so a check of numbers reads its numbers as
  the data's. A value that is not text is refused with the row's text fields and the
  `{{...}}` form for a figure; an unknown dataset, row or field names what there is, as
  whole addresses. `word_set_text` writes a field the same way (`{{d:notes/#2/summary}}`
  as an item's text), its facts naming the paragraphs it went into.
- **`set_cells` takes one value per cell** (R66): a cell's `from` names one value of a
  dataset or another document's table (`d:scores/#12/rating:0.0`, with a number format or
  a date pattern as a text reference takes), and a cell's `text` takes references. The
  result's `facts` name each value's cell; the cell keeps its source. A top-level `from`
  naming one value with cells that give only places is read as each cell's `from`, with a
  note; alone it is refused with the call that works. A whole dataset or a run of its rows
  fills the table as before.
- **A comment on a whole table or row** (R68): `word_comments` add (and
  `Document.add_comment`) takes a table's id or a row's. The comment covers it as Word
  16.106 anchors one on a selected table or row (measured: the range from the start of the
  first cell's first paragraph to right after the table -- or the row, unless it is the
  last -- and the reference opening the next paragraph); Word resaves the result
  unchanged. Deleting the paragraph after such a table, or the row after such a row, moves
  the reference on rather than refusing.

## 0.1.70 -- unreleased

- **A list that counts on through the copies of a sample, as the caller states it**
  (production round 43). Word lets one plain numbered list run on through every copy of a
  sample in a document on purpose (1-2 in the first, 3-4 in the next). The sample alone
  cannot show it, and in Word's XML such a copy looks the same as one that should have
  begun again, so it is never inferred: a `check` `copies` item takes `"lists": "run_on"`
  (ooxml-edit 0.94.0; `sample`, the default, keeps 0.1.69's rule). The copies of one
  reference stated so are a run, in document order: the first numbers as its sample shows,
  each later one goes on from the copy before it, in the same list (`runs_on_from` names
  it). A copy that restarts, or starts a list of its own, is `list_numbering` `starts at
  1` against `runs on`, fixed by `word_lists` `continue` -- never a restart; no restart is
  offered inside a running list, and the level and the label compare as before. Headings
  numbered by the outline are unaffected. A run of one copy is said in the reply's `note`.
- **`word_lists` `continue` takes `join`**: a paragraph of the list to go on from, where it
  is not the nearest earlier list over the same definition (`Document.continue_numbering`'s
  `from_id`). Given to another action it is left out, with a warning.

## 0.1.69 -- unreleased

- **`check(copies=...)` no longer counts numbered headings as list differences** (production
  round 43). Since 0.1.68 a copy's title numbered by its heading style through the
  template's outline (1, 1.1, 1.1.1) was told as `list_numbering` `starts at 2` against
  the sample's `starts at 1`, with a `word_lists` `restart` that would break the outline's
  numbers: every copy after the first failed to follow. Where a numbered item stands in
  its count is now compared only where the sample's own count begins inside the sample (a
  numbered list of its own: each copy's begins and goes on alike, a copy running on from
  the one before is still told, fixed by a restart). Where the sample's item is numbered
  by the outline (an outline level with numbering from its style, or a level tied to a
  style -- read from the structure, not the style's name), or its list runs on from before
  the sample, level and label are compared and the number is not; a copy's item numbered
  by the outline is never offered a restart.

## 0.1.68 -- unreleased

- **`check(copies=...)` compares lists and page settings as Word applies them** (production
  round 42). The copies comparison read a paragraph's indents and keeps as its own XML
  states them and its list membership not at all, so copies with dashes among round bullets,
  an item a level too high or a keep lost were said to follow their sample. Now each paired
  paragraph (a block, a table's cell paragraphs) is read through the style cascade --
  docDefaults, table style, paragraph style, list level, direct formatting -- and compared
  with its reference's: `list_level`, `list_format` (the label: `bullet •`, `decimal %1.`),
  `list_numbering` (`continues` or `starts at N`, counted over the body as the layout
  counts: a copy whose numbered list goes on from the chapter before says so),
  `indent_left`, `indent_first`, `keep_with_next`, `keep_lines`, `page_break_before` and
  `widow_control`. Values, not XML: a keep stated directly and by the style, an indent
  stated as the list gives it, a restarted bullet list or another list drawing the same
  label are no difference. One difference per cause (a level differing hides its label's
  and indents', a label differing hides its indents'; a pair whose styles differ waits for
  the style fix). Each with its fix -- `word_lists` `level`, `add`, `remove`, `format` (with
  `text_at`/`number_at` where the indents differ), `restart`, `continue`, or `word_format`
  (`clear` where the style gives the sample's value) -- and the reply's `list_fix` joins every
  copy's `word_lists` calls (at most 40, `more` past them); `word_follow_sample`'s `fix` no
  longer names a copy for list differences it keeps by design. A kept comparison is also
  keyed by the list items before the copy (an XML digest, nothing parsed). The paragraphs
  are read without parsing the package: each from its own XML with docx2svg's property
  reader, its table's style and cell conditions, resolved against the styles, numbering and
  settings alone (parsed once while those parts are the same); where docx2svg's final view
  joins paragraphs (a deleted or moved mark, a deleted row) the whole parse, as before -- the
  same values either way, paragraph for paragraph, on every fixture document. A reference in the
  same document gets `word_format` `like` its paragraph as the fix (round 42's `like`), one
  call per reference paragraph, wherever that takes nothing else compared -- not where a
  numbered item's numbering starts or a numbered item would join the reference's list
  (counting on from it), nor a page setting of a paragraph in another list; there, and for
  a reference in another document, the explicit calls. Cost, 22
  copies of a chapter with lists in a 70-block report, CPU per check: after an edit 0.307 s
  on 0.1.65 and 0.312 s here (medians of 8 runs each), the same version again 0.074 s both.
  No tool definition changes.
- Tests: `tests/test_shared_layout.py` shows a check after a render of the same version, and
  a render after a check, lay nothing out (the worker holding the layout answers, `"same"`),
  in `read_batch` and after a batch too; and the one case that lays out again, the holder
  busy longer than the pool's wait.

## 0.1.67 -- unreleased

- **Paragraphs made to look like a given one** (production round 42). `word_format` takes
  `like`: a paragraph whose look each target takes -- its paragraph style; its list at its
  level, numbered on from it (its own `numId` and `ilvl` where it has them, none where its
  style numbers it, `numId` 0 where it is taken out of its style's list); its direct indents;
  its page settings (keep with next, keep lines together, page break before, widow control).
  Each is taken whole (where the sample has none, the target's own goes); run formatting,
  spacing, alignment and tabs stay the target's (the result says so). A list a target leaves
  unused is removed. The call's other settings win where both say something (an explicit
  `paragraph_style`, keep, `keep_together` or `clear`). The result lists per target what was
  set (`data.like.set`) and the targets already alike (`alike`, no change; a call where every
  target is alike changes nothing and says so). A range, a cell or a span of one paragraph
  as the sample is that paragraph (a note says so); several are refused with their ids.
  Python: `Document.format_like(identifier, sample)` (`docx_agent.edit.like`).
- **New list items like the sample's, by level.** `word_insert_markdown` takes `like`: the
  paragraphs list items look like, by level (`["p:3", "p:4"]`: the top level like p:3, the
  second like p:4; one id for the top level; `""` for a level written as before). A level
  below the given ones is the nearest given one's list a level deeper per level, as Word's
  Tab demotes an item (the same style, the level's own indent). A style map naming a
  paragraph for a list role (`{"element": "bullet2", "style": "p:4"}`) is read as `like` for
  that role, with a note. Warnings say where a sample is in no list, or a bullet item stands
  for numbered ones. Python: `insert_markdown(..., like={1: "p:3", 2: "p:4"})`.
- **`word_lists` `remove` on items numbered by a list of their own over a numbering style**
  -- a writer removing a stray list's numbering, where `force` then takes every marker --
  now also names the `word_format` `like` call that joins the nearest earlier list at their
  level instead, keeping their marker and level.
- With a replacement (`at: "replace:..."`, 0.1.66's kept settings), list items written
  `like` a paragraph take its look, not the replaced items' settings.
- Tool definitions: `like` on `word_format` and `word_insert_markdown`, +66 tokens offline
  to every definition, none to the core. `word_insert_markdown` is sent strict: its tenth
  optional parameter takes the strict set to 6 tools and 24 optional parameters, Claude's
  limit (no tool leaves it).

## 0.1.66 -- unreleased

- **`word_set_text` writes a paragraph's style and its emphasis in the same call**
  (production round 42). Each item (and the single form) takes `paragraph_style`, a
  paragraph style the template has, by name or id; one it lacks is refused with the
  paragraph styles there are, and the same style again is a note, not a change. The text
  may carry inline emphasis in the template's character styles, as `word_insert_markdown`
  writes it: `**...**` the strong role's style (Strong), `*...*` the emphasis role's
  (Emphasis), and a span `[text]{Character style}` (also `{style="..."}` and Pandoc's
  `{custom-style="..."}`) any character style the template has -- one it lacks is refused
  with the ones there are. Marks inside a span are direct bold or italic beside its style,
  as `insert_markdown` writes a run with several marks. The result's `data.styled` lists the
  styled runs (`range`, `text`, `style`), at most 40, the rest counted. The text is read
  as CommonMark reads `*` (`5 * 3` and an unclosed `**` stay text) and as nothing else:
  `_` is never emphasis, links, code, HTML, entities and line-start blocks are their
  characters; a backslash before punctuation writes it (`\*` is an asterisk, `\[` a
  bracket). **Text with markup states the paragraph's emphasis:** its marked pieces get
  their styles and every other run loses its character style and direct bold and italic
  (other run formatting -- colour, size, font, language -- is kept as the diff keeps it; a
  hyperlink's runs keep their look); a repeat changes nothing. **Text without markup is
  written exactly as before**, its formatting kept. One undo step; tracked, the style
  changes are formatting revisions (`w:rPrChange`). Python: `markdown.styled.parse`,
  `Document.style_spans`. word_set_text has five optional parameters now and is sent
  non-strict to Claude (the dispatcher still validates it); edit_smartart takes its place
  in the strict set (6 tools, 23 optional parameters). +69 estimated tokens in the core.
- **`word_insert_markdown` at `replace:` keeps the replaced paragraphs' settings**
  (production round 42). Before, the new paragraphs had the style map's defaults only:
  replacing paragraphs lost their keeps, page break, indents, paragraph style and list
  membership (a replaced nested item's list became a new list). Now each new body
  paragraph takes the paragraph properties of the replaced paragraph of its kind -- a
  paragraph, a heading of the same level, a list item of the same kind (bullet or
  numbered) and level -- at its position, the last one's past the last (without its page
  break); a list's nesting counts from the replaced items' level, so a flat list replacing
  nested items stays nested, and items join the replaced items' list and count on in it.
  Markdown's word wins: the kind, a numbered list's start, a style the style map names
  (then only the keeps, page break and widow control are kept). The result's `data.kept`
  says per new paragraph what it kept and from which (at most 30, the rest counted);
  instances the Markdown list would have used and nothing names are removed. Python:
  `Document.insert_markdown(..., keep_settings=True)`, `EditResult.kept`
  (`docx_agent.markdown.keep`). No tool definition changes.

## 0.1.65 -- unreleased

- **A check's facts read the parse its layout was made from** (production round 41). A check
  made in the worker holding the document's layout opened a copy of the document from the
  bytes laid out, and its layout facts parsed those bytes with docx2svg a second time
  (`edit.effective`'s model; about a quarter of the facts' CPU). The copy now takes docx2svg's
  parse of the very bytes the layout was made from (`docx2svg.parsed_document`, docx2svg
  0.11.10) where the copy's bytes are those; with an earlier docx2svg, or other bytes, it
  parses them as before. The facts are the same: every call's result of a made-up build --
  two 11-page documents and the 46-page report, edited and checked, through a Toolbox with 2
  workers -- is 0.1.64's byte for byte, and
  `tests/test_worker_facts.py::test_the_facts_read_the_parse_the_layout_was_made_from`
  compares the facts both ways. With docx2svg 0.11.10 the worker's layout of each new version
  also builds the model only of the blocks that changed (docx2svg's kept parse, held with the
  layout in the worker, within what a held layout costs). No tool definition changes.

## 0.1.64 -- unreleased

- **`check(range=...)` says what a range's keep does to the pages, laid out** (production
  round 40). A range of whole blocks parted by a page break, short enough for one page, has
  a `fix` (`word_format` `keep_together: true`); what that does was not said: Word moves the
  range whole to the next page, which can leave much of the page before it blank and push
  what follows down -- seen only in the next render, then released, then offered again by
  the next check. Now each such range has `if_kept`: the document with that call's change
  alone, laid out from the layout checked (docx2svg's incremental layout, in the worker
  holding it; page for page a layout of those bytes alone), and read there -- `starts`,
  `ends`, `one_page`, `blank` (the page before it: `pt` and `share` of the body's height
  left blank at its foot, `now_pt` and `now_share` as it is now), `document_pages` (now,
  then), `after` (the page what follows starts on, now and then) and `said`, e.g. "keeping
  it whole (this range alone): starts on page 14, on one page; page 13 left 20% blank
  (142.2 pt), now 2%; the document stays at 46 pages; what follows stays on page 14". The
  other side for a range kept already that starts a page only because of its keep (no
  page break or section start before it): `if_released`, the same facts with the keep
  released and that call as its `fix` (`keep_together: false`) -- so an agent sees both
  sides and decides once. Each range is tried alone. At most four trials a check, none
  started past 6 s after the first; a range past them says so (`effect_left_out`) and how
  to ask (check it alone). Where a check reads the layout in the caller's process (a
  converter that cannot make the facts where the layout is held), no trial: the range says
  so.
- What a trial costs, measured as CPU time (the machine was shared): 0.79 s a range
  (median; 0.69-1.00 s over 19 parted ranges) on a made-up 46-page report with a contents,
  page cross-references and a page count, 0.71 s (0.53-0.88 s, 4 ranges) on a made-up
  11-page document -- about what laying the document out again after the keep costs, and
  against 0.16-0.19 s and 0.08-0.11 s for the same scoped check without it. A range on one
  page, taller than a page, or kept and not starting a page costs nothing. On by default
  for the ranges a check is given (`docx_agent.tools.shared.KEEP_TRIALS`); the caps are
  `docx_agent.tools.keep_trials.TRIALS` and `TRIAL_SECONDS`. No tool definition changes.
- A trial's result is kept in the worker that made it (`keep_trials.TRIAL_CACHE`, 256, least
  recently used out; never pickled), keyed by the digest of the bytes checked, the options,
  the range, kept or released and the caps: the same range of an unchanged document
  checked again lays nothing out, and an edit is another key. On the 46-page report, a
  repeated check of a parted table (other pages asked, so not the caller's kept facts)
  took 0.074 s of CPU (median, 6 tables), against 0.079 s without trials and 0.56 s for
  the first, tried.

## 0.1.63 -- unreleased

- **`word_format` formats text it finds** (production round 40). `find` takes items of
  `text`, `within` (a block or span; the body by default; `range` read as `within`),
  `occurrence` (from 1) and `expect` (`one`, the default, or `all`), as `replace_text` finds
  text, so a text and its character style go in one call instead of a search for offsets
  first. Every item is found before anything changes: a text found nowhere is refused with
  where it occurs written otherwise (case, spaces) and what `within` holds; one matching
  several, with each match's `occurrence`, range and context. `targets` is optional now (one
  of `targets` or `find`), and either takes one value in place of a list.
- **One way to name a place** (`docx_agent.tools.positions`). `at` -- `end`, `after:<id>`,
  `before:<id>`, `replace:<id>`, a position `p:A@5`, or a bare id read as after it -- is the
  form six of the nine placing tools took; `word_insert_text` takes it too, beside `target`
  and `where`, and `word_move`, `word_sections` and `word_fields`' TOC and caption read an
  `at` (`before:p:A`, `end`) as their `after`/`before`. Each placing tool reads another's
  name for a place as its own where that says the same thing (`after`, a `target` alone,
  `position`, `location`; a warning says so), and refuses one whose side is in its name
  (`before`, `where` with a `target`) with the arguments that work in `details.call`
  (`details.item` for an item). `word_insert_markdown` and `word_copy_from` take `ref`, the
  blocks made named as one id or a span; `after:$ref` is after a span's last block,
  `before:$ref` before its first. A `ref` holding an address says the place is `at`.
- **`word_edit_table` `set_cells` `from` adds the rows the data needs** with `grow: true`:
  after the last row, each as `insert_row` makes one (the last row's properties and cells,
  never a header row), in the call's undo step, tracked while tracking is on; `index` may be
  the row after the last, to append. Without it the refusal gives that call in
  `details.call`. A source with fewer rows than the table leaves the rows below as they
  were, and the warning now names them and the `delete_row` that removes them.
- Definitions: +236 estimated tokens to every definition (15,050 -> 15,286), none to the
  core; the strict set is 6 tools and 24 optional parameters (`word_insert_markdown`'s
  `ref`): it is full -- Claude's limit -- so the next optional parameter on a strict tool
  sends a tool non-strict.

## 0.1.61 -- unreleased

- **A check's summary digests only what was laid out again** (production round 39). Where
  the worker holding a document's layout lays the next version out from it, docx2svg keeps
  the pages and lines the edit did not reach -- the very objects -- and the summary a check
  compares by (`layout.LayoutSummary`, round 38) took a digest of every page and line again
  each time: now it takes those of the kept pages and lines from the summary of the layout
  before (`LayoutSummary(layout, before, keep=True)`) and digests only the rest. The summary
  is the one made whole, field for field (`tests/test_worker_facts.py`); it is pickled
  without what it holds for the next, and the summary before is let go when the task ends.
  Measured on a made-up 46-page report, a paragraph near the middle edited each time: 190
  to 210 ms of a worker's CPU per check that asks for a summary, now 10 to 12 ms.
- With docx2svg 0.11.9 (not required): a layout takes about two thirds of the CPU and a
  page's SVG about two fifths. Every call's result of a made-up build -- two 11-page
  documents (chapters, checks, a copied section, a table, fields, renders, save) and a
  46-page report edited and checked -- is 0.1.60's on 0.11.8, byte for byte.

## 0.1.60 -- unreleased

- **`render`'s `fast`: a page for about a third of the CPU while building** (production round
  39; ooxml-edit 0.92.0). An exact page is drawn by resvg from its SVG, which shapes each
  positioned glyph of the page alone (four fifths of a text-heavy page's time), and twice
  where two faces answer to one name (Aptos and Aptos Display: a page with a heading is drawn
  in two passes, the second over the first). `fast: true` outlines the text first (docx2svg's
  `outline_svg`: the faces, fallbacks, shaping and positions resvg would use, every pass at
  once) and rasterises once: 0.83 s against 2.06 s on a report page with a heading, 0.89 s
  against 1.37 s a page on average over 28 pages. The layout, page breaks and positions are
  the same SVG's; the pixels differ along glyph edges only. The result says so:
  `"approximate": ["pixels"]`, `approximate_pages`, each such image labelled
  `page 3 (approximate)`, and the summary the way to the exact image (render without
  `fast`). A fast image is kept apart from the exact ones; a page whose exact image is held
  gets that one. Exact renders are unchanged, byte for byte.
- Rendering runs in the pool's render lane (ooxml-edit 0.92.0): it yields to layouts and
  checks waiting for a worker, its deadline counts from when a worker takes it, and a worker
  past it finishes the page in the background (kept for the next call) rather than being
  stopped and started again with its layouts lost.

## 0.1.59 -- unreleased

- **A worker keeps as many documents' layouts as its memory budget holds** (production
  round 39; docx2svg 0.11.8). A process held two layouts (`_HELD`), two pickled ones
  (`_RECENT`) and two documents' measurements (`_MEASURES`): with six documents built at once
  on two workers, nearly every check laid its document out whole. They are now bounded by
  `docx_agent.layout.LAYOUT_MEMORY` -- 256 MB a process by default,
  `DOCX_AGENT_LAYOUT_MEMORY` (MB) to set it -- at a megabyte a page held (`PAGE_COST`,
  measured: 1.05 MB a page on a made-up 11-page document, 0.95 MB on a 46-page report):
  held layouts up to the budget (about 23 ten-page documents, or five 46-page reports), the
  measurements kept by lineage up to half of it (`MEASURE_COST`, 96 kB a block measured), a
  caller's own pickled layouts up to a quarter; the least recently used dropped first, the
  newest kept whatever its size. At most 1.75 times the budget in all, plus the layouts the
  tasks running at that moment hold. The study's made-up documents, two workers, half a core
  of other load (on a machine busy with other work, so absolute times are high): six
  writers 32.7 -> 18.2 s of CPU a document (worker CPU halved; documents per CPU-minute
  1.84 -> 3.30), twelve writers 31.2 -> 17.7; one writer and the 11-writer report on one
  document unchanged. Workers' largest resident memory with twelve writers 144 -> 250 MB.
- With docx2svg 0.11.8, a document's first save (a settings part written again, revision
  ids) no longer lays it out whole, and `word_fields` writing the page count into a footer
  lays the document out whole with the body's measurements (where its headers and footers
  hold no drawing, picture, object or frame).
- Pages and facts are the same, byte for byte.

## 0.1.58 -- unreleased

- A table cell merged with another after its values were labelled (a scale's `show: label`)
  holds both labels, one per paragraph, and at most one record: `check(scale=...)` now lists
  it under `unrecorded` (its steps in `label_of`; ooxml-edit 0.90.1), no longer skips it as
  "2 paragraphs of text"; `style_by_value` still writes nothing there. A cell rewritten from a
  source keeps its label's record, as any edit of a label does: a value written there is
  listed as a value typed over its label, with the fix.

## 0.1.57 -- unreleased

- **A document's layout stays in the worker that made it; a check's facts are made there**
  (production round 38; ooxml-edit 0.90.0). Every layout task pickled the layout back to the
  calling process, which read it (about 0.4 s of its CPU on a 46-page report), mapped it to
  ids and made the facts there, in the one interpreter every caller shares; the next task
  was handed it again. Now a layout is held in the process that made it (one per document,
  two documents a worker, as before) and named by its token; the document's layout tasks go
  to that worker (ooxml-edit's pool affinity, keyed by the document's lineage); a task
  waits for that worker, while it is busy, at most as long as laying the document out whole
  took last (going elsewhere costs at most that: the other worker lays out from the older
  layout it holds, or whole), then takes another. A lone check's layout facts -- page count,
  coverage, each range's pages and extent, the layout facts of the pages asked for -- are
  made in that worker on a copy of the document opened from the very bytes laid out (ids
  are the bytes' own), and only they come back; `since_last_check` compares small summaries
  of the two layouts here, ids followed through the document's aliases (as before). A
  render's layout task is the same: nothing pickled back. What stays here: validate, the
  fields, copies, a scale's values, and the reads that need the layout itself (word_inspect,
  a reflow in a short document's edits, update_fields), which fetch it from the worker
  holding it. Saving still writes the pages and lines of the layout checked last. Facts
  are the same, byte for byte: 131 documents compared through both paths (checks whole, by
  page, by range, after an edit), and a test replays checks, edits and ranges through both.
  Scoped facts resolve a table's row and cell keys from their row's element (half a
  scoped check's time went to resolving each from the root). Made-up 46-page report, two
  workers, 11 threads each editing its chapter, checking it and rendering a page, 4 rounds,
  4 CPUs with half a core of other load: check median 10-13 s -> 4-6 s, longest 31-36 s
  -> 11-30 s, wall 115-121 s -> 67-86 s, this process's CPU 48-51 s -> 13 s, workers' CPU
  196-204 s -> 124-160 s, layouts pickled 105-129 MB -> none; one writer: check 1.6-1.7 s
  -> 1.1-1.2 s.
## 0.1.56 -- unreleased

- **Retired ids stay retired across a save and a reopen** (production round 38; ooxml-edit
  0.89.0). Opened from its file alone, a document could give again an id deleted after the
  last surviving one of its sequence (the round 37 limit). `Document.id_state()` exports what
  the document's ids have been -- every value it had, each deleted id with the change that
  deleted it and who made it, drawing numbers, renames, the version -- as a short opaque
  string to keep beside the bytes; `Document.open(data, ids=state)` takes it back: no id is
  given again, naming a deleted one says `... was deleted by word_delete (agent=writer-2),
  the change that made version 7, before the document was saved and opened again`
  (`DeletedId.earlier`), and versions go on from the saved one (the next change gets one
  more than the highest the earlier session gave). Word's bytes are not touched. The tools:
  `Session.save(doc)` gives `data` and `state` at one version, `save_document`'s output
  carries `Output.state`, `Session.open(data, name, doc_id=..., state=...)` takes it back.
  A state of other bytes (a digest of their ids), damaged or of a later form is refused
  (`IdStateError`; the tool layer's `StateRefused`) with the way out; without a state,
  nothing changes. Size: 294 bytes for a 300-paragraph document after 1,500 edits and 600
  deletions; 427 bytes for 2,000 paragraphs and 1,000 deletions by 11 callers; about 5
  bytes per retired id Word wrote. No tool definition changed: offline tokens unchanged.
## 0.1.54 -- unreleased

- **A step's label in place of its value** (production round 38; ooxml-edit 0.87.0): a scale
  with `"show": "label"` makes `style_by_value` replace each value's characters with its
  step's label (a cell reads `High`, not `4.5`): the label takes the value's first character's
  formatting, then the step's character style (and a cell its shading), and the paragraph's
  entry in the provenance item keeps it beside its text facts with the value it stands for and
  its reference (`Document.text_labels`, `Document.keep_text_label`) -- through a save, a
  reopen and Word, as text facts are. An edit of a label keeps its record, stretched over the
  new text (a paragraph's or cell's whole text stays whole), so `check(scale=...)` can list the
  `labels` that are not their value's -- the value changed at its source, the label edited by
  hand, a value typed over it -- and the `unrecorded` ones (a step's label with no value kept),
  with the one fix. A value written by reference (`{{t:...}}`, `{{d:...}}`) found as a label
  is read again from its source where the session can. Exact text steps are unchanged; a cell
  takes a label in one paragraph of text. Tracked, the label is a deletion and an insertion.
- Tokens (offline estimate): the scale's `show` +14 in the core (3,034 -> 3,048) and +60 in
  every definition (14,950 -> 15,010, guard 15,010); a reviewer's core 2,908 -> 2,923, all
  8,256 -> 8,270. The strict set unchanged (6 tools, 23 optional parameters).

## 0.1.51 -- unreleased

- **Layouts after an edit cost a third as much in a worker pool** (production round 37; docx2svg
  0.11.7). A document is laid out from its last layout in whichever worker is free, handed
  over as a pickle without what its flow measured (most of it); the worker then measured
  every block again, about a whole layout. Each worker process now keeps what it measured
  of the document (docx2svg's `MeasureStore`, by lineage: two documents' worth, about 25 MB
  for a 46-page report) and measures only the blocks that changed: one paragraph edited,
  1.9-2.5 s of CPU -> 0.6-0.7 s. A check no longer has docx2svg find the pages whose drawing
  changed (nothing read them; after an edit that adds a page under a "Page X of Y" footer it
  drew every page: 2.65 -> 0.77 s). Layouts are pickled with their fractions rebuilt from
  their terms (a third less time each way). Many versions laid out at once: the layout
  the next version starts from is the newest started, not the last finished.
  Made-up 46-page report, 11 threads each editing its chapter then checking and rendering
  its page, 4 rounds, 4 CPUs: wall 164 -> 103 s, check median 18.1 -> 11.7 s (longest 43 ->
  29), render median 13.9 -> 10.0 s, workers' CPU 466 -> 276 s. Edits never wait for a
  layout (median 0.2 s throughout): a check and a render let the document go while they
  lay out. Pages, facts and renders are unchanged.

## 0.1.50 -- unreleased

- **An id is never given to another block** (production round 37, R36). A deleted block's
  id was free again, so the next new block got it, and a caller holding the old id reached a
  block it had never read. Now every id a document's session had -- in any part, in any
  state its history went through -- is kept beside the ids in use (`docx_agent.edit.ids.Ledger`)
  and never generated again; an undone deletion brings its block back with its id, and redo
  writes the same bytes. Naming a removed id fails as deleted (`DeletedId`, a `KeyError`;
  the tools' `not_found`), with the change that removed it -- "p:16425160 was deleted by
  word_delete (agent=writer-2), the change that made version 7" -- and how to read again;
  a block replaced by one block names its replacement. Copies keep their own ids only where
  the document never had them; drawing numbers (`d:`) are never reused either. A document
  saved and opened again goes on after the last generated id its file still has, so the
  holes deletions left are not filled (ROADMAP.md, "An id is never given to another block").
- What stays the same block keeps its id: Markdown written into a new document's one empty
  paragraph continues it (its paraId and textId, as typing into it in Word), and a table of
  contents rebuilt by `update_fields` keeps each line's ids in its place (so an update that
  changes nothing writes the same bytes); lines it drops are retired, lines it adds are new.
  A copy that replaces the blocks it was copied from (`copy_blocks(self, X, at="replace:X")`)
  now gets new ids, and `X` says it was replaced with the copy.
- Generating ids is now linear in the ids drawn: the seed's sequence is cached and each
  document remembers where it got to (it walked the sequence from its start on every call);
  reading the ids in use walks the tree once (`used_long_hex`; it walked it sixteen times).
  Each edit reads the block ids of the state it made once (about 9 ms on a document of 2,100
  paragraphs and 600 cells, on a loaded machine).
- Golden transcripts w5, w6, w9, w14 re-recorded for the ids now generated (holes skipped,
  retired values not reissued); w3 and batch-30-edits for the saved bytes (textIds).
- Tokens: no definition changed (error text only).

## 0.1.49 -- unreleased

- **Values styled by a scale, applied once** (production round 36, R31; ooxml-edit 0.85.0):
  `style_by_value(doc, scale)` gives each value of the scale's `targets` its step's style --
  a paragraph, a range (`p:A@4:5`), a cell, a table's column (`t:X/col1`: its body cells, a
  repeated header row, or the first where the table's look has a header row, left out), or
  the values written by reference (`{{t:checks/*/rating}}`, `Document.text_facts()`: the
  value's characters, or its cell where it is the cell's whole text). One character style
  per step, named from the scale (`Score 1 Low`), made once and reused, as Word writes one
  made with a font colour and shading (measured in Word for Mac 16.106: a made-up document,
  the style made and applied by script and saved -- `w:customStyle`, the id without spaces,
  based on Default Paragraph Font, `w:color` and `w:shd w:val="clear" w:color="auto"` in its
  `w:rPr`, no `w:qFormat`; Word keeps ours as written on a save and draws them, as docx2svg
  does); a cell is shaded as Word shades one and its text gets the style; a run's own colour,
  shading and highlight are taken off. A style whose colours are not the step's any more is
  set to them, with a warning (its uses follow). One undo step, tracked as formatting where
  tracking is on; `preview` says which styles it would make. `check(scale=...)` lists the
  values styled with another step (a value changed after styling), with none, or with the
  step but other colours, and the fix (`docx_agent.tools.scales`).
- Tokens (offline estimate): check's `scale` +158 in the core (2,876 -> 3,034, about 4,490
  counted by the proxy); `style_by_value` (deferred, `shared_misc`) +464: every definition
  14,328 -> 14,950 (guard 14,950); a reviewer's core 2,750 -> 2,908 (guard 2,910), all 8,096
  -> 8,256 (guard 8,260). The strict set unchanged (6 tools, 23 optional parameters).

## 0.1.48 -- unreleased

- **The outline: what each heading owns** (production round 36, R32). `Document.outline()`
  gives every heading of the body in order with its `level`, `text`, `range` (`h:p:A`), its
  `last` block, how many `blocks` it owns and the `section` it is in (`s:2`; `to_section`
  where its last block is in another). A heading's range -- the heading and every
  top-level block after it up to the next heading of its level or higher, tables, content-control blocks,
  deeper headings and section breaks included -- is `h:<heading>`, taken wherever a span is
  (`p:A..t:B`): `to_markdown` and `state`, `move_blocks`, `keep_blocks_together`, and the
  tools' `range`, `target`, `targets` and `blocks` (`word_read`, `word_inspect`, `find_text`,
  `check` and `render` `range`, `check`'s `copies`, `word_format`, `word_delete`, `word_move`,
  `word_lists`); a span's end may be one (`h:p:A..h:p:B`). `Document.heading_span` gives it
  as the span. A heading is a paragraph of the body itself with an outline level as Word
  reads it for a table of contents (`Document.blocks`' `level`): a Title is one only where
  the document gives it a level; a heading in a table, text box, content control, header or
  note owns nothing (`h:` on one is refused, naming the headings). `describe`'s `headings`
  add `section` in a document of several sections; a range that names nothing is refused
  with the headings as `h:p:A  Text` (shorter than the spans before).
- **Guards for a heading's content and a style's numbers** (R33). `word_delete` of a
  heading whose content stays (a paragraph, or a span that leaves some of what it owns) is
  refused, saying how many blocks would go under which heading, with the ways out: its
  range `h:<heading>`, or `force` (the warning then says where they went). `word_format`
  changing a heading's level (`paragraph_style`, `clear_direct`, `clear`) warns -- it does
  not refuse -- which headings and blocks now go under which heading
  (`docx_agent.edit.outline.moves`). `word_lists` `remove` on a paragraph its style numbers
  is refused (taking it out writes an override the style no longer decides), naming the
  paragraph styles like it that number nothing -- one based on it, one at its outline level,
  its base, one beside it, the default -- and `force`, which writes the override as before.
- Tokens (offline estimate, on 0.1.47): core 2,874 -> 2,876, every definition 14,270 -> 14,328
  (guard 14,275 -> 14,330), a reviewer's core 2,748 -> 2,750 (its guard); the strict set
  unchanged (6 tools, 23 optional parameters).
## 0.1.47 -- unreleased

- **Numbers in text no value holds** (production round 36, R28; ooxml-edit 0.84.0): `check`
  with `include: ["numbers"]` reads each body paragraph's and table cell's text
  (`FORMAT.number_texts`, `docx_agent.tools.textfacts`) as `find_text` reads it -- deleted
  text left out, a note's or drawing's mark a space -- and lists the decimals and
  percentages no value of the session's datasets or open workbooks' tables matches within
  the rounding the text shows (`unverified`, with the nearest values), and the typed
  numbers a value matches (`typed`, with the `replace_text` call that writes each by
  reference, scoped to its paragraph or cell). `range` narrows it as `check` resolves a
  range, `pages` by the layout (laid out with the lock let go, as `check` does); each text
  says its `page`. Left out: tables placed with `from`, a table of contents, headers,
  footers and notes, and the text written by reference. Opt in, capped; whole numbers and
  the ignore list are the application's (`Toolbox(numbers=NumberRules(...))`).
- **Text written by reference is kept in the file** (R28): a value a text tool writes by
  reference (`{{d:...}}`, `{{t:...}}` in `word_set_text`, `word_insert_text`,
  `replace_text`, `word_insert_markdown`) is kept on its paragraph in the provenance item
  (`kind="text"`, keyed by the paragraph's id, its text and each value's place, source,
  format and sources; `Document.text_facts()`, `Document.keep_text_facts()`), found by the
  text around it in the argument; `replace_text` keeps every place it wrote. It follows its
  text: every edit keeps the values it did not touch, moved, and drops those it touched or
  borders; a paragraph renamed keeps them, one deleted or left without any drops its
  entry; undo brings them back. Read after an edit made elsewhere (Word keeps the
  paragraph's id through an edit and a save), the values the changed span left alone stay.
  A split keeps the part with the paragraph's id; copies and joined paragraphs' second
  halves keep none.
- Offline tokens: check's include gains `numbers`: the core 2,871 -> 2,874 (about 4,254
  counted by the proxy), every definition 14,267 -> 14,270 (guard 14,270 -> 14,275); a
  reviewer's core 2,746 -> 2,748, all 8,095 -> 8,096 (guards unchanged). No parameter added:
  the strict set and its optional count are unchanged.

## 0.1.46 -- unreleased

- **A table parted from the line that introduces it or the line after it** (production
  round 36, R29). `check` with `layout` lists `table_parted`, beside `keep_with_next_at_foot`:
  a top-level table drawn on a later page than the paragraph just before it
  (`{"table", "para", "side": "lead_in", "kind", "para_page", "table_page", "fix"}`), or the
  paragraph just after it drawn on a later page than its last row (`{"table", "para", "side":
  "line_after", "kind", "row", "row_page", "para_page", "fix"}`) -- where that paragraph
  belongs with the table: `kind` `caption` (the Caption style), `colon` (a lead-in ending in
  a colon) or `one_line` (drawn on one line: a title, a source line). A longer paragraph of
  text is left out, as are a paragraph or a last row that keeps with the next already
  (`keep_with_next_at_foot`'s) and a page break or a section start between them. The fixes,
  measured in Word for Mac 16.106 (made-up probe, 33 cases, all drawn as docx2svg draws
  them): the lead-in keeps with the next (`word_format`) and goes to the table's page with
  its first row; a table on one page is kept together and with the next
  (`word_format_table`) and goes whole to the line's page; a table over several pages keeps
  its last row's deciding paragraph (the first of its first cell) with the next
  (`word_format`), and that row alone goes along (every paragraph of the row keeping is the
  same). Scoped by `pages` and `range`, at most 20, `table_parted_left_out` the rest.
- **A span of blocks kept on one page** (R30). `word_format(targets=["p:A..t:B"],
  keep_together=true)` -- also a table, a section or a block-level control -- writes what Word
  needs on each block (`Document.keep_blocks_together`): every paragraph keeps its lines
  together and, but the span's last, keeps with the next; every row of a table keeps with
  the next (its deciding paragraph), but the last row of a table that ends the span. Directly
  only where the styles do not give it; the span's last block keeps with what follows as it
  did. Measured in Word: a heading, a paragraph of seven lines, a five-row table and a line
  after move to the next page whole at every one of seven positions across the page's foot
  (21 cases with and without the flags: keep with the next alone lets the paragraph split;
  with its lines kept, whole); the documents the tool writes, 7 of 7 as docx2svg draws them.
  A row that keeps with the next is not broken over a page (Word moves it whole: 25 cases),
  so no `cantSplit` is written. `keep_together: false` removes what it writes and only that
  (a heading style's keep stays). Already kept, or not kept: no change, said in `warnings`.
  On one paragraph (or a range, a cell) `keep_together` keeps its lines together, as
  `keep_lines` -- as the Python API's name was read before, now without the warning. Where
  the document's current layout is at hand and draws the span taller than a page, the call
  warns: it cannot be kept (Word starts it on a new page and breaks it where the page is
  full).
- **Each range in `check(range=[...])` says whether it is on one page and kept** (R30: the
  caller's spans, nothing stored in the document; no new field): `one_page`, `kept` (every
  block holds the keeps `keep_together` writes) and, where it is not on one page, `breaks` --
  `{"after", "before", "page"}` between two blocks (`page_break: true` where the later one
  starts a page anyway, which no keep undoes), `{"inside", "pages"}` within one; at most 10,
  `breaks_more` the rest -- and `fix` (the `word_format` `keep_together` call) where its
  height fits a page's body, else `taller_than_page`. A range that is not whole blocks (a
  cell, a text range) gets none of these.
- **A table's frame in `word_design_facts`** (R34): `table_frames`, each top-level body
  table's stated width against the body between its section's margins (`body`; `over_body`
  where its indent and width reach past the right margin), its indent, its grid columns'
  widths, its style, and the rows whose last cell is empty with the height each states
  (`height`, `rule` `at_least`/`exact`; at most 10 per table); `usual_table_width`, the width
  most body tables share, and `narrower_than_usual` on a narrower one. Reported by default,
  after `table_styles`; at most 30 tables, `omitted` the rest.
- Not matched in docx2svg (measured, open): a row whose deciding paragraph keeps with the
  next is not split over a page in Word; docx2svg splits it (a kept-together table of tall
  rows at a page's foot: Word moves it whole). A chain of keeps taller than a page: Word
  breaks it before a kept table, docx2svg inside it. `check`'s facts follow docx2svg there.
- Offline tokens: every definition +43 (14,224 -> 14,267: `word_format` +38,
  `word_design_facts` +5), the core unchanged (2,871); the strict set unchanged.
  Replies: `check` with one span over two pages 56 -> 106 (its `one_page`, `kept`, one
  break and the fix; about +8 for a span on one page); `layout` +5 (`table_parted`, empty);
  `word_design_facts` of a one-table document 633 -> 664.

## 0.1.45 -- unreleased

- **A range's extent on its pages** (production round 35, R26). `check(range=[...])` gives
  each range, on each page it is drawn on, `extent`: `{"page", "top", "bottom", "body"}` in
  points -- the top of its first line and the bottom of its last there, from the page's top
  edge, as `DocumentLayout.where` measures a block, and the page's height less the top and
  bottom margins its section sets -- with `area: [top, bottom]` only on a page whose header
  or footer reaches past its margin and pushes the body in (docx2svg lays the body out
  there; `area` is the room it has), `columns` only where it is drawn in more than one; and
  `height`, `bottom - top` summed over its pages. At most 12 pages listed, the rest counted
  in `extent_more`. A block's own extent: name it as its own range beside the span
  (`range=["p:A..p:C", "p:A", "t:B", "p:C"]`) -- no new field. Python API:
  `DocumentLayout.extent(ids, pages=None)` -> `Extent(page, top, bottom, lines, columns,
  body, area)`.
- **The live view from the shared layout** (R27; `docx_agent.liveview`, an application API,
  not a tool). `view(session, doc, since=token)` (or `view(document)`) -> every page in
  order with the ids of the blocks it draws and its size, the pages whose drawing changed
  since `since` (all on a first call; `stale` with a note, and all, for a token no longer
  kept), a new token. `page_svg(session, doc, page, token, text="text"|"outlines",
  images="external"|"embedded", glyphs=None)` draws one page of the token's version -- even
  after the document moved on -- as `render_svg` draws it, pictures by name
  (`externalise_images`, pptx2svg's names), outlined text in one glyph set. Both read the
  layout the tools made of that version: `view` takes the document's lock for the bytes,
  lets it go while the version is laid out (waiting for a check's layout in progress there),
  and lays out on its own instead when its thread holds the lock already; `page_svg` holds
  no document lock. Changed pages are docx2svg's `changed_pages` for the same versions
  (tested over six kinds of edit).
- `DocumentLayout.blocks_on` maps the body's keys from one listing of the body (each key
  resolved alone listed it again: 0.7 s -> 0.09 s for 79 pages). A layout's pages are drawn
  under its own lock (the fourth in `docx_agent.layout`'s order).
- Measured on a made-up 79-page report, in process: a first view after a check 0.67 s, no
  layout (a third layout of their own: 12.4 s); after one edit and a check, view plus the
  changed page's SVG 0.27 s, no layout, against 1.49 s for docx2svg's layout from the
  previous one, its SVG and the blocks per page.
- Offline tokens: definitions unchanged (0). `check` with a range: +38 for one range over
  two pages (292 in all), +143 for a span and its four blocks (450).

## 0.1.44 -- unreleased

- **`set_language` retags the template's own language** (production round 35, R25;
  `docx_agent.edit.language.own_languages`). `styles="matching"` (still the default) now
  means the styles stating the template's own language, not only the old default's: in the
  attribute the new language is written in (`w:val`, `w:eastAsia` or `w:bidi`; the other two
  are not read), (1) `w:docDefaults`' language, (2) the Normal style's own language (without
  one, the default's), and (3) only when neither states one, the language more than half the
  styles stating one carry, when at least two do (a tie or a single style decides nothing).
  A template made in an English Word with a Dutch default -- Normal, headings, their
  character styles, footer and date styles in `en-US` -- is retagged whole; a style in
  another language (a German quotation style, an Italian character style) stays and is
  named, as are styles based on it. The warnings say which language was taken as the
  template's own and why when it is more than the default. `runs=True` retags runs in any of
  those languages. Runs are still untouched by default.
- `check`'s `punctuation_spacing` `language_mismatch` on a style in the template's own
  language (`style:Normal` of an English template) proposes the document's `set_language`,
  not that style's alone; a style in another language keeps its own fix.
- `word_styles` `set_language`'s summary names the tag written, not the default's other
  attributes.
- Offline tokens: definitions unchanged (0). On a made-up English template with French
  text (characters / 3.5): `set_language`'s reply 307 -> 265 (twelve styles kept became two),
  `check` (layout) before 289 -> 283, after 289 -> 148 (no `language_mismatch` left).

## 0.1.43 -- unreleased

- **The language of an existing document** (production round 35, R24;
  `docx_agent.edit.language`). `Document.set_language("fr-BE")` writes what a new document
  in that language has -- `w:docDefaults`' `w:lang` and the settings' `w:themeFontLang`, in
  the attribute Word writes the language in (`w:val`; `w:eastAsia` for Chinese, Japanese,
  Korean, Yi; `w:bidi` for the complex scripts) -- and the styles whose own language was the
  old default (`styles="matching"`; `"all"`, `"none"` or style names); styles in another
  language and runs' own tags stay (`runs=True` also sets the runs tagged with the old
  default; `default=False` sets the styles named only). One undo step; a no-op says so. The
  tag is checked against the tags Word writes (any case, `_` for `-`, `fr-Latn-BE` read as
  `fr-BE`, with a note); a bare language (`fr`), a region Word does not know (`fr-XX`) or an
  unknown language is refused with the tags that would do. `Document.languages()` says where
  the document states languages. Text written afterwards gets the language's spacing (R21).
  For the model: `word_styles` `set_language` with `language` (and `name` for a style's
  alone). Measured in Word (`tools/language_probe.py`, `tests/observations/language-word.json`):
  the tag and attribute Word writes for each language of its dictionary; how it reads tags;
  setting the Normal style's language writes the Normal style's `w:lang`, all the text's
  writes `w:lang` on every run, the Normal template's writes Normal.dotm only -- none
  rewrites `w:docDefaults`, `w:themeFontLang` or another style's language.
- **`check`'s `punctuation_spacing` no longer offers to delete French spaces** in text tagged
  English, German, Dutch, Spanish, Italian or Portuguese: such a paragraph is an entry of its
  own, `"kind": "language_mismatch"`, with the tag's `source` (`default`, `style:<name>`,
  `run`) and a `fix` that sets the language (`word_styles` `set_language`, French: the
  document's own French tag if it has one, else `fr-FR`); a run's own tag gets a note and no
  fix. French text keeps its `replace_text` fixes.
- Offline tokens: `word_styles`' `set_language` and `language` +56 to every definition
  (14,168 -> 14,224), none to the core (2,871); a reviewer's everything 8,037 -> 8,089.

## 0.1.42 -- unreleased

- **Spacing around punctuation by the text's language** (production round 35, R21;
  `docx_agent.edit.typography`). Text a call writes -- every tool that writes text:
  `word_insert_markdown`, `word_set_text`, `word_insert_text`, `replace_text`, table cells,
  comments, notes, headers and footers, text boxes, content control values -- in a run whose language is
  French gets a no-break space (U+00A0) before `:` `;` `!` `?` and inside `« »`: an ordinary
  space it wrote there becomes U+00A0, a missing one is put in next to what it wrote. Text
  that was there before is not changed; marks between words (`12:30`, `x?y`, URLs), code
  (Markdown code, the code styles), text Word does not proof (`w:noProof`) and field
  results are left alone. The result says how many spaces it wrote. Canadian French gets
  the guillemets only; other French variants take French's rule. `docx_format(typography=False)`
  (`Document.typography`) writes text as given. Measured in Word (`tools/typography_probe.py`,
  `tests/observations/typography-word.json`): French proofing flags a missing space and
  accepts an ordinary one, U+00A0 and U+202F; Word breaks a line before a mark after an
  ordinary space and never after U+00A0 or U+202F; AutoFormat writes U+00A0 inside
  guillemets; a run's language is its own `w:lang`, its styles', `w:docDefaults'` -- not
  `w:themeFontLang`.
- **`check`'s `punctuation_spacing`** (in `layout`; also where the layout fails): per
  paragraph of any story, the places still without the spacing -- `breakable` (an ordinary
  space), `missing` -- and, for English, German, Dutch, Spanish, Italian and Portuguese,
  the spaces their proofing flags (`space_before`, and `space_inside` guillemets for the
  last three; reported, never removed on writing), with `replace_text` fix calls. Scoped
  by `pages` and `range` as the other facts.
- `ooxml-edit>=0.81.0` (was 0.79.0): its shared `check` carries `range` and `copies` and
  its `render` `range` (production round 35, R18/R19), so 0.1.41's scoped checks, scoped
  renders and copies reach the model. The tests use the toolbox's own definitions (no
  longer adding them); offline tokens +229 to the core (2,642 -> 2,871) and to every
  definition (13,939 -> 14,168), a reviewer's core 2,746 and everything 8,037.

## 0.1.41 -- unreleased

- **`check` and `render` on some blocks** (production round 35, R18). `check(range=[...])`
  -- each range any address `word_read` takes: a block, a span `p:A..t:B` (`p:A..` to the
  end), a cell, a section `s:2`, a bookmark; several in one call -- reports the facts about
  those blocks: the layout facts of their paragraphs, tables and drawings, measured on the
  pages they fall on (`smallest_text` of their text only), `validate`'s problems found in
  them (`problems`, with `elsewhere` counting the rest; `docx_agent.validate.problems_in`:
  what one of their elements carries, or what their XML alone shows again), and each
  range's pages (`range: [{"range", "blocks", "pages"}]`). A range adds `layout` to the
  default facts. `render(range=[...])` draws the pages the blocks fall on, as `pages`
  does; on more pages than a call's images, one sheet (said in the warnings). With
  `pages` too, those of them. The layout is the document's shared one, laid out with the
  lock let go where the call may and on its own snapshot where it holds the lock (round
  34's rule; a test runs scoped checks lone and in a `read_batch` at once). A range that
  names nothing is refused with the body's sections as spans (`docx_agent.scope`).
- **Copies against their reference** (R19). `check(copies=[{"blocks", "reference": {"doc",
  "block"}}])`: each copy -- a block or span made from a sample, the reference in this or
  another open document -- compared with its reference block by block
  (`docx_agent.edit.copies`): whether it `follows` (every difference its own), the
  differences with their fix calls and `kind` (`own`, `structure`, `changed_by_copy`,
  `format`), and `example_text`: the copy's paragraphs still holding the reference's own
  sentences (of three words or twenty characters; not its header rows' labels). One
  `word_follow_sample` call per reference block makes every copy that drifted follow
  (`fix`). Each comparison is kept by the digests of both sides' blocks and of each
  document's styles and theme, not by the document's version, so an edit elsewhere finds
  it kept (`kept`, per copy `cached`); 128 per document, least recently used dropped.
  The reply keeps to a budget (20 differences a copy, 100 a reply; the copy's own
  counted, not listed) and says how to read the rest.
- **A comparison reads each style sheet once.** `word_compare_blocks`, `word_follow_sample`
  and the copies above asked the style sheet for a style's name for every paragraph
  compared, each time listing every style: 1.6 s for a copy of 10 blocks, now 0.13 s
  (`compare.styles_read`).
- The tool definitions are ooxml-edit's: `check`'s `range` and `copies` and `render`'s
  `range` reach the model once ooxml-edit's shared definitions carry them; the handlers
  take them now (tests add them to the definitions as ooxml-edit is to).

## 0.1.40 -- unreleased

- **No wait for a layout in progress while holding the document** (production round 34,
  R17). 0.1.38's shared layouts and 0.1.39's unlocked layouts could deadlock: a lone
  `check` laid the document out with its lock let go, then waited to take the lock back
  *before* ending its layout's flight, while a call holding the lock -- a `read_batch`'s
  `word_inspect` or `check`, a batch's `check`, any layout under the lock -- waited for
  that flight. Every other call on the document then queued for the lock. Now:
  - a flight's owner ends it (result or error) before it takes the document's lock back;
  - only a caller that let the document's lock go waits for a layout in progress; a
    caller holding it (and `Document.layout()`, which cannot tell) lays out on its own,
    from the document's last layout.
  The order of the locks and waits is written down in `docx_agent.layout`'s docstring.
  Tests run lone checks beside a `read_batch` of `check` and `word_inspect`, a batch with
  a check between its changes, `word_fields` update and nine callers at once, each joined
  with a deadline (a deadlock fails the test, never hangs the run).

## 0.1.39 -- unreleased

- **No layout under the lock** (production round 33, R16c; ooxml-edit 0.79.0). A `check`
  inside a batch and `word_fields` update laid the document out holding its lock, so
  every other call on it waited.
  - A `check` after a batch's last change now runs once the batch is done, as a check
    alone does: it lets the document go while it lays out (ooxml-edit runs a batch's
    reads after its last change after its undo step). A check *between* a batch's changes
    still holds the document, since it reads the state between them, and says so with
    the way out (`check laid the document out between the batch's changes, holding it:
    ... Put check after the batch's last change (or call it alone)`).
  - `word_fields` update does its work *ahead* of its change (ooxml-edit's `Tool.aheads`):
    every pass and its layout runs on a copy opened from the document's bytes, with the
    lock let go, and the copy's layouts become the document's
    (`docx_agent.layout.twin`/`adopt`, each layout kept under the bytes it is of). The
    update under the lock then writes what the copy wrote and finds each pass's layout
    cached. If another call changed the document meanwhile, the work ahead is done again
    from there (at most twice); after that the update lays out what changed, under the
    lock.
  - A page cross-reference (`insert_cross_reference` with `kind: "page"`) and
    `word_template` `upgrade_to_modern` lay the document out ahead the same way.
  - The work ahead never changes what a call does: anything that fails there is left to
    the call, which meets it again and reports it.
  - The layout engine is taken with the bytes, before the lock is let go: another call
    ending meanwhile pointed the document's converter elsewhere.
  - On the made-up 79-page report (tool layer, worker pool), with a one-paragraph read
    started 0.3 s into each call:
    - batch `[edit, check]`: the document held 3.8-5.9 s -> 0.7-0.8 s, the read waited
      3.5-5.6 s -> 0.3-0.5 s;
    - `word_fields` update after one edit: held 8.9-11.2 s -> 1.9-2.3 s, the read waited
      8.6-10.9 s -> 0 s. The update itself takes about as long as before (9-12 s), since
      it now works on the copy as well.
  - Tool definitions unchanged.

## 0.1.38 -- unreleased

- **Incremental, shared layouts; page-scoped facts** (production round 33, R16). A document
  is laid out from its last layout (docx2svg's `lay_out_docx(previous=...)`: from the page
  an edit reaches until the pages line up again, page for page a layout of the new bytes
  alone), for `check`, `layout_facts`, `update_fields`' passes and the Python API alike
  (`docx_agent.layout.lay_out_bytes`, the tool layer's worker task); never a stale one --
  where docx2svg cannot lay out from it (a style, a section, a header changed...) it lays
  the document out whole. The last layout is kept per document (one, as a pickle: about
  6 MB for a 79-page report) and is the same one the `render` tool keeps, so a check after
  a render of the same state lays nothing out, and the other way round. Callers asking for
  one state while it is laid out wait for that one layout (the lock let go where the call
  may let it go) instead of laying it out again. A layout is now made with docx2svg's
  `keep=True`, which keeps its measurements across the passes a body with page-number
  fields needs (9.1 s against `convert_docx`'s 13.0 s on the report). Page SVGs are drawn from
  the layout when asked for (`render_svg`), not all with it. `check(pages=...)`'s
  `direct_formatting` and `column_fit` work only on the blocks and tables drawn on those
  pages (the same entries as before for them). Less held under the document lock: a
  check's `validate` ran twice (once now), its field facts read every part again per field
  (once now); a long table's paths are listed once, not once per paragraph in it
  (`word_edit_table`'s Markdown, `keep_together`'s rows, the layout's ids, the layout
  facts: they grew with the square of the rows). On a made-up 79-page report (25 tables,
  one of 432 rows; tool layer, worker pool): a check after one edit 18-20 s -> 3-4 s; a
  check after a render of the same state 18 s -> 1.3 s; nine concurrent checks of one
  state 52 s -> 3.9 s (each); a batch with a check 19 s -> 3.6 s; `word_fields` update
  past its 30 s deadline -> 4-8 s; the layout facts, whole and for three pages,
  4.7 s / 0.9 s -> 1.6 s / 0.3 s; `word_edit_table` on the long table 3.6 s -> 1.5-2.2 s.
  Every page's SVG, signature, warning, coverage and layout fact the same as before on
  the 151-document corpus, and an incremental layout the same as a whole one there (278
  layouts from an earlier version). Tool definitions unchanged.

## 0.1.37 -- unreleased

- **`read_batch` in the core: many reads in one call, a reader's too** (production round 32,
  R15; ooxml-edit 0.78.0). `describe`, `word_read` (ranges, views), `word_inspect`,
  `check`, `find_text`, the listing tools... in one call, each answered as
  the call alone, within its own `max_result_chars`; the reply within 96,000 characters,
  what does not fit listed with the call that asks for it. It changes nothing and is the
  `review` role's, so a reader (`roles=["review"]`) has it in its core; a change among its
  ops is refused with the way out (`batch`). The prompt's line on `word_read` says several
  reads go in one `read_batch`; ooxml-edit's shared fragment names it too. Offline tokens:
  the core 2,458 -> 2,642 (about 3,910 counted by the proxy), every definition 13,756 ->
  13,939 (guard 13,940), a reviewer's core (review, resolve, accept) 2,333 -> 2,516 (guard
  2,520) and every definition 7,625 -> 7,808 (guard 7,810). Sent non-strict: the strict set
  is unchanged (6 tools, 23 optional parameters). `ooxml-edit>=0.78.0` (was 0.73.0).

## 0.1.36 -- unreleased

- **Numbered headings in a table of contents** (production round 32, R12): `update_fields`
  writes a heading's list number in its entry, as Word's own update does (measured,
  `tools/toc_numbers_probe.py`, `tests/observations/toc-numbers-word.json`, 27 made-up
  documents): the number (`3`, `3.1`, as the list draws it) in its own Hyperlink run, a tab
  run in the paragraph mark's formatting, then the heading's text; a number followed by a
  space -- or by nothing -- is the number, a space and the text in one run. A tab gets a
  left stop in the entry: the number's end (the line's start plus its width in the entry's
  face) plus 240 twips, moved to the left indent of the first `toc 1` ... `toc 9` style, in
  level order, at or past it (240 twips per level for a style the document lacks), else
  that point itself. Every one of the 27 documents' entries as Word wrote them.
- **The right tab stop next to the style's own** (production round 32, R14): an entry gets
  no right dot stop of its own when its `toc N` style has a tab stop (its own or inherited,
  any alignment or leader), as Word writes it -- no second stop 0.5 pt from the style's.
  A style with none (or one that clears its inherited stop) still gets the column's end less
  10 twips.
- **`not_followed` kinds** (production round 32, R13, the names pptx-agent's
  `ppt_follow_sample` uses): every entry `word_follow_sample` leaves has a `kind`: `own`
  (the copy's own text, lines and list membership), `changed_by_copy` (a style this
  document lacks that Word has no built-in for), `structure` (columns, widths of another
  column count, merges, another kind of block). `report: "actionable"` leaves the `own` ones
  out, counted per copy in `own`; over the reply's budget the `own` ones become counts
  before anything else is cut.

## 0.1.35 -- unreleased

- **Copies follow a revised sample** (production round 31, R8): `Document.follow_sample(sample,
  copies, sample_document=None, preview=False)` and `word_follow_sample` (deferred, in
  `word_style`) make each named copy of a sample table -- or paragraph -- take the sample's
  formatting in one undo step, keeping its own text and values
  (`docx_agent.edit.follow`): the table's properties (style, width, alignment, borders,
  shading, layout, margins, style options; not its alt text), the grid's column widths
  where the column counts agree, each row's and cell's properties from the corresponding
  sample row and cell (as `compare_blocks` pairs them: header rows one to one, the last body
  row the pattern for more), each paired paragraph's properties (not its list membership)
  and its runs' formatting property by property -- the copy's runs with its paragraph's
  usual value take the sample's, a word in its own emphasis keeps it; a paragraph with no
  text gets it on its mark. Never changed: text, rows, columns, merges, lists. The report
  says per copy what changed and `not_followed`: each difference `compare_blocks` still
  finds (less the copy's own row count), with `why` and `fix` calls where a tool makes it;
  20 per copy, 100 per reply, the rest counted (`more`, `left_out`). `preview` reports the
  same and changes nothing. A sample in another open document: styles by name, a built-in
  one added, one Word lacks reported. Tracked: `w:tblPrChange`, `w:tblGridChange`,
  `w:tcPrChange`, `w:pPrChange`, `w:rPrChange` as each edit records them; rows untracked,
  as Word (a warning). Addresses as the other tools take them: a cell or row address or a
  paragraph in a table names its table, an empty copy address and a repeat are ignored with
  a note, the sample itself is a no-op; an unknown one is refused naming the tables there
  with their rows and columns. +260 to every definition (13,459 -> 13,719), none to the core;
  not strict.

## 0.1.34 -- unreleased

- **The table style new tables get** (production round 31, R3), as Word's Table Design >
  Set as Default ("this document only") writes it (measured in Word:
  `feedback-round31/measurements-C.md`): `Styles.set_default(name)` and `word_styles`
  `set_default` write the settings' `w:defaultTableStyle` naming the style -- nothing else:
  not the styles' `w:default`, not the tables there are (Word draws a table with no style of
  its own as before, and reads its default table style from that setting, not from a table
  style's `w:default`). A built-in table style the document lacks is written as Word writes
  it; the same style again is no change, said. `insert_table(style="default")` and
  `insert_markdown`'s tables take it first, then the most used one, then Table Grid.
  `Styles.table_default()` reads it; `word_styles` `list` marks it `"default": true` (and
  its summary names it), `describe` too.
- **A style's tab stops** (R4): `Styles.modify(name, tabs=[{"position", "alignment",
  "leader"}])` (`add` too) and `word_styles` `add`/`modify` `tabs` replace a paragraph style's
  own stops (`[]` removes them), written as Word writes a style's tab stop (`w:val`,
  `w:leader`, `w:pos`, in order of position); `{"position": pt, "alignment": "clear"}`
  clears a stop the style inherits through `based_on` (Word's own clear writes `w:tab
  w:val="clear"`, and Word honours one written so: measured), with a warning when it
  inherits none there. A stop with no `position` is at the text column's end, worked out when
  written: the widest section's width between its margins (a warning names the widths where
  sections differ). Measured: Word draws a right tab past the right margin at the
  paragraph's right edge (the margin less a right indent) and one within the margin where it
  is, so a stop far past any margin would follow the margins from the file alone -- but
  docx2svg draws a stop where it is, past the page, so that form waits for docx2svg.
  `word_styles` `describe` lists a style's own stops. With `set_default`, +168 to every
  definition (word_styles is not strict); the caption element +8 (word_insert_markdown is
  strict: an enum value, so the strict set stays 6 tools, 23 optional parameters).
- **Frequent wrong calls** (R5a-d): `word_delete` with `find` and `target` finds within the
  target (a note says so; with a different `within` too, refused). A Markdown paragraph
  starting `: ` -- or, as Pandoc marks a table's caption, `Table: ` before or after a table
  -- is a caption paragraph in the Caption style (written as Word writes it where missing),
  its marker taken off; `style_map`'s new `caption` element names another style (in a quote,
  a list item or a note it is text; reading shows the paragraph's style on its block as
  before). A cell a table lacks (`word_inspect` `t:X/c1,2`, the cell edits) says the table's
  rows and columns, counted from 0, its merged cells and the positions no cell covers, with
  its cells' ids as the options. `keep_together` on a one-row table is no change with a note
  (`cant_split` keeps a row on one page) instead of a refusal that failed a whole batch.
- **`check`'s `column_fit`** (R6, in `layout`): a body table's column whose widest line uses
  at most 60% of its text width (every paragraph on one line), beside a column with a
  paragraph drawn on 3 or more lines, freeing at least 18 pt: both columns' width, widest
  line and longest word (pt), the wrapping one's lines, every column's suggested width (the
  roomy one its widest line or word, its cell margins and 3 pt; the rest to the wrapping
  one) and the `word_format_table` calls that set them. Thresholds decided, not measured.
- **`numbering_skips_level`'s `first` is gone** (its name in 0.1.32): `para` names the
  paragraph.

## 0.1.33 -- unreleased

- **"Numbering: None" stops a list level a style inherits** (production round 30, W13), as
  Word writes it (measured in Word: `feedback-round30/measurements-X.md`): a style based on
  a style linked to a level numbers at that level too (Word numbers it, 1. a. 2. a.), and
  `Styles.modify(name, numbering=None)` (`{"list": "none"}` in `word_styles`) now stops that
  as well: where the style still numbers through `based_on` after its own link goes, it gets
  `w:numPr` with `w:numId` 0 and no `w:ilvl` (what Word writes for a derived style's
  "Numbering: None"; Word keeps it on saving and draws no number, the paragraphs after it
  counting on). A style that numbers nothing, its own or inherited, is left as it was:
  `changed` false and a warning saying so (the tool's summary too). Linking a style to a
  level warns, like the previous holder's warning, naming each style based on it that numbers
  at the level too, with its paragraph count. `numId` 0 was already no numbering in
  docx2svg and in docx-agent's own numbering (`list_of`, `check`, `numbering_skips_level`,
  a style's list); tests hold it for a style's `w:numId` 0.
- **A list level's positions and what follows its number** (W14), as Word's "Define new
  multilevel list" writes them (measured): `set_list_format(..., number_at=, text_at=,
  follow=, tab_at=)` and `word_lists` `format` with `number_at`, `text_at` (points: the
  number's "Aligned at" and "Text indent at", the level's `w:ind` -- `left` the text,
  `hanging` the difference, `firstLine` where the number is right of the text, `firstLine` 0
  where they are one; the one not given keeps its place), `follow` (`tab`, `space`,
  `nothing`: `w:suff`, none for a tab) and `tab_at` (the level's `num` tab stop, "Add tab
  stop at"). A style linked to the level takes this indent. docx2svg draws every label and
  text where Word's PDF has them (ten cases). +90 to every definition (13,192 -> 13,282),
  none to the core; word_lists is not strict (the strict set: 6 tools, 23 optional
  parameters).
- **`word_styles` `describe` says a paragraph style's list level** (W15): `numbering`
  `{"list", "level", "own"}` and, for a level inherited through `based_on`, `from` (the
  style that holds it); `{"list": "none"}` for a style whose own `w:numId` 0 stops
  numbering; absent for a style that numbers nothing.
- **`numbering_skips_level` names its paragraph `para`** (W15), as the other layout facts
  do; `first`, its name in 0.1.32, stays with the same id for readers of that.

## 0.1.32 -- unreleased

- **A paragraph style linked to a list level** (production round 29, W12), as Word's "Link
  level to style" does it (measured in Word: `feedback-round29/measurements-W.md`).
  `Styles.modify(name, numbering={"list": <numId, or a style in that list>, "level": n})`,
  and `word_styles` `modify` with `numbering` (`{"list": "3" | "Chapter title", "level":
  1}`): the level names the style (`w:pStyle`, the definition's and an instance's override
  of it), the style numbers its paragraphs at that level (its `w:numPr`) with the level's
  indent (its own `w:ind` goes), and the style that held the level before is unlinked -- its
  `w:numPr` and `w:ind` go, so its paragraphs are no longer numbered, which a warning says
  with their count; a style linked to another level of the list moves. `numbering=None`
  (`{"list": "none"}` in the tool) unlinks the style: no level names it, and its
  `w:numPr` (and, where a level was linked, its `w:ind`) goes. A list or level the
  document lacks, a style in no list and a style not of paragraphs are refused before
  anything changes. Formatting and numbering in one call are one undo step. docx2svg draws
  the numbers as Word does (1, 1.1, 1.2, 2, 2.1, 2.1.1). +84 to every definition, none to
  the core; word_styles is not strict (the strict set: 6 tools, 23 optional parameters).
- **`check`'s `numbering_skips_level`** (W12, in `layout`): paragraphs numbered at a list
  level whose label shows a level above that no paragraph is numbered at -- a section
  style's `1.1` with no chapter before it (Word counts the unused level from its start:
  1.1, 1.2) -- with the style, the level and the unused levels (from 0), the label, the
  number the first one shows (where every level above is unused), how many and the first
  one's id. Read from the document, so listed where the layout failed too.
- **A row-limit refusal with no smaller range to offer** (W11): `word_edit_table`'s and
  `word_insert_markdown`'s refusal of a source with more rows than a table takes (or has
  room for) passed `valid_options=None` when the source could not take a row range (one
  row by key, a selection) and failed as `internal`; it is the refusal (`limit`, or
  `refused` for an existing table's room) with its advice and no options.
- Tests only (production round 29, C1; ooxml-edit 0.75.0): the shared edit_chart's `blanks`
  and `null` for a blank point in its values add 49 offline tokens to every definition, and
  nothing to the core, which does not load edit_chart. The token guards in `tests/` rise
  with it. edit_chart is never sent strict, so the strict set is unchanged (23 optional
  parameters). `read` now always says `blanks` (how the chart draws blank points), so
  w3-figures-update's two chart reads were re-recorded with `tools/refresh_goldens.py w3
  --new-keys blanks`: the data less `blanks` hashes as before.

## 0.1.31 -- unreleased

- **A render worker's kept layouts are safe from threads** (free threading, step 1). The
  layouts a worker keeps for the next call (`tools/render.py`, `_RECENT`) were an unlocked
  dict, and two tasks handed the same pickle got the same layout and the same
  `InstalledFonts`, which laying out and drawing write to: in-process threads with the GIL
  off (Python 3.15t) could raise from its eviction or write to one set of fonts at once.
  Every use now holds a lock, and a task takes its layout out until it is done, so a second
  task at the same time reads its own from the pickle; a layout handed as `previous` is not
  put back, since the new layout goes on with its fonts and measurements. A warm render (the
  layout held) costs what it did; copying the fonts per task instead would have added 10 to
  90 ms a call. New `tests/test_threads.py`; a thread note in
  [docs/api-tour.md](docs/api-tour.md). New `.github/workflows/freethreading.yml`: the suite
  on Python 3.15t, Linux and macOS, with lxml 7 (a pre-release, in that workflow only), the
  GIL off and `RuntimeWarning` an error, after checking that importing the package and its
  dependencies leaves the GIL off; not a required check yet.

## 0.1.30 -- unreleased

- **Every place-taking parameter reads the same ids** (production round 28, W9). One
  resolver (`docx_agent/edit/addresses.py`) behind every `target`, `range`, `within`,
  `targets`, `blocks`, `at`, `after`/`before` and `section`: a cell id (`t:X/c1,1`), a row
  (`tr:`, `t:X/r1`), a section (`s:2`, `s:body`), a bookmark (`bm:Name` or its plain name), a
  story, a text range and a span are read the same everywhere they make sense
  (ROADMAP.md, "One resolver for every place", has the table). `word_inspect` on a cell
  inspects the cell: its paragraphs, and `cell` with its id, table, row, column and the
  properties it states. `word_read` reads a cell's blocks, a row as its table with that row,
  a bookmark's or range's blocks. Scopes (`find_text`/`replace_text` `range`, every `within`,
  `word_format` and `word_lists` `targets`, `word_changes` `within`) take cells, rows,
  sections and bookmarks; text targets and the `at` of `word_fields`, `word_notes`,
  `word_drawings` and the content-control tool take a paragraph (its text), a cell (its paragraphs'
  text) and a bookmark as well as a range; a `section` takes any id in the body (its
  section). **Open spans:** `p:A..` runs from `p:A` to the end of its container (the body,
  or the cell it is in), `..t:B` from the start; refs at either end (`$a..$b`, `$a..`). A
  malformed span (`p:A...p:B`, `..`, three ends) is refused with the syntax, never as an empty
  id; a cell, row, span, section, bookmark, story or text range where one block is wanted, and a
  paragraph in a table given as a table, is `invalid_arguments` with the ids that would do in
  `valid_options`. Library: `AddressError` (a `KeyError`), `Document.range` takes a
  paragraph, cell, bookmark, hyperlink or run id, `section_of` any id in the body, `get` a
  bookmark's plain name. Calls that worked do what they did (but a reversed span, below); refusals that change: a cell,
  row, span, section, bookmark or text range where a paragraph or table is wanted was
  `not_found` ("no paragraph or table ..."), now `invalid_arguments` naming what it is.
- **`word_set_text` writes each `\n` as a paragraph** (W10). A `\n` in the text, refused
  before, now starts a new paragraph after the target (`Document.set_text_paragraphs`);
  `\v` stays a line break. No parameter: what was refused now works. The first line
  rewrites the target as before (its formatting kept); each new paragraph takes the target's
  paragraph properties -- style, alignment, spacing, indents, keeps, list membership --
  without a section break or a revision record, and its last text run's formatting, as
  Enter at the end of the paragraph and `insert_paragraph` after it do. A cell target whose
  text has a `\n` gets the lines as its paragraphs (its others go, as `word_edit_table`
  `set_cells` writes them); without one, its first paragraph is rewritten as before. With
  `items`, each target is split on its own. A repeat changes nothing; a paragraph that ends
  a section is refused (the new paragraphs would start the next one). Tracked like any
  insertion; one undo step.
- **A reversed span is refused everywhere alike.** `word_read`'s `range` and
  `word_insert_markdown`'s `replace:` read `p:B..p:A` (its last end before its first) the
  other way round; now they refuse it as `word_delete` and `word_move` do (`'p:B..p:A' ends
  before it starts`).
- **Tool definitions.** `word_set_text`'s `text` says a `\n` starts a paragraph (+14) and
  `word_read`'s `range` names a cell and an open span (+4): the core 2,440 -> 2,458
  estimated (about 3,638 counted by the proxy); every definition, with `word_inspect`'s
  `target` (+12), 13,028 -> 13,059. The strict set is unchanged: 6 tools, 23 optional
  parameters.

## 0.1.29 -- unreleased

- **A batch of Word ops costs about the same per op at any document size** (production
  round 28, W8: 31 tables, 124 `word_format_table` / `word_edit_table` ops took 122 s, three
  ops in four not run). Measured on made-up 23- and 24-page reports with 12 and 31 tables
  (`feedback-round28/timings-R.md`): what each op repeated over the whole document is done
  once per batch, or only for what it reads:
  - `word_format_table` `keep_together: true` lays the document out for its warning (a table
    taller than a page) once the document is as the call leaves it -- in a batch after the
    last op, one layout for the batch, where each op laid it out (ooxml-edit 0.73.0's
    `Call.defer`). The warning keeps its place among the batch's warnings. **Behaviour
    change, by decision:** in a batch it describes the document after the batch, not after
    that op -- the two differ only where a later op of the batch changes that table's height
    or place, and the state after the batch is the one the caller goes on with. A call alone
    is as before.
  - `word_edit_table` returns its table as Markdown from the table read alone
    (`Reader.block`): the blocks before it only have their list items counted (a list item
    in a cell numbers on from the body's list as before), the blocks after it are not read.
    `Document.to_markdown(<table or cell id>)` the same.
  - The effective formatting (`paragraph.effective`, the Markdown reader's emphasis, a
    table's row keeps) finds docx2svg's paragraph of the one asked by its path, checked by
    docx2svg's own `resolve_path`, instead of resolving every paragraph's path after every
    edit (work that grew with the square of the document); a paragraph not found so maps
    them all, as before.
  - The id index, the drawings without ids, the ids in use and the section breaks are found
    by lxml's walk or XPath, in C, not by a Python walk over every element.
  Every result, warning and byte is the one before: a golden-style test runs a mixed batch
  and each of its ops alone with all of this off and on, and the walks are compared with
  the old ones on every fixture.
- **A batch past its deadline says what was not run** (ooxml-edit 0.73.0): how many ops,
  the first and last, and a batch size that would have fitted at the rate the ops ran
  (`data.not_run`), in the summary too.
- Requires ooxml-edit 0.73.0.

## 0.1.28 -- unreleased

- **Asking for what is so already succeeds** (production round 27, W7). `word_format_table`
  `keep_together: false` on a table not kept together (one row, too) and `keep_with_next:
  false` where the last row does not keep were refused; now they change nothing, the summary
  is `No change to <table>`, `changed` is empty and a warning says why (`t:X was not kept
  together`, `t:X's last row did not keep with the next`); with another property in the call,
  that is set and the warning stays. A table its rows' style keeps together keeps its round-25
  warning; `keep_with_next: true` without `keep_together` stays refused. The library's
  `set_keep_together(..., False)` and `set_table_keep_with_next(..., False)` return the same
  unchanged `EditResult` with the warning instead of raising `EditError`. On a table not
  kept together whose last row keeps with the next on its own, `keep_with_next: false` (with
  or without `keep_together: false`) releases that row, the warning saying so (`t:X was not
  kept together: its last row's keep with the next is released`).
- **The same for the like refusals elsewhere.** `remove_from_list` on a paragraph in no list
  (`word_lists` `remove`): no change and a warning, where `EditError` stopped the whole call
  at the first such paragraph; the tool now takes the items in a span out of their lists and
  names the others in one warning. `inline_drawing` on a drawing in the line and
  `float_drawing` on a floating one (`word_drawings` `inline`, `float`): no change and a
  warning; floating one with settings sets those (as `set_drawing`), where it stands.
  `word_headers_footers` `remove` or `link` where the section has no such header or footer
  of its own, and `unlink` where it has one, changed nothing already but said `Removed...`;
  now the summary and a warning say no change. `add_bookmark` (`word_links`) under a name
  already marking exactly that text: no change and a warning (`bm:X marks this text
  already`); the name elsewhere stays refused. Refusals that guard against a mistake stay
  (a wrong target kind, a missing name, a one-row table kept together, a level or restart for
  a paragraph in no list, an inline shape). Tool definitions unchanged.

## 0.1.27 -- unreleased

- **`word_compare_blocks` pairs a cell's paragraphs by an alignment** (production round 26,
  W6). A cell's paragraph *k* was compared with the sample cell's paragraph *k* (or its
  last), so a copy whose cell lacked the sample's label line had its body line restyled as
  the label. Now the cell's paragraphs and the sample cell's are aligned in order by style
  and text (case and white space ignored): pairs whose texts are the same or 0.8 alike
  (`TEXT_SIMILARITY`, difflib's ratio) first, then pairs of the same style; two paragraphs
  matching neither way never pair. A sample paragraph left unpaired is a
  `missing_paragraph` (the cell; `reference` its `paragraph_style`, the start of its `text`,
  its `index`), a copy paragraph left unpaired an `extra_paragraph` (the paragraph; `value`
  its style and text), and where the counts differ the cell's `paragraphs` differ (`value`
  the copy's count, `reference` the sample's); none has a fix. A copy paragraph after a
  paired one, in that pair's sample style, repeats it (a sample line is the pattern for like
  lines after it, as the last body row is for more rows). Equal counts pair by position as
  before unless the alignment crosses a pair matching by text (reordered lines: missing and
  extra, no style fix). So a style fix rests on matching text, or on position where the
  counts are equal. Tool definitions unchanged.

## 0.1.26 -- unreleased

- **A table kept together and with the next block** (production round 25, W5).
  `word_format_table` `keep_with_next: true` with `keep_together: true` (scope `table`) keeps
  the last row with the next as well -- `w:keepNext` on its deciding paragraph, directly only
  where its styles do not keep it -- so a table and the box after it go to the next page
  together. On a table already kept together, `keep_with_next` alone keeps or releases the
  last row; on a table not kept together it is refused (a last row that keeps alone takes
  only itself to the next page with the block after it, the rest left behind: measured),
  as is `keep_together: false` with `keep_with_next: true`. `keep_together: false` removes
  the last row's keep with the others. A paragraph between that does not keep with the
  next lets the second table start a page alone (measured): the call warns and names it.
  `table_properties` gains `keep_with_next`; `describe` says `keep_with_next: true` beside
  `keep_together: true`. A table kept together is now one whose every row but the last
  keeps, the last too or not -- so a label style that keeps every row is reported as kept
  together `with_next` (it is, in Word), and `keep_together: false` on it warns that the
  style still keeps the rows.
- **check's `layout.settings`** (W5): the tables kept together moved from
  `layout.keep_together` to `layout.settings.keep_together` -- what the document is set to
  do, not facts to act on; a summary counts none of it. Entries gain `with_next: true`. A
  table kept together taller than a page keeps `taller_than_page` there and is also listed
  once in `keep_with_next_at_foot` (its first split, `taller_than_page: true`), so it stays
  among the facts to look at. `keep_with_next_at_foot` also reports a table whose last row
  keeps with the next, drawn last on its page with the next block on a later page (a chain
  of keeps longer than a page, broken there: `{"table", "row", "page", "next", "next_page"}`).
  Measured in Word for Mac 16.106 (`feedback-round25/probe-M/w5.py`, 37 cases): docx2svg
  places every one as Word does.

## 0.1.25 -- unreleased

- **Keep lines together** (production round 25, W4). `word_format` `keep_lines` (Word's
  "Keep lines together", `w:keepLines`; the Python API's `keep_together`, which the tool
  also reads as `keep_lines`, saying so) sets it on or off, and `clear: ["keep_lines"]`
  takes it back to the style's. check's `direct_formatting` reports a direct `w:keepLines`
  that differs from the styles' as `keep_lines`, as it does `keep_with_next`, and its fix
  clears it; `word_styles` describe and `word_compare_blocks` name it too. The tools say
  `keep_lines` for a paragraph everywhere, since a table's `keep_together` (`word_format_table`,
  check's fact) is another thing: `word_inspect`'s `effective` and `word_design_facts`' looks
  said `keep_together` and now say `keep_lines` (mapped at the tool layer; the Python API,
  `Document.state()`, `design_facts()` and `Paragraph.keep_together`, keeps its names). docx2svg already paginates by it (a paragraph so
  kept that does not fit at a page's foot moves whole); a made-up probe in Word for Mac
  16.106 drew all 7 cases as docx2svg does (`feedback-round25/probe-L/keep.py`): at a
  page's foot a paragraph splits, kept it moves whole, a style's keep released directly
  splits, a keep-with-next paragraph before it moves with it, and one taller than a page
  starts the next page and breaks where that is full.

## 0.1.24 -- unreleased

- **check's kept rows by Word's rule** (production round 25, W1). `keep_with_next_at_foot`'s
  table entries asked every paragraph of a row to keep with the next; Word keeps a row by
  the first paragraph of its first cell (a nested table first in that cell: its first
  paragraph), measured in round 24. The fact now asks docx2svg's rule
  (`docx2svg.table.row_keeps_with_next`), the one its layout paginates by, so a table whose
  first column alone keeps (a label style) and runs longer than a page is reported.
- **A table kept together** (W2). `word_format_table` `keep_together: true` (scope `table`)
  keeps every row but the last with the next -- `w:keepNext` on each row's deciding
  paragraph, only where its styles do not keep it (a direct release of a style's keep is
  removed) -- and releases the last row (`w:keepNext w:val="0"` only where its style keeps
  it), so the table goes to the next page whole and does not take the block after it along.
  `false` removes what it writes and only that, recognised by the rows' keeps -- on a table so
  kept, each deciding paragraph's direct keep that differs from its styles'. Measured in
  Word (11 cases, all as docx2svg draws them): a table that does not fit moves whole; a
  table whose label rows chained it to a heading and the next table now stays and the next
  one moves; a table longer than a page starts the next page and breaks where it is full
  (with or without a header row). check reports such a table as `keep_together`
  (`{"table", "pages", "direct"}`), the keeps and the release are not `direct_formatting`
  and no fix clears them; `table_properties()["keep_together"]`, and `describe`'s tables
  say `keep_together: true`. `Document.set_keep_together(table, on)`. One row: refused.
  A table kept together that is taller than a page is still kept so (Word starts it on a
  new page and breaks it where that is full): the result warns "taller than a page", decided
  from the layout after the edit (a kept-together table still drawn on more than one page;
  where the document cannot be laid out to it, the warning says that is not known), and
  check marks its `keep_together` entry `taller_than_page: true` instead of listing a
  `keep_with_next_at_foot` split after each kept row of it.
- **`past_margins` to the last character** (W3). A table's lines are measured from their
  first to their last character that is not a space: a table as wide as the column with no
  cell margins reported its lines' last spaces (0.8-1 pt past the edge). Measured in Word
  (`feedback-round25/measurements-J.md`, 20 characters at 9 widths each): only spaces hang
  past a cell's edge; punctuation, quotes, dashes and brackets need their whole advance
  inside, as docx2svg breaks them (180 of 180 as Word).
- **The render workers share one font scan** (R1). The first worker to start scans the font
  folders (`docx2svg.scan_fonts`, each file opened once) and saves the scan in a folder of
  the user's own in the temporary folder; the workers starting with it wait for it (a file
  lock) and every later worker takes it to `docx2svg.warm(scan=...)`, which reads only the
  files changed or added since (and saves the scan again), so a changed font folder is
  still seen. Renders are the same bytes with and without it. Needs docx2svg 0.11.1.

## 0.1.23 -- unreleased

- **A table without a header row** (production round 24, W2). Measured in Word: a table
  style's first-row formatting follows `w:tblLook`'s `w:firstRow` (the attribute where it is
  written, else its bit in `w:val`, and on for a table with no `w:tblLook`), never a row's
  `w:tblHeader`, which only repeats the row; Word's "Header Row" off writes `w:val` 0480 with
  `w:firstRow="0"`. Markdown whose header row is empty (`| | |`) is a table with no header
  row: no `w:tblHeader`, the first-row look off, every row a body row; the reader writes such
  a table back with an empty header row, so it round-trips. `word_format_table` takes `look`,
  the style options on by Table Design's names (`header_row`, `first_column`,
  `banded_rows`, `total_row`, `last_column`, `banded_columns`; the rest off), and
  `cant_split` on a row (`scope: "row"`) or every row (`scope: "table"`).
  `table_properties()["look"]` of a table with no `w:tblLook` is the default look (header
  row, first column, banded rows), as Word and docx2svg draw it, no longer all off.
- **Tables back to back stay two tables.** Markdown with two tables in a row wrote them
  adjacent, and Word joins adjacent tables into one (measured: the second's rows drew as rows
  of the first, its own look gone). An empty paragraph in the body's paragraph style (the
  mapped `paragraph` style, else the default) now goes between them, as `insert_table` keeps
  one -- also where an inserted table would touch a table already there. Measured: Word
  keeps the tables apart, each with its own look; docx2svg draws them alike. The separator
  reads back as nothing (an `empty` id comment with ids), so the Markdown round-trips to one
  separator, not two.
- **check's `keep_with_next_at_foot`** (W3): a keep-with-next paragraph whose next block
  starts a new page anyway -- a page break before it (its style's or its own), a page break
  at its start or at the end of the paragraph, a section break that starts a new page -- is
  no longer reported; a table split after a row whose paragraphs all keep with the next is
  (`{"table", "row", "page", "next_row", "next_page"}`): Word keeps such rows with the next.
  Read from docx2svg's layout, as the rest.
- **check's `header_not_repeated`** (W4): `fix` (`header_rows: 1`) only where the first row
  looks like a header -- the table style's first-row formatting applies to it, or all its
  text is bold, or each of its cells has a fill, unlike the second row -- named in
  `header_look`. A two-column table whose first row looks like the rest (labels and values)
  is not reported; another such table gets the call as `fix_if_header`.
- **Shading on styles** (W6): `styles.add(..., shading=...)` and `styles.modify`, and
  `word_styles` `add`/`modify` `shading`: `RRGGBB`, a theme colour, `"accent1 lighter
  80%"` / `"accent2 darker 25%"` (or `{"theme_color", "tint" | "shade"}`), `none` to remove;
  a paragraph style's behind its paragraphs (`w:pPr`), a character style's behind its text
  (`w:rPr`). Written as Word writes it (measured: Word's own theme shading on a style, and
  what Word saves): `w:shd w:val="clear" w:color="auto"`, `w:fill` the colour drawn and
  `w:themeFill` with `w:themeFillTint` or `w:themeFillShade`. `describe` reports it.
- **A restarted style-numbered item keeps its style's indent** (W7). Direct numbering takes
  the list level's indent, so where the style's differs, the restart's instance carries the
  whole level with the style's indent and the restart number as its start beside the
  `w:startOverride` (measured: Word draws the item at the style's indent, keeps the form on
  saving, and the items after it count on from it; with a level in the override Word counts
  from the level's start, and a level without the `w:startOverride` does not restart).
  `word_lists` `restart` and Markdown lists that restart (a list starting at 4, a later list
  of one insertion) alike; the warning about the level's indent is gone with the cause.
  docx2svg draws every form as Word does.
- Tool definitions, offline: every definition 12,824 -> 12,944 (guard 12,945), the core
  unchanged (2,440); a reviewer's all 7,281 -> 7,310 (guard 7,315). The strict set is
  unchanged: 6 tools, 23 optional parameters.

## 0.1.22 -- unreleased

- **A Word toolbox is sent the shared tools with a document's parameters only**
  (production round 23, V3; ooxml-edit 0.70.0, `Tool.kind_fields` and `kind_values`):
  `check` without a deck's `slides`, `boxes`, `spacing` and `contrast`, its `include`
  offering `validate`, `reflow`, `fields`, `layout` and `app` (not a deck's `fit`,
  `collisions`, `facts`, `design`, which this handler refuses), its default described for a
  document; `find_text`, `replace_text` and `render` without `slides`; `stories` offering
  `body` and `all` (a deck's `layouts` and `masters` were read as the body); `undo` without
  a deck's or workbook's `scope` (a document undoes document-wide, and still refuses it).
  `contrast`
  could apply to Word text (its colour against shading or a page colour), but nothing here
  measures it and the handler refuses it, so it is left out until it is measured. A call
  that still passes one is answered as before: `boxes`, `spacing` and `contrast` refused
  with `<name> is for decks; for a document use include`, `slides` refused by find and
  replace and read as `pages` (with a warning) by render and check. A toolbox with
  pptx-agent's tools too still sends all of them. Offline, from 0.1.21: the core 2,820 ->
  2,440, every definition 13,204 -> 12,824 (guard 12,825); a reviewer's core 2,612 -> 2,328
  (guard 2,330), all 7,564 -> 7,281 (guard 7,285). `replace_text` is strict and loses `slides`:
  6 tools, 24 -> 23 optional parameters.
- **`block_of(session, doc, id)` and `blocks_between(session, doc, a, b)`** (production
  round 23, V5): `docx_agent.tools.block_of` and `blocks_between` take the application's
  session and a document id outside a call -- each `$name` resolved by ooxml-edit 0.70.0's
  `Session.resolve_ref`, the document read under its lock -- beside a handler's
  `(call, ...)` forms, one implementation for both. An unknown ref or document is
  `not_found`; a document of another kind `invalid_arguments`. `session.refs(doc)` lists a
  document's refs. Requires ooxml-edit 0.70.0.

## 0.1.21 -- unreleased

- **Markdown lists in a style that numbers itself take its numbering** (production round 23,
  V1). Where the style a list maps to carries `w:numPr` -- its own or through `basedOn` -- at
  the list's level, `insert_markdown` writes no `w:numPr` and no indent: the style's
  numbering and indent apply, and the items count on from the style's earlier items, across
  calls and the paragraphs between, as Word numbers them (measured: 1, 2, a paragraph in
  another style, 3). A template's List Number 2 tied to level 1 of List Number's definition
  nests so; Word's own List Number 2, a list of its own at level 0, keeps direct numbering
  at level 1, as does a style with `numId` 0 or one whose numbering level is tied
  (`w:pStyle`) to another style (Word draws no number for it: measured). A list starting at
  another number, or a later list of the same insertion, restarts on its first item alone,
  Word's form. `word_lists` `restart` on an item its style numbers gives that item alone an
  instance over the same definition with a `w:startOverride` (what Word writes; the items
  after it count on from it), with a warning when the level's indent differs from the
  style's; `continue` on items with direct numbering that their style numbers too drops
  their `w:numPr`, or says exactly that when there is nothing earlier to continue. The
  Markdown reader reads Word's restart form as one list. `numbering.style_list(document,
  style_id)` is the rule.
- **A block-level content control is a block** (V2): `delete_block`, `move_block`,
  `move_blocks`, `copy_blocks` (and `at` positions, `word_delete`, `word_move`,
  `word_copy_from`) take its `cc:` id and act on the control with its content, as on a
  table. A control locked against deletion or editing (`w:lock`) is refused with the lock
  named, as is one holding a section break; tracked, a move is untracked and a deletion
  deletes the content as tracked text (Word has no revision for a control), with a warning.
  `blocks()` marks such a control `movable`; a copy's `blocks` and `copied` name the new
  control. An inline control is refused, with a pointer to `remove_control`.
- **Sections by number** (V4): `s:<n>` (from 1) names a section wherever a section id is
  taken -- `word_read` and `word_inspect` (the same resolver: the section's blocks),
  `word_sections`, `word_headers_footers`, `block_of`; `s:body` reads the body of a document
  with no body-level `w:sectPr` too. A number past the last says how many there are.
  `word_read`'s `range` says so: core +4 tokens (2,816 -> 2,820), every definition +10 with
  `word_delete`'s `cc:` (13,194 -> 13,204, guard 13,205); the strict set is unchanged.
- **`Style.outline_level`** (V6): a paragraph style's outline level, 1-9, by the rule
  `blocks()` uses for a paragraph that states none (built-in heading N is N; else
  `w:outlineLvl` through `basedOn`), `None` for body text and other kinds; one function,
  `styles.style_outline_level`, now serves both.

## 0.1.20 -- unreleased

- **Markdown column alignment through styles** (production round 22, Q3): `insert_markdown`'s
  `style_map` (and `word_insert_markdown`'s, and a table from `from`) takes
  `table_cell_center` and `table_cell_right`. A cell of a column aligned `:-:` or `-:`
  takes the style named for it and no direct `w:jc`, so `check` reports no direct
  formatting there; with no style named, the direct `w:jc` stays as before and the result's
  warning names the role that would avoid it. Left and unaligned columns are unchanged; no
  default names either role. Every tool definition +11 tokens (13,183 -> 13,194, guard
  13,195), the core unchanged.
- **`Document.block_of(id)` and `Document.blocks_between(a, b)`** (production round 22, U1):
  the top-level body block holding any id the library takes -- a nested paragraph (cell,
  nested table, text box, content control), range, run, table, row, cell, drawing (a
  group's member too), hyperlink, field, revision, content control, a note (the block of
  its reference), a comment (the block its range starts in), a bookmark (`bm:<name>` or the
  name: its start), a section (its break's paragraph) -- or `None` outside the body (a
  header's paragraph, a note's own text, `s:body`); an unknown id is a `KeyError`. And the
  inclusive span of top-level blocks between two such ids, through `_blocks_of`, so a
  reversed span is the block tools' `EditError`. Refs (`$name`) live in the tools' session:
  `docx_agent.tools.block_of(call, id)` and `blocks_between(call, a, b)` resolve them first.

## 0.1.19 -- unreleased

- **A table of contents' `\t` names built-in styles in the document's language too**
  (production round 21, D1). Word compares `\t`'s names with its own display names --
  Dutch Word lists a `\t "Kop 2;1"` heading and not a `\t "Heading 2;1"` one -- while the
  styles part stores built-in styles under their English names. A name is now taken as a
  stored name or alias, then as the built-in style the document's language shows under it,
  then as English's (`ooxml_common.stylenames.find_style`, Word's display names measured
  in English, Dutch, French, German, Spanish and Italian). The document's language is
  `Document.locale`'s, else the settings' `w:themeFontLang`, else `w:docDefaults`' `w:lang`.
  Without a locale the list is split on the separator Word uses in that language (`;` for
  the five, `,` in English and in a language not measured). Lane B's three cases that were
  expected failures pass: "Kop 2" as Dutch Word, and "Heading 2" in a Dutch document as
  English Word lists it (Dutch Word lists nothing there: the Word that wrote a field cannot
  be known, so both are taken).
- **`STYLEREF` names read as `\t`'s** (with docx2svg 0.10): `update_fields` looks a
  `STYLEREF`'s style up in the same language -- the document's locale, else its
  `w:themeFontLang` / default `w:lang` -- and in English, untrimmed as Word reads it, so
  `STYLEREF "Kop 1"` in a Dutch document stores the heading's text where the English Word
  measured stored its error (`tests/test_styleref_update.py`, `DOCUMENT_LANGUAGE`).
- **Theme colours with a tint or shade are Word's to the level** (production round 21, D2):
  `word_design_facts`' theme colours come from `ooxml_common.themetint.word_theme_tint`,
  Windows' integer HLS on a scale of 1530, which draws all 27 swatches of T7 (and 559 more)
  as Word does; three were a level off. Needs ooxml-common 0.34.0.

## 0.1.18 -- unreleased

- **`update_fields` writes `STYLEREF` results** (production round 21, T2): the text docx2svg
  draws for the field (its 0.9.0) -- in the body, the last text of the style before the
  field, else the first after it; in a header or footer, the text on **the first page that
  shows it**. Measured (`tools/styleref_probe.py`, `tests/observations/styleref-word.json`,
  nine made-up documents updated and saved by Word): Word stores the body's values so, and
  a header's from the pages its window drew (page 2's for a header shown on pages 1 and 2;
  for a header not drawn yet, neither the first page's nor page 2's) -- not knowable from the
  file, so the first page that shows it is written. The paragraph number switches (`\n`,
  `\r`, `\w`) and what docx2svg does not compute are left as they were and listed in
  `unknown`. The live view (`render`, `layout`) shows each page's text through docx2svg.

## 0.1.17

- **`replace_text` and `find_text` take a span** (production round 21, T3): `range`
  `p:A..t:B` is the blocks from A to B inclusive, their tables' cells too, resolved by the
  block tools' own resolver, with their errors for a reversed (`refused`) or unknown
  (`not_found`) span; `expect` counts over the whole span. `word_insert_text`'s and
  `word_delete`'s `within` take one the same way. Definitions unchanged.
- **Cells take their style as it is, and a style that does not fit a cell is named**
  (round 21, T4): `word_insert_markdown` writes no direct indent on a cell paragraph (it
  wrote none on main either: the report did not reproduce; the only direct paragraph
  property it writes there is a Markdown column alignment's `w:jc`). Where the `table_cell`
  style's effective indents run the text past the cell's edge (an indent more negative
  than the cell margin: Word draws the text past it, into the next cell, measured; docx2svg
  the same) or leave it no width, the result warns once per table and style, naming the
  style, the indent and the style it comes from. `check`'s `direct_formatting` leaves out
  the footnote and endnote separators' paragraphs (Word's own spacing; not content), so
  Markdown with every style role mapped checks clean.
- **A table as wide as the body's lines** (round 21, T5): `word_format_table` `width_of`
  `"body"` takes `width_percent` (default 100) of the lines of the paragraph around the
  table (the text width less its effective left and right indents,
  `Document.body_lines(table)`), stored as a width in points with the table's indent on the
  lines' left edge (centre and right placed by the indent), the columns' and cells' widths
  shared to it. Word draws its borders on the lines' edges, as it draws a text-width table's
  on the margins, and keeps it when it saves (measured; docx2svg draws it identically).
  `check`'s `past_margins` leaves out a table's side that stays within the body's lines
  (a negative indent's reach), and reports one reaching further as before. Tool
  definitions: +31 estimated tokens over every definition (13,152 -> 13,183, after T7's), none in the
  core; word_format_table is not strict.
## 0.1.16 -- unreleased

- **A table of contents lists what Word lists for `\o`, `\t` and `\u`** (production round
  21, T1): `update_fields` (and `word_fields`' update) rebuilt every table of contents
  from every outline-level paragraph, `\t` ignored -- a `TOC \h \z \t "Section title,1"`
  listed the body's Heading 2s as well. The entries are now chosen by Word's rules,
  measured on 51 made-up documents updated by Word (Dutch and English;
  `tools/toc_probe.py`, `tests/observations/toc-word.json`, the `fields` module
  docstring): `\o "a-b"` the paragraphs whose *style's* outline level is in the range
  (built-in `heading N` styles are level N whatever their definition says; a paragraph's
  own `w:outlineLvl` is not read); `\t` the paragraphs in each named style at its level,
  before `\o`'s; `\u` the paragraph's own level before its style's, and with `\u` a
  paragraph with none is never listed; neither `\o` nor `\t` is `\o "1-9"`; empty
  paragraphs never. `\t`'s list is split on the document's locale's list separator
  (`Document.locale`, en-US's `,` by default): Dutch Word takes `"Section title,1"` as one
  style name. `docx_agent.edit.fields.toc_options` reads an instruction as Word does.
  Not modelled: Word compares `\t`'s names with its own UI language's display names (Dutch
  Word: "Kop 2"); the styles part's names are compared, which are English Word's.
- **`Document.blocks()`** (T6): the body's top-level blocks in order, one dict each --
  `id`, `kind` (`paragraph`, `table`, `control`, `custom_xml`), `style` (display name),
  `level` (the outline level 1-9 a table of contents reads: `\u`'s, which for a paragraph
  stating none is `\o`'s), `section_break`, `movable` (`move_blocks` takes it). And
  `Document.outline_level(id)`. `word_describe`'s heading tree and `word_design_facts`'
  patterns read it, so their headings are now Word's outline levels: a built-in heading
  style is its level even where a paragraph states another; a body-text paragraph
  (`w:outlineLvl` 9) in a style with a level is not a heading.
- **`word_design_facts` reports every declared style** (T7): `include: ["declared_styles"]`
  (not in the default) lists every paragraph, character and table style, used or not
  (`used`), with its `basedOn` chain and its look after inheritance (what differs from the
  default paragraph style's, that style given whole), a table style its conditional
  formats (`parts`) and each place's fill, borders and text -- the resolution the styles in
  use go through. Paged by size (`cursor`, `next_cursor`): a template of 164 styles (100 of
  them table styles) is 152,000 characters of facts, about 7 pages at the default limit.
  **Colours are what Word draws**: a theme colour with its tint or shade
  (`w:themeColor`/`w:themeTint`/`w:themeShade`, `w:themeFill`...) is resolved to RGB --
  measured: Word draws the theme colour, not the `w:val` beside it, and the tint or shade
  is the HLS luminance's (ooxml-common's `lumMod`/`lumOff`, channels rounded down; 24 of
  27 swatches exact, 3 one level off; `tools/theme_tint_probe.py`,
  `tests/observations/theme-tints-word.json`) -- with `theme_color`, `theme_fill` (and in
  a border's text) naming it. This applies to the styles in use and table styles too, and
  paragraph shading and borders now appear in a style's look. word_design_facts' definition
  grows 42 offline tokens (every definition 13,110 -> 13,152, the guard 13,155; the core
  unchanged; a reviewer's largest 7,519 -> 7,560); it is not strict.

## 0.1.15 -- unreleased

- **Why a refresh was slow** (production round 20, S2): where the render worker lays a
  version out whole although it was handed the layout of the version before, `render`'s
  result says why in `data.relaid` -- `reason` (docx2svg's `relayout.FALLBACKS`: `styles`,
  `sections`, `fields-open`...), `at` (the block it names, by the id the Word tools take: the
  block in the document now, or `p:<paraId>` of one the edit deleted), `field` (the
  instruction of a field an edited block opens and another closes: the contents' `TOC`) and
  `part` (the part that changed: `word/styles.xml`). Nothing is added where only what the
  edit reaches was laid out. The worker's facts carry docx2svg's cause as it is
  (`relaid_cause`); `docx_agent.layout.relaid_facts` maps it. With docx2svg 0.8.0 a document
  with a table of contents, `PAGEREF`, `PAGE`, `SEQ` or `REF` in its body is laid out from
  the edit too (S1), where 0.7.0 laid it out whole (`relaid: "page-fields"`). Tool
  definitions unchanged. docx2svg's floor is raised to 0.8.0.

## 0.1.14 -- unreleased

- **The render worker lays out again only what an edit reaches** (production round 19, R1):
  `render` keeps the latest layout on the document (as before) and, when the document has
  changed since, hands it to its worker as the layout of an earlier version
  (`("previous", laid_out)` as the task's `state`); the worker lays the new bytes out from it
  (docx2svg 0.7.0's `lay_out_docx(previous=...)`: from the page the first changed block is
  on until the pages line up again), the pages byte for byte those of a layout of the bytes
  alone. The pages an edit left as they were then key to the images the store holds and are
  not drawn again, as before; the worker's facts say which pages changed (`changed`) and why
  the whole document was laid out again where it was (`relaid`). The first edit of a
  document stamps an id on every paragraph, which docx2svg measures nothing again for. A
  different font folder or locale lays the document out whole, as before. Tool definitions
  unchanged. docx2svg's floor is raised to 0.7.0.

## 0.1.13 -- unreleased

- **Pages and blocks both ways, in this API's ids** (production round 19, R3):
  `DocumentLayout.blocks_on(page)` is the ids of the body's top-level blocks (paragraphs and
  tables, the ids the Word tools take) that a 1-based page draws something of, in document
  order; `DocumentLayout.pages_of(id)` every page a paragraph, table, table row or cell (or
  an alias of its id) is drawn on -- each page of one split across pages, each page a header
  row is drawn again on; `[]` for a block nothing of which is drawn. Both read docx2svg's own
  page <-> block map (`Page.blocks`, docx2svg 0.6.0: element paths derived from the XML) and
  map its keys onto ids through the live tree, once per layout. `page_of` and
  `ids_on_page` are unchanged. No tool needs it: `check`'s facts already say each entry's
  pages and `render` returns images, so the definitions are unchanged; an application
  showing which pages an agent's section covers, or jumping from a reviewer's entry to its
  page, calls `doc.layout()`. docx2svg's floor is raised to 0.6.0.

## 0.1.12 -- unreleased

- **A render worker does docx2svg's one-time work at its start** (production round 19, R2):
  `PageRenderer.warm_up` -- a new worker's first task -- calls `docx2svg.warm()`, which
  imports docx2svg's modules and scans the font folders (the system's, Word's and
  `OOXML_FONT_DIRS`), so the worker's first layout does not. docx2svg 0.5.0 also reads only
  each font file's header tables for that scan, not the whole file: a worker's first
  16-page layout is about a second faster here, and its memory 1.4 GB smaller. The pages
  are the same bytes (`tests/test_parallel_render.py`). docx2svg >= 0.5.0.

## 0.1.11 -- unreleased

- **Empty paragraphs between text** (production round 18, Q4): `check`'s layout facts
  (`include: ["layout"]`, the family the spacers are in) list `empty_paragraphs`: per table
  cell of the main story and for the body, the empty paragraphs with a paragraph of text on
  both sides -- `{"kind": "empty_paragraphs", "at": "t:1A/c1,0" | "body", "paragraphs":
  [positions among the container's paragraphs, 0-based], "ids", "fix"}`, every run of a
  container in its one entry. Empty: no text but whitespace (tracked deleted text counts as
  text) and no tab, break, drawing, object, field, note or comment reference, content
  control or equation. A table, a block-level content control, and an empty paragraph that
  carries a section break, a frame or a page break before end a run and are not
  neighbours, so the empties beside them are not listed; leading and trailing empties
  (the paragraph a cell or the body ends on among them) never are; a paragraph whose mark
  is a tracked deletion is passed over. `fix`: `word_delete` calls, one span per run whose
  paragraphs are siblings, else one per paragraph, the last run first; under tracking they
  delete as tracked changes, as every `word_delete`. Read from the document, so listed when
  the layout failed too; `pages` keeps those on the pages asked for. Headers, footers,
  notes and text boxes are not looked at (the layout facts' spacers are the body's too). A
  run in the body is also among the `spacers` (with its height and a `space_before`
  alternative); either fix deletes it. Kept in docx-agent (`layout_facts.empty_paragraphs`):
  pptx-agent's rule is over DrawingML, and the two share only the grouping of a run.
  Definitions unchanged; strict sets unchanged.

## 0.1.10 -- unreleased

- **A reviewer's `word_changes` without `ids` and `all`** (round 17; needs ooxml-edit
  0.69.0, `Tool.action_fields`): a role set offered `list` alone (`review`,
  `review`+`resolve`, `review`+`edit`) is no longer sent the two parameters only `accept`
  and `reject` take. The full definition keeps them. Offline estimates: review core 2,595 ->
  2,544, all 7,506 -> 7,455; review+resolve core 2,603 -> 2,552, all 7,514 -> 7,463; the
  default and accept sets unchanged. Strict sets: unchanged except `review`+`edit`, which
  now sends `edit_smartart` strict too (the optional parameters freed make room).
- Online strict test (`tests/test_tools_online.py`): several calls of the same tool are
  taken together, and a definition with `items` is asked for its first action other than
  `list` (which takes no items).

## 0.1.9 -- unreleased

Needs ooxml-edit 0.68.0 (`ooxml_edit.pictures`, the SVG recolouring shared with pptx-agent).

- **An icon from the application's asset catalogue** (round 17, P6a). `docx_format(assets=...)`
  (new, `deck_format`'s counterpart; the catalogue protocol is ooxml-edit's
  `tools.assets`, the one pptx-agent takes) offers `word_find_asset` (deferred, in
  `word_objects`) and `word_drawings` `insert_picture` `asset` in place of `image`; without
  a catalogue neither is sent. Inline, or floating with `wrap`, as any picture; `at` may
  be a cell (`t:1A/c0,0`: the start of its first paragraph); `size_pt` is read as
  `width`; an asset's `alt_text` defaults to its id's last part in words.
- **SVG pictures and their tint**: `Document.insert_picture` takes an SVG and stores it as
  Word stores one it inserts (measured in Word for Mac, 2026-10-26: the SVG part by
  extension behind an image relationship and the blip's SVG extension, a PNG fallback at
  twice the SVG's own size, the picture at its own size at 96 dpi, named "Graphic N").
  `color` (on `word_drawings` too) tints it as PowerPoint's Graphics Fill does -- a theme
  colour with its `MsftOfcThm_..._Fill_v2` class and the theme's value, or `RRGGBB` --
  and draws the fallback from the tinted SVG. Measured: Word draws the SVG, not the
  fallback, and resolves the class against the document's theme. A bitmap cannot be
  tinted (`invalid_arguments`, field `color`).
- **Minimum text sizes by kind** (P6b): `docx_format(min_text_size=...)` -- one number, or
  `{"body", "table", "footnote", "endnote", "header", "footer", "caption"}` points
  (`docx_agent.edit.minimums`; `caption` is the Caption style's own) -- sets
  `Document.min_text_size`, which `check` reads when it is given no `min_size` (its layout
  facts' `small_text`, each entry with its kind's `min` for a mapping) and the tools that write content
  read too: `word_insert_markdown` and `word_edit_table` `set_cells` report `small_text`
  (and a warning) for the text they wrote that its styles make smaller. Unset (the
  default), nothing changes.
- Definitions: word_drawings' `color` +27 to every definition (13,083 -> 13,110; guard
  13,115), none to the core (2,816); with a catalogue configured, +151 more (13,261).
  Reviewers: 7,492 -> 7,519 (guard 7,520). The strict set is unchanged.

## 0.1.8 -- unreleased

- **`word_compare_blocks`** (round 17, P3; deferred, in `word_style`), the Word counterpart
  of `ppt_compare_slides` with a reference: `{doc, blocks: [...], reference: {doc?, block}}`
  compares each table or paragraph with the reference block -- a sample, in this document or
  another open one -- and lists every difference as `{block, property, cells | rows |
  paragraphs | columns, value, reference, fix}`, `fix` `{tool, calls}` (each call's
  arguments but `doc`) where a Word tool writes the reference's value, else `null`; paged
  by difference (`cursor`). Compared (`docx_agent.edit.compare`, as the tables state
  themselves): `header_rows`, `columns`, `rows` (body rows, the header rows apart; no fix:
  a filled copy has more by design), `merges` per row (split and merge calls), `widths` (the
  grid, within 0.5 pt: lengths are whole twips and every route to a width rounds to them;
  `WIDTH_TOLERANCE` says why), `width`, `table_style`, `table_alignment`, `table_shading`,
  `table_borders`; per cell `shading`, `borders`, `vertical_alignment`; per paragraph
  `paragraph_style` (by name, so another document's compare) and its direct formatting in
  `word_format`'s names (`clear` where the reference states none). Rows correspond by the
  reference's structure: its header rows one to one, then body row *i* to its body row *i*
  or its last. The tests run every fix call through the tools and compare again: nothing
  with a fix is left. New: `Document.compare_blocks`.
- **Fix: `word_format_table` `scope: "table"` with `borders`** set the table's style to the
  border's name ("the document has no table style 'single'"): the border style shadowed
  the `style` argument. Borders alone now leave the style as it was.
- Definitions: word_compare_blocks adds 258 to every definition (12,825 -> 13,083 by the
  offline estimate; the guard rises to 13,085), none to the core (2,816). A reviewer is
  sent it too (a reading tool): every definition a reviewer is sent 7,234 -> 7,492 (guard
  7,495). The strict set is unchanged.

## 0.1.7 -- unreleased

- **`word_copy_from` within one document** (round 17, P4): `source_doc` may be `doc` (it was
  refused, "copy from another open document"). `Document.copy_blocks(self, ...)` copies from
  a snapshot of the document as it is before the call and inserts as from another
  document: bookmarks renamed (or dropped), colliding paragraph, drawing, note, comment and
  control ids re-issued, lists, comments, notes and tracked changes as a copy from another
  document takes them; one undo step. A table can be copied after itself
  (`at: "after:t:1A"`), or over itself (`replace:`). The result is the same, part for part,
  as copying from a second open copy of the document (`tests/test_e6_copy.py`).
- `copy_blocks` with `replace:` (untracked) now takes the replaced blocks out before it puts
  the copy in, as the tracked replace did, unless nothing follows them in their container
  (a cell's last blocks): a copy that kept the ids of the blocks it replaced had them
  re-issued after the result's `copied` and `blocks` named them, so those named ids that
  were no longer there.
- `word_copy_from`'s description says "an open document, this one too" (every definition
  12,824 -> 12,825 by the offline estimate, the guard; the core unchanged).

## 0.1.6 -- unreleased

- **What names a block, in `word_read` and `describe`** (round 17, P5), so a sample table or
  control can be found without reading the XML. A table's id comment adds its alt text when
  it has some: `alt: ...` (its title, `w:tblCaption`) and `description: ...`
  (`w:tblDescription`), after `table style: ...`, on one line and cut at 120 characters;
  `<!-- t:3C table style: Report table alt: sample:record-table -->`. An inline content
  control's comment adds `tag: ...` and `title: ...` (`w:alias`), as a block control's
  already did. `describe` adds `alt` and `description` to each table that has them, and
  `tagged` (`[{id, kind, tag?, title?}]`: each content control with a tag or a title, at
  most 30; left out when there is none). New: `Table.alt_text`
  (`{"alt"?, "description"?}`). Golden transcripts: w11-contract-form's `describe` result
  is re-recorded with `--new-keys tagged` (its data less that key as recorded).
  Tool definitions are unchanged.

## 0.1.5 -- unreleased

- **`edit_chart` and `edit_smartart` as in a deck** (review, S10; needs ooxml-edit 0.67.0).
  The handlers (`tools/shared.py`) are now ooxml-edit's `charts.actions` -- the data
  actions, the missing-argument messages (`_chart_need` is gone), `add`'s checks and look,
  the SmartArt actions and the results -- with only finding the drawing and its `id` here.
  What a model sees change, as the user chose for both formats:
  - `add_category` takes the new label from `text`, as the shared definition says (it read
    `category`; a call giving only `category` is now "add_category needs text"), and its
    `values` may be left out (blanks), as `add_series`' may;
  - `set_legend` without `position` puts the legend on the right (it was refused), and a
    label position (`center`...) is refused (it was taken as the right);
  - `edit_smartart` `set_text` without `text` sets empty text (it was refused), and every
    result's `nodes` is `[{n, text, level}]` (it was each node's text, cut at 80
    characters);
  - every `edit_chart` result has `number_formats` (`values`, `data_labels`, `value_axis`)
    and, for a bar or column chart, `gap_width`; numeric categories are listed as numbers
    (they were text; dates are still ISO dates); `read` adds `axes` (each axis' title) and
    drops `number_format`, which is `number_formats.values`.
  Golden transcripts: w3-figures-update's `add_category` call now gives the label as
  `text` (it gave `category`), and its saved document is byte for byte the one recorded;
  the `data_sha`/`data_keys` of w3's, w9's and w14's chart results are re-recorded, each
  checked to differ only by the result keys above. `tests/test_chart_cases.py` runs
  ooxml-edit's table (`charts.cases`) through these tools, as pptx-agent's does through its
  own. Tool definitions are unchanged.

## 0.1.4 -- unreleased

- **Error codes with ooxml-edit's typed refusals** (review, S9; with ooxml-edit 0.66.0;
  the tests skip on an older one, and the requirement stays `>=0.65.0`).
  ooxml-edit now raises an `ArgumentError` for a value it refuses and a `UnitError` for one
  out of its range (`ooxml_edit.errors`), and its dispatcher says `invalid_arguments` and
  `unit` for them. What a model sees change: `edit_smartart` removing a diagram's last node
  is `invalid_arguments`, not `unit`, as in a deck. The library's own errors keep their
  codes (`ERRORS` is unchanged: `FormattingError` `unit`, `SpanError`, `PictureError` and
  `EditError` `refused`, `AnchorNotFound` `not_found`, `AmbiguousAnchor` `ambiguous`), and
  nothing here mapped an ooxml-edit `ValueError` that the typing makes redundant
  (`edit_chart`'s catch of `ChartDataError`, not one of the typed classes, stays). New
  `tests/test_tool_errors.py`. Tool definitions are unchanged.

## 0.1.3 -- unreleased

- **A linter, and `py.typed`** (review, S8): ruff checks pyflakes and a few bug-finding rules
  (`[tool.ruff]` in pyproject.toml; no formatter, no import sorting), as a step of CI's build
  job, pinned in the dev extra. What it found is fixed: unused imports and locals (the render
  tool's unused `entry`, `revisions/track.py`'s unused `rest`, the tests and the golden
  graders) and an f-string without a placeholder. `edit/charts.py`'s `_no_edit` keeps the
  `yield` after its `raise`: never reached, it is what makes the function a generator, which
  `@contextmanager` needs; a comment now says so. The wheel and sdist now carry `py.typed`,
  so a caller's type checker reads the annotations. mypy is not run here yet. Tools behave
  as before.

## 0.1.2 -- unreleased

- **The render plumbing is ooxml-edit's** (review, S5): a new `tools/render.py` is a thin
  adapter, `PageRenderer` (`RENDERER`), over docx2svg for ooxml-edit 0.65.0's shared
  pipeline (`ooxml_edit.tools.render`), which pptx-agent's slides use too. The adapter says
  what is a document's: laid out whole, once, in one worker, and its pages rasterised over
  the workers at once; the raster fingerprint (the rasteriser's font files, embedded faces,
  the sans-serif face); the `data-docx-*` attributes left out of the key; the layout kept
  on the document and handed back to the next call's worker. The rest -- `draw`'s cache
  lookups and keeping, the chunks, the worker tasks, the keys, the warm-up, the contact
  image's task, `png_size` -- is the shared copy; `tools/shared.py`'s `lay_out_pages`,
  `rasterise_pages`, `rasterise_tiles`, `warm_up`, `_code_stamp` and `png_size` are gone
  (`render_pages`, the serial renderer, stays). The same images byte for byte, the same
  keys, the same tool definitions and token counts; what changes, as pptx-agent did
  already: `png_size` and every PNG the renderer returns are checked to be a PNG
  (signature and header), and the warm-up's and the contact image's warnings are left out
  in the worker. Render timings unchanged within noise (4 pages at 1,000 px: median
  2,713 ms before, 2,709 ms after; a 3-page contact image 2,406 ms before, 2,354 ms
  after). `tests/test_parallel_render.py` calls the shared `lay_out_views` with `RENDERER`
  (the same assertions, the shared shapes). ooxml-edit floor 0.65.0.

## 0.1.1 -- unreleased

- **The Office theme read from ooxml-common, not copied** (review, S3): `edit/blank.py`
  writes a new document's theme -- its colours, Aptos Display / Aptos, the per-script
  faces, the format scheme's gradients and line widths -- from
  `ooxml_common.drawingml.theme`, shared with pptx-agent's new deck, instead of its own
  copy (`THEME_COLORS`, `MAJOR_FONT`, `MINOR_FONT`, `SCRIPT_FONTS` and `LINE_WIDTHS` stay,
  as the shared values). A test compared the copy with the shared data, once, on the pull
  request, before it went. The same theme as before, byte for byte. ooxml-common floor
  0.31.0.

- **One lookup for `edit_chart`'s series and category, name first** (review, N4): the
  handler finds them, and `edit_smartart` its node, with ooxml-edit 0.63.0's
  `charts.actions.resolve_series`, `resolve_category` and `resolve_node`, the lookup
  pptx-agent's handler uses too; this repository's own `_series` and `_category` are gone.
  What changes: a series NAME now wins over a position -- a number from 0 is a position
  only when no series has that name, so a chart whose series are called "1" and "2"
  means the same in a document and a deck (`series: "1"` took series 1 here before). A
  name is matched with whitespace collapsed, then full-width forms and case ignored; a
  name two series or categories share is refused (`label_not_found`, give the position)
  instead of taking the first; an unknown name is `label_not_found` (was `not_found`),
  with the names in `valid_options`; a missing series or category lists them too; a
  position past the end stays `not_found`. A formatting action's `category` is read only
  with a `series`, as in a deck. `edit_smartart`'s `node` past the end is `not_found`
  with the node numbers. The tool definitions are unchanged. ooxml-edit floor 0.62.0 ->
  0.63.0.

## 0.1.0 -- 2026-10-25

- **Versions that mean something** (review, N3): this is 0.1.0, the first version tagged
  (`v0.1.0`). It asks for `docx2svg>=0.2.0` (the `png` extra too), docx2svg's first tagged
  version, which always gives a layout its coverage, so the paths for a docx2svg without
  one are gone: `DocumentLayout.coverage` is docx2svg's, never `None`; `coverage_facts` no
  longer takes `stopped` (it answered from the stop alone when there was no coverage); a
  render's `coverage` is always given. A coverage given as a dictionary still may leave
  out `status`, `approximations` and `placeholders`. The same facts for every supported
  install. Each version that reaches `main` is tagged by the new tag workflow, and CI's
  `build` job checks that `pyproject.toml`'s version is the one this file's top version
  section names (`tools/check_version.py`). The dependency notes moved from
  `pyproject.toml` to CONTRIBUTING.md, "Dependencies".

- No private name of a sibling is imported any more (review, N2): docx2svg's
  `parse.document.cell_conditions` (was `_conditions`), ooxml-common 0.28.0's
  `imagemeta.pixels_and_density`, ooxml-edit 0.62.0's `charts.create.check_options` and,
  in `tools/charts_probe.py`, `charts.diagram.DiagramModel`; the tests patch docx2svg's
  `lay_out_docx` only. Each owner's `tests/test_public_api.py` now holds every name
  docx-agent imports from it. No behaviour change.

- CI runs nightly (03:17 UTC) and on demand, so a sibling's change that breaks this
  suite shows the next morning; ooxml-edit's own CI now runs this suite on its pull
  requests too. No code change.

- `word_design_facts` (round 16, F9), the counterpart of pptx-agent's `ppt_design_facts` for
  analysing a template: measured facts with ids, no verdicts (`Document.design_facts`,
  `docx_agent.edit.design`). `styles`: every paragraph style in use per role (`title`,
  `heading 1`-`9`, `body`, `list`, `caption`, `table`, `toc`, `header`, `footer`,
  `footnote`, `endnote`), its paragraphs, empty ones and an example id, and its look after
  inheritance from docx2svg's cascade (font, size, colour, bold and italic, alignment,
  spacing before, after and between lines, indents, keep options, outline level, numbering
  format and label; in a cell with the table style). `table_styles`: each table style in
  use, its tables, their style options, and its places -- header row, row bands, first
  column, last row and column when on, the corner -- each with the conditional formats
  applied, fill, the four borders after the conflicts between neighbours and the text, all
  from docx2svg's table resolver (`resolve_table`, `edge_winner`, its conditions) over a
  five-by-four sample. `sections`: page size, orientation, margins, columns, start and the
  header and footer each variant shows. `theme`: name, the twelve colour slots, the major
  and minor faces. `patterns`: one block shape under two or more headings of a level (a
  paragraph by its style, a run of one style once, a table by style and columns), with
  counts and example spans. Lists are capped (`omitted` counts the rest) and a result over
  the call's limit keeps fewer entries. `effective.style_look` is the cascade's look of a
  style with no direct formatting. Deferred, in `word_style`; a reading tool, so a
  reviewer's too. Definitions +169 estimated tokens over F8's: every definition 12,655 ->
  12,824 (guard 12,656 -> 12,825), the core unchanged (2,816), every reviewer definition
  7,064 -> 7,234 (guard 7,065 -> 7,235), the reviewer's core unchanged (2,608); not strict,
  the strict set unchanged.

- `check` takes `layout` in `include`, and `min_size` and `styles` (round 16, F8; ooxml-edit
  0.61.0, now the floor): layout facts, measured from the one layout reflow uses and render
  draws, and from docx2svg's style cascade (`docx_agent.layout_facts`) -- the smallest text
  drawn per kind (body, table, footnote, endnote, header, footer) and, with `min_size`,
  every paragraph's text below it (`fix`: clear a direct size where the style's is at
  least the minimum); direct formatting that makes a paragraph or all its text differ from
  its styles (paragraph, table, character), in word_format's names with the styles' values
  and the `word_format` call that clears it (bold on part of the text named in `in_part`,
  not cleared); with `styles`, the paragraph and table styles in use that the list does not
  name, and the listed names the document lacks; runs of empty top-level paragraphs used
  as space, with how far the next block would move without them, the `word_delete` call and
  the `space_before` that keeps the next paragraph in place (between paragraphs the larger
  of the two spaces counts, docx2svg's measured rule); keep-with-next paragraphs drawn last
  on a page, their next block on a later one; rows split across pages (no tool sets a row's
  "allow to break" yet: no fix) and tables on several pages whose first row is not drawn
  again (`word_format_table` `header_rows: 1` where none is marked); pictures, drawings and
  tables (as drawn) past the margins (`word_drawings` `resize` for an inline picture past
  the right one; a table only beyond Word's own outdent -- its first cell's left margin and
  half its outer border, the last cell's on the right, from the resolved table -- measured
  in Word 16.106: below mode 15 a default table's text is on the margin, in mode 15 its
  border, and a tblInd of -720 puts it 36 pt out in both); and `uncertain`, the pages with placeholders, approximations or stories
  not drawn, with `unknown_from` where a layout made to stop stopped. At most 20 of each,
  most telling first, `<fact>_left_out` the rest; `pages` keeps the facts on those pages.
  Giving `min_size` or `styles` asks for the facts; `layout` alone sets no baseline for a
  later reflow's `since_last_check`. On the 40-page made-up document of round 16, check with
  reflow and layout took 7.20 s against 6.89 s for reflow alone (best of 3; 0.38 s for the
  facts on a layout already made). Measured in Word 16.106 for Mac on made-up probes: a
  keep-with-next paragraph before a page-break-before paragraph stays at its page's foot, a
  90-line chain of them breaks where docx2svg breaks it, one that fits moves; a row taller
  than a page runs over four pages as docx2svg draws it, and a marked header row repeats.
- `word_format` takes `clear` (round 16, F8): the direct properties named (word_format's own:
  `size`, `font`, `bold`, `alignment`, `space_before`, `indent_first`...) removed, back to the
  style's; giving a property a value and clearing it is refused. What check's
  `direct_formatting` fix calls.
- Definitions: core 2,749 -> 2,816 estimated (+67, check; about 4,168 counted), every
  definition 12,493 -> 12,655 (+95 for word_format's `clear`; guard 12,494 -> 12,656), a
  reviewer's core 2,541 -> 2,608 (guard 2,542 -> 2,609), every reviewer definition 6,997 ->
  7,064 (guard 6,998 -> 7,065). The strict set's members are unchanged.

- **docx2svg carries on past what it cannot lay out** (round 16, docx2svg's `carry-on-r16`):
  the coverage of `check` (`reflow`), `render` and `save_document` lists `placeholders` --
  page, reason, block id -- of what it drew as a marked box instead of laying it out (any
  makes it `partial`), and a frame or a nested floating table that stopped the layout is now
  an approximation; pages past them are known. `Unknown` for a block past a stop remains for
  a docx2svg made to stop (`docx2svg.paginate.CARRY_ON = False`).

- `save_document` takes `clean` (round 16, F11; ooxml-edit 0.60.0, now the floor): the file
  saved without what Word keeps but never draws -- orphaned parts (a zip entry no content
  type is declared for, `[trash]/0000.dat`; a part nothing reaches), every `w:rsid*`
  attribute and settings' `w:rsids` list, webSettings' pasted `w:divs` with every
  `w:divId` (kept whole when a division sets a margin or a border: Word draws those,
  measured), an external `attachedTemplate` and its relationship
  (`docx_agent.edit.cleaning.clean`). The result's `cleaned` gives each kind's count and
  bytes and the file's sizes before and after; the summary the sizes. The session's
  document is unchanged. Measured in Word 16.106 on made-up documents: rsids, an external
  template link, 400 pasted divisions and an unreferenced part taken out (64,769 -> 13,066
  bytes), the cleaned file opens without a prompt and its PDF is the original's pixel for
  pixel on all 9 pages; with a `[trash]/0000.dat` entry too Word does not open the original
  without a dialog and opens the cleaned copy (130,433 -> 13,066 bytes); a division with a
  margin and a border is drawn, so it is kept. A Markdown save refuses `clean`. Definitions
  +42 estimated tokens: core 2,707 -> 2,749, every definition 12,451 -> 12,493 (guard
  12,452 -> 12,494), reviewer core 2,499 -> 2,541 (guard 2,500 -> 2,542), every reviewer
  definition 6,955 -> 6,997 (guard 6,956 -> 6,998); the strict set's members unchanged
  (save_document is strict on OpenAI only, `clean` a nullable boolean there).

- `Result.touched` names a body change's heading sections (round 16, F12):
  `{"doc", "part": "word/document.xml", "heading": "p:301", "level": 2, "blocks":
  ["p:301", "t:7"]}` -- the innermost heading before each changed block (the block itself
  when it is one), its level and the first and last block of the section it owns, as
  `section_blocks` and `describe` read them; `heading: null, level: 0` before the first
  heading; a change in no block (the last section's properties) and every other part as
  `{"doc", "part"}`, as before (`docx_agent.tools.touched`). Blocks are compared by their
  XML less the ids stamping writes, so the first edit's stamping reports no section; the
  blocks are found from the part's bytes, only the stretch a call changed read again: on a
  made-up 41-page document (444 blocks, 272 KB) 4.5 ms a call (median; 10.7 ms the first),
  and an edit's median 105 ms with it, 100-132 ms without. Pages are not named: which
  pages a change moved is known only from a new layout (render after the change and
  compare the pages' images by content). Application-only; no token change.

- `new_document`'s result has the new document as its `doc` (round 16, F10; ooxml-edit
  0.60.0's dispatcher), `open_document`'s too; it was `None`.

- `SEQ` with its switches before the identifier (round 16, F4; docx2svg's
  `fields.sequence_switches` and `sequence_step`, shared): `SEQ \# "00" Item` is 01, 02 as
  Word draws it, where it counted a sequence named nothing and drew 1. Measured in Word
  16.106 (45 fields, docx2svg ROADMAP H.8): a switch's argument is the next token whatever
  it is, a `\#` after a `\*` is Word's error text (left as it was and listed as unknown),
  a numeric picture's `#` with no digit a space.

- `check` takes `contrast` (ooxml-edit 0.59.0, round 15, T2): a deck's text below that
  contrast ratio with what is behind it; a document refuses it (`invalid_arguments`,
  `field: "contrast"`), as it does `spacing`. ooxml-edit 0.59.0 is the floor. Definitions
  +37 estimated tokens: core 2,670 -> 2,707, every definition 12,414 -> 12,451 (guard
  12,415 -> 12,452), reviewer core 2,462 -> 2,499 (guard 2,465 -> 2,500), every reviewer
  definition 6,919 -> 6,955 (guard 6,920 -> 6,956).

- Tools docs: layout runs in worker processes, so a script keeps its work under
  `if __name__ == "__main__":`; without the guard the toolbox no longer waits two minutes a
  call but lays out in subprocess workers, saying why (round 13, R6; ooxml-edit 0.58.0, no
  change here).

- What a call changed (round 13, R2; ooxml-edit 0.57.0): every tool result's `touched`, for
  the application and never in what the model reads, lists `{"doc", "part"}` for each part
  whose bytes changed (`word/document.xml`, a header, the comments, the numbering), undo
  and redo included -- ooxml-edit's default, no docx-agent code. Finer entries (the
  paragraphs and tables by id) would need a format mapping that compares a changed part's
  blocks by their `w14:paraId` and table ids; not built. No token change.

- `check` takes `spacing` (ooxml-edit 0.56.0, round 12, Q1): a deck's tightest gaps,
  padding and frame clearances in points; a document refuses it (`invalid_arguments`,
  field `spacing`), as it refuses `boxes`. The shared definition costs 35 estimated tokens:
  the core 2,635 -> 2,670, every definition 12,379 -> 12,414 (guard 12,415); a reviewer's
  core 2,427 -> 2,462 (guard 2,465), all 6,884 -> 6,919 (guard 6,920); the strict set
  unchanged.

- A contact sheet whose tiles do not fit the 2,576 px edge is drawn with narrower tiles,
  not refused (round 10, O4; ooxml-edit 0.55.0): too wide, the widest that fit the columns;
  too tall, the widest for the pages -- before drawing at the shortest page the sections
  declare (for the pages named, or the page count a render of this version found), and
  once drawn at the pages' own heights, drawn again narrower if need be (the layout kept:
  rasterising alone). `sheet.shrunk` (`{"from", "why"}`) and the summary say so; only tiles
  that would not fit even at 160 px are refused. Pages drawn with two faces the rasteriser
  files under one name (Aptos and Aptos Display) are drawn apart by docx2svg now
  (`face-not-addressable` no longer raised for them).

- `render` lays a version out once, not once a call (round 10, item 3): the layout comes
  back from the worker with the pages (pickled: the layout and the faces it was measured
  with) and is kept on the document by the bytes' digest, the latest only; the next call
  drawing other pages of the same bytes hands it to its worker, which writes the pages from
  it (`lay_out_pages(..., laid_out=...)`). 36-page sample-long, nine calls of four pages
  after a one-page edit: 5.0 s (17.4 s before; each call but the first 0.1 s); the first
  render of all 36 in nine calls 41.8 -> 29.5 s. Same PNGs. docx-agent now calls docx2svg's public
  `lay_out_docx`, `page_svgs` and `user_font_dirs` (docx2svg's round-10 API) instead of its
  private names.

- `render` lays a document out once and rasterises its pages over every worker at once,
  and keeps each image by its content (round 10, O1 and O3; ooxml-edit 0.52.0,
  ooxml-common 0.24.0): one worker lays out and writes the pages' SVGs (`lay_out_pages`),
  each keyed by its SVG -- less the `data-docx-*` attributes the rasteriser never reads --
  and the rasteriser's arguments (font files with their times and sizes, embedded faces by
  digest, options, the renderers' code); the pages whose image the toolbox's memory store
  does not hold are rasterised in chunks over the workers (`rasterise_pages`). A repeat of
  an unchanged document asks no worker; after an edit only the pages whose key changed are
  rasterised. The page count comes from the same layout (no second conversion). The result
  now has `cached` (the pages not drawn by the call); a contact sheet reuses the tiles and
  says which (`cached_tiles`). PNGs are `render_pages`' byte for byte.
- Refusals before drawing: the image budget (`call.check_images`), and a sheet of named
  pages too tall even at the shortest page the sections declare (`w:pgSz`); one still too
  tall once laid out is refused as before. `FORMAT.warm_up` warms each new worker outside
  any call's deadline. The main process makes a version's bytes once
  (`DocumentEntry.snapshot`). Definitions are unchanged; three golden transcripts
  re-recorded for the new `cached` key (`tools/refresh_goldens.py --new-keys cached`).

- `render` with `sheet` (round 9, N1; ooxml-edit 0.49.0), as for decks: up to 30 pages as
  one image, tiled in order, each labelled `page 3`; `pages` left out is every page up to
  30. `sheet.width` is each tile's (160-1280, default 360; the call's `width` stands in),
  `columns` 1-8 (default 4). Refused, naming the bound and what to do: more than 30, a page
  that is not there (as now), a sheet over 2,576 px wide or -- once the pages are drawn and
  their heights known -- tall, naming how many pages fit. `coverage` as for a render; the
  sheet is cached whole. Definitions: +64 to the core (2,570 -> 2,634) and every definition
  (12,314 -> 12,378; guard 12,380); a reviewer's core guard 2,370 -> 2,430, all 6,825 ->
  6,885; strict set unchanged.
- `edit_chart` (round 9, N2; ooxml-edit 0.48.0): a `scale` without `axis` -- in
  `set_axis_scale` or `add` -- is the value axis where it is the chart's one axis that takes
  bounds and units (column, bar, line, radar, dot); a scatter's x and y, a date axis or a
  secondary value axis must still be named, and the refusal names them, as it does for a
  scale of only `reverse` or `number_format`. Every "needs" refusal names what to give, where
  it said "series is required": `set_value needs category: 'A', 'B' or 'C' (or a number from
  0 to 2)` (the first 12 and how many more), the series, the chart's axes, the values' count,
  the legend positions, what `add` needs. Definitions unchanged.
- What a name that is no Word tool means (round 9, N5; ooxml-edit 0.47.0): "no tool
  'word_add_comment': use word_comments with action add", in a batch's op too, with the
  best few tools in `valid_options` instead of every one; an editor without the accept role
  is told `word_changes accept` needs it. ooxml-edit reads the tools' names and actions;
  `TOOL_HINTS` (`FORMAT.tool_hints`) adds the names it misses or settles wrongly: a link is
  `word_links add_hyperlink` (not a header's `link`), an image `word_drawings
  insert_picture`, a table, heading or paragraph `word_insert_markdown`, a page break
  `word_format` (`page_break_before`), margins, orientation and columns `word_sections
  set`, a checkbox or drop-down `word_controls insert`, a header, footer or page number
  `word_headers_footers set`. A batch op may carry `comment`/`note` (N4), kept in the call
  log. Data and tests only: definitions and the strict set unchanged.
- Several agents on one document (round 8, M1 and M2; ooxml-edit 0.46.0): a writer's, a
  reviewer's and an editor-in-chief's views of one shared session at once
  (`session.view(roles=..., context=...)`), each held to its own roles, in a batch too; the
  role line's accept sentence decided over the tools sent (`system_prompt(tools=...)`).
  Tests and the tools README only: no Word tool or definition changed.
- Tool roles (round 7, item 9; ooxml-edit 0.45.0): the Word tools are tagged for the
  additive roles `review`, `resolve`, `accept` and `edit` (`Toolbox(roles=...)`,
  `toolbox.session(roles=...)`). `word_comments` takes its actions' roles from
  `shared.COMMENT_ACTION_ROLES` -- list, add, reply `review`; resolve, reopen, delete (and a
  reply with `resolve: true`) `resolve`; editing a comment's text every role's (the user's
  decision: its author is not known) -- and joins the core of a role set without `edit`.
  `word_changes`' accept and reject are the `accept` role's, its list `review`'s, and it
  joins that core too (an editor-in-chief, `["review", "accept"]`, settles the tracked
  changes and changes nothing else). The `list` actions of `word_sections`, `word_fields`,
  `word_notes`, `word_links`, `word_drawings` and `word_controls`, and `word_styles`' list
  and describe, are `review`'s. `word_tool` takes `action_roles`, `call_role` and
  `review_core`. The default, every role, sends the definitions byte for byte as before
  (core 2,570, every definition 12,314 estimated). Estimated core / every definition:
  `["review"]` 2,350 (about 3,478 counted by the proxy) / 6,807; `["review", "resolve"]`
  2,358 / 6,815; `["review", "accept"]` 2,356 / 6,812; all three 2,364 / 6,820 -- guards
  `REVIEW_CORE_GUARD` 2,370 and `REVIEW_ALL_GUARD` 6,825 (tests/test_tools_roles.py);
  `["accept"]` 814 / 1,418; `["edit"]` 1,418 / 10,653. Claude's strict set: a reviewer's
  `word_comments`, `word_changes`, `word_notes`; `["edit"]` alone loses `word_changes` and
  gains `edit_smartart` and `set_properties`; the default's and `["review", "edit"]`'s are
  unchanged. The online check counts the review, review+resolve and review+accept cores
  and sends their strict tools.
- The loaded core's budget is now 6,500 tokens as count-tokens counts them (raised from 6,000
  by the user on 2026-10-17); the offline proxy and the online check use it.

- An empty `items` list is a no-op with a warning, not a silent or refused call (round 7,
  L7; ooxml-edit 0.43.0's `Result.nothing_given`): `word_set_text`, `word_insert_text`
  and `word_comments` (other than `list`) given `items: []` change nothing, record no
  undo step and warn `items is empty: nothing was written` (inserted, changed) -- what a
  model sends after trimming a batch. `word_comments` without `items` still needs them;
  `word_format`'s and `word_lists`' `targets` keep `minItems: 1`; a drop-down's choices
  are not a list of work and are unchanged. Tool definitions unchanged.
- `batch` runs a tool the application registered in the toolbox with these (round 7, L6;
  ooxml-edit 0.43.0), tested here with a made-up one.

- A dot chart (round 6, R10; ooxml-edit 0.40.0): `edit_chart` `add` with `chart_type:
  "dot"` (and `Document.insert_chart(..., "dot", ...)`) draws one marker per category on
  the value axis, no line -- a fixed 1-5 scale with the values as labels is one call
  (`axis: "value"`, `scale: {"min": 1, "max": 5}`, `data_labels: true`). A native line
  chart, so Word edits it as one: each series' line off and a 5 pt circle marker in the
  series colour (the marker Office gives a new scatter series, measured); `colors` colour
  the markers. `edit_chart read` reports any line chart whose series all have no line and
  a marker as `dot` (`Chart.is_dot`); `set_values` and `add_series` keep it one. The
  Markdown outline's chart line still says `line` (it reads the chart model's plot types).
  The `chart_type` enum gains `dot`: +2 estimated tokens to every definition (12,312 ->
  12,314), the guard stays 12,315; edit_chart is sent non-strict.
- Date formats (round 6, R9; ooxml-edit 0.38.0, `ooxml_edit.dates`). Excel's date tokens
  (`d dd ddd dddd m mm mmm mmmm mmmmm yy yyyy`, either case), everything else written as
  given; month and day names measured in Excel for Mac, 2026-10-16, for en-US, en-GB,
  nl-NL, nl-BE, de-DE, fr-FR, es-ES and it-IT; another locale refuses a name token and
  takes the numeric ones.
  - A reference in any text tool takes a date pattern: `{{d:events/#1/when:d mmmm yyyy}}`
    is `2 March 2026`, `2 maart 2026` in nl-BE; `:dd/mm/yyyy` is `02/03/2026` in every
    locale (fixed text). A date pattern on a non-date and a number format on a date are
    refused, naming the other. The prompt says so in one clause.
  - `word_insert_markdown` from and `word_edit_table`'s `set_cells` from take `date_format`:
    the dates of the columns placed in that pattern; refused without `from`, or when no
    column placed holds a date.
  - `edit_chart` add from takes `date_format`: the category dates are kept as dates
    (serials) in the pattern's Excel code for the session's locale (`[$-40C]d\ mmmm\ yyyy`),
    in the chart and in its workbook, on a text axis; Word shows the code's `/` as the
    viewer's date separator and the names by the prefix (measured in Excel). `render`
    draws them as Word does (docx2svg on ooxml-common 0.17.0: `5 januari 2026` under
    `[$-413]d\ mmmm\ yyyy`, measured in Word for Mac, 2026-10-16); `edit_chart read` lists
    them as ISO dates (`2026-01-05`) with `category_format`, the code (ooxml-edit 0.39.0), a
    category is named by that date, and the Markdown outline's chart line lists them so.
    ISO rather than the code's text: a model reads it whatever the locale, and it is the
    form `from` dates take. No definition changes.
  - Without a pattern nothing changes: dates are written in the locale's day order.
  - Definitions: +84 estimated tokens to every definition (12,228 -> 12,312), none to the
    core (2,570); the guard rises to 12,315. The strict set is unchanged. Needs ooxml-edit
    0.38.0.

- A deck's slide-number reference in a Word text tool's text (`{{slide:s:262}}`, round 6,
  R8) is refused: "slide references are for decks; a Word document has no slides. Write the
  text itself, or \{{ for the braces" -- `FORMAT.own_facts` names the prefix with that text
  (ooxml-edit 0.37.0), so it holds with no deck format loaded. Before, the braces were
  written as text. No change to any definition. Needs ooxml-edit 0.37.0.

- From ooxml-edit 0.36.0 (round 6, R5, R6): a text fact with a suffix that is no number
  format (`{{d:x/#1/avg:0.20}}`) says "'0.20' is not a number format" and lists the forms,
  not "no column 'avg:0.20'"; find_text's and replace_text's `slides` (decks only) take
  slide ids, which adds 12 estimated tokens to the core (2,558 -> 2,570) and to every
  definition (12,216 -> 12,228; the guard 12,220 -> 12,230).

- Forgiving the model's small mistakes (round 6, R2, R3, R7; ooxml-edit 0.35.0), each read
  with a line in the result's `warnings` and no change to any definition: a ref named
  `vatNote` or `vat-note` is kept as `vat_note` and `$vatNote` read as `$vat_note`, in the
  declared targets and through the tools' own `resolve` alike (refused when the folded name
  already names another range); `functions.word_set_text` as a batch op's `tool`; a key one
  level off says where it belongs (`word_sections` `top`: "top belongs one level down:
  margins.top"). `word_format` reads `top` as `space_before` and `bottom` as
  `space_after`, as pptx-agent's `ppt_format_text` does: it has no other top or bottom.

- Figures in text from a source (round 5, T4; ooxml-edit 0.33.0): `word_set_text`,
  `word_insert_text`, `word_insert_markdown` (`markdown`) and `replace_text` (`replace`)
  take references to one value, `{{d:by_topic/door/mean}}` or `{{t:checks/N-1/rating}}`
  (`:0.0`, `:#,##0`, `:0.0%` after one to format a number), and write the value in the
  session's locale (`2,2` in nl-BE, dates in its day order); the result's `data.facts`
  lists each value with its sources. `\{{` writes one literally and `{{name}}` stays as it
  is; a reference to no single value refuses the call, changing nothing. In Markdown the
  value is Markdown text, as the rest is. Not yet kept in the file, unlike a deck's: the
  provenance item keys a record by a table's or a drawing's durable id, and a paragraph's
  id changes when it is edited. The prompt: one sentence on references (199 characters,
  about 57 estimated tokens). The definitions are unchanged (every definition 12,216, guard
  12,220); the strict set is unchanged.

- A chart added with its look in one call (round 5, T2; ooxml-edit 0.32.0): `edit_chart`'s
  `add` also takes `data_labels: true`, `colors` (each series' colour in order, a pie's
  slices') and `style` with `part` (the text), the chart byte for byte the one `add` and
  the separate `show_data_labels`, `format_series`/`format_point` and `set_text_style`
  calls write (tested for column with a line series, line, pie and scatter); one undo
  step. A document's chart is sized by `width` (its height keeps Word's 432 x 252 ratio);
  `box` stays the deck's. The definitions: 63 estimated tokens in every definition
  (12,153 -> 12,216; the guard 12,155 -> 12,220), none in the core (2,558). The strict set
  is unchanged.

- Fewer rows of a source (round 5, T3; ooxml-edit 0.31.0), none of it in the definitions:
  `from` takes a row range -- `d:checks/#2:` (row 2 to the last), `d:checks/#1:#9`, and a
  workbook's `t:Sales/#1:#9` (xlsx-agent) -- each value with its sources. A table made from
  one keeps the header row repeating on each page (`w:tblHeader`), as every table from a
  source does: Word flows a long table over pages itself, so nothing like the deck's
  `continue` is needed. `set_cells` refused for want of rows now offers the row range that
  fits as `valid_options` ("..., or place fewer with d:checks/#1:#2 (nothing is cut)").
  The tool definitions, their estimated tokens and the strict set are unchanged.
- `describe` lists the session's datasets (round 5, T11; ooxml-edit 0.30.0), none of it in
  the definitions: a document's `describe` result gets `datasets` -- each one's id, columns,
  `types`, `rows` (a count) and `from` (`d1/t:Sales`, `d:by_rep`, or `application` for one
  the application kept), `stale`/`closed` when true -- so a figure placed from `d:<id>` is
  seen to have a source. Never a value; no key when the session has none.
- Dates from a source written one way (round 5, T18b; ooxml-edit 0.29.0), none of it in the
  definitions. `word_insert_markdown` and `word_edit_table` `set_cells` from a source write a `date`, `datetime` or `time` column's ISO
  8601 text -- a workbook's date column through `t:`, a derive's dates, a dataset labelled
  `date` -- in the session locale's day order, as a Python date already was (`1/5/2026`
  en-US, `5/1/2026` nl-BE), so one document no longer mixes `1/3/2026` and `2026-01-20`;
  unlabelled ISO text is written as it is. `edit_chart` categories from such a column are
  written the same way, and `set_values` matches its rows to categories written ISO (an
  older document) or in the locale. The kept provenance names cells, never values:
  unchanged. Needs ooxml-edit 0.29.0.

- Fewer wasted turns on names a model naturally writes (round 5, T6 and T8; ooxml-edit
  0.27.0), none of it in the definitions: the estimated tokens and the strict set are
  unchanged.
  - Run colours: the DrawingML names of the theme colours a deck or chart uses are read as
    Word's -- `tx1`, `tx2`, `bg1`, `bg2`, `dk1`...`lt2`, `hlink`, `folHlink` as `text1`,
    `text2`, `background1`, `background2`, `dark1`...`light2`, `hyperlink`,
    `followedHyperlink` -- and Word's own in any case and with a space before the number
    (`"Text 1"`, `"Accent 3"`; `formatting.theme_color_name`). The refusal still lists
    Word's names, and says the DrawingML ones are read as them. Chart colours take
    PowerPoint's and Word's names too (ooxml-edit's `charts.format`).
  - `word_insert_markdown` reads `columns` as `from_columns`, the name `edit_chart` uses
    for the same thing, and `word_edit_table` does when `columns` is a list of names (its
    own `columns` is split's count); each with a warning, `columns read as from_columns`.
  - Refusals say what would do (the dispatcher's): an enum value or unknown argument close
    to an allowed one says "did you mean"; `key` on a tool that takes none says keys are for
    the tools that create something; a ref name with capitals says the rule in words and a
    name that would do.

- `batch` applies its ops one by one by default (ooxml-edit 0.26.0, round 5 T1): a failing
  op -- an anchor that names nothing, an enum the schema refuses, a `$ref` a failed op would
  have made -- is skipped with its own error and the others still apply as one undo step;
  `data` then lists each op's outcome with `applied` and `failed`, and the summary names the
  ops to resend. `atomic: true` keeps the all-or-none batch. The format's new `restored`
  hook drops the document's indexes after a failed op is rolled back inside the batch.
  The definitions grow by 22 estimated tokens (core 2,535 -> 2,558, about 3,786 counted;
  every definition 12,131 -> 12,153, guard 12,150 -> 12,155); the strict set is unchanged.
  The golden transcripts replay unchanged: a batch whose ops all apply returns what it did.
- Source addresses in the saved file (ooxml-edit 0.25.0): where a table's or a chart's values
  came from -- the record of the result's `from` (`ooxml_edit.provenance`: the source
  without the session's handle, the source document's name, its version, per column the
  rows and their sources) -- is now kept in the document, where X1 kept it in the result
  only. One custom XML item related from the document part, the shape Word for Mac keeps
  through open, edit and save (measured 2026-10-14): `customXml/itemN.xml`
  (`<prov:sources xmlns:prov="urn:uvrt:docx-agent:provenance:v1">`, one
  `<prov:source kind="table|chart" key="...">` per object holding the compact JSON record),
  `itemPropsN.xml` with `ds:schemaRef` that namespace, a `customXml` relationship from
  `word/document.xml`. A table is keyed by its `t:` id (its first row's `w14:paraId`, kept
  by Word because every paragraph and row is stamped), a chart by its `d:` id (`docPr`).
  Other custom XML items are left as they are; the last record dropped takes the item, its
  properties and the relationship away, all in the call's undo step.
  - The docx format's `store_provenance` and `read_provenance` hooks:
    `word_insert_markdown`'s and `set_cells`' `from` call `call.keep_provenance`, and the
    shared `edit_chart` keeps a chart's. `session.provenance(doc)` and the new
    `Document.provenance()` read `{address: record}` for the tables and charts there are
    with tracked changes accepted; its `ignored` counts the entries left out (object gone,
    or not a record). `Document.store_provenance(address, record)` keeps one, `None` drops
    it.
  - Kept true, or dropped: `set_cells` without `from` over the block drops those columns'
    entries; a row inserted or deleted above the block shifts it, below it leaves it, inside
    it drops the record; a column inserted shifts the entries right of it, one deleted drops
    its entry and shifts the rest; merge and split drop it; a record with no column left is
    dropped. Rows are counted with tracked changes accepted. Accepting changes keeps the
    record; rejecting any change in a recorded table drops it (its old values may be
    back). A table renamed by a row at its top takes its record to the new id.
  - Deletes and copies: every outermost edit and batch prunes the entries whose table or
    chart is no longer in the file, so a deletion drops its record in its own undo step and
    undo brings both back; a save prunes nothing, and an entry whose object another program
    deleted is left out on reading and pruned by the next edit. A copied table (or chart)
    gets new ids, so no record -- never a shared one.
  - `word_edit_table`'s `insert_row` before row 0, and `delete_row` of row 0, failed with
    `not_found` (the table's id is its first row's, and the result looked the old one up);
    they now return the table under its new id, with `renamed` saying so.
  - No tool definition changes (about 12,131 estimated tokens, the guard 12,150); every
    `strict_problems` stays empty. ooxml-edit 0.25.0 is the floor.

- Tables from data (X1): `word_insert_markdown` (as a third choice beside `markdown` and
  `blob`) and `word_edit_table`'s `set_cells` take `from` -- a dataset `d:<id>` or another
  open document's table `t:<name>`, as ooxml-edit 0.22.0's `edit_chart` does -- with
  `from_columns` (the source's columns by name, in order; default all) and `header` (the
  header row's texts; `[]` for none; default the column names), the behaviour and result
  of pptx-agent's tables from data. Every source row is placed; numbers are written as
  chart category labels are (General, the session locale's decimal separator), dates as the
  source gives them, line breaks as line breaks in the cell's one paragraph, the text
  literally. A new table is the source's size (no `rows`/`columns`), written as a Markdown
  table is (`insert_blocks`, a no-header option in the Markdown table model: no
  `w:tblHeader`, `tblLook` `firstRow` 0); `set_cells` writes from row `index`. A source over
  63 columns, 4,096 rows or 5,000 cells, or too big for the table written into, is refused,
  never cut; a block over a merged cell is refused. `data.from` gives the source and, per
  placed column, its table column, source rows and their sources; none of it is saved.
  The result gives the table's id and size, not its Markdown (the caller has the data).
  One call is one undo step, tracked while tracking is on.
- `d:` is a drawing (`d:3`) and a dataset (`d:<id>`): the docx format's `source_hint`
  (ooxml-edit 0.23.0) says `d:3 is a drawing in this document, not a dataset` when a source
  argument (`from`, `edit_chart`'s too) is given a drawing's id. No argument that takes a
  drawing is a source.
- Every definition grows by 194 estimated tokens (about 11,933 -> 12,127; the guard 11,950 ->
  12,150), the core not at all. word_insert_markdown (seven optional parameters) stays
  strict; edit_smartart no longer fits Claude's 24 optional parameters and is sent
  non-strict. ooxml-edit 0.23.0 is the floor.
- A new table's paragraph and row ids are drawn once per seed instead of two at a time
  (the same ids): writing a 5,000-cell table took 80 s, now under one.

- The user's locale (ooxml-common 0.15.0's `Locale`, ooxml-edit 0.19.0's
  `Toolbox(locale=...)`): `Document.locale` and `Document.new(locale=...)`, set from the
  session for every document that joins it. Every layout and render passes it to docx2svg
  (`ConvertOptions(locale=...)`) -- `render_svg`, `render_png`, `layout()`, the reflow in
  each edit's checks, field and TOC page numbers, the `render` tool's worker (a subprocess
  worker too) and the layout worker; the locale keys the render and layout caches. A new
  chart (`insert_chart`) gets `add_chart(..., locale=)`, and its text takes the locale's
  language where the document states none, where it took en-US. en-US without one, never
  the server's. No tool definition changes.
- **Changed output:** a new blank document's `w:decimalSymbol` and `w:listSeparator` are
  the locale's, so `Document.new()` without one writes en-US's `.` and `,` where it wrote
  `,` and `;` (the measuring Word's, Dutch, metric) -- accepted. A locale with a decimal
  comma writes those again, part for part. A new document's language, not given, is the
  locale's (en-US without one). A Letter page wrote `.` and `,` already: unchanged.
- `blank.Locale` is split: the page's margins, distances, tab stop and hyphenation zone are
  `blank.PageDefaults` (`Document.new(page_defaults=...)`; `blank.METRIC`, `blank.US`), the
  separators come from the shared `Locale`. `blank.Locale`, and `METRIC` or `US` given as
  `locale=`, are deprecated (`DeprecationWarning`) and write what they wrote. With docx2svg
  #8 a decimal tab stop aligns on the locale's separator: `.` by default where docx2svg
  aligned on `,`.
- ooxml-edit 0.18.0 makes workbooks a shared-tool kind, and the shared definitions every
  Word request carries grow with it (`describe`, `find_text`, `new_document`'s `kind`,
  `save_document`'s `format`): the core 2,471 -> 2,535 estimated (about 3,752 counted by
  the proxy, within 6,000), every definition 11,880; the guard rises to 11,950.
  `save_document` refuses a format that is not a document's (`xlsx`, `xlsm`, `xltx`) with
  `invalid_arguments` naming docx, dotx and markdown, where it would have failed as
  `not_found`.
- Rendering and layout in a daemonic process (a Celery prefork worker's child; ooxml-edit
  0.17.0): `render_pages` and `layout.convert_bytes` are registered worker tasks, so
  ooxml-edit's subprocess workers run them there -- in parallel, with deadlines that kill --
  instead of in-process.
- Chart formatting (production feedback round 3, G1-G4; ooxml-edit 0.15.0): axis scales,
  gridlines, series and point colours and markers, combination charts, chart text and point
  labels through `document.chart(...)` and `edit_chart`'s new actions, in Word's sizes;
  `insert_chart` takes `radar_filled` and `bubble`, `category_order`, `gridlines` and
  `bubble_scale`. Word 16 opens and draws every new construct unprompted and keeps it on a
  save. The every-definition guard rises to 11,850 (11,774 estimated, +646), the core
  unchanged; w3's golden records `read`'s new keys (`scales`, `types`).
- `render` rasterises, and `check` lays out, a snapshot with the document's lock let go:
  the bytes and version are taken under the lock (with `validate` and `fields`, which a
  check reads from the same version), the worker draws or lays them out while other calls
  may edit the document, and the result -- cached under the snapshot's version -- reports
  that version. A layout finished after an edit is mapped to ids on a copy opened from the
  snapshot's bytes. Inside a batch, unchanged. Needs ooxml-edit 0.14.0 (production
  feedback round 3, A6).
- `render`'s and `check`'s `slides` (read as pages) take numbers only: ooxml-edit 0.14 lets
  a deck name slides by id there, and an id given for a document is refused, naming
  `pages`; `pages` itself stays numeric (`"1"` is refused: `pages[0] must be a number`).
- Python 3.14 and 3.15: CI runs the suite on both, on Linux, macOS and Windows, and the
  classifiers declare them. `requires-python` stays `>=3.10`. Python 3.14 made
  `forkserver` Linux's default start method (`fork` before); the worker pool names `spawn`
  itself, so nothing changes, and a test now runs the layout and render tools, with the
  application's font folders, in a worker under every start method the platform has.
- The golden transcripts hold on every CI runner, not only on a Mac with Office: each
  recorded result also carries `data_keys` (its data's schema) and `data_sha_core` (its data
  less what the layout measures), and `tests/test_tools_goldens.py` replays every
  transcript everywhere, comparing all but the layout (defined once in
  `tests/goldens_replay.py`). A result that gains a key -- as `coverage` did, unnoticed by
  CI -- now fails on Linux, macOS and Windows. `tools/refresh_goldens.py` re-records them,
  refusing unless only the named new keys changed and every saved document is unchanged
  (CONTRIBUTING.md, "Golden transcripts").
- The application's own font folders, for the tools and the library: `Toolbox(font_dirs=...)`
  (or a session's own, ooxml-edit 0.13) sets `Document.font_dirs` on every document the
  session opens or makes, and every layout and render uses them -- reflow, `coverage` in
  `render`, `check` and `save_document`, fields' and a TOC's page numbers, PNGs -- in the
  worker process too: the folders are resolved where the toolbox runs (`Document.font_dirs`,
  else `OOXML_FONT_DIRS`) and passed as docx2svg's `font_dirs`, so they also key the layout
  and render caches. No tool definition or prompt changes. Before, a face only in such a
  folder was reported missing and the layout incomplete. Needs ooxml-common 0.8.0 and
  ooxml-edit 0.13.0.
- `check` (with `reflow`), `render` and `save_document` return `coverage`, from docx2svg's
  coverage summary: whether the layout is complete, the blocks laid out, where it stopped
  (by id), header and footer stops, and the faces substituted with open ones or missing.
  "Check passed" can now be told apart from "couldn't check". In the library:
  `DocumentLayout.coverage` and `coverage_facts()`. Needs docx2svg with
  `docx2svg.coverage`.
- `coverage` gains `status`: `complete`, `approximate` or `partial`. When docx2svg laid a
  place out by a rule it has not measured instead of stopping (for example a floating
  drawing in a table cell at an unmeasured position), `approximations` lists the first
  five with page, reason, element path and message, and `approximations_total` gives the
  count when there are more. Needs docx2svg with `Coverage.status` (uvrt/docx2svg#5); an
  older docx2svg still gets `status` derived from `complete`. The golden transcripts'
  data digests are re-recorded for the new key.
- Markdown: a line break that ends its paragraph (a cover page's Shift+Enter) is written
  as `<br>`. It was written as `\`, which CommonMark reads back as a literal backslash at
  the end of a block. When reading Markdown, `<br>`, `<br/>` and `<br />` are line breaks,
  and a paragraph that is only `<br>` is a paragraph of line breaks.
- The invalid `\h` escape in `to_markdown`'s docstring is fixed. CI now compiles the
  sources with syntax warnings as errors.
- README: which fonts the layout needs, and the open substitutes.
- `undo` refuses ooxml-edit 0.12's `scope` (`invalid_arguments`): a document undoes
  document-wide, since every edit shares its body part.
- `edit_chart` `add` makes a radar chart (`chart_type: "radar"`), as Word inserts one:
  lines in the theme's accents, the legend at the top (measured on Office for Mac 16).
  Without `position`, a new chart's legend is where the application puts it. Needs
  ooxml-edit 0.11.0.
- Golden w14-supplier-radar (a supplier comparison with a caption): a radar chart from a CSV.

## 0.0.1 -- 2026-10-08 (initial public release)

Developed 2026-10-03 to 2026-10-08:

- **E0:** a lossless package on [`ooxml-edit`](https://github.com/uvrt/ooxml-edit), live
  views with stable ids, undo, validity checks, rendering and reflow feedback through
  [`docx2svg`](https://github.com/uvrt/docx2svg), and Microsoft Word as the oracle under a
  machine-wide lock.
- **E1-E3:** text ranges and anchors, find and replace across runs, styles and direct
  formatting, lists, hyperlinks, bookmarks, cross-references and pictures; Markdown with
  ids out and in (in the document's own styles); tracked changes and comments.
- **E4-E6:** sections, headers and footers, notes, fields and tables of contents; tables,
  floating drawings, text boxes, shapes and content controls; new documents and templates,
  blocks copied between documents, compatibility-mode upgrade, properties.
- **Charts and SmartArt** wherever Word holds them, with their data and embedded
  workbooks kept in step.
- **Agent tools** (`docx_agent.tools`) on `ooxml_edit.tools`, documented in
  `SUPPORTED.md` and `GUIDANCE.md`, with golden transcripts of the trial's Word tasks.
