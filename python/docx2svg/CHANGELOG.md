# Changelog

docx2svg has not been released to PyPI. Each version that reaches `main` is tagged
`v<version>`, from 0.2.0, the first tagged. The public repository starts from a single
snapshot commit; the development history before it is summarised here.
[`ROADMAP.md`](ROADMAP.md) records every measurement in detail.

## 0.16.9 -- v2026.12.30

### Changed

- **Your own fonts now go before installed ones.** A font in a folder you name (`font_dirs`, else `OOXML_FONT_DIRS`) is used before a copy that
  happens to be installed on the computer, for line breaks and for pictures, face by face. Until now the installed copy was used. Text in
  charts and drawings follows. Nothing changes where you name no folder.
- One limit in Word documents: a variable font whose default is not its regular, such as Raleway, is not found by its family name in your
  folder. An installed copy is then used, as before. Give the static files of such a font instead.

### Fixed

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

## 0.16.8 -- v2026.12.28.1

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

## 0.16.7 -- v2026.12.28

### Fixed

- Charts write their numbers as Word does: `General` in full in labels (1234.5678, not 1234.57) and in nine characters along an
  axis, dates in labels as dates, and an axis of shares in its own number format where it has one.

- A character a page's face does not have is drawn, in pictures and in text as outlines, in a face
  chosen by Word's fallback order, then by the text's style and weight, not in the first face that
  has it (which could be a slanted one). In a chart's or a text box's line only that character
  changes face.
- Text as outlines keeps its size where one line mixes faces with other units per em.

## 0.16.6 -- v2026.12.26

### Changed

