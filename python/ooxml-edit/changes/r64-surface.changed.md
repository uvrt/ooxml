- `Toolbox.system_prompt` follows the tools offered. A format's fragment (the Excel workbook
  one, say) and the shared fragment's lines about documents, checks, renders and saving now
  come only where one of the format's own tools is offered (shared tools such as `describe`
  do not count). An agent of the data tools alone gets `prompts.GENERAL` and the data fragment
  instead. A toolbox with a format's tools gets the same prompt as before (round 64, F1).
