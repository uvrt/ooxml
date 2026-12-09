# What the siblings import

Back to the [README](../README.md).

docx2svg, docx-agent, pptx-agent and ooxml-edit (in their `src`, `tests` and `tools`), and
the crates' generators and harness scripts (named by crate: ooxml-drawingml, ooxml-fonts,
ooxml-oracle, ooxml-render), import these names from ooxml-common. Nothing else of it is
used: what no sibling imported was removed (`CHANGELOG.md`).
`tests/test_public_api.py` lists the same names, each with the siblings that use it, and
fails when one is gone -- or when this page and that list disagree. The oracle's metafile
recorder also wraps the private `ooxml_common.metafile._draw` for a run.

To rename one, keep the old name as an alias for one release, with a comment saying who it
is kept for, and move the sibling to the new name. A sibling that starts importing a name
adds it here and to the test.

Each line is a module, then which siblings import what from it.

- `ooxml_common.dates` -- ooxml-edit: `DateNames`, `LANGUAGES`, `LCIDS`, `NAMES`, `format_serial`, `names_tag`
- `ooxml_common.drawingml.pattern` -- ooxml-render: `PRESET_CELLS`
- `ooxml_common.drawingml.preset_text_rects` -- ooxml-drawingml: `PRESET_TEXT_RECTS`
- `ooxml_common.drawingml.presets` -- ooxml-drawingml: `PRESETS`
- `ooxml_common.fonts` -- docx-agent, ooxml-fonts: `bundle_dir`
- `ooxml_common.fonts.office` -- docx2svg: `WORD`, `WORD_FONTS`, `font_dirs`, `system_font_dirs`, `with_subfolders`; docx-agent: `FONT_DIRS_ENV`; docx-agent, docx2svg, ooxml-oracle, pptx-agent: `user_font_dirs`
- `ooxml_common.fonts.rasterdb` -- ooxml-edit: `file_stamps`, `resvg_system_dirs`; docx2svg: `load_order`
- `ooxml_common.fonts.sfnt` -- docx-agent: `relabel`
- `ooxml_common.locales` -- docx-agent, docx2svg, ooxml-edit, ooxml-oracle: `EN_US`, `Locale`
- `ooxml_common.metafile` -- docx2svg: `inline_metafile_images`
- `ooxml_common.metafile.dib` -- ooxml-oracle: `dib_to_image`
- `ooxml_common.numfmt` -- ooxml-edit: `DATE_KINDS`, `MEASURED`, `is_date_code`
- `ooxml_common.opc` -- ooxml-edit: `CONTENT_TYPES_PART`, `REL_CHART`, `REL_IMAGE`, `REL_OFFICE_DOCUMENT`, `normalize_part_path`
- `ooxml_common.outlines` -- docx2svg: `FontSetup`, `embed_glyphs`, `glyph_sheet`, `outline_text`
- `ooxml_common.raster` -- docx2svg: `RasterizerNotAvailable`
- `ooxml_common.text.fontmap` -- ooxml-fonts: `SUBSTITUTIONS`, `substitution_for`
- `ooxml_common.text.kerning` -- ooxml-fonts: `KernTable`
- `ooxml_common.text.measure` -- ooxml-fonts: `is_cjk`
- `ooxml_common.text.metrics` -- ooxml-fonts: `FontMetrics`, `METRICS`
- `ooxml_common.text.recorded_symbol_faces` -- ooxml-fonts: `ADVANCES`, `DECORATIONS`, `METRICS`
- `ooxml_common.text.symbol_fonts` -- ooxml-fonts: `PREFERRED`, `SYMBOL_FACES`
- `ooxml_common.text.symbol_maps` -- ooxml-fonts: `MAPS`
- `ooxml_common.units` -- ooxml-edit: `EMU_PER_POINT`
- `ooxml_common.xmlutil` -- ooxml-edit: `NS_R`
- `ooxml_common.zipparts` -- ooxml-edit: `PartStore`, `RawEntry`, `ZipPart`, `read_parts`, `with_central_records`
