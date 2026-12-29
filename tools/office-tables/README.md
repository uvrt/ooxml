# The measured tables

What the Rust core knows of Office's fonts, shapes, patterns and style names, as the tables its
data files are written from. Nothing released imports this folder and nothing installs it: only
the generators below read it, from the checkout.

| Table (`office_tables/`) | What it holds | Written by | Read by, and the data it writes |
| --- | --- | --- | --- |
| `text/metrics.py`, `text/kerning.py` | Advance widths, line metrics and kern pairs of the measured faces, upright and bold | `crates/ooxml-fonts/tools/extract_font_metrics.py` | the same tool: `crates/ooxml-fonts/data/faces-common.bin` (with the italic cuts) |
| `text/fontmap.py` | `SUBSTITUTIONS`: which face stands in for an Office face, and how good it is | by hand, each row with its reason | `crates/ooxml-fonts/data/generate.py`: `substitutions.tsv` |
| `text/symbol_maps.py` | The Unicode character of each code of Symbol, Wingdings and Webdings | `derive_symbol_maps.py` | the same: `symbol-maps.tsv` |
| none | The box each code of those faces draws | `crates/ooxml-fonts/tools/extract_symbol_boxes.py` | the same tool: `crates/ooxml-fonts/data/symbol-boxes.tsv` |
| `text/symbol_fonts.py` | The symbol faces' names, and the characters preferred for drawing | by hand, compared with PowerPoint | the same: `symbol-maps.tsv` |
| `text/recorded_symbol_faces.py` | The advances Word lays Symbol and Wingdings out with | recorded from Word; its tool is in docx2svg's history | the same: `recorded-faces.tsv` |
| `drawingml/preset_specs.py`, `drawingml/presets.py` | ECMA-376's preset shapes: adjustments, guides and paths | `crates/ooxml-drawingml/tools/derive_preset_geometry.py` | `crates/ooxml-drawingml/data/generate.py`: `presets.tsv` |
| `drawingml/preset_text_rects.py` | Each preset shape's text rectangle | `derive_preset_text_rects.py` | the same: `presets.tsv` |
| `drawingml/pattern.py` | The 54 pattern fills, pixel by pixel | measured from PowerPoint; its docstring says how | `crates/ooxml-render/data/generate.py`: `patterns.tsv` |
| `stylenames.json` | Word's built-in style names per language, and its list separator | `word_style_names.py` | `crates/ooxml-style-names/data/generate.py`: `style-names.tsv` |

The font files the widths are measured from are `python/ooxml-fonts`, also read from the
checkout. Office's own faces are read where Office installed them; only the measurements are
kept here, never a font file: the tables are measurements of typeface designs, not font
software.

## Changing a table

1. Change the table: run the script that writes it, or edit it where it is kept by hand. Each
   script's docstring says how to run it and which source it needs.
2. Run the generator that reads it, with any Python 3.11 or later, for example
   `python crates/ooxml-render/data/generate.py`. Only `extract_font_metrics.py` needs a
   package: fontTools.
3. Commit both. The tests here fail when a data file is not what its generator writes.

## Tests

`python -m pytest`, `ruff check .` and `mypy`, each in this folder. CI runs them with
ooxml-common's (`tools/ci.py`, `TABLE_TESTS`).

## Older scripts

A few oracle scripts (`crates/ooxml-oracle/python/frozen_*.py` and `metafile_record.py`,
`powerpoint/probes/font_embedded_probe.py`) import modules, some of these tables among them,
from the ooxml-common of a frozen commit (`crates/ooxml-oracle/reference.toml`). They keep
those names and do not read this folder.
