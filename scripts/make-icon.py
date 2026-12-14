#!/usr/bin/env python3
"""Draws LinkCtrl's app icon: a lime paper plane on the dark Ctrl launcher tile.
   python3 -I scripts/make-icon.py data/icons/com.vknxworks.LinkCtrl.png"""
import sys
from PIL import Image, ImageDraw, ImageFilter
S = 1024
out = sys.argv[1]
top, bot = (0x3A, 0x3C, 0x42), (0x23, 0x24, 0x28)
tile = Image.new('RGBA', (S, S))
d = ImageDraw.Draw(tile)
for y in range(S):
    f = y / (S - 1)
    d.line([(0, y), (S, y)], fill=tuple(round(top[i] + (bot[i] - top[i]) * f) for i in range(3)) + (255,))
def P(x, y):
    return (x * S, y * S)
# The plane: two faces and a fold, tip at the top right.
tip, left, fold, tail, inner = P(0.80, 0.20), P(0.18, 0.47), P(0.47, 0.56), P(0.56, 0.84), P(0.43, 0.64)
shadow = Image.new('RGBA', (S, S), (0, 0, 0, 0))
ImageDraw.Draw(shadow).polygon([(x + 18, y + 26) for x, y in [tip, left, fold, tail]], fill=(0, 0, 0, 110))
tile.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(28)))
plane = Image.new('RGBA', (S, S), (0, 0, 0, 0))
pd = ImageDraw.Draw(plane)
# A lime gradient across the plane (#D9F99D to #84CC16), masked by its outline.
grad = Image.new('RGBA', (S, S))
gd = ImageDraw.Draw(grad)
a, b = (0xD9, 0xF9, 0x9D), (0x84, 0xCC, 0x16)
for y in range(S):
    f = min(1, max(0, (y - 0.2 * S) / (0.64 * S)))
    gd.line([(0, y), (S, y)], fill=tuple(round(a[i] + (b[i] - a[i]) * f) for i in range(3)) + (255,))
mask = Image.new('L', (S, S), 0)
ImageDraw.Draw(mask).polygon([tip, left, fold], fill=255)
ImageDraw.Draw(mask).polygon([tip, fold, tail], fill=255)
plane.paste(grad, (0, 0), mask)
# The fold: the lower wing in a deeper lime, and the crease.
pd.polygon([fold, tail, inner], fill=(0x4D, 0x7C, 0x0F, 255))
pd.polygon([tip, fold, inner], fill=(0x65, 0xA3, 0x0D, 255))
pd.line([tip, fold], fill=(0xF7, 0xFE, 0xE7, 160), width=8)
tile.alpha_composite(plane)
m = Image.new('L', (S, S), 0)
ImageDraw.Draw(m).rounded_rectangle([0, 0, S - 1, S - 1], radius=58 * 4, fill=255)
tile.putalpha(m)
tile.resize((256, 256), Image.LANCZOS).save(out)
