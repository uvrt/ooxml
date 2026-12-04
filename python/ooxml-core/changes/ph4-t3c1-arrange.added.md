- `ooxml_drawingml::shape_props`: `fill_of` (the fill a shape's or group's properties state) and `put_fill` (another
  shape's fill put in their place).
- `ooxml_slides::reshape::with_parent`: the element holding a shape (the shape tree, a group) changed;
  `ooxml_slides::stamp::STAMP_PREFIX`: the one prefix a stamp (an existing shape's, a new one's) declares.
- The host's checks after a call read what it removed as touched too (a deleted shape's slide).
- `ppt_arrange` front, back, forward, backward, group, ungroup and delete on the Rust core, as 0.1 arranges shapes;
  duplicate, align, distribute, grid and flow are refused as not supported until their port.
