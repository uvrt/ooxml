- A small picture that claims a large size is prepared fast (`prepare_picture`, its overview and tiles). A 161-byte fax
  TIFF of 64,805 x 41,239 pixels took over a minute; now it takes half a second. Rows equal to the row above are
  counted, not converted again, in every format, so blank parts of real scans cost next to nothing too.
- A one-bit TIFF is reduced on its packed bits: an A0 page at 600 dpi (Group 4, 19,866 x 28,087 pixels) takes about 2
  seconds instead of 38. The images are the same, byte for byte.
- A picture read row by row (PNG, JPEG, TIFF) over 1,152 Mpx (about 1.2 billion pixels) is refused, with its size and
  the limit in the message. A one-bit TIFF is not: only its sides are limited (65,535 pixels), as before.
