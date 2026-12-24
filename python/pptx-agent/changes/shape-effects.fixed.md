- A shape whose own effect list is empty (`<a:effectLst/>`) no longer shows its theme's shadow:
  PowerPoint draws none.
- PowerPoint slides' shadows are blurred as PowerPoint blurs them (measured on screen), a third of
  the radius where it was half, so they look a little tighter; one whose `rotWithShape` is off
  keeps the page's direction on a turned or flipped shape.
- An inner shadow lies on the side its direction points to; it was drawn on the opposite one.
- A soft edge fades out at the shape's outline; it was still half there.
- Neither a shadow nor a soft edge touches the text of a filled shape.
- The shadow of a group and of a picture cut to a shape is drawn; neither was.
- A level or upright line with a shadow, glow or soft edge is drawn, in Word documents too; the
  whole line was missing.
- Gradients from the middle have their own rings: `circle` a true circle through the corners,
  `rect` and `shape` rectangles; all three were one circle stretched to the box. Two colours mix
  in linear light, as PowerPoint mixes them.
