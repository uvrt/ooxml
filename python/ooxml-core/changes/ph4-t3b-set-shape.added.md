- `ooxml_drawingml::transform`: a shape's transform changed as 0.1 changes it, on the transform element itself (a
  shape's or group's `a:xfrm`, a graphic frame's `p:xfrm`): offset and extent made whole from what it inherits,
  rotation, flips, a group refitted around its members, a connector's routed frame put on it. `set_extent` moved
  here from `shape_props`.
- `ooxml_drawingml::table_grid`: a table's columns or rows rescaled to a new frame in proportion.
- `ooxml_drawingml::shape_props`: gradient fills, `set_preset`, `set_adjustments`.
- `ppt_set_shape` on the Rust core, as 0.1 changes shapes; connectors glued to a moved, sized, turned or reshaped
  shape are routed again, and the groups around it refitted.
