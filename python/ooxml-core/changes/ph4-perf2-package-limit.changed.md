- A package of up to 200 MB opens by default (`max_package_bytes`, was 50 MB, which was never measured; user
  decision 2026-12-08). The session totals stay as they were: open documents together at most 200 MB, blobs at
  most 100 MB, one blob at most 50 MB.
- A size refusal now carries its numbers in `error.details`, as other limit refusals do: `limit` (the bound),
  `given` (what was given) and `setting` (the `HostSettings` key that sets it, such as `max_package_bytes`). This
  covers a package's bytes, parts, expanded bytes and compression ratio, the open documents' count and bytes,
  and an asset's bytes and pixels. A wrong declared type or an unreadable ZIP has no numbers.
