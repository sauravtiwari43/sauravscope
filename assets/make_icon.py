"""Draws the app icon: a small treemap in the shape of an S. Needs Pillow."""
from pathlib import Path
from PIL import Image, ImageDraw

S = 1024
img = Image.new("RGBA", (S, S))
d = ImageDraw.Draw(img)
d.rounded_rectangle((32, 32, S - 32, S - 32), 210, fill="#191a1d")
# The tiles spell an S.
for box, color in [
    ((200, 156, 824, 276), "#338ced"),
    ((200, 304, 392, 424), "#00a888"),
    ((200, 452, 824, 572), "#efefef"),
    ((632, 600, 824, 720), "#d28e05"),
    ((200, 748, 824, 868), "#e76624"),
]:
    d.rounded_rectangle(box, 36, fill=color)
here = Path(__file__).parent
img.resize((256, 256), Image.LANCZOS).save(here / "icon.png")
img.save(here / "icon.ico", sizes=[(n, n) for n in (16, 20, 24, 32, 48, 64, 128, 256)])
# Mac icons leave a margin around the shape.
mac = Image.new("RGBA", (S, S))
mac.paste(img.crop((32, 32, S - 32, S - 32)).resize((824, 824), Image.LANCZOS), (100, 100))
mac.save(here / "icon-mac.png")
