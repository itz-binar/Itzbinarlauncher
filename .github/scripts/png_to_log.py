"""Prints pictures into the CI log as base64 PNG between markers, for a look at what the
overlay paints without downloading an artifact: png_to_log.py <picture> <NAME> [...]."""
import base64
import io
import sys

from PIL import Image

args = sys.argv[1:]
for path, name in zip(args[::2], args[1::2]):
    im = Image.open(path).convert("RGB")
    if im.width > 1280:
        im = im.resize((1280, round(im.height * 1280 / im.width)), Image.LANCZOS)
    buf = io.BytesIO()
    im.save(buf, "PNG", optimize=True)
    b = base64.b64encode(buf.getvalue()).decode()
    print(f"{name}-PNG-BEGIN")
    for i in range(0, len(b), 3000):
        print(b[i : i + 3000])
    print(f"{name}-PNG-END")
