- `describe` of a workbook catalogues it as xlsx-agent 0.1 did, in place of refusing as not supported: its
  kind, date system, protection, flags and calculation cache, what the session's write policies let a model
  write (`writable`), its sheets, every region with its key columns, columns summarised and two sample rows,
  the blocks whose header is unclear, the names that are not ranges and the problems. A workbook too big for
  about 3,000 tokens loses sample rows, then columns, then items, then regions, and `cut` says what and where to
  ask for it.
