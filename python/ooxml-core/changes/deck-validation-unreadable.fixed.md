- A deck version that cannot be read as a deck is now refused by the save gate with a new problem
  `unreadable_part` naming the part it could not read, in the same shape as a workbook's. Before, the deck's
  validation was skipped and the save went through unchecked.
