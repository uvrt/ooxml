- `render` on a deck draws single slides again (numbers, ids `s:258` or refs; at most 4 per call), each image labelled
  `slide 3 (s:258)`, with `cached` listing the slides the session's store already held.
  - Without `width`, each slide is drawn as wide as its smallest text needs: capitals at least 7 px tall, between
    0.8 and 1.333 px per point (768 to 1280 px on a 16:9 slide). 0.1 drew 1280 px.
  - An explicit `width` still wins, held to that ceiling (1280 px on a 16:9 slide).
  - The contact sheet (`sheet`) and layout or master views (`L2`, `M0`) are refused as not supported for now.
