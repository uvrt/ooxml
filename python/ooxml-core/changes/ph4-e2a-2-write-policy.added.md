- A session with a write policy (`policies` in its xlsx settings) now opens workbooks. The policy
  is checked against each workbook as it opens, as xlsx-agent 0.1 checked it: a sheet, table or
  column it names that the workbook lacks, a derived column, or `new_rows` on a table with no
  capacity or key refuses the open (`refused`, details `{"code": "bad_policy", "path":
  "tables[0].columns[1]"}`, 0.1's words and options). A policy naming a defined name or detected
  region is not supported until those are read. Writes stay refused until the write tools'
  port, which applies the policy to every write.
