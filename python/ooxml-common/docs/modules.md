# What is in ooxml-common

Back to the [README](../README.md).

## Modules

| Module | What it is |
| --- | --- |
| `ooxml_common.opc` | The OPC names ooxml-edit shares: the content-types part, relationship types, `normalize_part_path` |
| `ooxml_common.zipparts` | A package's parts kept as their compressed ZIP entries until they are needed (`read_parts`, `PartStore`): a part read whole or streamed from any offset (`ZipPart.read`, `ZipPart.open`), checked as it is inflated -- bounded by its declared size, its CRC-32 at the end (`PartError`) |
| `ooxml_common.xmlutil` | The XML namespaces the packages share |
| `ooxml_common.units` | EMU, point and pixel constants |
| `ooxml_common.locales` | `Locale`, the regional settings a conversion or an edit is in -- decimal, thousands and list separators, date order, language -- with the fixed default `EN_US` (see the README, "Locale") |
| `ooxml_common.numfmt` | A number format code read once: its sections, its tokens, and whether it shows a date, a time, a percent, a text (`classify`, measured in Excel: `MEASURED`) |
| `ooxml_common.dates` | A date's serial printed in its number format code as Office shows it (`format_serial`: `[$-413]d\ mmmm\ yyyy` is `5 januari 2026`), with the month and day names measured per locale (`NAMES`, `LCIDS`; an unprefixed code's per interface language, `INTERFACE_NAMES`) and the 1900 and 1904 date systems |
| `ooxml_common.fonts` | The `ooxml-fonts` bundle's folder (`bundle_dir`) and the families it supplies (`BUNDLED_FAMILIES`) |
| `ooxml_common.fonts.office` | Where Office for Mac finds a face, read in place: Word's bundle, macOS's folders and Office's cloud-font cache (`cloud_font_dirs`), in Word's measured order (`WORD`), an application's own folders (`user_font_dirs`, `OOXML_FONT_DIRS`), and the font tables a lookup reads |
| `ooxml_common.fonts.rasterdb` | The font files resvg loads, in its order (`load_order`), and their stamps (`file_stamps`) |
| `ooxml_common.fonts.sfnt` | An SFNT's tables read and written, and a face renamed (`relabel`) |
| `ooxml_common.fonts.slowfs` | A warning, once per folder, for font folders on a slow mount |
| `ooxml_common.text.metrics` | Generated advance-width tables for the faces measured (ooxml-fonts' `faces-common.bin` is written from them) |
| `ooxml_common.text.kerning` | Kerning class matrices: each face's OpenType feature (`KERNING`, from GPOS) and the legacy `kern` table of the face it stands for (`LEGACY_KERNING`) |
| `ooxml_common.text.fontmap` | Clone substitution with its grading (`SUBSTITUTIONS`; ooxml-fonts' `substitutions.tsv` is written from it) |
| `ooxml_common.text.measure` | The default text measurer the metafile players size their text with, and `is_cjk` |
| `ooxml_common.text.symbol_maps`, `symbol_fonts`, `recorded_symbol_faces` | What each code of a Microsoft symbol face stands for, and the advances Word lays Symbol and Wingdings out with (ooxml-fonts' tables are written from them) |
| `ooxml_common.outlines` | Text as outlines: `outline_text(svg, fonts)` draws every `<text>` as the glyph paths resvg would draw it with from the font files a rasterisation is handed (`FontSetup`) -- resvg's font database and fallback (`fontdb`), harfrust's shaping (`shaper`), usvg's text layout (`svgtext`), TrueType, CFF and variable outlines (`face`) -- so an SVG needs no font to be viewed; what it cannot draw so stays text, with why (`KeptText`). One glyph set for many pages: `outline_text(glyphs={})`, `glyph_sheet`, `embed_glyphs`; ids made of the outline (`glyph_id`). See [fonts.md](fonts.md#text-as-outlines) |
| `ooxml_common.raster` | `RasterizerNotAvailable`, which docx2svg raises and re-exports |
| `ooxml_common.metafile` | An EMF or WMF picture drawn from its GDI records as one SVG (`metafile_to_svg`), an EMF+ file from its EMF+ records, as Windows draws them; what it leaves out named (`MetafileDrawing.warning`); `inline_metafile_images` writes such pictures inline for a rasteriser that draws no text in an SVG picture; `metafile.dib`, device-independent bitmaps as PNG |
| `ooxml_common.drawingml` | The ECMA-376 preset geometry (`preset_specs`, `presets.PRESETS`), each preset's text rectangle (`preset_text_rects`) and the 54 `a:pattFill` presets (`pattern`): the sources of ooxml-drawingml's and ooxml-render's generated tables |

`stylenames.json`, Word's built-in style names in each measured language, ships with the
package: ooxml-style-names' table is written from it (`tools/word_style_names.py` measures it).

## Threads

The module caches (pictures, metafiles, font folders, outlined faces and shaped runs) are
safe to use from several threads, with the GIL off too (Python 3.15t;
`tests/test_threads.py`).

## What is deliberately not in it

- **Rendering.** Slides, pages, shapes, text bodies and charts are drawn by the Rust core
  (ooxml-core); the Python renderers that were here went once nothing called them
  (`CHANGELOG.md`).
- **The metric generators.** `crates/ooxml-fonts/tools/extract_font_metrics.py` and
  `crates/ooxml-drawingml/tools/derive_preset_geometry.py` live beside the crates whose data
  they write, and write into this package too: the first reads Office's faces through the
  local font profile (`crates/ooxml-fonts/tools/font_profile.py`), and the second's manifest
  is frozen pptx2svg's renderer policy. ooxml-common's `tests/test_generators.py` holds the
  tables to both. The second also writes `drawingml/presets.py` -- every preset its
  manifest leaves out -- so that `PRESETS` is the whole table.
