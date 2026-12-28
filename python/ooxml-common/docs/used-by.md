# What the siblings import

Back to the [README](../README.md).

docx2svg, docx-agent, pptx-agent and ooxml-edit (in their `src`, `tests` and `tools`), and
the oracle's harness scripts (ooxml-oracle), import these names from ooxml-common. Nothing else of it is
used: what no sibling imported was removed (`CHANGELOG.md`).
`tests/test_public_api.py` lists the same names, each with the siblings that use it, and
fails when one is gone -- or when this page and that list disagree.

To rename one, keep the old name as an alias for one release, with a comment saying who it
is kept for, and move the sibling to the new name. A sibling that starts importing a name
adds it here and to the test.

Each line is a module, then which siblings import what from it.

- `ooxml_common.fonts` -- docx-agent, docx2svg: `bundle_dir`
- `ooxml_common.fonts.sfnt` -- docx-agent: `relabel`
- `ooxml_common.locales` -- docx-agent, docx2svg, ooxml-edit, ooxml-oracle: `EN_US`, `Locale`
- `ooxml_common.raster` -- docx2svg: `RasterizerNotAvailable`
