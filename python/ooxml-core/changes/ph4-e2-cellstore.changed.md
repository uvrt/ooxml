- Workbooks: each sheet's cells are held in a compact store built once per saved version and shared by
  every read. The sheet part is read in one scan, only as far as a read needs, and the rows read are kept
  decoded: a later read takes up where the last one stopped, and repeated reads of a sheet no longer parse
  it again. The chart and Word `from` reads use the same store. A malformed sheet part is refused by the
  same reads as before.
