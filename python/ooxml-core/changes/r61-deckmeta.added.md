- Decks can be made neutral samples (round 61): `set_properties clear: true` takes out every property that names a
  deck's people or origin (every core property, the last modifier included; company, manager, hyperlink base and
  template; custom properties, custom XML data, revision information, the thumbnail) and lists what it cleared;
  `ppt_read_slides` geometry shows a shape's alt text (`alt_text`, `alt_title`), its click link (`link`) and whether
  a picture plays media (`image.media`), and `ppt_set_shape` sets or removes them; `replace_text` replaces inside
  SmartArt nodes (data model and drawing) instead of failing the call; a comment author no comment names any more
  is dropped from the authors part, and the part with it when it lists none (after deleting comments or a commented
  slide). A Word document refuses `clear` with the call that sets each property instead.
