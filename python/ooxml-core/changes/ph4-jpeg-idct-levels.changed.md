- A JPEG drawn much smaller than its pixels is now decoded at the reduced size it is drawn from (its scaled IDCT,
  1/2 to 1/8, then box averages past 1/8) instead of decoded whole and halved. That holds less memory, and PowerPoint's
  screen shows it as close as before (`observations/jpeg-scaling.json`). Its pixels change slightly; other pictures
  draw as before.
