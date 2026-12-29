- **Fill a page like a finished one in one call.** `ppt_read_slides` with `detail: "write"` gives a page's texts with their formats as
  `ppt_set_text` takes them: `styles` and `items`, for slides, shapes, tables, cells and notes. An agent changes the words and sends them to
  a copy of the page, in one batch with the `duplicate`. Until now no read said which words of a cell are bold, how large each line is and
  what colour each square has. The system prompt says so in one sentence where `ppt_read_slides`, `ppt_manage_slides`, `ppt_set_text` and
  `batch` are all sent: applications that cache the prompt cache it anew.
- What such an item cannot say is named beside it (`kept`: raised, in capitals, a field). `ppt_set_text` writes nothing for an item that
  states what is there already, so none of it is lost.
