- Workbooks: each sheet's cells are held in a compact store built once per saved version and shared by
  every read: one pass checks the whole sheet part and indexes its rows, and a block of 256 rows is decoded
  only when a read first reaches it. Repeated reads of a sheet no longer parse it again, and the chart and
  Word `from` reads use the same store. A sheet part that is malformed anywhere is now refused on any read
  of it, not only on reads that reach the fault.
