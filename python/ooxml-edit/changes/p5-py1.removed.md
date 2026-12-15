- The Python chart editor `ooxml_edit.charts` (`Chart`, `add_chart`, `Diagram`, `GraphicHost`, the chart workbook, `charts.actions` and `charts.cases`) is removed. Every format's `edit_chart` (and SmartArt editing) has run in the Rust core since the formats were moved to it, so nothing shipped imported it (phase 5, Python inventory PR 1).
  Instead: `edit_chart` through the host `Toolbox` (Rust).
