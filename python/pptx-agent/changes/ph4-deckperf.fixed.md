- A text or table edit no longer slows down with the number of parts in the deck: what it changed is found by
  comparing only the parts the edit wrote, and its validation and change list no longer read the whole package
  again. The replies are unchanged.
- The live view's `changes(since)` no longer decodes a deck's embedded fonts again for every version: it paints with
  the faces the open deck keeps for its tools. The answers are unchanged.
