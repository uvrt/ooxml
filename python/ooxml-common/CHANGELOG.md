# Changelog

Versions are set in `pyproject.toml`; none is on PyPI yet. Each version that reaches `main`
is tagged `v<version>` on the commit that brought it, from 0.28.0; the earlier ones were
never tagged.

## 0.49.0 -- v2026.12.28.2

### Removed

- **The measured tables are no longer in the package:** `ooxml_common.text` (`metrics`, `kerning`, `fontmap`, `symbol_maps`, `symbol_fonts`, `recorded_symbol_faces`), `ooxml_common.drawingml` (`presets`, `preset_specs`, `preset_text_rects`, `pattern`) and the file `stylenames.json`. They are the sources the Rust core's data is generated from, and no released package read them. `ooxml_common.locales`, `raster`, `fonts`, `fonts.sfnt` and `units` stay as they are.

  An application that imported one of these now gets `ModuleNotFoundError`. To find out, search your code: `grep -rnE "ooxml_common\.(text|drawingml)|ooxml_common import .*(text|drawingml)|stylenames\.json" <your code>`. No result means nothing changes for you.
  Instead: none in Python. The Rust core measures text and draws shapes, patterns and symbols: use the agents' `render` and check tools, or docx2svg.

## 0.48.1 -- v2026.12.26

### Changed

- **Python 3.11 or later is required** (it was 3.10), as in every package of this release.
  ooxml-core's wheels also need glibc 2.28 or later.

## 0.48.0 -- v2026.12.18

### Added

- "Open Sans" is a bundled family (`ooxml_common.fonts.BUNDLED_FAMILIES`), with a substitution row to itself and an italic cut. Its advances come from the font bundle's own files (`ooxml_common.text.metrics.FROM_FILE`), not from a table here.

### Removed

- `ooxml_common.text.metrics.METRICS` and `ooxml_common.text.kerning` no longer hold a table for Lato. The Rust core lays Lato and Open Sans out from the font bundle's own files, all four cuts, so `metrics_for("Lato")` (and `metrics_for("Open Sans")`) return `None`. `text.metrics.FROM_FILE` names the two families.
  Instead: the Rust core's measures (ooxml-core), which read Lato and Open Sans from the ooxml-fonts files

## 0.47.0 -- v2026.12.16

### Removed

- The modules `ooxml_common.opc` (the content-types part, relationship types, `normalize_part_path`), `ooxml_common.zipparts` (parts kept as their compressed ZIP entries: `read_parts`, `PartStore`, `ZipPart`, `RawEntry`, `with_central_records`) and `ooxml_common.xmlutil` (`NS_R`) are removed. Their one user was ooxml-edit's Python package model, which is removed too (phase 5, Python inventory PR 3).
  Instead: the Rust host (ooxml-core) reads and writes packages; read a ZIP's entries with the standard library's `zipfile`.

- `ooxml_common.numfmt` and `ooxml_common.dates` are removed (phase 5, Python inventory PR 6). Only `ooxml_edit.dates` imported them, and it is gone too. The Rust core reads format codes and writes dates through them (`crates/ooxml-numfmt`). Excel's measured codes (`numfmt.MEASURED`) and the measured date and name cases of their tests are now that crate's `tests/data`, and it is held to every one of them.
  Instead: none in Python. The Rust core reads number formats and dates (`ooxml-numfmt`), and the tools on the host use it.

- The machine's font-folder policy is removed from `ooxml_common.fonts` (phase 5, Python inventory PR 7). From `office`: `FONT_DIRS_ENV`, `MACOS_FONT_DIRS`, `OFFICE_CLOUD_FONTS`, `WORD`, `WORD_FONTS`, `Application`, `cloud_font_dirs`, `env_font_dirs`, `font_dirs`, `refresh_font_dirs`, `system_font_dirs`, `user_font_dirs` and `with_subfolders`. The whole `slowfs` module is gone too. The Rust core now holds the same rules, once. Its slow-file-system warning is logged on `ooxml_core.fonts`, no longer on `ooxml_common.fonts`. `office` keeps the font-table readers and `css_match`, which the text-as-outlines code uses.
  Instead: `ooxml_core.user_font_dirs`, `ooxml_core.word_font_folders`, `ooxml_core.refresh_font_dirs` and `ooxml_core.FONT_DIRS_ENV` (format libraries: `ooxml_edit.tools.hosted.user_font_dirs`).

- Text as outlines, the metafile player and their font helpers are removed (phase 5, Python inventory PR 8). The Rust core does all of this now, and docx2svg calls it. Removed: the `ooxml_common.outlines` package (`outline_text`, `FontSetup`, `glyph_sheet`, `embed_glyphs`, `glyph_id`, `KeptText`); the `ooxml_common.metafile` package (`metafile_to_svg`, `inline_metafile_images`, `MetafileDrawing`, `metafile.dib`); `ooxml_common.fonts.office` (the font-table readers and `css_match`); `ooxml_common.fonts.rasterdb` (`load_order`, `file_stamps`, `resvg_system_dirs`); and `ooxml_common.text.measure` (`DefaultTextMeasurer`, `is_cjk`). The dev extra no longer installs resvg-py.
  Instead: docx2svg's `ConvertOptions(text="outlines")`, `docx2svg.png.outline_svg`, `docx2svg.glyph_sheet` and `docx2svg.embed_glyphs` for text as outlines. docx2svg and the hosts draw EMF and WMF pictures themselves, through the Rust core. There is no Python replacement for the font-table readers or the measurer.

## 0.46.0 -- v2026.12.10

### Changed

- The `fonts` extra is **ooxml-fonts** (pptx2svg-fonts under a new name, the same files), and
  `ooxml_common.fonts.bundle_dir()` finds the `ooxml_fonts` module; `pptx2svg_fonts` is no longer looked for.

### Removed

- **ooxml-common keeps only what is used** (Phase 4): what Word's packages (docx2svg,
  docx-agent), pptx-agent, ooxml-edit and the crates' generators import, and what that needs
  (`docs/used-by.md`). The rest, which the retired pptx2svg alone called, is deleted:

  - **Scene and chart rendering:** `ooxml_common.chart` (`read`, `layout`, `rules`), and
    DrawingML's readers and renderers: `drawingml.color`, `context`, `diagram`, `effect`,
    `elements`, `fill`, `geometry`, `guides`, `model`, `read`, `read_text`, `read_tree`,
    `rules`, `scene`, `shape`, `source`, `source_tree`, `svg`, `table_styles`,
    `text_chain`, `textbody`, `textmeasure`, `theme`, `wrap`.

    Instead: the `render` tool of pptx-agent or docx-agent, through `ooxml_edit.tools.Toolbox`
    (`open_document`, then `render`): the Rust core (ooxml-core) reads, lays out and draws
    slides, pages and charts.
  - **Embedded fonts and the font report:** `fonts.check`, `fonts.embedded`, `fonts.eot`,
    `fonts.mtx`; PowerPoint's face lookup in `fonts.office` (`POWERPOINT`,
    `POWERPOINT_FONTS`, `HostFace`, `find`, `index`, `faces_in`, `face_bytes`, `metrics`,
    `metrics_of`, `layout_metrics`, `has_own_table`, `search_dirs`, `user_search_dirs`,
    `user_families`, `Face`, `read_cmap`, `name_records`); `fonts.INSTALL_HINT`,
    `bundle_mode`, `font_dirs`, `available_families`, `missing_families`,
    `GENERIC_FAMILY_DEFAULTS`; `text.measure.FontToolsTextMeasurer` and `TextMeasurer`,
    with the `[measure]` extra.

    Instead: the Rust core reads a document's embedded fonts and the installed faces
    itself; name an application's own folders with `font_dirs` (`Toolbox(font_dirs=...)`,
    docx2svg's `ConvertOptions`) or `OOXML_FONT_DIRS`; the bundle's folder is still
    `ooxml_common.fonts.bundle_dir()`.
  - **Pictures and rasterising:** `icc`, `imagemeta`, `svgimage`; `raster`'s backends
    (`available_backends`, `choose_backend`, `render_with_resvg`, `render_with_cairosvg`,
    `draw_in_passes`, `pass_svg`, `without_undrawn_text`...); `fonts.rasterdb.needed_font_files`
    and `parsed_svg`.

    Instead: `render` returns each slide or page as a PNG, and `docx2svg.svg_to_png` rasterises
    an SVG with the Rust core's resvg; `RasterizerNotAvailable` stays.
  - **Package and XML helpers:** `cfb`, `kinds`; `opc.OpcPackage`, `Relationship`,
    `rels_path_for`, `resolve_target` and the slide relationship types; `xmlutil`'s helpers
    (`child`, `children`, `local_name`, `parse_xml`...); `units`' conversions (`emu_to_px`,
    `px_to_emu`, `emu_to_pt`...); `numfmt.KINDS` and `TOKEN_KINDS`.

    Instead: `ooxml_edit.opc.OpcPackage` for a package's parts, and the agents'
    `open_document`, which names a file's kind or says why it is none; the constants
    (`units.EMU_PER_POINT`, `xmlutil.NS_R`...) stay.
  - **Word data and lookups:** `stylenames` (its table, `stylenames.json`, still ships),
    `themetint`, `locales.locale_for` and `KNOWN_LOCALES`, the East Asian helpers of
    `text.fontmap` (`japanese_fallback`, `east_asian_family`, `theme_east_asian`...),
    `create_font_mapping`, `own_metrics`, and `text.symbol_fonts`' `translate`,
    `to_unicode`, `symbol_face`, `recorded_font_metrics`.

    Instead: none; they were internal to the Python renderers. docx-agent applies Word's
    style names and theme tints in the Rust core; build a `Locale(...)` for any locale
    other than `EN_US`.

## 0.45.2 -- v2026.11.26

### Fixed

