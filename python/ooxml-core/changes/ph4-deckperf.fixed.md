- A deck's text and table edits no longer cost a walk of the whole package. Two versions of a package are compared by
  the parts they do not share (`Package::changed_parts`, `same_parts`), so a version's validation, its change list
  and a version read for an edit look again only at what the edit wrote; a version that wrote no relationships nor
  the presentation, content types or core properties part is read as a deck by the version before it
  (`Deck::read_from`). The output is unchanged.
- A deck's changes feed paints with the embedded faces the open deck keeps for its tools, instead of decoding them
  again for every version it paints. The answers are unchanged.
