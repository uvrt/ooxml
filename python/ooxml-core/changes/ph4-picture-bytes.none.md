A slide's pictures are carried as their parts' bytes from the package to the painter, not as base64 text. They are written as base64 only where the SVG is written, so the SVG is unchanged and a picture is no longer encoded, copied and decoded again on the way.

No tool calls the painter yet.
