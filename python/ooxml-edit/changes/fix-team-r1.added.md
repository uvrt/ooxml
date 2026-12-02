- **A fixed clock per session.** `Toolbox.session(clock=...)` (and `Session(clock=...)`) also takes a
  `datetime`: every document the session makes or edits is dated by that moment, whatever its
  format -- a new document's creation, tracked changes, comments, the day a date field shows. On the
  Rust host it is the host session's own setting, so no call reads the clock for it. With the
  session's `locale` (its language and number separators are those of every new document), the same
  edits in two sessions save byte-identical files. A callable clock is read at each call, as before;
  the default stays the system's time, en-US.
