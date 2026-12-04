- `ooxml_drawingml::connectors`: a connector's route between two ends and the frame, preset and adjustments that
  draw it, as PowerPoint writes them (0.1's router, checked against a new PowerPoint probe: 258 of 280 glued
  layouts to within 2 EMU, every straight one).
- `ooxml_drawingml::presets`: each preset's connection sites (`data/sites.tsv`) and their places for a size and
  adjustments (`connection_sites`); a custom geometry's (`custom_sites`).
- `ooxml_slides::new_shapes::connector`: a new connector, its ends glued to shapes' sites.
- `ppt_add_connector` on the Rust core, as 0.1 adds connectors. An end facing back at the start is stepped out of
  from its site, not its shape's box, as PowerPoint does (an ellipse's diagonal sites, a turned shape's); a shape
  without sites is refused at its end, listing the shapes that have some.
