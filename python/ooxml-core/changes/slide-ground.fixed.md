- **A slide is drawn on white, and with no background on its `bg1`** (lane ph4-wf): a slide whose
  background lets anything through (alpha below 100 %, a gradient with a see-through stop, a
  picture that may hold transparent pixels) is drawn over opaque white in its SVG and PNG, as
  PowerPoint composites it, whatever the theme or colour map. Its PNG has no transparent pixel
  any more; a viewer showed those black (a master background of alpha 0 rendered black slides).
  A slide that states no background anywhere is filled with its colour map's `bg1`, which is
  black under a dark map, as PowerPoint shows it. Before, that slide was white.
