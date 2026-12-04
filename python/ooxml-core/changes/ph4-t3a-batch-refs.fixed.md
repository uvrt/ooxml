- In a batch, an op refused before it ran (its arguments refused as planned, or its document not open) now
  claims the refs it asked for, like an op that ran and failed: a later op that names one is refused with
  "$name was to be made by ops[N], which failed: fix that op and resend both", not "no ref $name".
