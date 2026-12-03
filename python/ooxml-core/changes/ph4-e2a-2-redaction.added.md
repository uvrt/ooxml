- A workbook whose declarations redact terms (`{"redact": ["Acme Corp", "re:Project\s+\w+"],
  "with": "[redacted]"}`) now opens, and gives every text with them replaced, as xlsx-agent 0.1
  did: cell text (shared, inline and a formula's saved text), number format codes, an Excel
  table's column names and sheet names (shown redacted, made unique with ` (2)`; declarations
  still name a sheet as the file stores it). An Excel table or defined name whose name holds a
  term is not listed, and a formula whose text holds one is withheld. A deck's or document's
  `from: "t:<name>"` reads the redacted values. A declaration's own name, column id or
  description that holds a term is refused (`redacted_term`), and a refusal names a sheet
  redacted.
- A redaction's `re:` patterns are compiled in linear time, as a `clean` rule's are (decisions
  regex-without-lookaround-2026-12-02 and regex-linear-2026-12-02), and matched over the whole
  text: lookaround is refused as `bad_pattern`, and so is a pattern that matches empty text.
