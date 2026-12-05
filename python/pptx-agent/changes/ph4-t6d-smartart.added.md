- `edit_smartart` on a deck: `set_text`, `add_node`, `add_child` and `remove_node`, as 0.1 makes them. A text edit
  patches the cached drawing where it can show the edit exactly, and otherwise drops it (its relationship, part
  and content type), as an added or removed node always does: PowerPoint lays the diagram out again when it opens
  the deck. Refusing to remove the last node carries the call that empties it instead.
