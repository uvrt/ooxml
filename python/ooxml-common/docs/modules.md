# What is in ooxml-common

Back to the [README](../README.md).

## Modules

| Module | What it is |
| --- | --- |
| `ooxml_common.units` | EMU, point and pixel constants |
| `ooxml_common.locales` | `Locale`, the regional settings a conversion or an edit is in -- decimal, thousands and list separators, date order, language -- with the fixed default `EN_US` (see the README, "Locale") |
| `ooxml_common.fonts` | The `ooxml-fonts` bundle's folder (`bundle_dir`) and the families it supplies (`BUNDLED_FAMILIES`) |
| `ooxml_common.fonts.sfnt` | An SFNT's tables read and written, and a face renamed (`relabel`) |
| `ooxml_common.raster` | `RasterizerNotAvailable`, which docx2svg raises and re-exports |

## What is deliberately not in it

- **Rendering and text measuring.** The Rust core (ooxml-core) draws slides, pages and charts
  and measures their text. An application reaches it through the agents' tools and docx2svg.
- **The measured tables** (font widths, kerning, symbol fonts, preset shapes, fill patterns,
  Word's style names). The Rust core's data is generated from them, and no Python package
  reads them, so they are kept in the repository, not in a package:
  [tools/office-tables](../../../tools/office-tables/README.md).
