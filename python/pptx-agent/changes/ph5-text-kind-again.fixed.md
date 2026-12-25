- `ppt_set_text`, `ppt_format_text`, `ppt_edit_master set_prompt` and `style_by_value` check their
  target again on the version they change. Where another writer took a table's row out just
  before, or another editor's version came in with a table or group under the shape's address,
  the call is refused, as it is when made after that change. Before, such a call could reply
  that it had changed the target with the text written nowhere, or written inside the other
  editor's table, where a slide may not hold it.
