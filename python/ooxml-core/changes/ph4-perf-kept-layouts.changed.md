- An open deck keeps its text bodies laid out across versions (`ooxml_slides_layout::laid::LayoutMemo`, within the
  session's cache budget), each with the body as the layout reads it, its frame and what it is measured with. A text
  edit lays out again only the bodies it changed, not every body on its slide, for the edit's own fit, its checks
  and its reads; a layout's or a master's edit lays out again the bodies it changed on every slide that shows it.
  The output is unchanged.
