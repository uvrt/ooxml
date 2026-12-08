- A deck call's or batch's reply checks on a version that cannot be read as a deck now say the check could not
  run: `validate` carries one new problem `unreadable_part` naming the part, as the save gate does. Before, the
  reply carried no checks, which read as nothing found.
