- `ooxml_opc::write::with_copy_sharing`: a part copied beside itself with the parts it relates to shared or copied in
  turn, once (ooxml-edit's `copy_part`); `with_copy` is it with every target shared. A copied part is its tree where
  it was written as one, else its bytes.
- `ooxml_slides::copies`: a shape copied within its deck as 0.1 duplicates one: fresh ids, no identity, glue inside
  re-pointed, and the relationships it uses carried (pictures, media and links shared; a chart, a diagram or a tags
  part copied for the copy).
- `ppt_arrange` duplicate, align, distribute, grid and flow on the Rust core, as 0.1 arranges shapes.
