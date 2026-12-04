- `ppt_add_picture` runs on the Rust core: a picture inserted from an image blob or a catalogue asset on a slide,
  a layout or a master, a picture's image replaced (its frame, height or width kept, from an anchor), or an empty
  picture placeholder filled and cropped to its box. An SVG stays vector beside a PNG fallback drawn at its placed
  size and 300 dpi, pixel for pixel as 0.1 drew it; an image already in the deck is stored once.
