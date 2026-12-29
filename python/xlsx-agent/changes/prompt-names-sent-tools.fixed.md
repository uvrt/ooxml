- The system prompt no longer tells an agent to render a workbook and to run `check` before it saves. No workbook tool does either, so
  an agent looked for them in vain. Nothing else changes in the text for all the workbook tools.
- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send, those of the data tools too. An agent that only reads is told to change and
  save nothing. If your model searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with names
  the line about searching is left out.
