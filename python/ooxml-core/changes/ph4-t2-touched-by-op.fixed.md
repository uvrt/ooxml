- A host batch says what each op that changed its document touched again (`touched_by_op`, keyed by op,
  as ooxml-edit 0.1's batch says it): each op's touched from the state it was applied to through the
  version it made, by the same reading a call alone gets; an op that touched nothing is not named. A Word
  batch says none, as 0.1's did (`FormatDoc::touched_by_op`).
