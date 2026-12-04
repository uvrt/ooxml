- A picture too large to draw safely no longer takes the process's memory: before it is decoded, each slide's and
  page's pictures are charged against a decode budget read from their headers (64 Mpx or 256 MiB a picture, 128 Mpx
  or 512 MiB a slide or page). One over its budget is drawn from fewer pixels: a PNG read row by row however large, a
  JPEG by its scaled decode, an interlaced PNG or a WebP decoded whole up to 128 Mpx and then halved. One that cannot
  be (a side over 65,535 pixels, a GIF over 64 Mpx, an interlaced PNG or WebP over 128 Mpx, a progressive JPEG needing
  over 512 MiB) is left out of the PNG; its outline still draws, and the SVG is unchanged. Word's `render` says each
  with a `picture-reduced` or `picture-refused` warning naming the page and the picture's media parts; a slide's
  drawing carries the same notes (`SlideRaster::drawn`). Pictures within their budgets draw as before.
