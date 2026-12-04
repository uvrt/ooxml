- `xlsx_trace` builds its index of a workbook's table rows once per workbook version and keeps it with the
  version's sources, as xlsx-agent 0.1 kept one per workbook state: a repeat call on an unchanged workbook no
  longer reads every table again (20,000-row table: about 0.3 ms instead of about 300 ms).
