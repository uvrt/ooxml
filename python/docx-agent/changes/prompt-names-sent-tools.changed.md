- An agent that gets only some of the tools is no longer sent to the others. `toolbox.system_prompt(tools=[...])` (or `groups=`) prints
  a sentence only when its tools are among those you send, and a toolbox made of some of `TOOLS` follows the tools it has. For the core
  tools (`groups="core"`) the text goes from 1,015 to 843 tokens.

  - Without a tool that reads a document, one line says that its state is in the task and in the replies.
  - Without `save_document`, an agent that edits and has `check` is told to run it before it finishes.
  - An agent that only reads is told to change and save nothing.
  - A writer without the `accept` role (`roles=["review", "edit"]`) is told that `word_changes` lists tracked changes, no longer that it
    accepts and rejects them.

  With all the tools the text is the one you have, byte for byte, and so is a reviewer's given by `roles=["review"]` alone. If your model
  searches for tools, pass the definitions (`tools=toolbox.definitions(...)`), not their names: with names the line about searching is
  left out.
