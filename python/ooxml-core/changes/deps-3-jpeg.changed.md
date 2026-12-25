- A JPEG picture on a drawn slide or page has the pixels libjpeg-turbo gives, exactly: before, most were up to
  five levels off, and a few with unusual colour samplings were wrong. A progressive one is decoded in about half the time.
- JPEGs that were left out are drawn: an 8-bit lossless one, one without Huffman tables (a video frame), one with an
  unknown Adobe colour mark, and a progressive one cut short, as far as its data goes.
- A JPEG whose header gives no height is not drawn, and the drawing's notes now say so. One of over about 44 megapixels
  whose colours come in separate scans is drawn at half its pixels, to hold no more memory than others.
