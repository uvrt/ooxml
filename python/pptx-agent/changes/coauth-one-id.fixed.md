- After another editor's version came in (`refresh`), two shapes of one slide could have the same id where
  both sides had added shapes inside groups, and two shapes of a layout or a master wherever both had added
  one. Every id is now once in its part: theirs keep their ids, yours get new ones, and what named yours
  by its id follows (a connector glued to it at any level, an animation, a comment, which used to jump to
  the other editor's shape). Members of groups and shapes on layouts and masters are now in `renumbered`,
  and a change sent to an old address is refused with both named, as for any other shape.
- `undo` by the scope of a slide that got a new id in a refresh is refused (`ambiguous`) with the address of
  each: `s:258` for yours, `s:257!` for theirs.
- An import (`ppt_manage_slides`, `source_doc`) of a slide by an address that names another editor's slide in
  the deck it is in is refused the same way. Before, it copied theirs.
