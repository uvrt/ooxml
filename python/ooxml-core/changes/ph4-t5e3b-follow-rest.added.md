- `ppt_follow_sample` follows tables (style, widths, row heights, cells, rows mapped to the sample's header, body and
  total rows), pictures (crop where they show the sample's image), groups (members in turn), the sample's
  relationships (across decks too), shapes added under fresh ids, shapes removed (`remove`) and the stacking order. A
  preview's new ids are not handed out again. Departures from 0.1, by ruling: a restack is reported (`order` on the
  shapes it moves), a sample's hyperlinks leave no stray relationship, and an unmoved frame in a placeholder reports
  no `box`.
