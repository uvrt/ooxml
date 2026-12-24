- `ppt_add_shape` and `ppt_set_shape` take `shadow` (`color` with its opacity, `blur`, `distance`,
  `angle`; `none` takes it off, `inherit` gives the theme's back) and `soft_edge` (points);
  `ppt_set_shape` on pictures, connectors and groups too. Every other effect of a shape stays.
- `ppt_add_shape` takes `gradient`, as `ppt_set_shape` does, and both a gradient from the middle
  outwards: `kind` `circle`, `rect` or `shape` beside `linear`.
- `ppt_read_slides` (`geometry`) gives a shape's `gradient`, `shadow`, `soft_edge`,
  `other_effects` and `effects_from`, `describe` a background's `background_gradient`, and
  `ppt_compare_slides` compares `shadow` and `soft_edge`.
