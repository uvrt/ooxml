- serde_json goes from 1.0.154 to 1.0.157 for two advisories: RUSTSEC-2026-0649 (a RawValue deserialized from a
  Map skipped JSON validation) and RUSTSEC-2026-0650 (parsing a Value from untrusted input could overflow the
  stack). The output is unchanged.
