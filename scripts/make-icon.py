#!/usr/bin/env python3
"""Draws LinkCtrl's app icon: two rose chain links on the dark Ctrl launcher tile.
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

def link_mask(box, width):
    """A rounded-rectangle ring (one chain link), rotated later with the whole layer."""
    m = Image.new('L', (S, S), 0)
    md = ImageDraw.Draw(m)
    x0, y0, x1, y1 = box
    r = (y1 - y0) / 2
    md.rounded_rectangle(box, radius=r, fill=255)
    md.rounded_rectangle((x0 + width, y0 + width, x1 - width, y1 - width), radius=r - width, fill=0)
    return m

W = 74
a = link_mask((170, 392, 600, 632), W)
b = link_mask((424, 392, 854, 632), W)
# The rose gradient (#FDA4AF to #E11D48), top-left to bottom-right.
grad = Image.new('RGBA', (S, S))
gd = ImageDraw.Draw(grad)
c0, c1 = (0xFD, 0xA4, 0xAF), (0xE1, 0x1D, 0x48)
for y in range(S):
    f = min(1, max(0, (y - 0.25 * S) / (0.5 * S)))
    gd.line([(0, y), (S, y)], fill=tuple(round(c0[i] + (c1[i] - c0[i]) * f) for i in range(3)) + (255,))
from PIL import ImageChops
layer = Image.new('RGBA', (S, S), (0, 0, 0, 0))
gap = (0x2E, 0x30, 0x35, 255)
def over(mask):
    """Paste a link piece on top, with a thin gap in the tile's tone around it."""
    layer.paste(gap, (0, 0), mask.filter(ImageFilter.MaxFilter(17)))
    layer.paste(grad, (0, 0), mask)
# Interlocked: link b over a at the top crossing, a over b at the bottom one.
layer.paste(grad, (0, 0), a)
over(b)
bottom = Image.new('L', (S, S), 0)
ImageDraw.Draw(bottom).rectangle((400, 512, 624, S), fill=255)
over(ImageChops.multiply(a, bottom))
layer = layer.rotate(-35, resample=Image.BICUBIC, center=(S / 2, S / 2))
shadow = Image.new('RGBA', (S, S), (0, 0, 0, 0))
alpha = layer.split()[3]
shadow.paste((0, 0, 0, 120), (18, 26), alpha)
tile.alpha_composite(shadow.filter(ImageFilter.GaussianBlur(26)))
tile.alpha_composite(layer)
m = Image.new('L', (S, S), 0)
ImageDraw.Draw(m).rounded_rectangle([0, 0, S - 1, S - 1], radius=58 * 4, fill=255)
tile.putalpha(m)
tile.resize((256, 256), Image.LANCZOS).save(out)
