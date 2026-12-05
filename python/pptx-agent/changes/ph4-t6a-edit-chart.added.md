- `edit_chart` on a deck on the Rust core: `read`, every data and style action on a slide's chart (the embedded
  workbook kept in step, the frame's source record kept true), and `add`: a new chart in a graphic frame on a slide,
  its chart part and embedded workbook, finished with its look in the same step, as 0.1 writes it. The embedded
  workbook drops the shared strings no cell uses any more, as Excel's save does. `from` is still refused as not
  supported yet.