A font whose `cmap` or `kern` ranges are laid over each other is refused in a moment (the Rust reader's `glyph_ink`
fuzz timeout; a document's embedded face or a font folder could ask for hours). A format 12/13 `cmap` subtable whose
groups claim more than the Unicode codespace (0x110000) in all, or a format 4 one whose segments claim more than
0x10000, is refused before any code is read (`fonts.office`, and `fonts.sfnt`, whose count of distinct codes never
stopped groups repeating the same ones); `fonts.office` skips a group wider than the codespace, as the Rust reader
does. `read_legacy_kern` reads no more pairs than the table's bytes hold and stops at an Apple subtable shorter than
its header. The raster font filter reads a subtable two records share once, and a face whose `cmap` records claim
more than four times the codespace in all (real faces: at most once, LastResort) is not read but kept, as a face it
cannot read. Fonts within the spec read as before (1,415 macOS and Office faces compared).

## 0.45.1 -- v2026.11.25

### Added

- **A part keeps its local record for a writer to copy** (co-authoring request 1).
  `ZipPart.header` and `ZipPart.descriptor` (and `RawEntry`'s) are the entry's local header
  and data descriptor as the file has them, and `copyable` says whether the header holds the
  entry's sizes (no data descriptor, no needless ZIP64) -- `zipparts.local_record`.
  ooxml-edit's save copies an untouched entry with them byte for byte, so it keeps its
  MS-FSSHTTPD chunk signature.

## 0.45.0 -- unreleased
- **An entry as it was read, for a writer that copies it** (round 46: untouched parts saved
  as their compressed entries, ooxml-edit 0.101.0). `PartStore.compressed(path)` gives the
  part's entry while the part is still what was read -- its `ZipPart`, or for a part of
  another method than stored or deflated (bzip2, LZMA; still read whole at open) a
  `zipparts.RawEntry` -- with its compressed bytes as they are in the file
  (`.compressed`), method, sizes, CRC-32 and `flags`: the entry's general purpose flags
  that describe its data, without the data-descriptor and UTF-8-name bits a writer sets
  for itself (`zipparts.entry_flags`). `None` once the part is replaced.

## 0.44.0 -- unreleased
- **A package's parts stay compressed until they are needed** (production round 46: a
  workbook whose sheet is 534 MB of XML in a 70 MB file took 1.25 GB open).
  `zipparts.read_parts(source, normalize=None)` reads a ZIP (bytes, a path or a binary
  file, read whole; no handle is kept) into its file entries and a `zipparts.PartStore`:
  part path -> bytes, each part kept as its `zipparts.ZipPart` -- a view of the file's
  compressed bytes with the entry's size, CRC-32 and method -- until it is replaced with
  bytes. A lookup inflates the part (nothing is cached); `ZipPart.open(offset=0)` is a
  binary file over the inflated bytes, inflated 64 KB at a time as it is read, from any
  offset (a reader that inflates a part from its start notes the inflater's state every 16
  MB -- 64 notes at most, some 40 KB each -- so a later reader starts at the last note
  before its offset); `PartStore.size`, `stored` and `copy` answer without inflating.
  Every entry is checked at open as `zipfile` checks one it reads (local header, name,
  overlaps, encryption; a part neither stored nor deflated is read at once, as before),
  and its data as it is inflated, more strictly than `zipfile`: never past the declared
  size (the inflater is bounded by it, so a bomb whose entry understates its size is
  refused before more than a piece is held), not short of it, and the CRC-32 once a read
  reaches the end -- `zipparts.PartError`, a `zipfile.BadZipFile`. A `ZipPart` is
  immutable, copies as itself, pickles with its bytes, and is read by many threads at once
  (each reader its own inflater).
- `OpcPackage.open` keeps the parts so (`parts` is a `PartStore`; `from_parts` still takes
  a dict), and `OpcPackage.open_part(path)` (a binary file, streamed), `part_size(path)`
  and `part_entry(path)` (the `ZipPart`) are new. `read` gives the same bytes as before.

## 0.43.0 -- unreleased
- What a file's bytes are (production round 44, R63a): `kinds.identify_package(source)` and
  `kinds.package_kind(source)` read bytes, a path or a binary file and give the kind its main
  part declares (`"xlsx"`, `"dotm"`...; `kind_of` of the content type of the part
  `_rels/.rels` names as the office document), or `None` with a `reason` naming what it is
  instead: an Excel 97-2003 workbook (a compound file with a `Workbook` or `Book` stream, or a
  BIFF2-4 file), a Word 97-2003 document (`WordDocument`), a PowerPoint 97-2003 presentation
  (`PowerPoint Document`), an encrypted package (`EncryptedPackage`), an XML spreadsheet or
  document of Office 2003, PDF, RTF, OpenDocument, a `.xlsb`, a slide show or add-in, or a ZIP
  that is no package. Only the ZIP's central directory and those two small parts are read,
  within `IDENTIFY_LIMITS` (50 MB, 2,000 entries -- the libraries' own limits -- and 1 MB and
  a 200x expansion for each part read); a part with a document type declaration is not parsed.
  A file object is put back where it stood. The compound file reader is `ooxml_common.cfb`
  (`compound_file_names`), as xlsx-agent's opener reads one (`tests/test_identify.py`).

## 0.42.0 -- unreleased
- Aptos Narrow's own advance widths (production round 44, for xlsx-agent's fitted column
  widths): `METRICS["Aptos Narrow"]`, its bold, and its kern pairs (`KERNING`,
  `LEGACY_KERNING`), generated as Aptos's are -- by pptx2svg's
  `tools/extract_font_metrics.py`, from the face Office installs (`Aptos-Narrow.ttf`,
  `Aptos-Narrow-Bold.ttf`, read through the local font profile); measurements only, no font
  file. It is Excel's default body face, and a condensed cut: 8% narrower than Aptos on
  "Stock level by warehouse", 15% on a 40-letter word at 11 pt.
- `text.fontmap.own_metrics(family)`: the very face's own widths -- its own table, or a
  Latin clone's verified to the same widths (Calibri -> Carlito) -- or `None`; never a near
  face's, as `metrics_for` gives one ("Aptos Light" -> Aptos). Calibri Light (Carlito runs
  it 1.3% wide) and East Asian faces reached by another name answer `None`.
- Nothing changes for the renderers: `metrics_for("Aptos Narrow")` stays Aptos's table, as
  pptx2svg and docx2svg measured it (it is drawn as Carlito, about 11% wider than Aptos
  Narrow), and `fonts.office.has_own_table("Aptos Narrow")` stays false, so where Office is
  installed they still measure the installed face.
- (0.41.0 was not used.)

## 0.40.0 -- unreleased
- `xmlutil.local_name` keeps each tag's local name once found (production round 39): a
  document's few hundred tags are asked for over and over -- a check's paths resolved name
  every sibling on the way -- and a look-up takes about a quarter of the time splitting the tag does. At most
  `xmlutil.LOCAL_NAMES` (8,192) tags are kept; past that, the others are split each time, as
  before. The same names; a tag that is not a string fails as it did (`tests/test_xmlutil.py`).
- `OpcPackage.from_parts(parts)`: a package of parts already read (part path -> bytes, the
  content types part among them), as `OpcPackage.open` makes one of a ZIP's -- each path
  normalised, the content types read -- for a caller that holds a package's parts and would
  otherwise write and read a ZIP, or call the private `_load_content_types`
  (`tests/test_package_and_images.py`).
- (0.39.0 was not used.)

