- A Word document version that cannot be read is no longer skipped by the save gate or left out of a reply's checks:
  the save is refused and `validate` carries one new problem `unreadable_part` naming the part (the main document
  part as opened where the error names none), as decks and workbooks do. Before, the reply carried no checks, which
  read as nothing found.
