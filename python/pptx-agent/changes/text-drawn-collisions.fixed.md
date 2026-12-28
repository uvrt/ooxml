- `check` and every changing call tell two texts as colliding only where their letters do, when one is turned or stands in a
  chevron or a circle: lines turned with their group, and the names in a row of chevrons, were told though they did not touch.
  A line past a turned text, and a turned shape beside a title, are no longer told either.
- A text that begins on a filled shape and runs 2 points or more out of it is told where the shape's edge was too pale to be, or
  ran between two lines: `{"detail": "edge", "shape", "other", "past"}`, `past` in points.