- **Python 3.11 or later and, on Linux, glibc 2.28 or later are required** (they were 3.10 and
  2.17; glibc for ooxml-core's wheels, which this package installs).

### Fixed

- A table nested in a shaded cell keeps its borders when rendered: before, the cell's shading was drawn over them. Its borders and shading now stop at the edges of its cell, as on Word's screen; its text is still drawn whole.
- A cell under a border thinner than its neighbour's is shaded up to its own border, and the borders below a table's last row all start at the same height.
- A paragraph with borders or shading that wraps beside a drawing, or goes on in another text column, keeps its bottom border and has its own box in each column.

- A paragraph's borders and shading are drawn in table cells too when rendered, cut off at the cell's edges as Word cuts them: before, they were missing, and white text on a dark shaded paragraph in a cell could not be seen.
- Neighbouring paragraphs that share one box keep it over the space between them, and the border between them lies inside the side borders. Shaded neighbours without borders are shaded over that space too.
- The box of a paragraph with a hanging indent, such as a list item, starts at its first line.

## 0.16.5 -- v2026.12.25.2

### Fixed

- Bold text in a font that has no bold of its own, where the font itself is at hand (Open Sans Light,
  Raleway Light), is drawn as Word draws it: the font's own letters, thickened by a line of the text's
  colour round them. It looked like plain text. Pages do not reflow.

## 0.16.4 -- v2026.12.24.1

### Fixed

- **Security: `svg_to_png` and `outline_svg` open no file a picture in the SVG links to**, nor does
  drawing a document's pages. Such an image file of the machine was opened, and drawn into the PNG.
  Only pictures held in the SVG are drawn, as before.

## 0.16.3 -- v2026.12.23

### Fixed

- More documents are drawn whole, from ooxml-core's layout: one whose header or footer holds a frame (`w:framePr`, often around the page number), and one with a floating table nested in a table's cell. Before, both were refused. Some frames are still refused, with the paragraph and the reason named: one that reaches the body's text, one that an inside or outside alignment gives another height on every other page, one with a table that would go beside it, and one with a floating drawing in it. A frame, drop caps too, now takes each attribute it does not state from the style it is based on, so such a paragraph can move.

## 0.16.2 -- v2026.12.18

### Changed

- Italic and bold-italic text in charts, metafiles and text effects is measured with the italic cut's own advances, as docx-agent's `render` measures it. Body text is unchanged.

## 0.16.1 -- v2026.12.16.1

### Fixed

- Pages follow Word in more documents, from ooxml-core's layout: field results Word does not draw (an instruction that is empty or begins with a digit or punctuation), the text after right, centre and decimal tabs, a custom stop at the hanging indent, and stops past the right margin in compatibility mode 15. Page counts can change in documents with such fields or tabs.

## 0.16.0 -- v2026.12.16

### Changed

- The application's font folders and Word's folders now come from the Rust core (`ooxml_core.user_font_dirs`, `ooxml_core.word_font_folders`), not from ooxml-common; the folders and their order are unchanged. `docx2svg.rust.font_dirs(options)` now returns `(location, path)` pairs (`"bundle"` for Word's own bundle), the form `WordFonts` takes. The warning for a folder on a slow file system is logged on `ooxml_core.fonts` (phase 5, Python inventory PR 7).

- **Text as outlines is drawn from the rasteriser's own layout** (`ConvertOptions(text="outlines")`, `--text outlines`, `docx2svg.png.outline_svg`; phase 5, Python inventory PR 8). The glyphs are now taken from resvg's own text layout in the Rust core (`ooxml_core`), with the same faces, fallbacks, shaping and positions as the PNG. A Python re-implementation of that layout no longer does it. Right-to-left and complex-script text, `rotate`, vertical text, `textPath` and `<style>` sheets are now outlined, where before they were kept as text. A text with a colour or bitmap face, or a pattern fill, is still kept as text with a `text-not-outlined` warning.
- **Glyph ids change.** A glyph's id is still `g` plus base-62 digits of its outline's SHA-1, but the outline is now written as resvg reads it. The same glyph therefore gets a new id: a glyph set (`ConvertOptions(glyphs={})`) kept from an earlier version does not match the pages drawn now. Draw it again.
- **A text holding a link** (`<a>`) is now also kept, transparent, over its outlines (the selectable layer, for that text alone), so the link stays clickable. Before, the link wrapped the outlines themselves.
- `docx2svg.png.outline_svg` now returns `docx2svg.png.Outlined` (`svg`, `kept`, `glyphs`), with `kept` as `docx2svg.png.KeptText` (`reason`, `family`, `sample`, `message`), in place of `ooxml_common.outlines.Outlined`. Its `missing` and `outlined` fields are gone.

### Fixed

- Pages follow Word in more documents, from ooxml-core's layout: decimal measures without a unit, autospacing in table cells, hidden paragraphs, a face the machine lacks (Calibri or Cambria, or the font table's `w:altName`), symbol bullets in a missing symbol face, rows, floating tables and nested tables at the page's foot, bold cuts that name themselves regular, and text around drawings wrapped top and bottom.

### Removed

- `docx2svg.png.drawing_plan` and `docx2svg.png.DrawingPlan` are removed (phase 5, Python inventory PR 8). Nothing in docx2svg called them since text as outlines moved into the Rust core: `svg_to_png` and `outline_svg` plan the passes themselves.
  Instead: none needed. `svg_to_png` and `outline_svg` draw a text whose face shares its name with another one in the right pass on their own.

## 0.15.1 -- v2026.12.01

### Changed

- `page_setup(options, raster=...)` hands the Rust host the faces its `render` draws pages with (a
  `page_raster`); it needs ooxml-core 0.13.0.

## 0.15.0 -- v2026.11.25

### Changed

docx2svg draws with the Rust core (lane svg-thin): `convert_docx_to_svg`, `convert_docx`,
`convert_docx_to_png` and the command line lay a document out with `ooxml_core.WordPages` and draw it as
docx-agent's `render` does: the same page SVG, and PNG drawn by the same raster with the same faces (at 300
dpi unless a size is given). Pages differ from docx2svg 0.14's where
the Rust layout follows Word more closely; Word is the reference. `Conversion.layout` is now the
`ooxml_core.LaidPages` (it was docx2svg's Python `Layout`). A document the layout does not lay out yet
raises `LayoutError`, now a subclass of `NotImplementedError` that says why and what to do instead. A page
drawn but not yet as Word draws it is a `drawn-not-as-word` warning. `resolve_path` resolves a path with
the Rust Word model's rules (`ooxml_core.element_path`). docx2svg now depends on ooxml-core and no longer
on resvg-py; the `png` extra installs nothing extra and is removed in the next release.

### Removed

- `docx2svg.rust` no longer lays documents out: `Engine`, `RustLayout`, `RustPage`, `svgs`, `page_png`,
  `fallbacks` and `count_fallback` are gone, and with them the dual path where a version the Rust layout did
  not lay out was laid out by docx2svg's Python layout instead. The module keeps what a Rust session lays its
  documents out with (`page_setup`, `engine_key`, `memory_budget`, `word_fonts`); `page_setup` now raises
  `ValueError` for options the Rust layout does not take instead of answering `None`. docx2svg's own layout
  (`lay_out_docx`, `convert_docx_to_svg`) is unchanged.

  Instead: a Rust session's own page engine (`ooxml_core.Session.pages`, set with `page_setup`) lays a
  document out and renders it; a version it does not lay out yet is refused by the tools as not supported,
  with a way out.

docx2svg's Python layout modules are gone (lane svg-thin, PR 2): `layout`, `paginate`, `relayout`, `linebreak`,
`lines`, `measure`, `fonts`, `hyphenate`, `model`, `parse`, `resolve`, `table`, `svg`, `drawing`, `chart`,
`diagram`, `fields`, `notes`, `floating`, `wrap`, `vertical`, `outlines`, `scope`, `recorded`, `opc`, `units`,
`xmlutil`. They were never public; the thin layer did not use them since the previous release. The
hyphenation patterns moved to the Rust core (ooxml-text). `docx2svg.coverage` keeps only `Coverage`, `StopInfo`
and `coverage_from`; `docx2svg.paths` only `resolve_path`; `docx2svg.errors.failure` is gone.
Instead: the public functions (`convert_docx_to_svg`, `convert_docx`, `convert_docx_to_png`, `svg_to_png`,
`resolve_path`), and `docx2svg.rust.word_pages(options).lay_out(data)` for the laid-out document
(`ooxml_core.LaidPages`).

docx2svg's Python layout is gone (lane svg-thin, cut-python-from-start): docx2svg is a thin layer over the
Rust core's layout and drawing (ooxml-core), the engine docx-agent's `render` draws with. Withdrawn, each
answering with what to use instead when asked for (`docx2svg.WITHDRAWN`, for one release): `lay_out_docx`,
`convert_docx_to_layout`, `page_svgs`, `parsed_document`, `drawn_faces`, `warm`, `scan_fonts`, and the
Python model and parser's names `Document`, `Paragraph`, `Run`, `Section`, `PageMargins`, `PageSize`,
`PageInfo`, `Package`, `parse_document`, `parse_package`. `ConvertOptions.advances`, `metrics`,
`decorations` and `names` are refused (`ValueError`) for one release, then removed. `svg_to_png` and
`convert_docx_to_png` take `backend="auto"` or `"resvg"` only (cairosvg is refused). docx2svg's submodules
(`layout`, `paginate`, `fonts`, `model`, `parse`, ...) were never public and go in the next release.
Instead: `convert_docx_to_svg`, `convert_docx_to_png` and `convert_docx` as before; for a layout to keep,
`docx2svg.rust.word_pages(options).lay_out(data)` (an `ooxml_core.LaidPages`: `.svg(page)`,
`.pngs(pages, raster)`, `.pages()`, `.page(n)`, `.coverage_summary()`; `WordPages.update(parts)` lays a
changed version out from the last one); for the model, docx-agent's `word_read` and `word_inspect`; for
measuring, `font_dirs` and `font_substitutes`; for cairosvg, rasterise `convert_docx_to_svg`'s pages
yourself.

## 0.14.0 -- v2026.11.23

- **`docx2svg.rust` keeps less again (lane L4f):** lines' heights, cells' stacked lines,
  geometries, cells' resolved formats and painted spans' pens are kept compact or shared in
  Rust (ooxml-core 0.10.0). Its measures at 2,988 pages: 311 -> 192 MB; 350 pages painted:
  109 -> 77 MB. Pages and SVG are unchanged.

- **`docx2svg.rust` keeps half the memory for its measures (lane L4e):** the Rust text
  engine's pieces are 104 bytes each, were 208 (ooxml-core 0.10.0).Its measures at 350 pages: 353 -> 149 MB.

- **`docx2svg.rust`, read lightly (lane L4b):** a page's rules, pictures and floats are read
  without its lines; a span's pens become `Fraction`s only when read; `RustLayout.ids_of`
  and `line_texts`.

- **`docx2svg.rust.memory_budget()`** (lane L4b): the process's `ooxml_core.MemoryBudget`,
  which every `Engine` counts in -- its memos held, its pages' paint within the limit,
  kept in Rust -- and from which a host reserves the layouts it keeps. A `RustLayout`
  keeps four pages as docx2svg's objects for its readers (was 24): the rest are read again
  from the paint Rust keeps.

- **`docx2svg.rust`** (lane L4): the layout in Rust (`ooxml_core.WordPages`), read as
  docx2svg's `Layout` -- `pages` whose frame, `info` and `blocks` are there at once and
  whose lines, spans, rules, pictures and floats are painted in Rust when first read --
  with each page's SVG drawn in Rust, byte for byte `page_svgs`'. `Engine` lays the
  versions of one document out, each from the one before; a version or option it does not
  take is `None`, counted by reason (`fallbacks()`). Held in Rust, a `RustLayout` is never
  pickled. `tests/test_rust_layout.py` holds it to the Python layout on every fixture.
- Lane L4c: a page's drawings are painted in Rust (`ooxml_word_pages::drawings`) --
  pictures, shapes, groups and charts, floating or inline, with what `drawing.draw` and
  `chart.py` say of them -- so a document holding them is laid out in Rust too.
  `RustLayout.page_svg` takes no painter any more.
- Lane L4d: SmartArt, VML shapes and VML text paths (watermarks) are painted in Rust too,
  and a document with a chart is laid out in Rust in any locale: `Engine` is made for the
  options' whole `Locale` (separators, date order, list separator and language). A
  `RustLayout` float's `primitives` carry the face a text path is drawn in, for
  `drawn_faces`.
- `drawn_faces` counts the faces a chart's or a SmartArt diagram's text is drawn in (read from
  its markup, `drawing.markup_faces`), so the rasteriser is handed their files: a page whose
  body named no such face drew the chart's words and numbers in whatever face answered the
  generic family, or, where none did (Linux with the open substitutes), none at all.

### Added

`docx2svg.rust.page_setup(options)` (lane H7b): what a Rust session lays its documents out
with for these options -- an `ooxml_core.PageSetup` of the fonts `word_fonts` finds, the
engines' locale, decimal tab and glyph size, counted in the process's memory budget -- and `engine_key(options)`, what an engine for them is made for -- so the
session keeps each document's engine itself; `None` for options the Rust layout does not take.

### Fixed

`docx2svg.rust` (lane CL1): a version whose body holds a paragraph the Rust layout draws as a
placeholder is laid out in Rust (it fell back to the Python layout before): its
`placeholders` and its coverage (`partial`, the placeholder's block not among
`blocks_laid_out`) come from Rust. With `paginate.CARRY_ON` off the Rust layout is not used
(it always carries on): the fallback is counted as `layout stops`.

`docx2svg.rust` (lane LT1): a page laid out in Rust gives its text boxes' lines -- each
floating drawing's `lines`, in page coordinates -- and `RustPage.text_lines()` lists them in
paint order with the page's own, as docx2svg's Python layout does (ooxml-core's
`LaidPages.page`). Before, a paragraph in a text box was drawn in the page's SVG but was
not among its lines: docx-agent's `ids_on_page` left it out and `drawn_faces` missed its
faces.

## 0.13.1 -- unreleased

- `MeasureStore.forget(lineage)`: drop what one lineage measured -- docx-agent's layout workers
  let go of a closed document's measurements with it (round 58).

## 0.13.0 -- unreleased

- **A table style's regions drawn as Word draws them** (round 58, measured in Word 16.106 for
  Mac by docx-agent's `tools/table_regions_probe.py`; its tests compare this drawing of the
  probe document with Word's, cell by cell and line by line):
  - where conditional formats overlap, a column band is over a row band (ECMA-376 orders
    them the other way): row band, column band, first/last column, first/last row, corner;
  - a `w:tblStylePr` of type `wholeTable` is drawn nowhere (the style's own properties are
    the whole table's);
  - every row at the top marked to repeat (`w:tblHeader`) is the header row when its option
    is on, and the row bands count from the row after them (header option off: those rows
    are even bands);
  - band sizes above 1 (`w:tblStyleRowBandSize`, `w:tblStyleColBandSize`) band several rows
    or columns at a time: `cell_conditions` now says bands as positions (`hBand:<n>`,
    `vBand:<n>`) and `resolve.cascade.banded` names them against the style's sizes
    (`cell_conditions` takes the header rows; `parse.document.leading_header_rows` counts
    them);
  - a region's borders are the region's: a row region's `left` at its rows' start, `right` at
    their end, `insideV` between its cells, `insideH` between its rows; a column region's
    `top` on the table's first row, `bottom` on its last;
  - text whose colour is automatic is drawn white on a cell fill darker than Rec. 601 luma 60
    (`layout.automatic_text_on_cell`: grey 3B white, 3C black).

## 0.12.1 -- unreleased

- **A layout made from a previous one says its substituted faces as a full layout does.**
  It measures with the previous layout's faces, whose record lists each substituted face in
  the order the earlier versions first met it; the coverage's `substituted_fonts` and the
  `font-substituted` warnings listed them in that order, so the same bytes were said
  differently after different earlier layouts (two writers' checks on one document,
  depending on which layout each was made from). They are now said in the order the
  layout's body draws their faces, page by page, then the others as recorded
  (`docx2svg.coverage.in_layout_order`): the order a full layout says them in.

## 0.12.0 -- unreleased

- **A layout from a previous one costs what the edit changed** (round 57, lane R). On a
  made-up 295-page report with a table of contents and a "Page X of Y" footer, laying it out
  again after one edit took 1.1-9.3 s of CPU; where it went: renumbering the kept pages'
  paths (a walk of every glyph: up to 5 s after an inserted block), measuring again every
  table after an inserted block (its key held its block number), drawing every line of the
  pages after an edit that moves text on (up to 125 pages, each line drawn again though only
  its height on the page changed), each page's footer laid out and drawn again, and per
  layout reading the whole main part twice (the body's elements; the paragraphs' features).
  Now, kept in the process (a pickled layout leaves them out, as the parse kept in round 41):
  a table that only moved keeps its measurements, its paragraphs' block numbers moved
  (`table.rebased`); a line of a paragraph or cell with the same measurements is taken from
  the layout that drew it, moved to where its pitch starts (`layout._Placer._body_line`,
  `_cell_line`: not a line broken beside a drawing, in columns, or with its paragraph's
  floating drawings; not one whose drawing added a rule, a picture or a warning); a header
  or footer with the same texts on a page of the same size is drawn once (`_draw_story`);
  only the body elements between the first and last bytes that differ are scanned and read
  for their features (`relayout.scan_body`, `scope.kept_features`); renumbering copies a
  span, rule or line only where its path moved; a section's page count and a twip length are
  found once. Same report, CPU per edit (best of three; five edit kinds at the start, middle
  and end): 1.1-9.3 s before, 0.87-1.9 s after; the 15 edits 44.3 s -> 18.1 s; without the
  contents and footer 30.4 s -> 12.6 s; a whole layout 24.4 -> 21.4 s. The layout is the
  same: every page's SVG byte for byte against a full layout for all 30 edits, and
  `tests/test_relayout.py`'s property over random edits (its full set too); new
  `tests/test_relayout_reuse.py`. Layout state format 5.

## 0.11.14 -- unreleased

- **An empty cell merged away with tracking on is drawn merged** (round 54 follow-up, lane
  K). docx-agent 0.1.100 writes a tracked merge as `w:cellDel` cells with their content and
  marks kept; Word's Accept All gives such a cell to the cell before it, and removes it
  only when its content and its own paragraph marks are all deleted (measured by lane M,
  Word 16.106 for Mac). The final view counted only text as kept, so an empty cell merged
  away was drawn removed, the row's later cells a column left (472 px off Word's Accept
  All). A paragraph mark not deleted now counts as kept, the same rule as docx-agent's
  accept: `m-empty` and a cell whose text alone is deleted are exact (0 px, every rule
  pixel); the other merges and the revision probe (79 / 79) are unchanged. ROADMAP.md,
  stage 7f.

## 0.11.13 -- unreleased

- **Deleted paragraph marks at a table's edge are drawn as Accept All leaves them** (round
  54 follow-up, lane J). The final view is the document with every revision accepted
  (0.11.12 for a table's structure); for a deleted mark with no paragraph after it in its
  container it still drew Word's *No Markup* screen, which keeps the paragraph where it
  stands. Measured with Word 16.106 for Mac (the revision probe, nine cases more, exported
  with every revision accepted and saved accepted; ROADMAP.md, "Revisions -- measured",
  R.3): **before a table** the paragraph joins the first cell's first paragraph, under its
  properties; **at a cell's end** the cell takes the next cell of its row in (its last
  paragraph joined to the next cell's first, the next cell's grid columns gone where no
  other row covers them), a row's first cell's other paragraphs leave the table before that
  row (the table split there in a later row), and a cell with no next cell in its row goes
  with its content, as Word's Accept All loses it. **Below mode 15 no joined line is drawn
  lower** (R.4 was Word's screen only; Accept All draws none). The whole revision probe is
  scored against Word's Accept All now: 79 / 79 cases, every line, glyph and rule pixel, in
  every setting (before: 64 / 79 in mode 15, 55 / 79 below it -- the 15 and 24 cases where
  Word's screen differs, drawn as the screen). Word's screen lines for those cases are kept in the fixture as a
  measurement. A table the final view moves content into or out of is laid out afresh by
  an incremental layout (`Table.joined`), as a full layout lays it out.

## 0.11.12 -- unreleased

- **A table's pending structure changes are drawn as Accept All leaves them** (production
  round 54, R110). The final view is the document with every revision accepted; for a
  table's structure that is not Word's *No Markup* screen, which keeps drawing a cell with a
  pending deletion (`w:cellDel`: a tracked column deletion, a tracked merge's cell merged
  away) until it is accepted. A column deleted with tracking on was drawn empty at its width
  (round 53's rule); now the cell is left out and the grid columns only such cells cover go
  with it, the other columns keeping their widths -- measured with Word for Mac on a
  four-column table with no width, fixed and 100 % (ROADMAP.md, "Tables -- measured", stage
  7f): every glyph where Word's Accept All draws it, every rule pixel (before: the last
  column 471 px right). A deleted cell whose content is not deleted widens the cell before it, as Word's Accept
  All does (measured); a row all of whose cells are deleted goes; `w:cellMerge` merges down
  as accepting does. docx-agent's tracked table edits scored against Word's Accept All:
  exact but for a merge across a body row, whose Accept All in Word keeps a widened grid
  (recorded in ROADMAP.md as an approximation). Cells' paths name the document's own rows and cells
  (`Table.cell_paths`), deleted ones counted. The grid-mismatch probe (its tracked merges now a
  document of their own) and the revision probe's cell cases are scored against Word's
  Accept All now.

## 0.11.11 -- unreleased

- **A row off its table's grid is laid out as Word lays it out** (production round 53,
  R107). A table holding a row whose cells reach past `w:tblGrid` -- a row copied from a
  table of another grid, a cell added without a grid column, Word's own form of a tracked
  merge or column deletion (the cell merged away kept, with `w:cellDel`) -- stopped every
  layout with an `IndexError` (`table.cell_box`). Measured
  (`tools/make_grid_mismatch_probe.py`, ROADMAP.md "Tables -- measured", stage 7e): Word
  widens the grid to the row, each added column its cell's width past the grid (360 twips
  where it states none); **a fixed table is drawn at its `w:tblW`** (in every fixed table:
  four 2,000-twip columns in a 6,000-twip table are four of 1,500), each column keeping its
  margins; a cell with `w:cellDel` is drawn (its room) in the final view until accepted;
  the row above's bottom border runs past a shorter row's end. Every grid line is clamped
  to the grid's. A table off its grid is warned of (`table-grid-mismatch`: its path, its
  rows); a failure laying out or drawing a table is raised as **`docx2svg.LayoutError`**
  (new, public), naming the table's path, the failure its cause. 1,901 glyphs a document,
  each within a twip of Word's (`tests/test_grid_mismatch.py`). Every page's SVG of 72
  documents (this repository's fixtures and local corpora, docx-agent's fixtures) is 0.11.10's
  byte for byte, and every recorded probe scores as before.

