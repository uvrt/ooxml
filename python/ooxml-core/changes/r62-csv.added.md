- **Exports in other encodings, and imperfect CSVs** (`data_open`, round 62 B2 and B3). The import rules move to
  version 7, so every export is read again once.
  - Encoding: a byte-order mark (UTF-8, UTF-16LE, UTF-16BE) wins. Otherwise the `encoding` given (any WHATWG
    label: `windows-1252`, `utf-16le`, `shift_jis`, ...). Otherwise, for CSV and TSV, UTF-16 found by its NUL
    bytes, then UTF-8, then Windows-1252 when the export is not UTF-8. A UTF-16 JSON export with a mark is read
    too. An export that is not UTF-8 says `encoding` and `encoding_by` (`bom`, `given`, `detected`, `fallback`).
    One that mixes UTF-8 with other bytes is refused at the byte, and the `try_call` gives
    `encoding: "windows-1252"`. Before, anything not UTF-8 was refused.
  - Lines above the header (a title, a "generated on" line, blanks) are found by the records' widths and passed
    over: `skipped_lines` and `skipped` (the lines' text). `skip_lines` says it instead
    (`skip_lines: 0` reads the first line as the header; a `header_line` sent is read as `skip_lines` one
    less, with a note). A record that does not read in the first 20 lines is
    refused with a `try_call` that passes over it.
  - A record with more fields than the header keeps them as columns `_extra1`, `_extra2`, ..., reported as
    `extra_rows` and `extra_records`. Before, it was refused.
  - `blank_values` on `data_open`, and on a `read` entry for one column, reads the values it names as blanks
    (matched as written, white space around them ignored). Each column's readings count them (`blank_values`).
    There is no default list.
  - A column whose values mostly read as one type but is text says why in its readings: `text_because` with
    the type, how many values are not of it, and the first three with their records.
  - A `read` with `as` whose values read two ways that nothing settles (a decimal mark, a date order) is refused
    `ambiguous`, with the two readings and the call that gives one. It was an internal error before.
  - A `read` with `as` and values that are not of the type is refused naming the values and their records,
    and the reading only where it mattered. The `try_call` adds them to that entry's `blank_values`. The
    message says `as`, no longer `as_type`.
