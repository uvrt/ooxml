- `ppt_add_shape` takes `path` in place of `preset` and `box`: a shape of one's own, as SVG path
  data in slide points (`M 60 200 C 200 200 260 240 400 240 L 400 280 Z`). It is an editable
  freeform with the fill, line and text of any other shape; the reply gives its box. A path
  that stays open is a line, unfilled unless `fill` is given; parts that overlap are holes. A
  `box` stretches the path into it, with a warning where that is uneven.
- `ppt_read_slides` `geometry` gives a freeform's outline as `path`, which `ppt_add_shape`
  takes back; `path_unread` says why where path data cannot say it exactly.
