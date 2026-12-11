"""Render a Deem prompt pack into a PNG (the "language description as an image"
experiment): a vision model reads the image instead of ~700-1600 text tokens.
usage: py tools/render_pack.py spec/prompt_compact.txt out.png [width=768] [font_px=13]"""
import sys
import textwrap

from PIL import Image, ImageDraw, ImageFont

src, out = sys.argv[1], sys.argv[2]
width = int(sys.argv[3]) if len(sys.argv) > 3 else 768
px = int(sys.argv[4]) if len(sys.argv) > 4 else 13
font = ImageFont.truetype(r"C:\Windows\Fonts\consola.ttf", px)
cw = font.getbbox("M")[2]  # monospace cell width
cols = max(20, (width - 8) // cw)
lines = []
for line in open(src, encoding="utf-8").read().splitlines():
    lines += textwrap.wrap(line, cols, break_long_words=True, replace_whitespace=False) or [""]
lh = px + 2
img = Image.new("L", (width, 8 + lh * len(lines)), 255)
d = ImageDraw.Draw(img)
for i, line in enumerate(lines):
    d.text((4, 4 + i * lh), line, font=font, fill=0)
img.save(out, optimize=True)
print(f"{out}: {img.size[0]}x{img.size[1]}, {len(lines)} lines")
