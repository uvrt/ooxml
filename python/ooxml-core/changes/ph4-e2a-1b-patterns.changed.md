- A declared column's patterns (`clean`'s `strip` and `extract`) are compiled in linear time
  (decisions regex-without-lookaround-2026-12-02 and regex-linear-2026-12-02). Lookaround
  (`(?=`, `(?!`, `(?<=`, `(?<!`) is refused as `bad_pattern`; backreferences and conditional
  groups stay refused. Patterns xlsx-agent 0.1 refused for their cost (a repeat inside a repeat,
  repeats that give characters back, many alternations) are now accepted.

  Instead: write a pattern without lookaround, keeping what is wanted in its capture group
  (`Status:\s*(\S.*)$` rather than `(?<=Status:\s*)\S.*$`).
