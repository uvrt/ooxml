- `ppt_follow_sample` keeps the colours a copy set itself (a tile's, a table cell's or a text's
  on a scale) where the sample's revision did not change the sample's: outlining the sample's
  tiles no longer paints every copy's values in the sample's colours. Where the sample changed
  a colour and the copies have their own, theirs stay and `not_followed` says so (kind
  `colours`); after a change of palette, one `style_by_value` with the new scale sets them.
  A duplicated or imported slide keeps for this the colours it was made with, in a slide tag
  (`UVRT_SAMPLE`: ids and colours, no text). Slides made before this have none: their colours
  are kept where they differ from the sample's, the reply says so, and from then on they have
  one.
- A text colour the sample changed now follows on runs that state their own colour, too.
