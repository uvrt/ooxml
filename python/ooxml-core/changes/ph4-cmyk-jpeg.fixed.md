- A CMYK or YCCK JPEG is drawn in its colours instead of nearly transparent. It is decoded by the raster itself, as
  Office reads one (a CMYK file without Adobe's marker inverted all the same), and its inks are converted plainly,
  (255 - ink)(255 - key). Office draws them through a CMYK profile, so colours still differ from it until Windows
  PowerPoint's default is measured (`observations/cmyk-jpeg.json`).
