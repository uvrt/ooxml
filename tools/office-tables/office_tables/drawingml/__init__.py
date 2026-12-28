"""DrawingML's measured tables, data needing no document model.

* :mod:`~office_tables.drawingml.preset_specs` is the ECMA-376 preset geometry, and
  :mod:`~office_tables.drawingml.presets` the whole table -- its ``PRESETS`` is every name
  ``ST_ShapeType`` allows;
* :mod:`~office_tables.drawingml.preset_text_rects` is each preset's text rectangle;
* :mod:`~office_tables.drawingml.pattern` is the 54 ``a:pattFill`` presets, measured.

``crates/ooxml-drawingml/data/generate.py`` and ``crates/ooxml-render/data/generate.py``
write the Rust crates' tables from them.
"""
