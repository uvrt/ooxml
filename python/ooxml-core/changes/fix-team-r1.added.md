- A host session takes a fixed time (`Host.session(fixed_time=<seconds since 1970 UTC>)`; in Rust
  `SessionConfig::fixed_time`, read through `Session::now` and `Session::date`): every write of the
  session is dated by it, whatever the format, and a call reads one moment for all its writes (a
  batch's ops among them). Without it, the session's clock dates each call, as before.
- The save guarantee is a test: a save keeps every part no edit changed byte for byte and in the
  order read, and two saves with no edit between them are byte-identical (every Word fixture).
