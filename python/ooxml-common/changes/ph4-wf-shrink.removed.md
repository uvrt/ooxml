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
