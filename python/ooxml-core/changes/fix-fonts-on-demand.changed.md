- A cold start reads whole only the font files a document's faces resolve to. The font folders are scanned once
  for both the layout and the drawing index, and that scan's header tables now also give the drawing names and
  the rasteriser's drawing plan. Before, every face in the folders was read whole up to three times: with a
  70-face folder that was about 144 MB per cold page, and with this Mac's system folders 2.9 GB. The output is
  unchanged.
