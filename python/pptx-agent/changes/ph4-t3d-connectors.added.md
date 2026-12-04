- `ppt_add_connector` runs on the Rust core. An elbow or curved connector to a site inside its shape's box (an
  ellipse's diagonal sites, a turned shape's) now steps out of that site as PowerPoint does; a shape without
  connection sites is refused at that end (`items[i].from.shape`), listing the shapes there that have some.
