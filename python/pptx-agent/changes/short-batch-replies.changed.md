- A `batch` of deck calls answers short: only what its calls did not say. An agent reads its whole conversation again on every
  turn, and the reply said each table, box and slide order again for every op. In made-up decks, 16 new tables of 5 by 3 now
  answer in 1,264 characters (11,763 before) and one flag changed on each in 367 (8,400 before). New ids, computed sizes,
  rows that grew, what does not fit, failures, warnings and checks are all there, and the summary says that an op not listed
  did as asked. The tools README, "What a batch tells", lists what each tool tells. Calls on their own answer as before.

  **If your own code reads a batch's reply**, add `"detail": "full"` to the arguments it dispatches: the reply is then the one
  you know, byte for byte. Without it these are gone:

  - `changed`, `created`, `removed`, `renamed`, `warnings`, `checks` and `next_cursor` where there is nothing in them; from
    `changed` and `removed` the ids a call named; from `created` the ids a ref names, which `refs` has.
  - In `data.ops`, the ops with nothing to tell, so find an op by its `op`, never by its place. Of the others `tool`, `summary`
    and `created`, but for a failed op and one of any other tool. New are `data.unchanged`, the ops that changed nothing, and
    `data.layouts`, what new slides of a layout share.
  - A table's address, style, flags, labels, cells and size, its rows' heights where an edit did not change them, and where each
    cell came from; `fits` of `ppt_set_text`. A new slide's place and its placeholders' boxes, and with a ref its placeholders
    (`$page/title` reaches them). The boxes of shapes and pictures that did not move or are where the call put them, `moved`,
    a picture's `svg`. Of several pictures in one call those with nothing to tell, and the `address` of the others: find one by
    its `item`. The slide order. The list of layouts, a prompt and its note. A diagram's nodes after a text was set. A deck's
    title, author and language.

  `result.summary`, `created`, `changed` and `removed` stay whole for your code, whichever reply the model reads.
