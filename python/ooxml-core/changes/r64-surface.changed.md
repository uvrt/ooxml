- The eight data tool definitions say each thing once: nested fields whose name says it
  carry no description, the export notation is given in `data_open` only, and the paging, table,
  filter and keeping wording is shorter. No field or default changed (round 64, F6).
- An export's `key` is documented: it is the store's content key, the BLAKE3 hash of how the
  export was read and of its bytes as read. It is neither the registered name nor the file's
  SHA-256 (round 64, F3).
