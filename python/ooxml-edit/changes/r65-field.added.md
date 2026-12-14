- `Limits.max_field_bytes` (2 MiB): the bytes of one field of a data export, read whole up to
  it. An export with a longer field is refused with its whole length, record and column, and
  the refusal names this setting (round 65 L1).
