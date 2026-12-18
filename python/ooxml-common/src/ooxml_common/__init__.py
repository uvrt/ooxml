"""The Python parts of Office Open XML that Word's packages (docx2svg, docx-agent) and
ooxml-edit share, and the measured tables the Rust crates' data is generated from.

Rendering is the Rust core's (ooxml-core); what stays here is what the Python packages
still call, and the tables the ``crates/*/data/generate.py`` scripts read.

* :mod:`ooxml_common.units` -- the EMU and point constants;
* :mod:`ooxml_common.locales` -- the regional settings a conversion or an edit is in
  (:class:`~ooxml_common.locales.Locale`), en-US unless the caller says otherwise;
* :mod:`ooxml_common.fonts` -- the font bundle's directory and SFNT writing;
* :mod:`ooxml_common.text` -- measured advance widths, kerning classes and the font map,
  the source of ooxml-fonts' generated tables;
* :mod:`ooxml_common.raster` -- the error raised when no rasteriser is available;
* :mod:`ooxml_common.drawingml` -- the ECMA-376 preset geometry and pattern tables, the
  source of ooxml-drawingml's and ooxml-render's generated tables.

Standard library only at runtime.  Capability arrives through extras: ``[measure]``
(fontTools, for measuring real font files) and ``[fonts]`` (the OFL font files the
tables were measured from).
"""

__version__ = "0.48.0"
