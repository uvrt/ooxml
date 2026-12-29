- A line feed in a run's text (`ppt_set_text`, `ppt_add_shape`) starts a new paragraph of the same format. Until now it did so too,
  but every later paragraph got the format of the one before it, and nothing said so.
