- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send. For an agent with `ppt_set_text`, `ppt_format_text`, `ppt_add_shape`,
  `ppt_set_shape`, `ppt_edit_table` and `batch` the text goes from 998 to 769 tokens. It named twelve tools this agent does not have,
  and now names none.

  - Without a tool that reads a deck, one line says that its state is in the task and in the replies.
  - Without `save_document`, an agent that edits and has `check` is told to run it before it finishes.
  - An agent that only reads is told to change and save nothing.
  - A toolbox made of some of `TOOLS` follows the tools it has.

  With all the tools the text is the one you have, byte for byte, and so is a reviewer's given by `roles=["review"]` alone. If your model
  searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with names the line about searching is
  left out.
