- Shape matching for like slides is one shared module (`ooxml_slides::matching`: placeholders by type and idx, then
  unique names, then kind and nearest box, as 0.1 matches them), and the copies of a sample are told by what a copy
  keeps of it (`ooxml_slides::copies_of`). `ppt_follow_sample` settles its sample and copies on them and refuses as
  0.1 refuses; following itself is not supported yet.
