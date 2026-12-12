- The data tools' kept datasets record the SHA-256 the application registered a file with as
  `registered_key` in their provenance (a zip's key for its members; `right.registered_key` for
  a join's other export), and `data_open` lists it on each export entry. It is left out where no
  key was registered (round 64, F3).
- `ooxml_data::locales::KNOWN` and `LANGUAGES`: the locale tags whose decimal mark, grouping
  mark and date order the data tools know (CLDR 47), public; `data_locales()` and
  `data_languages()` give them to the Python facade (round 64, F2).
