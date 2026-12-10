- A declared column's `clean` patterns and a redaction's `re:` terms are matched in linear time: lookaround
  (`(?=`, `(?!`, `(?<=`, `(?<!`) is refused as `bad_pattern`, where 0.1 took it. Patterns 0.1 refused for their
  cost are now accepted. Instead: write the pattern without lookaround, keeping what is wanted in its capture
  group (`Status:\s*(\S.*)$` rather than `(?<=Status:\s*)\S.*$`).
  [regex-without-lookaround-2026-12-02, regex-linear-2026-12-02]