## 0.11.10 -- unreleased

- **The parse kept between versions, in the process that laid them out** (production round
  41). A layout made from the one before still parsed the new version whole: unzipped, read
  every part and built the model of every block of the body, and digested every element
  of it to find what changed. A layout that keeps its state now keeps, in its process only
  (a pickle of the layout leaves them out, as a worker's layout handed to its caller):
  - **the body's blocks** (`docx2svg.parse.document.KeptBlocks`): a top-level paragraph's or
    table's model is made from its element's bytes, the namespaces around it and the
    theme's colours as the settings map them -- nothing else -- so the next version takes it
    as it was where those are the same, and builds only the others. A paragraph takes its
    new place (its path); a table or a content control is kept by its place too. A block
    inside a field that spans blocks (a table of contents' line) is kept where its parse
    changed none of the fields open at it, and taken where they are in the same state (all
    its parse reads of them); the blocks opening and closing such a field are built. An
    element whose bytes occur twice in a document is built the second time, so no two
    blocks share an object.
  - **the body's segments by their bytes**: the next version digests only elements it has
    not seen.
  - **the document as parsed** -- `docx2svg.parsed_document(layout, data)`: the parse a
    layout was made from, where `data` is its bytes, else a parse of them; for a caller
    that reads the model of the version it laid out (docx-agent's check facts).
  The document is the same either way, every field of every block:
  `tests/test_kept_blocks.py` compares it, as pickles, with a parse of the bytes alone after
  random edits of made-up reports, and holds a layout's parse to the parse of its bytes after
  laying out, drawing and laying out again from it (nothing a layout does changes a model
  object). Every page's SVG of the local corpus (151 documents, 934 pages; laid out whole,
  from themselves and after an edit) is 0.11.9's byte for byte, and `tests/test_relayout.py`'s
  random edits lay out as a full layout with the parse kept from version to version. What is
  kept is about 1-2% of what a held layout keeps (0.3 MB of blocks and segments and 0.5 MB of
  parsed document for a 46-page report whose layout keeps 37 MB).
  Measured (this machine, a 10-page and a 46-page made-up document): the parse is 23 and 52
  ms, of which building the body's model 11 and 35 ms and the XML parse 2 and 8 ms; reading
  the segments 13-26 ms; after an edit the body's model is built for the changed blocks only
  (and a table of contents' first and last paragraph).

## 0.11.9 -- unreleased

- **Less CPU per layout, the same pages** (production round 39, from a profile of their
  volume runs). Nothing a layout draws, warns or reports changes: every page's SVG of the
  local corpus (151 documents, laid out whole, from themselves and after an edit) is
  0.11.8's byte for byte.
  - **Numbers written in integers.** `svg.number` rounds a fraction to four decimals from its
    numerator and denominator (an integer as it is) instead of making a `Fraction` ten
    thousand times larger: drawing a page's SVG takes 40% of the time it took.
  - **A glyph placed with one fraction.** The placer moved each glyph to the column by
    adding two fractions it made per glyph (`layout.px_at`): one, made over the layout
    unit's denominator.
  - **Faces and kerning found once.** `InstalledFonts.face` keeps each family and style's
    face (the folders, the styles, the substitutes: the same face every time) and
    `InstalledFonts.kern` each pair's kerning (at most `fonts.KERN_PAIRS`); neither is
    pickled. What finding a face records (`substitutions`, `missing`) it records the first time.
  - **Properties resolved once per document.** A paragraph's properties depend on the
    document's styles, numbering and settings and on its style, its table's style and
    conditional formats and its direct formatting; a run's on those, its character style,
    its direct formatting and whether it is a contents link. A layout resolved each
    paragraph and run several times (a 46-page report: 14,400 times, for 31 distinct
    inputs); each distinct input is now resolved once per parsed document and the same
    `Resolved` handed to all (`resolve.cascade`). A document parsed again starts afresh;
    direct formatting holding a value that cannot be hashed is resolved each time.
  - **Pieces with slots.** `linebreak.Piece` (one per character) is a slotted dataclass:
    made faster, kept in less memory.
  Measured on this machine (busy: other runs on it), CPU of a whole layout and of its pages'
  SVG, best of five, after a first layout: a made-up 11-page document 1.81 -> 1.16 s and
  0.26 -> 0.10 s; a made-up 46-page report 6.57 -> 4.17 s and 0.93 -> 0.35 s. Each change
  alone, switched off and on in one process (the report): the cascade 15%, the faces 6%,
  pieces with slots 6-7%, one fraction per glyph 5-6%, kerning pairs 2-6%, the numbers
  most of the SVG's share.
  `tests/test_autospacing.py`'s model without autospacing parses its probe again: a parsed
  document keeps what it resolved with the model it was resolved by.

## 0.11.8 -- unreleased

- **Settings compared by what the layout reads** (production round 39). A layout from a
  previous one laid the whole document out again, measuring every block afresh, whenever
  `word/settings.xml` changed at all -- a revision id, the proofing state, a document
  variable, or the part written again with other quotes, as a document's first save does.
  The part is now compared by a digest of what the layout reads of it
  (`docx2svg.parse.document.settings_read`: the theme's font languages, the compatibility
  mode and options, the default tab stop, even and odd headers, hyphenation, the colour
  mapping, the note settings), and only a change there is `settings`
  (`tests/test_relayout.py`).
- **A header or footer changed keeps the body's measurements** where neither version's
  headers and footers hold a drawing, a picture, an object or a frame (what body text may
  wrap around): the whole document is laid out again (`headers-footers`), but the line
  breaks of the blocks that did not change are taken from the previous layout, as for the
  other measured fallbacks. A document's fields updated -- its page count written into the
  footer's cached `NUMPAGES` -- cost a layout measured afresh: 1.9 against 1.3 s of CPU on
  a made-up 11-page document, 7.3 against 5.0 s on a 46-page report.
- **`MeasureStore(..., entries=N)`**: at most `N` measurements in all, the lineages used
  longest ago dropped first (the one put last kept): a memory budget (about 70-90 kB a
  measurement, measured on the same two documents) instead of a number of documents.
- Pages are unchanged: the same SVG, page for page, as a full layout of the same bytes.

## 0.11.7 -- unreleased

- **Measurements kept per process** (production round 37). A layout handed between worker
  processes without its measurements (most of its pickle) was laid out again from with
  every block measured again: on a made-up 46-page report, one paragraph edited, 1.9-2.5 s
  of CPU, about a whole layout. `lay_out_docx(..., measures=docx2svg.relayout.MeasureStore())`
  takes the measurements the process made of the same document in earlier layouts, by
  lineage (`layout.state.lineage`: started by a layout that measures afresh, handed on by
  each that reuses its previous layout's measurements): 0.6-0.7 s. `STATE_FORMAT` 4.
- **`changed_pages=False`**: `lay_out_docx` leaves `layout.changed_pages` `None`. Telling
  them draws each page laid out or drawn again and the page it replaces; after an edit
  that adds a page to a report whose footer shows the page count, that is every page --
  6.5 of 11 s of such a layout (profiled) -- for a caller that does not read them.
- **Faces looked up faster**: `InstalledFonts` holds its folders' face index instead of
  asking the cached `installed_index` each time, whose key compares every folder's `Path`
  (a fifth of measuring a long document's text). Not pickled with it.
- **A section edited is measured again**: a layout from a previous one after a section break
  was added, removed or edited ("sections") reused the previous layout's measurements, which
  are kept by the section's number -- a section made narrower kept its old line breaks (one
  document of the local corpus; on 0.11.6 too). Such a layout now measures afresh.
- Pages are otherwise unchanged: the layout is the same with a store, without one and with
  `changed_pages=False` (`tests/test_measure_store.py`, random edits).

## 0.11.6 -- unreleased

- **A row kept with the next is not split** (production round 36). A table row whose first
  cell's first paragraph keeps with the next is never split at a page's foot in Word: it
  moves whole, as a `w:cantSplit` row does; docx2svg split it (docx-agent's probes: 10 of
  24 cases of rows of six lines, 5 of 15 with one kept row). Measured in Word 16.106, with
  no `settings.xml` and in mode 15 (`tools/make_table_keep_probe.py`, 28 cases added, 64
  per document): one taller than a page moves and is split at the next page's top; a
  chain of kept rows taller than a page breaks between rows in mode 15 and inside the row
  at the foot with no `settings.xml`; and in mode 15 a chain of keeps taller than a page
  that runs into a table (a heading and a paragraph kept with 60 kept rows) breaks before
  the table, not where the page is full. The probe's cases agree 123 of 128, from 99; the
  five left are not keeps (ROADMAP.md, stage 6b). Pages change only in documents with such
  rows or chains.

## 0.11.5 -- unreleased

- **One glyph set for the document, and smaller outlines** (production round 32, R10). Text
  as outlines was 6 to 6.5 times the text's size on a text-heavy report: every page carried
  its own glyph definitions, and every glyph was a group of its own (Word's text is placed
  character by character). `ConvertOptions(text="outlines", glyphs={})`: every glyph
  definition goes into the dict, by id, and the pages only reference them (`<use
  href="#g…">`). New `docx2svg.glyph_sheet(glyphs)`, the set as one `<svg>` that draws
  nothing and takes no room, to put once in the HTML page that shows the pages inline, and
  `docx2svg.embed_glyphs(svg, glyphs)`, a page standalone again -- byte for byte the page
  outlined alone, to save or to hand to `svg_to_png`. Kept across renders, the dict gains
  only the glyphs an edit added. From ooxml-common 0.38.0: the characters of a line are one
  group, each glyph at the offset that puts it exactly where its own `x` did; a glyph's id
  is made of its outline, so it is the same on every page and in every render, whatever
  folder its face was read from (an embedded face is written to a new temporary folder
  each render, which renamed its glyphs each time): an edit on one page leaves every other
  page's outlined SVG byte for byte as it was (R11's unit here is the page; new test); path
  data uses `t`/`s`. The drawing does not change: every outlined page's PNG is 0.11.4's,
  byte for byte (every third document of the local corpus, 37 documents, 358 pages, at 300
  dpi; and the made-up report below). Measured: a made-up 24-page report, text 1,153 KB
  (389 KB gzipped page by page), outlines 6,985 KB (956 KB) in 0.11.4, 3,412 KB (754 KB)
  with a set per page, 2,707 KB (467 KB) with one set -- 2.3 times the text, 1.2 gzipped,
  from 6.1 and 2.5. The local corpus (110 documents): text 46.5 MB (19.1 MB gzipped),
  outlines 153.4 MB (31.0 MB) in 0.11.4, 87.8 MB (27.2 MB) with a set per page, 76.8 MB
  (22.5 MB) with one set; every page with one set, embedded again, is byte for byte the page
  outlined alone (ROADMAP.md, "Text as outlines"). docs/api.md, "Text as outlines". Needs
  ooxml-common 0.38.0. The default SVG is byte for byte what it was (110 documents, 838
  pages).

## 0.11.4 -- unreleased

- **Text as outlines** (production round 31, R2). `ConvertOptions(text="outlines")` writes
  each text as the paths of its glyphs, so a page needs no font where it is viewed: a browser
  that may not be sent Word's faces. The default stays `"text"`, and the default SVG is byte
  for byte what it was. The outlines are drawn from the files `convert_docx_to_png` hands the
  rasteriser -- each face where it is installed, a face the document embeds written while it
  is read, the generic sans-serif face, `font_dirs` -- in the same passes, by
  `ooxml_common.outlines` 0.37.0 (resvg's face choice and fallback, harfrust's shaping,
  usvg's layout), so the page looks like its PNG. A metafile drawn as SVG goes inline first,
  its text outlined too, as the PNG draws it. A text it cannot draw so stays text, with one
  `text-not-outlined` warning per reason and face (right-to-left and complex-script text, a
  colour face). `selectable_text=True` keeps each text, transparent, after its outlines for
  selecting, searching and copying. PNG output is unchanged either way. New
  `docx2svg.png.outline_svg(svg, ...)`, with `svg_to_png`'s font arguments; the files the
  rasteriser is handed are now `_raster_fonts`, shared by `convert_docx_to_png` and the
  outlines (its PNGs byte for byte what they were), and a pass's `png._pass_fonts`. Command
  line: `--text outlines`, `--selectable-text`. Measured on the local corpus (110 documents, 838 pages, 300 dpi, this machine's Word faces): rasterised by resvg from the text and from the outlines with the same files, 831 pages are identical and no pixel differs by more than 64 of 255 (one chart page's anti-aliased edges). The SVGs are 3.3 times the size (46.5 MB to 153.4 MB) and take about ten times as long to write (31 s to 310 s, about 0.33 s a page more); rasterising the outlined pages took 0.38 times as long (4,240 s to 1,614 s), no fonts to load (ROADMAP.md, "Text as outlines"). docs/api.md, "Text as
  outlines". New `tests/test_text_as_outlines.py`. Needs ooxml-common 0.37.0.
## 0.11.3 -- unreleased

- **A table of contents' entries drawn as Word draws them** (production round 31, R1). A
  run in a `w:hyperlink` inside a `TOC` field's result whose character style is named
  `Hyperlink` or `FollowedHyperlink` takes from that style only its fonts and capitals
  (small capitals drawn as capitals): no colour, underline, bold, italic, size or other
  effect, so the entry is drawn in its `toc N` paragraph style and its own direct
  formatting, as Word draws it (measured; ROADMAP.md, H.10). The same run outside a link,
  other character styles and links elsewhere are unchanged. `model.Run.toc_link` marks the
  runs. Output changes only for such entries.

## 0.11.2 -- unreleased

- **Free threading** (step 1). New `.github/workflows/freethreading.yml`: the suite on
  Python 3.15t, Linux and macOS, with the GIL off and `RuntimeWarning` an error, after
  checking that importing the package and its extras leaves the GIL off; not a required
  check yet. It is green, so the package is classified `Programming Language :: Python ::
  Free Threading :: 2 - Beta`. A thread note in [docs/api.md](docs/api.md): the fonts
  `lay_out_docx` returns, and a `previous` layout, are one task's at a time. No code change.

## 0.11.1 -- unreleased

- **A row's keep, for a document before any layout** (production round 25, W1).
  `table.lead_paragraph(row)` is the paragraph whose `w:keepNext` keeps a row of the
  document (`model.Table.rows`) with the next -- its first cell's first, a nested table's
  first row's where the cell starts with one -- and `table.row_keeps_with_next(document,
  row)` its keep through the style cascade: the rule `table.keeps_with_next` lays rows out
  by, the walk shared (`table._lead`), for docx-agent's layout facts and its
  `keep_together` (`tests/test_table_keep.py`: the same paragraph for every row of the
  round-24 probe). No output changes.
- **A font scan opens each file once** (production round 25, R1). The names a rasteriser
  files a face under are read from the `name` table the scan has already read, as the
  file is scanned, not by opening every file a second time (161 files took 319 opens);
  a `FontScan` now carries them for every file, so a worker given one opens none of the
  files it recorded. `scan_fonts(options=None, *, scan=None)` is `warm`'s scan alone, for
  a process that starts several workers to scan once and hand to each `warm(scan=...)`.
  No output changes.

## 0.11.0 -- unreleased

- **Table rows kept with the next** (production round 24, W1). A row whose first cell's
  first paragraph keeps with the next (`w:keepNext`, directly or by its style; the first of
  a table nested there first) goes to the next page with the row after it, whole, a chain
  of such rows together; the table's last row with the paragraph after the table; a chain
  reaching the first row takes the table to the next page, and a `keepNext` paragraph
  before it with it -- one taller than a page starts the next page and breaks where it is
  full (`table.keeps_with_next`, `paginate._keeps`). Measured in Word by
  `tools/make_table_keep_probe.py` (36 cases, no settings and mode 15: 35 of each as Word,
  16 before; the one left is a nested table across the foot, which Word splits and the
  model moves whole). `tests/test_relayout.py` also edits reports whose tables keep their
  rows, laid out from the edit as a full layout.
- **List levels as Word takes them** (differences production round 23 measured). A direct
  `w:numPr` of only `w:ilvl` is direct numbering (the level's indent over the style's);
  any level of a `singleLevel` definition is its level 0, counted on; a level a multilevel
  definition does not have draws no number, its first line at the left indent; a
  paragraph numbered by its style whose level is tied (`w:lvl/w:pStyle`) to a style not in
  its style's `w:basedOn` chain draws no number and is not counted
  (`resolve.cascade._numbered_directly`, `_list_level`; `NumberingLevel.style`, `.single`).
  `tools/make_list_level_probe.py`: every glyph of 16 cases as Word draws it.
- **Indents that leave a cell's text no width** (production round 21 measured). Measured
  (`tools/make_narrow_text_probe.py`): in a fixed-layout table and in the body Word breaks
  inside the words as the renderer does; one word to a line is an autofit column widened
  to the cell's indents and widest word. In mode 15 an autofit table as wide as the text
  column -- wider than its room by its borders' halves -- is now sized from its content and
  drawn at its width, as Word draws it, where it was laid out on its grid
  (`table.column_wide`).
- **A run's shading in its theme colour** (production round 24, lane I's W6). A run's
  `w:shd` -- direct or from a character style -- with `w:themeFill` (and
  `w:themeFillTint` / `w:themeFillShade`) is drawn in the theme's colour, as paragraph
  and cell shading already were, not the `w:fill` beside it (measured: `accent1` tint 66
  drawn 83CAEB, `accent2` shade BF BF4E14, beside decoy fills).
- On the local corpus (110 documents, 838 pages: this repository's and docx-agent's
  fixtures and goldens, round 19's and round 21's documents) no page changed and no warning:
  none holds a kept table row, a list level of these kinds, a mode-15 autofit table whose
  content needs more than its grid, or a run's theme shading.

## 0.10.0 -- unreleased

- **Theme colours drawn as Word draws them** (production round 21, D2). A run's `w:color`
  with `w:themeColor` (and `w:themeTint` / `w:themeShade`), and a paragraph's, table's or
  cell's `w:shd` with `w:themeFill` (and `w:themeFillTint` / `w:themeFillShade`), are drawn
  in the theme's colour -- `text1` and the other three through `w:clrSchemeMapping` --
  not in the `w:val` / `w:fill` written beside it: measured, Word never drew a decoy value
  there. The tint and shade are `ooxml_common.themetint.word_theme_tint` (Windows' integer
  HLS on a scale of 1530; every measured swatch to the level). Read while the package is
  parsed (`parse.properties.theme_colours`, set by `parse_package`); a part parsed alone
  reads the stated value as before. A run's shading and borders keep their stated colour
  (not measured). On the local corpus (74 documents, 430 pages) one page changed: a
  hyperlink whose style states `0563C1` beside `w:themeColor="hyperlink"` is drawn in the
  theme's `467886`, as Word draws it.
- **`STYLEREF` names in other languages** (production round 21, D1). `fields.find_style`
  goes through `ooxml_common.stylenames.find_style`, untrimmed as Word reads `STYLEREF`:
  besides a stored name (case ignored) or a heading level, the built-in style Word shows
  under the name -- Dutch Word's "Kop 1", German Word's "Überschrift 1" -- for the
  languages ooxml-common measured (en, nl, fr, de, es, it), read in the conversion's
  language when the caller gave one (`ConvertOptions(locale=...)`), else the document's
  (`w:themeFontLang`, then `w:docDefaults`' `w:lang`; `fields.names_language`), as
  docx-agent reads a table of contents' `\t`. Word reads its interface language's names,
  which a file does not say: English Word gave its error for "Kop 1" in a Dutch document,
  where this shows the heading -- documents are written in their own Word's language. Such
  names were left as Word cached them in a non-English conversion; now they are computed.
  Error texts stay in the conversion's language. Needs ooxml-common 0.34.0.

## 0.9.0 -- unreleased

- **`STYLEREF` per page** (production round 21, T2). A header or footer's `STYLEREF` shows
  each page's text of its style -- the first on the page, the last with `\l`, else the last
  before the page, else the first after it -- and one in the body the last before it in the
  document, else the first after it, `\p` as `above` / `below`; the style found by its name,
  case ignored, or a heading level (`fields.find_style`, one function for a shared resolver
  to replace), Word's English error texts where there is none (ROADMAP.md, H.9; measured on
  eleven made-up documents, `tools/make_styleref_probe.py`, 475 of 475 values Word's). The
  paragraph number switches (`\n`, `\r`, `\w`) and a few cases are drawn as cached, warned
  `field-not-computed:STYLEREF`. A header whose `STYLEREF` text makes it taller on a page
  moves that page's body, as in Word: the layout's passes lay such a page out under its own
  header (`paginate.Flow.page_stories`). A layout from a previous one redraws the kept pages
  whose header text changed (`relayout.State.story_refs`, `STATE_FORMAT` 3), and lays a
  document whose header height varies whole (`relaid` `styleref-height`). Documents without
  `STYLEREF` draw byte for byte as before (74 documents, 430 pages).

## 0.8.0

- **A body with page-number fields is laid out from the edit too** (production round 20,
  S1). A table of contents (its lines' `PAGEREF`s), `PAGE`, `NUMPAGES`, `SECTIONPAGES`,
  `SEQ` and `REF` in the body no longer make `lay_out_docx(..., previous=layout)` lay the
  whole document out (`relaid` `"page-fields"` and `"cross-references"` are gone). A full
  layout lays such a body out in passes -- the fields' cached results, then the values each
  pass finds, until they settle, four passes at most -- and a layout from a previous one
  makes the same passes, each from the same pass of the previous layout
  (`relayout.State.passes`), in stretches (`relayout.windows`): the blocks the edit changed,
  and every other block whose text the pass sets differs (a contents line whose page number
  changed, the captions after an inserted one and the `REF` to them, a `PAGE` on a page that
  moved). Each stretch is laid out until a page starts in step with the previous pass again
  -- a page break after it, typically, even where pages were added or removed before it
  (the pages after it are then moved on, their footers drawn again) -- so every pass, its
  fields' values and the number of passes are a full layout's, and every page's SVG is byte
  for byte a full layout's. `changed_pages` holds the contents page where a number on it
  changed; `State.fresh` the pages laid out again. Timings (made-up reports with contents,
  16 / 40 pages, warm, against 0.7.2): a sentence more in a paragraph 2.31 -> 0.28 s / 6.13 ->
  0.49 s; a heading of the contents moved on a page 2.59 -> 0.65 s / 6.30 -> 0.96 s; a page
  more before a page break 2.82 -> 0.73 s / 6.99 -> 1.43 s.
- **A full layout of a body with fields is faster**: every field pass after the first takes
  the measurements of the paragraphs whose text it did not change from the first (they were
  measured afresh), and the fields' values are found from only the paragraphs that hold a
  field or a bookmark (warm, 40 pages with contents: 6.8 -> 5.0 s). Rendering is unchanged
  (57 documents, 412 pages compared page for page).
- **What caused a full layout** (S2): `Layout.relaid_cause` -- `None`, or `{"reason": ...}`
  with `at` (the body element's path) and `para_id` (its `w14:paraId`) where one element is
  why, `field` (the instruction of the field an edited element opens and another closes:
  editing the contents' first line, which holds the `TOC` field's start, is `fields-open`)
  and `part` (the part that changed: `word/styles.xml`). The remaining reasons are listed in
  `Layout.relaid_cause`'s documentation and `relayout.FALLBACKS`.
- Made-up reports with contents, captions and cross-references
  (`tools/report_docs.report(toc=, toc_break=, fields=)`, `FIELD_EDIT_KINDS`) and the seeded
  relayout tests over them (with and without a page break after the contents), a small set
  per pull request and more under `RELAYOUT_FULL=1`.

## 0.7.2 -- unreleased

- **Type checking** (mypy, as ooxml-common's): `mypy` checks the package (`[tool.mypy]` in
  pyproject.toml: Python 3.10, not strict, an unannotated function's body unchecked), as a
  step of CI's build job, pinned in the dev extra. It reported 343 errors; there are none. The
  fixes are annotations, not checker settings: fields typed `object` now say what they hold
  (`Layout.state` a `relayout.State`, `Page.info` a `PageInfo`, `Graphic.fill` and its
  siblings ooxml-common's source types, a table item's `flow` a `TableFlow`,
  `ConvertOptions.coverage` a `Coverage` ...), a few were wider than declared (a geometry's
  edges and a mixed line's face metrics may be fractions; a chart title's alignment a
  `Literal`), `xmlutil.attr_int` and `lines.shares_of` are overloaded on what they are given,
  variables reused for another type are renamed, and an invariant the code relies on (a
  plan with no reason holds the previous state; a paragraph broken again has its source) is
  stated where mypy cannot see it. No `# type: ignore` was added. Two corners of malformed
  input change: a face with no `hhea` table now raises `FontError` where it raised
  `TypeError`, and a `REF` run without a field raises `Uncomputable`. Rendering is unchanged:
  every page of the 74 documents compared (430 pages) draws byte for byte as before.

## 0.7.1 -- unreleased

- **CI time: the relayout property tests in two sizes.** Round 19's seeded random edits
  (`tests/test_relayout.py`) took about four minutes of each CI leg. A pull request's run now
  makes a small seeded set -- two edits per seed of the small reports, two of the reports
  with footnotes and with sections, one of the 16-page report, two of the report with
  fields -- and a new test makes one edit of every kind (`report_docs.EDIT_KINDS`) in turn;
  every fallback test runs as before. The full set (96 edits of the small reports, the 16-
  and the 40-page report, ...) runs with `RELAYOUT_FULL=1`, in a new workflow
  (`.github/workflows/relayout-full.yml`: ubuntu, Python 3.15; nightly, on push to main, on
  demand, and on a pull request that changes the relayout code or its tests). The assertions are unchanged; only the number of edits differs. Locally the
  module takes about 100 s instead of 245 s. Rendering is unchanged.

## 0.7.0 -- unreleased

- **Laying a document out again from a previous layout** (production round 19, R1):
  `lay_out_docx(data, options, previous=layout0)` lays the new version of a document out from
  a layout of an earlier one, from where the edit reaches, and returns the usual
  `(layout, data, fonts)`. The layout is the one a layout of the new bytes alone makes --
  every page's SVG byte for byte, its warnings and coverage the same -- and it carries
  `changed_pages` (the 1-based pages whose drawing differs from `layout0`'s page of the same
  number, `data-docx-*` attributes aside, and the pages `layout0` did not have: the ones to
  draw and send again) and `relaid` (`None`, or why the whole document was laid out again).
  What changed is found by comparing the bytes: every part but the main one by digest, the
  body's top-level elements by a digest of their bytes, with what each block is measured
  from beyond its XML (its list labels, what the flow cannot model in it).
  `changed_blocks` is accepted as a hint and never trusted over that. Then:
  - the flow (`paginate.flow`) takes a paragraph's lines and line heights, and a table's
    flow, from what the previous layout measured (`relayout.Measures`, kept by the element's
    digest without its `w14:paraId`/`w14:textId` -- so stamping ids measures nothing again --
    and by the text the layout sets in it: a footnote's number, a `SEQ` field's value; the
    later passes that set the body's page-number fields measure afresh);
  - the pages are laid out again from the page holding the first changed block -- or the
    page before, where its end may hang on the change (the change starts the page, or a
    chain of keep-with-next blocks from its start reaches it) or the page starts inside a
    paragraph broken beside a drawing -- with the pagination's state as it stood there
    (`Pagination.states`, `paginate(resume=..., until=...)`), until a page starts where a
    page of the previous layout did, in the same unchanged block and line, with the same
    footnote carried over and the same page number relative to its place. From there the
    previous layout's pages are taken as they are: their elements' paths renumbered where
    blocks were inserted or deleted before them, moved on (their numbers with them) where the
    edit added or removed pages, and their headers and footers drawn again where the page
    number or the page count they show changed (the pages before the edit too, for
    `NUMPAGES`);
  - the warnings each kept page recorded are recorded again, in page order (`Layout.log`).
  The whole document is laid out again -- the measurements of unchanged blocks still reused
  where the parts they depend on are the same -- and `relaid` says why
  (`relayout.FALLBACKS`) where an edit cannot be scoped: styles, numbering definitions,
  settings, theme, fonts, headers and footers, the notes parts, a picture or chart part,
  section properties, footnote references added or removed, page-number fields in the body
  (`PAGE`, `NUMPAGES`, `PAGEREF`, a TOC's page numbers), `SEQ` and `REF`, footnotes
  numbered per page, line numbers, several text columns, a field or a deleted paragraph mark
  spanning blocks, other options, a layout from another docx2svg or one that kept nothing.
  A layout keeps what the next needs in `layout.state` (`relayout.State`: picklable, with the
  layout); `keep=False` keeps nothing, and the converters that do not hand a layout back
  (`convert_docx_to_svg`, `convert_docx_to_png`, `convert_docx`, `convert_docx_to_layout`)
  keep nothing. A layout without `previous` is laid out as before, and draws the same; the
  flow resolves each paragraph's properties once instead of up to four times, a paragraph
  that may be broken again beside a drawing resolves its runs only when it is
  (`ParaSource.chars`), and a line-breaking `Piece` pickles as its fields alone. `tests/test_relayout.py` holds
  the property over seeded random edits of made-up reports -- a paragraph's or a cell's text
  changed or grown, paragraphs, rows and page breaks inserted and deleted, footnotes --
  each layout made from the one before (`RELAYOUT_CASES` sets how many; CI runs 160 of 4
  pages, 20 of 6 with footnotes, 10 of 16 and 4 of 40), and every fallback. On made-up 16- and 40-page
  reports (this machine, fonts on local disk), a one-paragraph edit that fits on its page
  takes 0.27 s instead of a full layout's 1.65 and 4.06 s; one that pushes text on to the
  next pages 0.52 and 0.33 s; a page break that adds a 41st page 1.58 s (every footer drawn
  again). Rendering is unchanged.

## 0.6.0 -- unreleased

- **Pages and blocks, both ways** (production round 19, R3): which body blocks each page
  holds, and which pages each block is on, keyed by what the XML alone gives -- the path of
  the block's element in the main part, as `data-docx-path` counts it, and a paragraph's
  `w14:paraId`. `Page.blocks` lists the keys of every paragraph, table, table row and cell
  the page draws something of (a table's key, then its rows', cells' and their paragraphs'),
  once each, in the order the page draws them; `Layout.blocks_on(page)` the top-level ones;
  `Layout.pages_of(key)` every 1-based page a block is drawn on -- each page of a paragraph,
  table or row split across pages, each page a header row is drawn again on -- by path (a
  run's path is taken as its paragraph's) or by paraId. `paths.block_keys(path)` gives the
  keys of a drawn object's path. Read from what each page draws (its body lines, floating
  drawings and their text boxes, placeholders, stop), so nothing is added to the layout's
  work; headers, footers and notes are not the body's. `tools/report_docs.py` writes the
  made-up reports the tests use (headings, lists, tables with a header row, side panels in
  text boxes text wraps beside, a header and a `Page N of M` footer). Rendering is
  unchanged.
## 0.5.0 -- unreleased

- **A cheaper first layout in a process** (round 19, R2). A process's first layout read
  every installed font file whole to find which faces each holds -- 688 files, 1.4 GB on a
  Mac with Office -- and kept the bytes (`ooxml_common.fonts.office.read_file` caches
  them): most of the gap between a first and a second call, and 1.4 GB of memory per
  render worker. The folder scan now reads each face's table directory and its `name`,
  `OS/2` and `head` tables at their offsets (`fonts._scanned_faces`), once per file for
  both of the index's orders and for the rasteriser's family index; only a face the
  layout uses is read whole. The same index, entry for entry, as the whole-file scan on
  this machine (2,584 entries), and the same answers for made-up fonts that cannot be
  read (`tests/test_warm.py`). A process's memory after a 16-page layout: 1,444 MB ->
  65 MB.
- **`docx2svg.warm(source=None, options=None, *, scan=None)`**: a render worker's one-time
  work done at its start -- every module imported, the font folders `options` names
  scanned -- and, with `source` (a template), that document laid out and its first page
  drawn, which loads the faces and hyphenation patterns it uses. It returns a
  `docx2svg.fonts.FontScan` (picklable: per file, its modification time and size and the
  faces in it); a later process's `warm(scan=...)` reads only the files whose time or
  size changed (`fonts.font_scan`, `fonts.load_scan`; stamps as
  `ooxml_common.fonts.rasterdb.file_stamps` takes them; a scan of another version is
  ignored). Output is byte-identical with and without it: three subprocesses (cold,
  warmed, warmed from the scan) draw the same pages, warnings and coverage.
- **Plain speed-ups of every layout**: a run's character formats
  (`resolve.character_format`) are made once per run and slot rather than per character
  and call, and kept on the run's `Resolved` (left out of its pickle); `layout.units_px`
  makes one `Fraction` instead of two for an integer, and `half_points_offset_px` is
  cached. The same values, so the same output: the VRT snapshots, and 37 documents (341
  pages: the fixtures, docx-agent's fixtures, local documents and two made-up 16- and
  40-page reports) hashed page by page with this machine's fonts, the same as 0.4.2.

## 0.4.2 -- unreleased

- **A font scan skips a file without a `head` table again** (hotfix after S8): since
  ooxml-common 0.33.1 its `Face` raises `FontError`, not `TypeError`, for a font that lacks
  `head`, `hhea` or `hmtx`. `fonts.installed_index` skipped only `struct.error` and
  `TypeError`, so macOS's `Supplemental/NISC18030.ttf` (no `head`) stopped the whole scan on
  macOS. It now skips `FontError` too, as the other scans here already did; a test builds
  such a font in memory. Rendering is unchanged.

## 0.4.1 -- unreleased

- **A linter, and `py.typed`** (review, S8): ruff checks pyflakes and a few bug-finding rules
  (`[tool.ruff]` in pyproject.toml; no formatter, no import sorting), as a step of CI's build
  job, pinned in the dev extra. What it found is fixed: unused imports and locals (in
  `layout.py`, `lines.py`, `fonts.py`'s second `import os`, the tests and the tools) and
  f-strings without a placeholder. `units.emu_to_twips`, which nothing called, is gone. The
  wheel and sdist now carry `py.typed`, so a caller's type checker reads the annotations.
  mypy is not run here yet. Rendering is unchanged.

## 0.4.0 -- unreleased

- **One raster backend for both renderers** (review, S7): `png.py` was written after
  pptx2svg's and copied its mechanism. Finding the backends, calling resvg-py and cairosvg
  with their options, `RasterizerNotAvailable`, and drawing a page in passes
  (`pass_svg`) are now `ooxml_common.raster`, which pptx2svg uses too. `png.py` keeps what is
  Word's: the plan of which text goes in which pass (`fonts.drawing_plan`), and the
  generic `sans-serif` named for the placeholders' labels. Every public name stays, with
  what it raises. `RasterizerNotAvailable` is now ooxml-common's class, so it is pptx2svg's
  as well. Two things are now as pptx2svg had them. `backend="auto"` stops probing at the
  first backend that imports, instead of importing cairosvg too. A pass leaves out the
  texts it draws nothing of (`ooxml_common.raster.without_undrawn_text`), which resvg would
  lay out and not draw. PNGs are byte for byte what they were, per backend: every fixture
  document at 500 px, plus a small SVG with each size, scale, background and
  `sans_serif_family` option, through resvg and through cairosvg (118 images), and five
  pages drawn in two passes (a heading face filed under the body face's name), through resvg.
  `tools/fidelity.py` adds `ooxml_common/raster.py`'s source to the cache key of our raster.
  The ooxml-common floor is raised to 0.33.0.

## 0.3.0 -- unreleased

- **Packages and XML are read through ooxml-common** (review, S6): `docx2svg/opc.py` and
  `docx2svg/xmlutil.py` were copies of `ooxml_common.opc` and `ooxml_common.xmlutil` with
  other contracts (a missing part raised in one and was `None` in the other; `children`
  was an iterator in one and a list in the other). The ZIP, content types and
  relationships are now `ooxml_common.opc.OpcPackage`'s, and the XML helpers
  `ooxml_common.xmlutil`'s, with `children` and `child` its new `element_children` and
  `element_child` (ooxml-common 0.32.0, the dependency is raised to it), which step over
  comments and processing instructions as docx2svg's own did: docx-agent hands
  `paths.resolve_path` and the property readers lxml trees, which keep them. Where the
  shared reader answers otherwise, docx2svg says what it read before, in `docx2svg.opc`:
  `main_part` (the root relationship's office document, else `word/document.xml`),
  `read_part` (a missing part raises `KeyError`) and `content_type` (`""` where
  `[Content_Types].xml` says nothing, so a picture whose type the package does not state
  is still not drawn). `docx2svg.opc` keeps the Word relationship types;
  `docx2svg.xmlutil` keeps `attr_int` and `attr_bool` and re-exports the shared helpers.
  `paths.path_part` takes an `OpcPackage` or, as before, anything with
  `main_document_part` and `related`. Rendering output is byte-identical (the VRT
  snapshots, and 236 documents rendered before and after).
- **Kept for one release:** `docx2svg.Package` (`docx2svg.opc.Package`), now an
  `OpcPackage` with the old names on it (`main_document_part`, `read` raising, `exists`,
  `related`, `part_by_id`, `resolve`, `rels_part_for`, `content_type` giving `""`). Its
  relationships are ooxml-common's (`target_part`, `is_external`, where the old ones had
  `target_mode` and `external`), and it no longer holds the ZIP open (`archive` is gone).
  `docx2svg.xmlutil.descendants` is ooxml-common's, which leaves out the element it starts
  from; nothing here used it. An `OpcPackage` reads every part when it opens, where the old
  reader read each on first use: the 40-page timing document lays out and draws in the
  same time.

## 0.2.0 -- 2026-10-25

- **Versions that mean something** (review, N3): this is 0.2.0, the first version tagged
  (`v0.2.0`), and docx-agent now asks for `docx2svg>=0.2.0`. Each version that reaches
  `main` is tagged by the new tag workflow, and CI's `build` job checks that
  `pyproject.toml`'s version is the one this file's top version section names
  (`tools/check_version.py`). The dependency notes moved from `pyproject.toml` to
  CONTRIBUTING.md, "Dependencies". No code change.

- **The names docx-agent imports are declared and held** (review, N2): docs/api.md, "Used
  by docx-agent", lists the 44 names docx-agent's `src`, `tests` and `tools` import from
  here, and `tests/test_public_api.py` imports each one, so a rename fails this
  repository's CI rather than docx-agent's next run; the test holds the section and its
  list to the same names. `parse.document.cell_conditions` is the public name of
  `_conditions`, which stays as an alias for one release, as `_lay_out` does for
  `lay_out_docx`. docx2svg now uses ooxml-common 0.28.0's public
  `imagemeta.pixels_and_density` (the dependency is raised to it), and its tests and
  tools `fonts.sfnt.read_tables` and `text.measure.font_kern_units`. No behaviour change.
- **CI runs nightly** (02:47 UTC) and on demand, so a change in ooxml-common that breaks
  this suite shows the next morning; ooxml-common's own CI now runs this suite on its
  pull requests too. No code change.
- **The layout carries on past what it cannot lay out** (round 16). No single unsupported
  item stops the document or a header, footer or text box any more: each is laid out by an
  approximate rule (`layout-approximate:<reason>`) or drawn as a placeholder -- a dashed grey
  box of its stated or estimated height, `data-docx-placeholder="1"`, in the flow where it
  stands (`layout-placeholder:<reason>`, page and element path, `Coverage.placeholders`) --
  and everything after it is laid out. A table the measured rules refuse is laid out on its
  `w:tblGrid`, a floating table nested in a cell against its cell (as Word draws one,
  measured), one in columns in the flow, a frame as a
  paragraph, a cell paragraph or nested table it still cannot lay out as a placeholder in
  its cell; a row taller than the page is drawn whole and the table goes on. The table of
  every stop path, before and after, is in ROADMAP.md ("Carrying on past what is not laid
  out"). `paginate.CARRY_ON = False` stops as before. **Changes the output** of every
  document that stopped: it now has all its pages. The probe scorers keep the measured
  rules' scores (`strict_layout`); `tests/test_pages.py` likewise.
- **An absent face is laid out with a default substitute** (round 16): the face pptx2svg
  uses for it (`ooxml_common.text.fontmap.substitution_for`: Carlito for Calibri Light),
  then that face's Office original (Calibri), else the first installed face of its class
  (font table `w:family` / `w:pitch`, or its name), reported as approximate
  (`font-substituted`, `Substitution.kind`). Substitutes named are followed through
  (Calibri Light -> Calibri -> Carlito). A slot that names no face is Word's fallback (Times
  New Roman for complex script, MS Mincho for East Asian, as measured); a character a face
  lacks is measured in another face (`font-glyph-fallback`). None of these stops a
  paragraph any more.
- **A watermark's letters are kerned, its faces' outlines read, its fit and face as Word
  decides them** (round 16, F5c; measured in Word 16.106's PDF, ROADMAP.md): a fitted text
  path's letters are set at their advances with the face's pair kerning (`GPOS` `kern`, else
  the legacy table), one SVG `x` per letter -- "AVATAR" in Calibri was up to 11.8 pt off
  Word's glyphs, now 0.4. Outline boxes are exact and read from CFF faces too
  (`docx2svg.outlines`, standard library): an OpenType CFF face is drawn fitted instead of
  approximate. Italic in a face with no italic is the upright face slanted by 0.34 in font
  units, fitted slanted. Whether a text path fits is its shape type's `fitshape` alone (Word
  ignores the shape's own), and one whose type does not fit is **not drawn** (Word draws
  nothing). "Times New Roman" or no `font-family` is drawn in the theme's minor face.
  **Changes the output** of watermarks with kerned pairs, in CFF faces, in synthetic italic,
  in Times New Roman or none, and of text paths that do not fit.
- **A watermark's letters fill its shape, as Word draws them** (round 16, F5b; measured in
  Word 16.106's PDF of a watermark Word made): a text path that fits its shape (`fitshape`,
  from its own `v:textpath` or its `v:shapetype`, Word's `_x0000_t136` where that is not at
  hand) is stretched on both axes until its glyphs' outlines (`glyf` boxes,
  `fonts.Face.ink`) fill the shape's box less 0.1 in left and right and 0.05 in top and
  bottom, centred. It kept the face's proportions, so the letters were 116 pt tall in a
  194.6 pt box and 9 pt off centre; now 187.4 pt, centred, where Word draws 187.0 (along:
  430.4 pt, Word 430.5). No longer reported approximate where the face's outlines are at
  hand. The PNG is now also given the watermark's face (`drawn_faces`), which it drew in a
  fallback face before. **Changes the output** of every document with such a watermark.
- **VML is read** (round 16, `docx2svg.parse.vml`): a watermark's text path is drawn behind
  the text on every page of its header (stretched to its box, its colour, opacity and
  rotation; approximate), a header's other content goes on after it; an embedded object's
  preview picture, VML rectangles, ovals and text boxes are drawn; positioned VML floats,
  other VML is a character of its box, and VML stating no size is a placeholder.
- **Cropped pictures** (`a:srcRect`, negative sides padding) are drawn cropped, floating
  and inline, as pptx2svg crops (round 16). A floating one was drawn uncropped with
  `drawing-not-drawn:cropped`; an inline one uncropped, silently.
- **Footnotes on a page shared with columns** (round 16): the notes of a one-column section
  after a continuous break -- a table cell's or a paragraph's -- were laid out but not drawn
  on a page holding a section of several columns; they are drawn at the page's foot.
  `make_columns_probe.py`'s `notesregion` scores rise (`columns-observations.json`).
- **`SEQ` with its switches before the identifier** (round 16, F4; measured in Word 16.106):
  `SEQ \# "00" Item` counts `Item` and draws 01, 02, as Word does, where it was "names no
  sequence" (`fields.sequence_switches`, `fields.sequence_step`, which docx-agent's field
  update now shares). A switch's argument is the token after it whatever it is (`SEQ \r Mm`
  names none); a `\#` after a `\*` is not computed (Word draws an error in its language);
  a numeric picture's `#` with no digit is a space (`\# "#0"` draws " 2"), for every
  computed field.

- **Two faces the rasteriser files under one name are drawn apart** (round 10, item 4):
  Aptos Display and Aptos are both "Aptos" at 400 to resvg, so a page with headings in one
  and body text in the other drew both in whichever loaded first and warned
  `face-not-addressable`. `svg_to_png` now draws such a page in passes
  (`fonts.drawing_plan`, `png.pass_svg`): each face's text in a pass without the other
  family's files, over the passes before -- with Word's and the cloud cache's faces and
  with an application's folder holding both. docx-agent's render path, which calls
  `svg_to_png`, gets the same. Pages that need no pass are unchanged byte for byte.

- **A public API for laying out once and writing pages later** (round 10):
  `lay_out_docx(source, options)` returns `(layout, data, fonts)` -- every page laid out, the
  bytes, the faces it was measured with; picklable, so a layout can be kept or handed to
  another process -- `page_svgs(layout, data, options, fonts=..., device_size=...)` writes
  the selected pages byte for byte as `convert_docx_to_svg` does, and `user_font_dirs(options)`
  is the folders the rasteriser is handed after the faces the SVG names (docs/api.md).
  The private names docx-agent used (`_lay_out`, `_svgs`, `_user_dirs`) still work.
- **Rasterising loads only the fonts a page can use** (round 10, O2; ooxml-common 0.23.0,
  now the floor): `svg_to_png` hands resvg the files of its folders and list that the page
  can use, in resvg's load order (`ooxml_common.fonts.rasterdb`), instead of every file of
  every folder on every call. Same pixels: 845 page renders (fixtures, local documents,
  five font setups, the docx-agent render path) byte-identical to before. With system
  fonts on Linux (fontconfig's list) everything is handed over, as before.
- **EMF+ pictures are drawn from their EMF+ records** (round 7, L9 step 2; ooxml-common
  0.22.0, now the floor), as Windows PowerPoint draws them, no longer from a dual file's GDI
  fallback; an EMF+-only file is no longer a placeholder. A file whose EMF+ records draw
  nothing is drawn from its GDI records with a `metafile-records` warning. VRT snapshots
  unchanged.
- **EMF and WMF pictures are drawn** (round 7, L9; ooxml-common 0.21.0, now the floor):
  an inline or floating picture whose part is a metafile was a placeholder of its extent
  (`picture-not-drawn`); it is now drawn from its GDI records as SVG by ooxml-common's
  player, measured against Windows PowerPoint's drawing of the same records (Word's own
  drawing not measured). What the player leaves out -- EMF+ records among them, a dual
  file being drawn from its GDI records -- is a `metafile-records` warning; a metafile
  that draws nothing keeps the placeholder. `svg_to_png` writes these pictures inline
  (resvg draws no text in an SVG `<image>`). A picture bullet in EMF or WMF still stops
  the layout. VRT snapshots unchanged.
- **A chart's date categories are drawn as dates** (ooxml-common 0.17.0, now the floor): a
  category kept as a serial under a date code -- `[$-413]d\ mmmm\ yyyy`, as ooxml-edit's
  `date_format` writes it -- reads `5 januari 2026` where it read `46027`, as Word for Mac
  drew it (measured 16 October 2026). A code without a language prefix takes its names
  from `ConvertOptions.locale`'s language; a `/` is drawn as `/` (Word shows the viewer's
  region separator, which the locale does not hold). Word's automatic chart title is
  unchanged (already measured here, `chart_title_size`). Goldens unchanged.

- **The caller's locale: `ConvertOptions(locale=...)`.** It takes ooxml-common's shared
  `Locale` (0.15.0, now the floor): what Word takes from its machine rather than from the
  document. A decimal tab stop aligns on its decimal separator -- Word aligns on the
  system's (measured) -- and a chart's numbers are printed in its decimal and thousands
  separators (`ChartBuilder(locale=...)`). The default is `EN_US`, never the operating
  system's locale. **This changes the default output** of a decimal tab stop: it used to
  align on a hard-coded `,`, the measuring machine's separator, and now aligns on en-US's
  `.`, so `1234.5` after a decimal stop puts its `.` at the stop where it was drawn as
  after a right stop. No VRT snapshot holds a decimal stop, so none changed; a caller-built
  `Locale` with a `,` decimal draws byte for byte what was drawn before, and the probes
  measured in Word (`tools/read_render.py`, `tools/read_tab_leader_probe.py`) are scored
  in that locale (`render_record.MEASURING_LOCALE`). Charts' default output is unchanged.
- **An absent Symbol or Wingdings draws every glyph, from shared tables.** The recorded
  metrics moved to ooxml-common (`text.recorded_symbol_faces`, unchanged;
  `tools/record_symbol_faces.py` writes them there), and what an absent face's symbols are
  drawn as is now ooxml-common's `text.symbol_fonts`, built from the Unicode Consortium's
  tables, which pptx2svg uses too: every code whose glyph Unicode encodes -- Symbol's
  Greek and mathematical signs, all of Wingdings -- instead of the eleven bullet-library
  characters before. Wingdings' check (U+F0FC) stays U+2713, as Word and PowerPoint draw it.
  Requires ooxml-common with `text.symbol_fonts`.
- **Python 3.14 and 3.15.** CI runs the suite on both, on Linux, macOS and Windows, and
  the classifiers declare them. `requires-python` stays `>=3.10`; no library change, and
  the `png` extra's resvg-py has wheels for both. CPython 3.14's Windows builds deflate
  with zlib-ng, whose bytes differ from zlib's for the same entries (both valid; what a
  package holds is unchanged), so CI's check that `tests/fixtures/` is current leaves the
  `.docx` out of its diff there, where `tests/test_parse.py` compares it part by part as
  it does everywhere.
