- A slide's pictures are decoded faster: the levels a drawing needs are made on up to four threads before it is drawn,
  within the same decode budgets, and a picture drawn whole keeps its decoded pixels for the next drawing instead of
  being decoded again. The output and the picture notes are unchanged.
