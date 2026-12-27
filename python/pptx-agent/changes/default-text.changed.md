- New shapes follow the template: where its theme states a default size or font for text boxes or shapes (PowerPoint's
  "Set as Default"), `ppt_add_shape` and the plain tiles of `ppt_tiles` now give it to text without its own, as
  PowerPoint does, and `ppt_add_svg` gives its font to text that names no family. Before, they left it out.
