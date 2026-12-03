- One colour specification parser (`ooxml_colour::spec`): `accent1 lumMod=75%`, `Text 2`, `#1F4E79` read as
  pptx-agent 0.1's `Color.parse` and ooxml-edit 0.1's `color_element` read them, the theme colours the
  caller's (a deck's with `phClr`, a chart's without). Charts use it in place of their own; a colour's
  element is written by `ooxml_drawingml::text_format::colour_element` for both. Its refusals are one set of
  words: a blank specification and a bad modifier value (`x%`, `nan%`, `inf%`) say what a colour takes
  instead of Python's own errors.
