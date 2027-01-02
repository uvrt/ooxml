- `check` with `include: ["template"]` no longer lists every cell or shape `style_by_value` coloured as a fill of its own: those whose
  colour is their value's are one line for each scale (`scales`). A colour that is not its value's is still told, with the scale's
  name. It needs a record each coloured shape and table keeps from now on, in the file too: what was coloured before is told as
  it was, until `style_by_value` runs there again, also where every colour is right already (that is then a change of its own).