## 0.38.0 -- unreleased
- Smaller outlines, one glyph set per document, and ids that do not move (production round 32, R10 and R11). Text as outlines was 5 to 6.5 times its text's size, and a shape that did not change could still be sent again:
  - **One glyph set for many pages.** `outline_text(svg, fonts, glyphs={})`: every glyph definition goes into the caller's dict (id -> `<path id d/>`) instead of the page's `<defs>`, and the page holds only references (`<use href="#g…">`). `glyph_sheet(glyphs)` writes the set as one `<svg>` element that draws nothing and takes no room (`width="0" height="0"`, `position:absolute`, `aria-hidden`), ordered by id, to put once in an HTML page that shows the pages inline; `embed_glyphs(svg, glyphs)` puts a page's own definitions back into it, in the order of their first use -- byte for byte the page outlined on its own, to rasterise or save. Without `glyphs` a page is standalone, as before. `Outlined.glyphs` lists the ids a page uses.
  - **A glyph's id is its outline's.** `g` and six base 62 digits of the hash of its path data (`glyph_id`), where it was a hash of the font file's path, face number, glyph and instance: the same glyph has the same id on every page, in every render and from whatever folder its face was read -- an embedded face is written to a new temporary folder on every render, which gave every glyph of it a new id each time. Two outlines never share an id: one already another outline's in the set takes one more digit. Two pages' definitions under one id are therefore the same path, so pages inlined in one HTML page cannot draw each other's glyphs wrongly. A gradient restated over the text's box is named by the box and the gradient both (two pages' `grad-1` of other colours were one id).
  - **Shorter path data.** `path_data` writes `t` for a quadratic and `s` for a cubic whose first control point is the last one's reflection, where it is so in the rounded numbers -- every run of TrueType off-curve points, whose on-curve points are implied midpoints -- and no `l` after a relative move; numbers were already relative, rounded once and separated only where they would run together. A glyph definition stays in font units at three decimals: whole units would save under a fifth of a glyph set's bytes (the made-up report's set: 4,658 halves in 50,948 bytes), move an implied midpoint by half a unit and lose its `t`.
  - **Fewer groups.** A text whose characters are each placed (docx2svg writes an `x` for every character) was a group with a transform for every glyph; consecutive one-glyph spans with the same paint and size are now one group, each glyph at its offset in font units. resvg reckons `origin + scale * offset` in single precision, and a glyph a ten-thousandth of a pixel off its own `translate` lights an edge pixel otherwise: each takes the shortest offset, to four decimals, that lands on its own position in single precision, and starts a new group where none does (about one glyph in thirty). A span of more glyphs is drawn as before. The outlined pages' PNGs are byte for byte 0.37.0's (measured below), so they draw the text's pixels as closely as before.
  Measured on two made-up text-heavy documents (resvg-py 0.5; sizes summed over the pages, gzip per page; "set" is the pages with one glyph set plus its sheet); every outlined page's PNG is 0.37.0's, byte for byte:

  | | text | 0.37.0 outlines | 0.38.0 per page | 0.38.0 set |
  |---|---|---|---|---|
  | 49-slide deck (pptx2svg 0.3.7) | 548 KB, gz 68 KB | 2,894 KB (x5.3), gz 729 KB (x10.8) | 2,533 KB (x4.6), gz 670 KB | 1,698 KB (x3.1), gz 281 KB (x4.1) |
  | 24-page report (docx2svg 0.11.5) | 1,153 KB, gz 389 KB | 6,985 KB (x6.1), gz 956 KB (x2.5) | 3,412 KB (x3.0), gz 754 KB (x1.9) | 2,707 KB (x2.3), gz 467 KB (x1.2) |

  On the local corpora (this machine's fonts): pptx2svg, every third deck (191 decks, 995 slides), text 12.33 MB, 0.37.0's outlines 24.73 MB, 0.38.0's 22.01 MB slide by slide and 16.83 MB with one set (gzipped slide by slide 4.47, 9.05, 8.36 and 6.03 MB), every slide's PNG 0.37.0's byte for byte; docx2svg, 110 documents, text 46.5 MB, 153.4 MB, 87.8 MB and 76.8 MB (19.1, 31.0, 27.2 and 22.5 MB), every third document's pages (37 documents, 358 pages, 300 dpi) 0.37.0's PNGs byte for byte. Every page outlined with one set and embedded again is the page outlined alone, byte for byte.

  What is left is the references: a glyph drawn is about 31 bytes (`<use href="#gAbc123" x="1706"/>`) where its character was one. New tests in `tests/test_outlines.py`: `t`/`s`, ids from the outline (the same face read from two folders draws the same bytes), a taken id, the shared set (each page embedded back is the page alone, byte for byte; the sheet the same whatever order the pages were drawn in), one group for characters placed one by one (its PNG the text's, byte for byte), two pages' gradients. No change when nothing is outlined.

## 0.37.0 -- unreleased
- Text as outlines (production round 31, R2): new `ooxml_common.outlines`. `outline_text(svg, fonts, selectable=False)` writes every `<text>` of an SVG as the paths of the glyphs resvg (0.48, through resvg-py 0.5) would draw it with, from the fonts a rasterisation is handed -- `FontSetup(font_files, font_dirs, system_fonts, families)`, or a function giving the setup per `font-family` value for a page drawn in passes -- so the SVG needs no font where it is viewed. Glyph shapes go into the SVG, never font files. Followed from resvg's source: its font database and face choice (`fontdb`: load order, typographic family names, CSS matching, ties to the first loaded) and usvg's fallback for a character a face lacks; harfrust's shaping with its default features (`shaper`: GSUB single, multiple, ligature and contextual substitutions; GPOS pair, mark and contextual positioning with variation deltas, or the legacy `kern` table; HarfBuzz's fallback spaces and hidden default ignorables); usvg's layout (`svgtext`: text chunks, `text-anchor`, `dx`/`dy`, `baseline-shift`, `letter-spacing`, `word-spacing`, `textLength`/`lengthAdjust`, `xml:space`, underline, overline and line-through from the face's metrics, each chunk shaped with every span's face, a gradient spread over the text's box); and the outlines (`face`: TrueType simple and composite glyphs placed at their first phantom point, `gvar` with untouched points interpolated and each point's delta rounded to a unit as skrifa does, `HVAR` or phantom-point advances, `avar`, CFF Type 2 charstrings, CID-keyed or not). Each glyph is one definition per face, glyph and instance, in font units, and each use a `<use>` in a group scaled to its run; a run with a stroke, a translucent fill or a paint server is one path, as resvg draws it. What it does not draw as resvg would stays text and is listed with why (`KeptText`): right-to-left and complex-script text, colour (emoji) and CFF2 faces, `textPath`, `rotate`, vertical writing, small caps, a `<style>` sheet, a span no loaded face answers to. `selectable` keeps each text, transparent, after its outlines for a viewer to select and search. Measured against resvg on the bundle's faces (`tests/test_outlines.py`: the outlined SVG's PNG is the text's PNG byte for byte) and through pptx2svg 0.3.6 and docx2svg 0.11.4 on their corpora. [docs/fonts.md](docs/fonts.md#text-as-outlines) says what goes into the SVG. Standard library only; `resvg-py` joins the `dev` extra for the test. Nothing else changes: the renderers' output is byte for byte what it was unless they are asked for outlines.

## 0.36.0 -- unreleased
- Blank chart points as Office draws them (production round 29, lane V). Measured 2026-11-03 in PowerPoint 16 for Mac on screen (ScreenCaptureKit) and in Word 16 for Mac as a PDF export, on line, column, radar, scatter (markers, and with lines) and area charts with a blank point under every `c:dispBlanksAs` setting:
  - A chart that does not state `c:dispBlanksAs`, or states it without `val`, draws a blank as zero, which is the schema's default for `val`. This renderer drew a gap.
  - An area chart draws `span` as zero: its band is not joined across the blank. This renderer joined it.
  - Everything else matched already: gap, zero and span on line, radar and scatter; columns; area gap and zero.
  New `chart.layout._blanks_as` is used by the line, radar, scatter, area and 3D line and area drawings. Bars and surfaces are unchanged: their blank drawing is not measured. `SourceChart.display_blanks_as` stays what the file states (`None` when it states none). One golden moves: `case-16-malformed-charts-lay-out-rather-than-word`, an area series whose points are all blank and whose chart states no setting, now draws as a flat band at zero (a path with no area) instead of nothing. New `tests/test_chart_blanks.py`.

## 0.35.0 -- unreleased
- Safe with the GIL off (free threading, step 1). On Python 3.15t three module caches raised from threads: the embedded-font cache (`fonts.embedded`) is an LRU whose get, move and eviction another thread's eviction came between (`KeyError`; and `decoded_faces` iterated it while another thread wrote it), so every read and write of it now holds one lock -- the decoding itself stays outside it; `svgimage.with_pixel_sized_images` read an entry back after another thread could have cleared the cache, and now uses the value it found or made; `metafile.inline_metafile_images` summed the keys of a dict another thread wrote, and now keeps a count under a lock. New `tests/test_threads.py`: eight threads over more keys than each cache holds, for about a second; on 3.15t the old code failed it within that time. Thread notes in [docs/modules.md](docs/modules.md) (`FontToolsTextMeasurer` is one thread's). New `.github/workflows/freethreading.yml`: the suite on Python 3.15t, Linux and macOS, with the GIL off and `RuntimeWarning` an error, after checking that importing the package leaves the GIL off; not a required check yet; green, so the package is classified `Programming Language :: Python :: Free Threading :: 2 - Beta`. No output change.

## 0.34.0 -- unreleased
- Word's built-in style names in other languages (production round 21, D1). A field names a style as the Word that wrote it shows it -- Dutch Word's `TOC \t "Kop 2;1"`, English Word's `"Heading 2,1"` -- while `styles.xml` stores built-in styles under their English names; measured, Dutch Word lists a `\t "Kop 2;1"` heading and not a `\t "Heading 2;1"` one. New `ooxml_common.stylenames`: `NAMES`, each built-in style's display name per language, for English, Dutch, French, German, Spanish and Italian (`stylenames.json`, 364 to 369 styles each, measured on Word 16.106 for Mac started in each interface language: `name local` of every style of a new document, matched to its stored name by a font size given to each; list styles left out, and the few character styles that kept their own size listed as not placed); `LIST_SEPARATORS` (`,` in English, `;` in the other five, Word's own `list separator`); `builtin_names`, `list_separator`, `measured_language`; and `find_style(name, styles, language)` -- a stored name or alias first, then the built-in style the document's language shows under that name, then English's, without regard to case, trimmed or not as the field says (`trim`: Word trims `TOC \\t` names and not `STYLEREF`'s). Since the Word that wrote a field cannot be known, both the document's language and English are accepted. `tools/word_style_names.py` measures another language (it takes the Word oracle's machine-wide lock, and puts `Normal.dotm` back after Word replaces it on a language change). Shipped as package data (`pyproject.toml`, `MANIFEST.in`).
- The colour Word draws for a theme colour's tint or shade (production round 21, D2). New `ooxml_common.themetint.word_theme_tint(base, tint, shade)`: Windows' integer HLS arithmetic on a scale of 1530 (six hue sectors of 255), the hue's per-channel terms rounded up and every other step down, `FF` the colour itself and the tint counting when both are given. Measured on Word 16.106 for Mac: 560 made-up swatches (five themes, tints and shades 01 to FE, on cell shading and text alike) from Word's PDF, checked against on-screen captures, plus round 21 lane B's 27 -- all to the level (`tests/fixtures/word-theme-tints.json`, `tests/test_themetint.py`), where DrawingML's float HLS `lumMod` / `lumOff` with the channels rounded down got 353 of the 560. docx-agent's design facts and docx2svg use it.

## 0.33.1 -- unreleased
- A linter and a type checker (review, S8). `ruff check .` with a small set of rules that find bugs rather than judge style (pyflakes, syntax errors, mutable and call defaults, `return` in `finally`, discarded comparisons, pylint's errors; `[tool.ruff]` in pyproject.toml), and `mypy` over the package, not strict (`[tool.mypy]`), both clean and both run by CI's build job, pinned in the `dev` extra (ruff 0.17.2, mypy 2.4.0). The package ships `py.typed` (PEP 561), in the wheel and the sdist, so a checker in pptx2svg, docx2svg or the agents reads these annotations. What they found, fixed: unused imports (`chart/read.py`, `drawingml/source_tree.py`, `fonts/rasterdb.py`, `metafile/gdi.py`, three tests), an unused local in `textbody.py`; and annotations that said less or other than the code does -- `units.emu_to_px` and `px_to_emu` take a float `dpi` (callers scale it), `encode_png` takes a `bytearray`, `drawingml.read.parse_rectangle_alignment` and `parse_line_join` return their `Literal`s, `parse_text_rect` a 4-tuple. A font without a `head`, `hhea` or `hmtx` table now raises `FontError` from `fonts.office.Face` where it raised a `TypeError`. Otherwise no behaviour change: the goldens and the renderers' suites are unchanged.

## 0.33.0 -- unreleased
- One raster backend for both renderers (review, S7): new `ooxml_common.raster`, what pptx2svg's and docx2svg's `png.py` each had a copy of. `BACKENDS` (resvg-py, then cairosvg), `importable` (any failure to import is "not installed": cairosvg's wheel without libcairo raises `OSError`), `available_backends`, `preferred_backend` (imports nothing after the winner) and `choose_backend(backend, none_installed=...)` (`"auto"` to the best installed, or `RasterizerNotAvailable` with the renderer's install hint; `ValueError` for a name that is not a backend); `RasterizerNotAvailable`; `render_with_resvg` (width, height, `zoom` for scale, background, font files and folders, `skip_system_fonts`, and `families`, resvg's generic family options such as `sans_serif_family`; handed only the font files the SVG can use, `fonts.rasterdb.needed_font_files`) and `render_with_cairosvg`; `as_bytes`. And drawing a page in passes, where two faces it uses answer to one name in resvg (Aptos Display and Aptos): `pass_svg(svg, stacks, number, underlay)`, `draw_in_passes(svg, stacks, count, draw)` and `without_undrawn_text`, from pptx2svg's `fonts/office.py` -- which text goes in which pass stays each renderer's plan, since PowerPoint and Word find a face in different places and orders. Standard library only at import; a backend is imported when it is probed or called. New `tests/test_raster.py` holds the options each backend is called with (a stand-in module records them), the choice and what is imported to make it, and the passes, without either renderer; [docs/used-by.md](docs/used-by.md) and `tests/test_public_api.py` list what the renderers use. No behaviour change here; the renderers' PNGs are byte for byte what they were, per backend.

## 0.32.0 -- unreleased
- docx2svg reads packages and XML through this package (review, S6), and needs one thing it did not have: `xmlutil.element_children(parent, name=None)` and `xmlutil.element_child(parent, name)`, `children` and `child` over elements only. A comment or a processing instruction has a tag that is not a string; lxml keeps them, as does an ElementTree parser built with `insert_comments` or `insert_pis`, and docx-agent hands docx2svg lxml trees. `children` returns them, and asked for a name reads their tag as one, which fails; the new two skip them. On a tree `parse_xml` made, which holds neither, they return what `children` and `child` return. `children` and `child` are unchanged. New `tests/test_xmlutil.py`; [docs/used-by.md](docs/used-by.md) and `tests/test_public_api.py` list what docx2svg now imports from `opc` and `xmlutil`. Standard library only; no behaviour change.

## 0.31.1 -- unreleased
- This package's own tests hold it (review, S4): measured with coverage.py, they covered 72% of it (pptx2svg's suite and these together, 89%); now 88% by themselves -- `chart/layout.py` 61% to 91%, `drawingml/read.py` 46% to 98%, `drawingml/read_tree.py` 41% to 99%, and `textbody.py` 81% to 97%, `opc.py` 38% to 99%, `imagemeta.py` 35% to 98%, `metafile/emf.py` 57% to 96%, `metafile/wmf.py` 51% to 96%. New golden suite, `tests/test_goldens.py` (`tests/goldens.py`): made-up inputs under `tests/fixtures/` -- the 17 chart parts and 30 shape trees of pptx2svg's generated decks (`tools/make_chart_gallery.py`, `tools/make_feature_sweep.py`), 28 chart parts pptx2svg's own tests write, the feature sweep's slides as pptx2svg resolves them (pictures replaced by 2 x 2 PNGs), a hand-written shape tree and theme, hand-built scenes (`tests/handmade_scene.py`) and metafiles (`tests/metafile_sweep.py`), each with its source in `tests/fixtures/*.json` -- laid out, read and drawn through the public API, under PowerPoint's rules and Word's, and held byte for byte to what this version produces, in `tests/golden/` (1.5 MB; the fixtures 0.5 MB). Embedded PNGs are compared by their pixels, not their deflate stream. Regenerate with `python -m pytest tests/test_goldens.py --update-goldens`, which skips rather than passes. New `tests/test_package_and_images.py`: an in-memory package read end to end, and pictures' natural size and colour profile from made-up headers. CI's test job runs the suite under coverage on its Linux 3.12 leg and fails below 87% (`[tool.coverage]` in pyproject.toml; `text/kerning.py`, a generated table, is not traced, since tracing its import takes 40 s). The suite takes about 8 s, 11 s under coverage. No code change.

## 0.31.0 -- unreleased
- Office's built-in data lives once, here (review, S3). New `drawingml.table_styles`: PowerPoint's 74 built-in table styles by GUID, moved from pptx2svg's `parse/table_styles_builtin.py` with their provenance (measured from PowerPoint 16 by pptx2svg's `tools/derive_table_styles.py` and `tools/derive_themed_table_styles.py`) -- `BUILTIN_TABLE_STYLES`, `MEASURED_BORDERS` (the Light Style 2 lines), `THEMED_STYLE_XML` and `THEMED_STYLES` -- and what both consumers read from it: `REGIONS` (in the order pptx2svg lays them), `color_parts` (a compact `slot/transform` expression), `builtin_name`, `builtin_regions` (a style's regions with the measured borders in), `themed_style_xml` (a themed style's `a:tblStyle`) and `builtin_text_colors` (each region's text colour, either kind of style). pptx2svg draws from it and pptx-agent derives its names and text colours from it instead of keeping copies. New `drawingml.theme`: the Office theme a new file gets, from pptx-agent's and docx-agent's `edit/blank.py` -- `OFFICE_THEME_COLORS`, `OFFICE_MAJOR_FONT`, `OFFICE_MINOR_FONT`, `APTOS_PANOSE`, and the per-script faces, `POWERPOINT_SCRIPT_FONTS` and `WORD_SCRIPT_FONTS` (Word's Japanese body face is 游明朝 where PowerPoint's is 游ゴシック; the rest agree), the format scheme's `OFFICE_FILL_GRADIENTS` and `OFFICE_BACKGROUND_GRADIENT`, and its line widths, `POWERPOINT_LINE_WIDTHS` and `WORD_LINE_WIDTHS` (PowerPoint's a step wider). [docs/used-by.md](docs/used-by.md) and `tests/test_public_api.py` list the names the three import. Standard library only; no behaviour change.

## 0.30.0 -- unreleased
- ooxml-edit reads this package instead of keeping copies (review, S2): from ooxml-edit
  0.64.0 it depends on ooxml-common (this package still never imports ooxml-edit,
  `tests/test_independence.py`), and its `dates.NAMES`, `LANGUAGES`, `LCIDS`,
  `is_date_code` and `tools.DEFAULT_LOCALE` are this package's `dates` tables,
  `numfmt.is_date_code` and `locales.EN_US`. `tests/test_numfmt.py` no longer lists the 21
  codes where ooxml-edit's copy read otherwise than Excel: it checks that ooxml-edit
  agrees on every measured code. `tests/test_dates.py` checks ooxml-edit's names are
  these. [docs/used-by.md](docs/used-by.md) and `tests/test_public_api.py` list the names
  ooxml-edit imports (`dates`: `DateNames`, `LANGUAGES`, `LCIDS`, `NAMES`, `names_tag`;
  `numfmt`: `is_date_code`, and `DATE_KINDS`, `MEASURED` in its tests; `opc`:
  `CONTENT_TYPES_PART`, `REL_CHART`, `REL_IMAGE`, `REL_OFFICE_DOCUMENT`,
  `normalize_part_path`; `units.EMU_PER_POINT`; `xmlutil.NS_R`). No code change.

## 0.29.0 -- unreleased
- One reading of a number format code (review, S1): new `ooxml_common.numfmt`. `sections(code)` cuts a code where Excel does (not at a quoted, escaped, `_` or `*` `;`), `tokens(section)` lexes a section into `Token`s (dates, times -- `m` read as minutes after an hour or before a second --, elapsed time, AM/PM, digits, exponent, percent, `General`, `@`, quoted and escaped text, padding, fill, colour, condition, locale, other brackets), `classify(code, section=None)` says what a section shows (`Classification`: `kind` one of `KINDS` -- general, number, percent, date, time, datetime, text --, `elapsed`, `lcid`) and `is_date_code(code, section=None)` whether it is a date or a time. The first section decides unless another is asked for: measured in Excel for Mac 16.106 (2026-10-25), `0;[Red]d` showed a positive serial as `46028` and `CELL("format")` said a number, while its negative serial showed `####`. Dates and times are also `e`, `g`, `b`, the Thai `ว ด ป` and `ช น ท`, `[ช]`, `上午/下午` and `A/P` alone, and a first section with `[$-F800]`/`[$-x-sysdate]` (the system's long date) or `[$-F400]`/`[$-x-systime]` (its time), each measured. `numfmt.MEASURED` is the table: 108 codes with the kind and the text Excel showed, which `tests/test_numfmt.py` holds `classify` to (and lists where ooxml-edit's own copy still differs, with it installed); xlsx-agent runs it through its reading. Standard library only.
- `dates.is_date_code` is now `numfmt.is_date_code` (the same function), and `dates` and `chart.layout` read codes with `numfmt`: their own date checks and section splitters are gone. What changes: `dates.is_date_code("0;[Red]d")` (and `0;0;d`, `0.00E+00;d`) is `False`, the codes above are `True`; a chart's number category is printed as a date or kept as the cache's text only when the section its value is shown with is a date or time -- `0;[Red]d` prints a positive serial as a number (`46028`, as Excel showed), and `[h]`, `[ss]`, Thai, era and system codes keep the cache's text instead of being printed as a number or as their own letters (`ว/ด/ปปปป`). `format_number` and `format_serial` no longer cut a section at `\;`, `_;` or `*;` (Excel showed `0\;0` as one section). `format_serial` no longer prints a code with Thai elapsed hours (`[ช]`), a time. Every other output is unchanged (60,000 generated codes compared against the old functions).

## 0.28.0 -- unreleased
- Each version is tagged (review, N3): a tag workflow (`.github/workflows/tag.yml`) tags the commit that brings a version to `main` `v<version>`, this one first, and never touches another tag; CI's `build` job checks that `pyproject.toml`'s version is the one this file's top section names, and `ooxml_common.__version__` the same (`tools/check_version.py`), so a sibling's floor on this package names a tag. No code change.
- The names the siblings import are declared and held (review, N2): [docs/used-by.md](docs/used-by.md) lists every name pptx2svg, docx2svg, the agents and ooxml-edit's tests import from here (332 names in 46 modules, from an AST scan of their `src`, `tests` and `tools`), and `tests/test_public_api.py` imports each one, so a rename fails this repository's own CI rather than a sibling's next run; the test also holds the page and its list to the same names, and no listed name may start with an underscore. The three private names siblings imported get public ones: `fonts.sfnt.read_tables` (was `_directory`), `imagemeta.pixels_and_density` (was `_pixels_and_density`) and `text.measure.font_kern_units` (was `_font_kern_units`); the old names stay as aliases for one release. New `fonts.embedded.forget_decoded()`, which empties this process's decoded-face cache, for the pptx-agent test that replaced the private `_decode_cache`. No behaviour change.

## 0.27.0 -- unreleased
- CI runs pptx2svg's and docx2svg's suites (their main) against every change here, in a `downstream` job (Linux, Python 3.12), so a change that breaks a renderer fails on its own pull request; installs ooxml-edit (test only) so `tests/test_dates.py`'s agreement with `ooxml_edit.dates` runs instead of skipping; and runs nightly (02:07 UTC) and on demand. No code change.
- Where a run's inherited text properties come from, in one place (round 15): new `drawingml.text_chain`. `inherited_layers(placeholder_type, table_cell=...)` gives the layers below the run and its paragraph, nearest first -- for a shape that is not a placeholder (a text box, an autoshape, a group's member) its list style, its `p:style/a:fontRef` and the presentation's `defaultTextStyle`, **not** the master's `otherStyle`; for a placeholder its layout's and master's placeholders and the master's `titleStyle`/`bodyStyle`/`otherStyle`; for a table cell the table style's `tcTxStyle` and the master's `otherStyle` -- and `default_paragraph_fallback(kind)` whether a style's `defPPr` stands in for a level it lacks (not for a shape). `source_name(layer, level)` is the short name tools report ("defaultTextStyle lvl1", "style fontRef", "master bodyStyle lvl2"), `first_stated` the first layer that states a value, `DEFAULT_COLOR`/`DEFAULT_SIZE` what nothing stating one gives (black, 18 pt). Measured on PowerPoint 16.106 for Mac, 23 October 2026: 51 probes in 9 made-up decks, each candidate layer its own colour and size, read from the slide show on screen, the PDF export and PowerPoint's own `font color`, which agreed on every probe. pptx2svg draws with it and pptx-agent reports with it. Standard library only.

## 0.26.0 -- unreleased
- What a live, editable view of a slide asks of the drawing (round 13), all off by default, the drawing unchanged: `RenderContext.edit_marks` puts each drawn table cell's fill and text in a `<g data-pptx-id="<table id>/cell<row>,<column>">` (grid positions from 0; a cell with no fill gets a box drawn as nothing, `fill="none"`), marks each text body with an owning id with `data-pptx-text` (`shape`, `cell`, or `diagram` for a SmartArt drawing's piece; a chart's text is not marked) and leaves `data-pptx-path` out, since it is a position that an added or removed element changes. `RenderContext.scope_ids(scope)` mints the ids that follow as `<prefix>-<scope><n>` from 1 (new field `id_scope`, empty by default), so a caller drawing each shape under its own scope gets definitions that depend on that shape alone. `RenderContext.hyperlinks=False` draws a shape's, picture's or run's content without the `<a href>` around it. pptx2svg's whole corpus draws the same PNG, byte for byte, with each on.

## 0.25.0 -- unreleased
- An effect's filter region fits what it can reach (round 10, survey 6): `drawingml.effect.render_effects(..., bounds=...)` takes the extent of what the filtered element draws, and the region is that grown by each effect's reach -- three standard deviations of its blur (four for an inner shadow, which blurs the inverse of the shape) plus a shadow's offset (on every side: the blur is drawn before it is moved, and resvg moves it along the page's axes) and two user units, a soft edge's blur too (resvg's blur reads the region past the edge) -- in user space (`effect_region`), instead of 200% of the bounding box, which a rasteriser blurs whole: a full-slide shape's shadow blurred four slides of pixels. `render_shape` gives the bounds for a shape with no text in a preset that stays in its box (rectangles, rounded and snipped ones, ellipses; the outline twice its width), `render_image` for a picture (its frame, a stretch pushed out of it, its outline); a shape drawn turned (its rotation, or an enclosing group's: new `RenderContext.turned`) keeps the old region, since the rasteriser's antialiasing of a turned edge can come out a sample different at another region origin. Same PNGs on the corpus; the SVG's `<filter>` attributes change. Where the old region was shorter than a blur's reach -- a small shape with a large blur, its shadow cut square at half the shape's size from it -- the blur is no longer clipped (a fidelity fix: 322 of 1,040 made-up shapes and pictures with every effect at sizes from 12 px to the slide, all such cases; the other 718 byte-identical).
- `text.fontmap.mapped_font` looks a normalised name up in an index of the mapping (cached by the mapping's items, so a mapping changed in place is indexed afresh) instead of normalising every key per call -- about 50,000 normalisations on a template (round 10, survey 9).
- One parse per SVG for the rasteriser's checks (round 10, survey 7): `fonts.rasterdb.parsed_svg(svg)` keeps the last two parses, which `needed_font_files` and pptx2svg's glyph check share. `metafile.inline_metafile_images` reads a picture's root from the first 768 bytes of its payload before decoding it whole, and keeps what it inlines per payload (64 pictures, 32 MB of payload).
- A one-time warning for a slow file system (round 10): `fonts.slowfs`. The first time a font folder in use (`font_dirs`, `OOXML_FONT_DIRS`; checked by `office.user_font_dirs`), the font bundle or the library itself is on WSL's mount of a Windows drive (9p, drvfs) or a network file system (NFS, SMB/CIFS, FUSE network mounts), a warning on the `ooxml_common.fonts` logger names the folder and file system and says to keep the fonts on the local disk (bake them into the image, or copy them to a local folder at start) and point `OOXML_FONT_DIRS` there. Linux only, from `/proc/self/mountinfo`; once per process per folder; standard library only.

## 0.24.0 -- unreleased
- Decoded embedded faces handed between processes (round 10, survey 4): `fonts.embedded.decoded_faces()` gives the faces this process decoded, by the SHA-256 of the payload each came from, and `remember_decoded(faces)` takes faces another process decoded into this one's cache, so a payload already decoded elsewhere is not decoded again (MicroType Express decoding is pure Python: 0.15 s to 1.1 s a face, 7 to 14 s for a template that embeds eight, in every new worker). Memory only; failures are not handed on; malformed entries are ignored. The tool layer decodes a deck's faces in one worker and hands them to the others with their tasks.
- `fonts.rasterdb.file_stamps(font_files, font_dirs)`: `load_order` with each file's modification time and size, what a cache of rasterisations keys on.

## 0.23.0 -- unreleased
- The rasteriser is handed only the font files an SVG can use (round 10, O2): new `ooxml_common.fonts.rasterdb`, whose `needed_font_files(svg, font_files=..., font_dirs=..., system_fonts=..., families=...)` names, in the order resvg would load them, the files of the caller's list and folders that can take part in drawing the SVG -- every face filed under a name a run can resolve to (its stack, the generic families' targets, the default family, the serif family resvg appends to every stack) and every face that maps a character some candidate face of its run lacks. resvg-py 0.5 builds a new font database on every call, opening and parsing every file it is handed; with an application's folder of Office faces, the bundle and two passes a slide, that was most of a rasterisation where opening a file is slow. Same pixels by construction, from how resvg's font database (fontdb 0.24 behind resvg 0.48) chooses a face and a fallback, read from its source: what is kept keeps its load order, so ties and fallbacks resolve to the same face. Names compared without case, unreadable files kept; the system's fonts are never left out (resvg-py loads them once per process) and are only read to know which characters their faces lack. Answers `None` -- hand over everything -- for CSS (`<style>`, a font in a `style` attribute), `<use>`, a picture by reference, and system fonts on Linux (fontconfig's list). Walks cached per process with one stat per folder (none per file); faces and character maps cached by path, time and size; `refresh_font_dirs()` forgets them too. Also `load_order()`, `resvg_system_dirs()`, `forget()`.

