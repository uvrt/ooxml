- A deck's changes feed writes date and time fields as `render` draws them: at the call's date, else the session's
  clock (it took the epoch), and in the call's locale's language, else the session's (it took none, so en-US).
  Two views of one slide no longer differ.
