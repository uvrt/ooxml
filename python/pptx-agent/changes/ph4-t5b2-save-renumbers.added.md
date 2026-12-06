- `save_document` of a deck holding slide numbers written by reference writes them as the slides are now, as 0.1
  does, in one undo step where any changed, and lists what it renumbered (`slide_numbers`); a host batch's checks
  list the net of what its ops renumbered.
