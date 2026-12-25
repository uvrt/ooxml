- `ppt_follow_sample` follows a revision that is a duplicate of the slide the copies were made
  from, the old version staying in the deck: a duplicate knows the slides it came from, saved
  with it. Since 0.2.14 nothing moved there, and the reply said nothing records what the sample had.
- `ppt_follow_sample` without `copies` leaves the slides the sample came from, and versions its
  copies followed, as they are, with a warning; it took them for copies.
