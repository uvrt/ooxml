- **A `;` export with decimal commas keeps its header when one record has an extra field**
  (data tools, round 64 D1). The delimiter is decided on the header and the records together:
  a count that holds for the header and every record but a few (the extras kept in `extra_rows`)
  beats one that holds only once the header is passed over, as decimal commas give `,`. A close
  call is warned of, naming both delimiters and the `data_open` call with `delimiter` that reads
  it the other way. The import rules move to version 8, so every export is read again once.
- A text column's `date_order` and `decimal` are given only as its values that read as a type
  settle them, or as the caller fixed them, each with its `_by`; a day-first column with a
  placeholder no longer says `mdy` (round 64 D3).
- Lines passed over above the header are given whole up to 200 characters; a longer one is cut
  there and ends in `…` (was 40 characters, unmarked; round 64 F4).
- A file whose name says no format (none, or only `.zst`) is typed by its content, decompressed
  first: JSON in an extensionless `.zst` reads as JSON. When the name says one format and the
  content starts as the other, the name decides and a warning says so (round 64 F5).
- "opened with the default readings" is said once per export per session, again only after a
  `data_open` read it otherwise (round 64 F7).