- **An application's own font folder, from the environment too.** Without
  `ConvertOptions.font_dirs`, the `OOXML_FONT_DIRS` environment variable (folders
  separated by `os.pathsep`, shared with pptx2svg) is read, for layout and drawing alike,
  and by `svg_to_png`; an explicit empty list means none. Either is added to the folders
  Word uses and searched after them, as `font_dirs` always was, and the folders under it
  are now read too. Requires ooxml-common 0.8.
- **Fonts without Office.** An Office face that is neither installed nor embedded is laid
  out and drawn with its open metric compatible substitute, if that is installed: Carlito
  for Calibri, and Liberation Sans, Serif and Mono for Arial, Times New Roman and Courier
  New. Each pair was measured equal in advances and line metrics against Word's copy.
  Every substitution is reported (`font-substituted`), and none is made when the real face
  is present. An absent Symbol or Wingdings is laid out from the integers recorded from
  Word's copies (`docx2svg.recorded`, `tools/record_symbol_faces.py`), and its bullets are
  drawn as Unicode equivalents. `ConvertOptions.substitute_fonts` (`--no-substitute-fonts`)
  turns substitution off, and `ConvertOptions.font_substitutes` names approximate
  substitutes. The README has a new "Fonts" section.
- **Coverage.** `ConvertOptions.coverage` / `Layout.coverage` (`docx2svg.coverage`) say
  how much was laid out: the pages, the blocks laid out and skipped, the first stop with
  its reason and path, header, footer and text-box stops, and the faces substituted or
  missing. The CLI prints its summary.
