"""The Python parts of Office Open XML that Word's packages (docx2svg, docx-agent) and
ooxml-edit share.  Rendering and text measuring are the Rust core's (ooxml-core).

* :mod:`ooxml_common.units` -- the EMU and point constants;
* :mod:`ooxml_common.locales` -- the regional settings a conversion or an edit is in
  (:class:`~ooxml_common.locales.Locale`), en-US unless the caller says otherwise;
* :mod:`ooxml_common.fonts` -- the font bundle's directory and SFNT writing;
* :mod:`ooxml_common.raster` -- the error raised when no rasteriser is available.

Standard library only at runtime.  The ``[fonts]`` extra adds the OFL font files.
"""

__version__ = "0.48.1"
