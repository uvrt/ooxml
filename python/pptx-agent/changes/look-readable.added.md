- **A fill on which a look's text reads poorly is told**: `ppt_add_shape`, `ppt_set_shape` and `ppt_add_svg` warn, in one line for all shapes
  of the call, where the fill or gradient the call gives leaves the text in its look's colour below the application's `min_contrast`, else
  4.5:1 (large text 3:1). The look's color stays. Not where the call's `contrast` check names the shape already.