## 0.22.0 -- unreleased
- EMF+ is played (round 7, L9 step 2): new `ooxml_common.metafile.emfplus`. An EMF+ file -- dual or EMF+-only -- is drawn from its EMF+ records, as Windows PowerPoint draws it; its GDI records are skipped, but those after an `EmfPlusGetDC`, until the next EMF+ record. Played: the object table (64 slots, continued objects assembled) -- brushes (solid, hatch, linear gradient with blend factors and preset colours, path gradient with surrounding colours, a boundary path or points, blend, preset colours and focus scales, texture), pens (world and other units, start and end caps including triangles and anchors, joins, miter limits, dash styles, custom dashes, dash caps and offsets, inset alignment, compound arrays), paths (float, 16-bit and relative points, run-length point types), regions, bitmaps (indexed, 16-, 24- and 32-bit, ARGB and premultiplied, PNG/JPEG/GIF/BMP payloads), metafile images (drawn inline, nesting capped), fonts and string formats; `FillRects`/`DrawRects`, polygons, lines, ellipses, pies, arcs, paths, regions, closed and open cardinal curves, Béziers, `DrawImage`/`DrawImagePoints` (interpolation honoured), `DrawString` (units, styles, alignment, line alignment, wrapping, no-wrap, clipping), `DrawDriverString` with characters, `Clear`; world transform set/reset/multiply/translate/scale/rotate with the prepend and append orders, the page transform, `Save`/`Restore`, `BeginContainer`/`BeginContainerNoParams`/`EndContainer`, `SetClipRect`/`SetClipPath`/`SetClipRegion` with every combine mode that is one SVG clip, `ResetClip`, `OffsetClip`, the rendering origin. A file whose EMF+ records draw nothing is drawn from its GDI records instead, and says so (new `MetafileDrawing.gdi_fallback`; `emf_plus` now means the EMF+ records were played, and no longer makes a drawing incomplete).
- Measured against Windows PowerPoint for Microsoft 365 (PDF export of 22 made-up EMF+ files, slide show of five, 17 October 2026, in a 400 x 300 pt picture): EMF+ pixels are the EMF's (px 20 at 19.95 pt of a 400 px frame); pen strokes centred, world widths scaled by the world transform, pixel widths not; flat caps end at the point, square and triangle reach half a width beyond, `ArrowAnchor` two widths across and `sqrt(3)` long with its tip on the point and the line a width shorter; `Miter` past the limit cut at it, `MiterClipped` bevelled, default limit 10; dashes 3-1, 1-1, 3-1-1-1, 3-1-1-1-1-1 widths and custom entries in widths, `DashOffset` in widths, round dash caps inside the dash with the line's own ends flat; inset strokes inside closed figures; compound bands; `FillPolygon` and `FillPath` even-odd, `FillClosedCurve` nonzero with its winding flag; cardinal splines with control points a third of the tension times the neighbours' chord (fitted within 0.2 px); clockwise angles; 8 x 8 device-pixel hatches with a transparent back colour showing through; linear gradients along the brush rectangle's x axis through the brush transform, kept at their end colours past it whatever the wrap mode, in the colours of `Reserved1`/`Reserved2` (Windows drew nothing where they were 0); path gradients shaded triangle by triangle from the centre (drawn as a bitmap of one sample per device pixel clipped to the shape, as Windows' PDF does); texture tiles from the brush origin, sharp, every wrap mode but `Clamp` tiled plainly (`TileFlipXY` drew as `Tile`), `Clamp` once; prepend and append world operations; the page scale honoured and a unit written in the flags' low byte not converted (inches came out in pixels) -- the unit is read from the high byte, where it is `UnitWorld` in every measured file; a container with no unit there not mapped; `Save`/`Restore` and containers restoring transform and clip; clip rectangles through the world transform; `Replace`, `Intersect`, `Exclude`, `ResetClip`; bitmaps top-down, `DrawImagePoints` by three corners.
- Also measured (Windows' PDF of slides 23 to 25 and 27 to 29, slide show of 23 and 26): `GetDC` hand-over (GDI drawn after it until the next EMF+ record, and not after); translucent colours as opacity; `SourceCopy` blended as `SourceOver`; bitmap alpha alike for ARGB, PARGB and PNG; a bitmap's source pixel i centred on i (not i + 1/2) with transparency sampled past it -- nearest neighbour starts with a half block and ends half a block early, the smoothed modes fade out at the right and bottom (drawn half a pixel up and left, padded with a transparent column and row, clipped; the PDF draws every mode sharp and exact, the screen is followed); `DrawString`'s layout box moved a sixth of an em left and padded a sixth of an em each side (`Near` at x, `Center` an em/6 left of centre, `Far` an em/3 in), clipped to the moved box, lines ascent plus descent apart, the first baseline 0.97 of the ascent below the top, an aligned block 0.12 em taller (Arial 16 to 28 px, within 0.1 px); `NoWrap` one clipped line; `DrawDriverString` with characters at its origins, or with natural advances from the first (slide show; its PDF export fails). Antialiasing and text hints ignored (no visible difference measured).
- Measured and not followed: Windows' PDF draws pixel-unit pen widths at 0.16 pt a pixel and hatches at 10.6 pt a tile (device-dependent; here reference-device pixels); its blend-factor ramp starts later than the factors say (the factors are followed); its PDF drew preset colours green-yellow-green where its slide show drew red-yellow-green (the slide show is followed). Named in the warning: glyph-index driver strings, custom line caps, gamma-corrected gradients, triangle dash caps (drawn flat), asymmetric compound arrays, hatch styles past 5 (approximated), right-to-left and vertical strings, clip combinations that are not one SVG clip.
- `gdi.font_attributes` and `gdi.line_metrics`: the text attributes GDI and EMF+ text share. `EMR_EXTTEXTOUTW` by glyph index stays named: glyph indices are the Office face's, and the substitute faces the renderers draw with number their glyphs differently.

## 0.21.0 -- unreleased
- EMF and WMF pictures are drawn from their GDI records (round 7, L9 step 1): new `ooxml_common.metafile`, whose `metafile_to_svg(data)` plays an Enhanced or Windows Metafile into one SVG -- the header's frame mapped onto the picture (`preserveAspectRatio="none"`), pens (`CREATEPEN`, `EXTCREATEPEN` with caps, joins, dashes and user styles; stock and null pens), brushes (solid, hatched with their background mode, DIB and monochrome patterns, null), lines, polylines, polygons and poly-polygons (16- and 32-bit), Béziers, rectangles, rounded rectangles, ellipses, arcs, chords and pies, `POLYDRAW`, paths (`BEGINPATH` ... `FILLPATH`/`STROKEPATH`/`STROKEANDFILLPATH`, `CLOSEFIGURE`, `WIDENPATH`), clipping (`INTERSECTCLIPRECT`, `EXCLUDECLIPRECT`, `SELECTCLIPPATH`, `EXTSELECTCLIPRGN`), `SAVEDC`/`RESTOREDC`, every mapping mode with window and viewport origins and extents (negative ones too), `SETWORLDTRANSFORM`/`MODIFYWORLDTRANSFORM`, `SETPOLYFILLMODE`, bitmaps (`STRETCHDIBITS`, `BITBLT`, `STRETCHBLT`, `SETDIBITSTODEVICE`, `ALPHABLEND`, `TRANSPARENTBLT`), regions, gradient rectangles, pixels, and text (`EXTCREATEFONTINDIRECTW`, `SETTEXTALIGN`, `SETTEXTCOLOR`, `EXTTEXTOUTW`/`A` with `Dx` and escapement, faces through `font_family_value`). A placeable or plain WMF plays the same subset. What it leaves out is named, with counts, in `MetafileDrawing.warning()`; `complete` is true when nothing was. Hardened as pptx2svg's preview extraction is: caps on input, records, objects, points, output and decoded pixels, bounds-checked reads, and nothing raises.
- Measured against **Windows** PowerPoint (PowerPoint for Microsoft 365's PDF export and slide show, 17 October 2026, 22 made-up EMFs and a WMF in a 400 x 300 pt picture; Mac PowerPoint's metafile player differs and is not followed): the frame is inclusive and converted with `szlDevice / szlMillimeters` (px 40 of a 400 px frame at 139.9 pt, the 0.9975 Windows draws; `szlMicrometers` ruled out by y 240 at 299.40); bounds ignored; null pens and brushes draw nothing; plain pen widths honoured, round caps and mitred joins; dashes three widths and one, dots one and one, caps included, user styles in logical units; `ALTERNATE` even-odd, `WINDING` nonzero; shapes in a path bracket added to the path; rectangle, rounded rectangle (radii half the corner) and ellipse filling their box exactly; a pen under an anisotropic map drawn anisotropically; negative extents drawn upright; `MWT_SET` ignored, as Windows does; a 1-bit DIB in its palette, an enlarged bitmap smoothed (the slide show; the PDF export draws blocks); text top-aligned a font ascent below its point, `Dx` placing each character, escapement turning it, `TA_CENTER` on the sum of the advances; a WMF's ellipse one pixel short at right and bottom. Not reproduced: hatch spacing (8 reference pixels here; Windows' PDF 10.6 pt, device-dependent), a WMF that sets `MM_TEXT` (drawn in its box; Windows' PDF at 0.5925 scale, device-dependent), Windows' up-to-one-pixel baseline rounding.
- EMF+ is not played yet: a dual file (which Windows draws from its EMF+ records only) is drawn from its GDI records, and `MetafileDrawing.emf_plus` and the warning say so.
- `inline_metafile_images(svg)`: such pictures written inline as nested `<svg>`, for resvg, which draws no text in an SVG it reads through `<image>`.
- `ooxml_common.metafile.dib` is pptx2svg's DIB decoder moved here, with `decode_dib` (the pixels) and `split_packed_dib`.

## 0.20.0 -- unreleased
- A date code without a language prefix is drawn in the interface language's own names (round 7, follow-up 4b): measured, PowerPoint (charts) and Excel for Mac, 17 October 2026, switching Office's interface language (region Dutch (Belgium)), every month (the 15th of each, 2026) and day (5 to 11 January 2026); regions alike (fr-FR = fr-BE, es-ES = es-MX). New `INTERFACE_NAMES` and `date_names(code, locale)`, which `format_serial` prints with. French: `mmm` `janv févr mars avr mai juin juil août sept oct nov déc` (the prefixed `[$-40C]`/`[$-80C]` have dots), `ddd` `lun. mar. mer. jeu. ven. sam. dim.` in a PowerPoint chart (an Excel cell shows them without dots; a chart is what is drawn), full names fr-FR's. Spanish: `ene feb mar abr may jun jul ago sept oct nov dic`, `lun mar mié jue vie sáb dom`, full names es-ES's -- neither es-ES's (`ene.`, `lu.`) nor `[$-A]`'s (`set`). Italian: it-IT's own names, listed as measured. English (UK) and Dutch (and German, Jan/Mar/May/Dec and Mon–Thu) showed their prefixed names. Any fr-*, es-* or it-* locale takes its set where no prefix is read; a prefix is unchanged under every interface language (measured).
- Known limit, documented in `ooxml_common.dates`: a chart's `m/d/yy` (the workbook's built-in short date, id 14, as a chart cache keeps it, or a custom `m/d/yy`) is printed as written (`1/5/26`). Office shows the viewer's short date there, never US order: PowerPoint's charts and Excel's id 14 cells read 5 January 2026 as `5/01/2026` under a Dutch, Spanish or Italian interface, `5/01/26` under French, `05/01/2026` under English (UK) (region Dutch (Belgium), 17 October 2026); under a Dutch interface Excel's id 14 followed the region (16 October). The pattern depends on interface language and region together, whose combinations are not measured, so no pattern is substituted.

## 0.19.0 -- unreleased
- A region's date names are its language's (round 7, L5): a date category under `[$-80C]` (French (Belgium), as Excel stores `[$-fr-BE]`) was drawn with en-US's names, its id not listed; and a locale such as fr-BE or en-BE fell back to en-US's names for an unprefixed code. Measured in Excel for Mac, 17 October 2026: en-BE and en-IE named a date as en-US, fr-BE and fr-CH as fr-FR, de-BE and de-CH as de-DE, and Excel stored `[$-fr-BE]` as `[$-80C]`, `[$-en-IE]` as `[$-1809]`, `[$-fr-CH]` as `[$-100C]`, `[$-en]` `[$-9]`, `[$-fr]` `[$-C]`, `[$-de]` `[$-7]` (and `[$-nl]` `[$-13]`, 16 October), each with its language's names; a raw `[$-en-BE]` showed English. So `LCIDS` lists those ids too, new `LANGUAGES` (en, nl, de, fr, it, each with the tag whose names it takes) and `names_tag(tag)` give a region its language's names, a `[$-ll-CC]` prefix is read whenever its language has names (`[$-de-BE]`, `[$-it-CH]`), and a locale's region takes its language's names where no prefix says otherwise. `[$-de]` reads as the tag, not the id 0xDE. ooxml-edit 0.44.0 writes these codes; a test checks the two tables agree where both are installed. Ids not measured (`[$-411]`, `[$-C09]`) are read as before, in the locale's language.
- Spanish regions keep their own names (measured on PowerPoint and Word for Mac's charts, 17 October 2026): `[$-80A]` (es-MX, as Office re-saves `[$-es-MX]`) abbreviates days `lun. mar. mié.`, `[$-A]` (es) months `ene ... set` and days `lun mar mié`, `[$-C0A]` (es-ES) `lu. ma. mi.`; full names alike. `NAMES` lists es-MX and es; `LANGUAGES` has no es, so another Spanish tag (`[$-es-AR]`) is not read and the locale's names apply. `[$-810]` (it-CH) and `[$-10]` (it) draw it-IT's names.
- A chart Office re-saved draws its dates again (measured, the same day): a code with a language tag (`[$-en-BE]d\ mmm`) is re-saved as an `mc:AlternateContent` in the cache -- a `c16r2` Choice's `formatcode2` holding the tag, a Fallback `c:formatCode` of `[$]...` -- and the axis' `c:numFmt` gains a `c16r2:formatcode2` attribute; the cache read as having no code and the categories were drawn as serials (`46027`). Now the Choice's `formatcode2` is read, else the Fallback's code (a bare `[$]` is the locale's language), and a `numFmt`'s `formatcode2` before its `formatCode` (axes, data labels): English for `[$-en-BE]`, German for `[$-de-BE]`, as Office drew them.

## 0.18.0 -- unreleased
- PowerPoint draws a rich chart title in its own fonts, not the text cascade's (new `ChartRules.rich_title_fonts`, `True` for `POWERPOINT`, `False` for `WORD`). Measured, PowerPoint 16 for Mac's PDF export, 16 October 2026, in a deck whose text boxes are Aptos (`+mn-lt`): a `c:title/c:tx/c:rich` whose paragraphs state no `a:defRPr` and whose runs name no face (new `title_states_no_font(chart)`) is **ArialMT, regular**, black, at the run's size or 18 pt -- at chart-wide sizes none, 8 and 24 pt, under an unsized title `c:txPr`, under a chart-wide `c:txPr` naming `+mn-lt` (still Arial), and at 24 pt with the run's `sz="2400"`; the caller's cascade had drawn it Aptos. A title whose paragraph states an `a:defRPr` (new `title_states_defaults(chart)`) is the theme's **minor face** unless a face is stated, and **bold** unless `b` is stated: `sz="1862"` alone, Aptos bold; `b="0"` with or without `+mn-lt`, regular; `+mn-lt` and `sz` on the paragraph and the run without `b`, bold. A run naming a face without paragraph defaults keeps it, regular. Colour, and size where stated, stay the caller's; the title band is measured in the face drawn. Not covered (not measured): a title `c:txPr` stating a face or a size, a list style naming a face, an empty `<a:defRPr/>` (read as none), East Asian faces, axis titles, Word. `RICH_TITLE_FALLBACK_FACE` is `"Arial"`. Measured and not applied: chart glyphs drawn at whole points (docs/word-and-powerpoint.md).

## 0.17.0 -- unreleased
- Date categories are printed as dates: a category kept as a serial under a date code (`[$-413]d\ mmmm\ yyyy`, as ooxml-edit's `date_format` writes them) was drawn as its number (`46027`); now new `ooxml_common.dates.format_serial(value, code, locale, date1904=...)` prints it -- day, month and year tokens, the code's literal text as written. Measured on PowerPoint and Word 16 for Mac, 16 October 2026: 46027, 46063 and 46096 under `[$-413]d\ mmmm\ yyyy` read `5 januari 2026`, `10 februari 2026`, `15 maart 2026`; under `[$-407]d\ mmm\ yyyy` `5 Jan 2026` ... `15 Mär 2026`; under `[$-409]dd/mm/yyyy` `05/01/2026` ... `15/03/2026`. The month and day names (`NAMES`, `LCIDS`: en-US, en-GB, nl-NL, nl-BE, de-DE, fr-FR, es-ES, it-IT) were measured in Excel for Mac the same day, and are ooxml-edit 0.38's table (a test checks the two agree where both are installed). The `[$-LCID]` prefix names the language; a code without one (or with one not listed) takes the locale's `language` -- measured, an unprefixed code and a date axis took the interface language's names -- and a language with no measured names en-US's. A `/` is printed as `/`: Office shows the viewer's region separator there (`-` in a Dutch (Netherlands) region, `.` in a German one, `/` in English (UK and US), French, Spanish, Italian and Dutch (Belgium) ones), which `Locale` does not hold. A time code (`h:mm`), a token not read (`ddddd`) or a serial that names no day keeps the number, as before. New `SourceChart.date1904` (`c:date1904`) counts serials from 1904.
- PowerPoint draws a chart's automatic title: a `c:title` with no `c:tx` over one series was not drawn (`ChartRules.auto_title=False`); it is now the series' name, bold, in the theme's minor face, at 1.2 times the chart's `c:txPr` size rounded to the point, 18 pt where the chart states none (`powerpoint_auto_title`, `powerpoint_auto_title_size`). Measured, PowerPoint 16 for Mac's PDF export, 16 October 2026: chart-wide 8, 10, 11 and 24 pt gave 10, 12, 13 and 29 pt, none 18 pt; a title `c:txPr` without a size changed nothing. What the title's own `c:txPr` states (new `SourceChart.title_text_properties`) is drawn over those defaults, as the schema says (not measured with a size). Over several series PowerPoint shows its own words, which are not measured, and nothing is drawn, as before. Word's automatic title is unchanged (the caller's, docx2svg's).

## 0.16.0 -- unreleased
- Numeric chart categories are printed in their format and the locale: a category axis (and a category name in a data label or a per-point legend) whose `c:cat` is a number cache prints each number through the cache's `c:formatCode` -- or the point's own `formatCode`, which the schema puts first -- with `format_number(value, code, locale)`. Measured on PowerPoint 16.106 for Mac, 13 October 2026: 1.5, 2.25 and 1234.5 under `General` read `1.5 2.25 1234.5` in an English (United States) region and `1,5 2,25 1234,5` in a Dutch (Belgium) one; under `#,##0.00` `1.50 2.25 1,234.50` and `1,50 2,25 1.234,50`. Previously they were invariant text whatever the code (`1234.5`, never `1,234.50`). A date or time code keeps that invariant text (the serial), as before: dates are not formatted here. Read as the new `SourceChartSeries.category_values` and `category_point_format_codes`; `categories` and `ChartData` keep the invariant text. A scatter's `c:xVal` is unchanged (not measured).

## 0.15.0 -- unreleased
- One locale for every library: new `ooxml_common.locales.Locale`, the regional settings Office takes from its machine rather than from the file -- `decimal_separator`, `thousands_separator`, `date_order` (`dmy`, `mdy` or `ymd`), `language` (a BCP 47 tag, kept in its conventional case: `nl_be` is `nl-BE`) and `list_separator`. Frozen, hashable, picklable and validated (one character each, not a letter or digit; the thousands and list separators not the decimal one). The default is `EN_US`, fixed -- never the machine's locale, so a file draws the same on any server; the caller passes the user's. `locale_for(tag)` finds a listed locale by tag and raises `LookupError` for any other rather than guessing; `KNOWN_LOCALES` lists only `en-US`, since what Office does in another locale is measured before it is listed.
- A chart prints its numbers in a locale: `format_number(value, code, locale)` and `ChartBuilder(..., locale=...)` write tick labels and data labels (values, percentages, bubble sizes, a label's `VALUE` field) with the locale's separators, the format's own text unchanged: in a Dutch locale `"€"#,##0.0"m"` is `€12,4m`, as PowerPoint and Word 16 for Mac drew it on a Dutch machine. `ChartData` stays in the invariant `.` and `,`. Without a locale the output is what it was.

## 0.14.0 -- unreleased
- A table can carry its style's background: `TableData.background` is a fill drawn once over the whole table, under every cell (a gradient runs across the table, not across each cell; a cell without a fill of its own, or with a translucent one, shows it), and `TableData.effects` apply to the table as a whole, as a shape's do -- the `a:tblBg` of PowerPoint's "Themed Style 1" and "2", a theme fill style with an effect style's shadow. Both default to `None`, which draws as before. Measured by pptx2svg on PowerPoint 16's PDF export of both families under a 2013 and a 2007 Office theme.

## 0.13.0 -- unreleased
- A paragraph holding only whitespace draws its bullet, as PowerPoint does: a space, a tab, a no-break space or several, in one run or more, first paragraph or later, in a placeholder or a text box, wrapped or not. The bullet (or number, or picture) takes the whitespace run's size and colour and the line is as tall as that run; a break before the text leaves the bullet alone on the first line. An auto-number numbers and counts such a paragraph, and no longer counts an empty one (no run, or only an empty run), which draws nothing: `a`, whitespace, `b`, empty, `c` is 1, 2, 3, -, 4, not 1, -, 3, -, 5. Measured on PowerPoint 16's PDF export (`tests/test_blank_paragraphs.py`). New `DrawingRules.blank_paragraphs`: `"text"` for PowerPoint; Word keeps `"empty"`, what was drawn before, as it is not measured.

## 0.12.0 -- unreleased
- An SVG picture whose root's size is in `pt`, `pc`, `in`, `cm`, `mm`, `em`, `ex` or `%`, or is not stated, can be rasterised as PowerPoint draws it: new `ooxml_common.svgimage`, whose `natural_size` is the size PowerPoint draws an SVG at before stretching it to its frame -- a length at 96 px to the inch, an `em` of the root's font-size or 12 px, the `viewBox`'s size for a percentage or no size, and 500 px (a percentage of it) without a `viewBox` -- and whose `with_pixel_size`/`with_pixel_sized_images` restate an SVG's (or every `data:image/svg+xml` picture in a page's) root `width` and `height` in pixels, add a `viewBox` of that size where there is none, and re-encode a non-UTF-8 SVG as UTF-8, changing nothing else. resvg-py 0.5 drew nothing for `width="72pt"` ("SVG has an invalid size") or a Latin-1 SVG, and CairoSVG drew an SVG with no `viewBox` unscaled. Measured on PowerPoint 16's PDF export of 30 SVG pictures (pptx2svg's `tools/make_svg_size_probe.py`), every one where `natural_size` puts it. The SVG is read as untrusted: expat, nothing loaded, only to the root's start tag; one with an internal DTD subset (entities) is left alone.

## 0.11.0 -- unreleased
- An axis in reverse order is drawn reversed: `c:scaling/c:orientation val="maxMin"` lists a category axis' first category at the top of a bar chart and at the right of a column chart, puts a value axis' minimum at the top (or the right), and turns a scatter's or a bubble chart's x and y axes round. The axis crossing it stands where its own `c:crosses` says, `max` being the reversed axis' far end -- the plot's near edge -- and an unstacked bar grows from where the category axis crosses (a column chart whose reversed value axis is crossed at its maximum rises from the bottom edge). A clustered bar chart's group and its legend turn round with the category axis; data labels on a reversed value axis stand beyond the bar's hanging end. Measured on PowerPoint 16's export of charts ooxml-edit writes with `set_axis_scale(reverse=True)`; a 3-D scene is not reversed.
- Minor gridlines (`c:minorGridlines`) are drawn, under the major ones, at the minor unit and never at a major value or the crossing; a category axis' major gridlines at every band edge, both plot edges included; a scatter draws its y axis' gridlines before its x axis'. Measured on PowerPoint 16.
- PowerPoint charts draw their axis titles, where Word does (`ChartRules.axis_titles` is now true by default): measured on PowerPoint 16 on columns, bars, lines, scatter and bubble charts with 10 to 20 pt titles, every title within PowerPoint's half-point raster of Word's placement. A scatter's and a bubble chart's titles are drawn too, in either application, the x axis' at the bottom and the y axis' at the left.
- A clustered horizontal bar chart puts its first series at the bottom of each group and lists its legend from the last series, in PowerPoint as in Word (`bars_upward` and `legend_order="stack"` are now the defaults): measured on PowerPoint 16 with two and three series, the legend at the right and below; stacked columns beside a side legend reverse too, stacked bars and clustered columns do not. A bar's data label now stands on the bar `bars_upward` drew.
- Not changed: Office's automatic value axis that does not start at zero for bars (PowerPoint drew 105..145 for values of 120 to 141; we draw 0..160).

## 0.10.0 -- 2026-10-11
- Font folders are walked once per process, not on every text measurement: `with_subfolders` (and so `user_search_dirs`, `user_families`, `search_dirs`), `system_font_dirs` elsewhere than macOS and `cloud_font_dirs` keep their answer and check it with one stat per folder -- none per file, no listing -- walking again only where a folder's modification time changed. A text-fit report with a 600-file, 30-folder font folder went from 633 stats and 62 listings to 32 stats; a pptx2svg render with host fonts from 1,264 stats and 124 listings to 62. A changed folder also drops the face index, font bytes and advance tables, so a font added at any depth is seen by the next lookup (previously never, within a process). New `refresh_font_dirs()` forgets every walk and index, for what a folder's time does not show (a file rewritten in place, coarse file-system times). The walk lists what `rglob("*")` with `is_dir()` listed, in the same order (`docs/fonts.md`).

## 0.9.0 -- 2026-10-10
- A data label with text of its own is drawn: a `c:dLbl`'s `c:tx` -- rich text with each run's size, face, colour, bold, italic and underline, or a cell's cached string -- is printed instead of the composed label, even with every `c:show*` flag off, on every chart kind; its `CELLRANGE`, `VALUE`, `SERIESNAME`, `CATEGORYNAME`, `PERCENTAGE` and `BUBBLESIZE` fields are the point's. "Value From Cells" (`c15:datalabelsRange` with `c15:showDataLabelsRange`) prints the range text first, `alpha; North; 3`. Read as `SourceChartDataLabels.text`/`show_range` and `SourceChartSeries.label_range`; measured on PowerPoint 16's export of pptx2svg's `tools/make_point_label_probe.py`. Word's charts get the same.
- Text in a symbol face can be drawn without the face: `ooxml_common.text.symbol_fonts` says which Unicode character every code of Symbol, Wingdings, Wingdings 2, Wingdings 3 and Webdings stands for (0x20..0xFF and its private-use alias U+F020..U+F0FF; `to_unicode`, `translate`), generated by `tools/derive_symbol_maps.py` from the Unicode Consortium's published tables (Adobe's Symbol table; UTC L2/11-344 for the Wingdings sets, by character name) under a few drawing preferences compared with PowerPoint 16's export (`PREFERRED`: Wingdings' `ü` is U+2713, the light check PowerPoint draws). `RenderContext.mapped_symbol_faces` draws a run or a character bullet in such a face as those characters, in `FALLBACK_FAMILIES`, while it is still measured as the face.
- The integers Word lays Symbol and Wingdings out with moved here from docx2svg (`text.recorded_symbol_faces`, unchanged), and `symbol_fonts.recorded_font_metrics` turns them into a measurer's table, so both renderers lay an absent Symbol or Wingdings out at its own advances.
- The font report says what happens to an absent symbol face instead of "widths guessed".
- A text field's type is read: `SourceTextRun.field_type` is `a:fld@type` (`"slidenum"`, `"datetime1"`, a chart label's `"CELLRANGE"`), so a renderer can evaluate the field for the slide it draws instead of drawing its cached text. `None` for a plain run.
- Python 3.14 and 3.15: CI runs the suite on both, on Linux, macOS and Windows, and the
  classifiers declare them. `requires-python` stays `>=3.10`. No code change was needed.

## 0.8.0 -- 2026-10-10
- An application's own font folders, for both renderers: `ooxml_common.fonts.office.user_font_dirs()` -- an explicit `font_dirs`, else `OOXML_FONT_DIRS` (`os.pathsep`-separated), else none -- searched before every other location (`USER`, `user_search_dirs`, `with_subfolders`, `user_families`; `search_dirs(font_dirs=...)`, `metrics(dirs=...)`), and `check_families(supplied=...)` grading their faces `exact`.
- A table row of empty cells is one line tall, as PowerPoint draws it: an empty paragraph is laid out at its end-of-paragraph size when a row's height is measured, instead of the row keeping a shorter stored height (measured: 28.8 pt for 18 pt Aptos cells stored 14.4 and 18 pt).
- A legend at the top stands under the chart's title in PowerPoint too, not over it (`ChartRules.legend_under_title` now defaults to true; Word already did): measured on radar, column and line charts in PowerPoint 16 for Mac, where the legend's first baseline moves down by the title's band.

## 0.7.0 -- 2026-10-08
- Draw chart text in the colour its `c:txPr` cascade states -- tick and category labels, legend entries, data labels, and titles that state none of their own -- as PowerPoint and Word do, plain `tx1` where nothing states one.
- Print a number format's text round the number (`"€"#,##0.0"m"` is `€12.4m`), its zero section, scaling, optional decimals and exponent; honour a data label's and an axis' `sourceLinked`.
- Stand a radar's category labels off their vertex by 4% of the radius, centred on the anchor on a sloping spoke.

## 0.6.0 -- 2026-10-06
- Resolve a run's Japanese face as PowerPoint does.
- Find installed faces by their English typographic family.

## 0.5.0 -- 2026-10-06
- Kern with the table each application charges: the legacy `kern` table, measured (`KerningSource`, `LEGACY_KERNING`).
- `ooxml_common.fonts.office`: find faces where Office for Mac keeps them, in each application's measured order.
- Measure text as it is drawn (`as_drawn`), wrapping inside `marL`, and report the text area's offset.

## 0.4.6 -- 2026-10-06
- Measure a text body through a public API (`drawingml.textmeasure`).
- Name the package kinds (`ooxml_common.kinds`, `kind_mismatch`).

## 0.4.5 -- 2026-10-06
- Draw autofit as PowerPoint opens a file: what it stores, nothing re-fitted.

## 0.4.4 -- 2026-10-04 (0.4.3 the same day)
- Show the titles Word shows; lay out and draw axis titles as Word does; give a short plot back half of what it lacks.
- Let the caller colour a chart's default axes, ticks and gridlines.
- Compose colour transforms as PowerPoint does, each step kept in scRGB percentages.
- Start a run at the advance of the run before it, in its own face.

## 0.4.2 -- 2026-10-03
- Keep the font collection a shape's `fontRef` names.

## 0.4.1 -- 2026-10-01
- Lay a chart out as Word does (`ChartRules.WORD`).
- Draw a custom path's outline, a run's glyphs and a first baseline as Word does.

## 0.4.0 -- 2026-10-01
- The chart reader and layout, the shape tree and text body readers and their renderers moved here from pptx2svg.
- Find a SmartArt diagram's cached drawing for either format.
- Since 0.3.2: read a picture's ICC profile and convert matrix/TRC colours to sRGB; draw axis tick marks where PowerPoint draws them.

## 0.3.0 to 0.3.2 -- 2026-09-27 to 2026-09-28
- DrawingML's reader and renderers (fills, outlines, effects, patterns) moved here from pptx2svg.
- Draw DrawingML as Word does where Word measurably differs (`DrawingRules`, `ColorRules`).
- 0.3.1, 0.3.2: lay a shape's text out in its geometry's text rectangle, and say where Word and PowerPoint put it against the outline.

## 0.2.0 -- 2026-09-27
- DrawingML's value types moved here, keeping each application's colour rule.
- Carry every preset geometry, and draw any geometry as path data.
- Leave reading a deck's faces to the consumer; keep the tests that need only the tables.

## 0.1.0 -- 2026-09-25
- Extracted from pptx2svg with its git history: OPC, units, fonts, measured text metrics.
