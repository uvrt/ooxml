# What is in ooxml-common

Back to the [README](../README.md).

## Modules

| Module | What it is |
| --- | --- |
| `ooxml_common.units` | EMU, point and pixel constants |
| `ooxml_common.locales` | `Locale`, the regional settings a conversion or an edit is in -- decimal, thousands and list separators, date order, language -- with the fixed default `EN_US` (see the README, "Locale") |
| `ooxml_common.fonts` | The `ooxml-fonts` bundle's folder (`bundle_dir`) and the families it supplies (`BUNDLED_FAMILIES`) |
| `ooxml_common.fonts.sfnt` | An SFNT's tables read and written, and a face renamed (`relabel`) |
| `ooxml_common.text.metrics` | Generated advance-width tables for the faces measured, upright and bold (ooxml-fonts' extractor writes `faces-common.bin` from them, with the italic cuts) |
| `ooxml_common.text.kerning` | Kerning class matrices: each face's OpenType feature (`KERNING`, from GPOS) and the legacy `kern` table of the face it stands for (`LEGACY_KERNING`) |
| `ooxml_common.text.fontmap` | Clone substitution with its grading (`SUBSTITUTIONS`; ooxml-fonts' `substitutions.tsv` is written from it) |
| `ooxml_common.text.symbol_maps`, `symbol_fonts`, `recorded_symbol_faces` | What each code of a Microsoft symbol face stands for, and the advances Word lays Symbol and Wingdings out with (ooxml-fonts' tables are written from them) |
| `ooxml_common.raster` | `RasterizerNotAvailable`, which docx2svg raises and re-exports |
| `ooxml_common.drawingml` | The ECMA-376 preset geometry (`preset_specs`, `presets.PRESETS`), each preset's text rectangle (`preset_text_rects`) and the 54 `a:pattFill` presets (`pattern`): the sources of ooxml-drawingml's and ooxml-render's generated tables |

`stylenames.json`, Word's built-in style names in each measured language, ships with the
package: ooxml-style-names' table is written from it (`tools/word_style_names.py` measures it).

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