- **A drawing text wraps around in a cell aligned vertically or merged** (ROADMAP F.25) is
  laid out as Word lays it out, where the table stopped: the cell laid out from its top,
  then its lines and drawings moved down together by `w:vAlign`, the drawing's foot
  counting in the height aligned; such a drawing kept inside its cell; and a line with no
  room beside a `wrapTight` / `wrapThrough` drawing stepping down a line at a time. A
  drawing positioned as no probe measured in a cell is **approximated** instead of
  stopping the table: `Coverage.approximations` lists each (reason, page, path),
  `Coverage.status` is `complete`, `approximate` or `partial`, and the warning is
  `layout-approximate:cell-drawing`.
- CI installs Carlito, Caladea and Liberation on Linux and macOS, so the layout code runs
  there past the first paragraph. `tests/test_substitutes.py` checks Carlito's layout of
  `layout-sweep.docx` glyph for glyph against Word's recorded Calibri numbers.

- Chart labels as Word draws them (ooxml-common 0.7): tick, category and legend text in
  its `c:txPr` colour (`tx1` at 65%, as Office writes it), data labels in their own number
  format (`€41.2m`), and a radar's category labels 4% of the radius off their vertex.

## 0.1.0 -- 2026-10-08 (initial public release)

Developed 2026-09-24 to 2026-10-07, phase by phase against Microsoft Word's PDF export:

- **Phase 0:** the Word oracle (AppleScript export to vector PDF, measured with
  pypdfium2), a generated fixture that is ours, and a loop that closes.
- **Phase 1:** the format-neutral half shared with pptx2svg extracted into
  [`ooxml-common`](https://github.com/uvrt/ooxml-common).
- **Phases 2-4:** the vertical model, line breaking to an exact inclusive budget,
  hyphenation (English, Dutch, German, French, from openly licensed patterns), and
  pagination with keeps, footnotes, endnotes, tables, text columns and floating drawings.
- **Phase 5:** SVG and PNG output, every glyph checked against Word's PDF; headers,
  footers and computed fields; charts and SmartArt; tracked changes in Word's final view.
- **API:** `convert_docx` (layout and SVGs from one layout), `data-docx-path` element
  paths with `docx2svg.paths.locate`, `Page.info`, list counters without a document.
