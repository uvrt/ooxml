"""The Python parts of Office Open XML that Word's packages (docx2svg, docx-agent) and
ooxml-edit share, and the measured tables the Rust crates' data is generated from.

Rendering is the Rust core's (ooxml-core); what stays here is what the Python packages
still call, and the tables the ``crates/*/data/generate.py`` scripts read.

* :mod:`ooxml_common.opc` -- the OPC container: ZIP parts, content types, relationships;
* :mod:`ooxml_common.zipparts` -- a package's parts kept as their compressed ZIP entries,
  read whole or streamed, checked as they are inflated;
* :mod:`ooxml_common.xmlutil` -- namespace-agnostic helpers over ``xml.etree``;
* :mod:`ooxml_common.units` -- the EMU and point constants;
* :mod:`ooxml_common.locales` -- the regional settings a conversion or an edit is in
  (:class:`~ooxml_common.locales.Locale`), en-US unless the caller says otherwise;
* :mod:`ooxml_common.numfmt` -- a number format code read once: its sections, its
  tokens, and whether it shows a date, a time, a percent, a text (measured in Excel);
* :mod:`ooxml_common.dates` -- a date's serial printed in its number format code, with
  the month and day names measured per locale;
* :mod:`ooxml_common.fonts` -- the font bundle's directory, where Office for Mac finds a
  face (:mod:`~ooxml_common.fonts.office`), the rasteriser's font files and SFNT writing;
* :mod:`ooxml_common.text` -- measured advance widths, kerning classes and the font map,
  the source of ooxml-fonts' generated tables;
* :mod:`ooxml_common.raster` -- the error raised when no rasteriser is available;
* :mod:`ooxml_common.outlines` -- an SVG's text drawn as the glyph outlines resvg would
  draw it with, so that it needs no font to be viewed;
* :mod:`ooxml_common.metafile` -- EMF and WMF pictures drawn from their GDI records as
  SVG, and device-independent bitmaps as PNG;
* :mod:`ooxml_common.drawingml` -- the ECMA-376 preset geometry and pattern tables, the
  source of ooxml-drawingml's and ooxml-render's generated tables.

Standard library only at runtime.  Capability arrives through extras: ``[measure]``
(fontTools, for measuring real font files) and ``[fonts]`` (the OFL font files the
tables were measured from).
"""

__version__ = "0.45.2"
