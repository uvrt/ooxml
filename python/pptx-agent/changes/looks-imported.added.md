- **A shape from another deck takes this deck's look of the same name.** A `card` on a slide that `ppt_manage_slides import` brings in, or that follows
  a sample of another deck (`ppt_follow_sample`), is put in this deck's `card`, piece by piece; what is its own stays. Where this deck has no look of
  that name, or the slide keeps its own master, the formatting stays as it was. The reply counts them in `looks`.
- A shape with a look keeps its corner in points when `ppt_set_shape` or `ppt_arrange` resizes it or its group.
