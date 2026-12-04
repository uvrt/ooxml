- `ppt_set_shape` runs on the Rust core. Turning a placeholder that inherits its frame now writes the frame with
  the rotation, as a flip does (0.1 wrote the rotation alone, which PowerPoint draws at the slide's origin); a
  group or table given an outline is refused at `items[i].line`. Recolouring an SVG picture through `fill` or
  `line` waits for the picture port and is refused as not supported.
