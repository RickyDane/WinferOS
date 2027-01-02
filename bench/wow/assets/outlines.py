#!/usr/bin/env python3
"""Made glyphs.json once: the letters of Geist (SIL Open Font License) that the cards use, as outlines, so that an SVG looks the same
everywhere. Only needed again for other letters or weights:  uv run --no-project --with fonttools --with uharfbuzz outlines.py"""
import io, json, os
import uharfbuzz as hb
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont
HERE = os.path.dirname(os.path.abspath(__file__))
CHARS = [chr(c) for c in range(32, 127)] + list("×–−·→…äöüÄÖÜß’“”„¢")
out = {}
for weight in (450, 600, 700):
    font = instantiateVariableFont(TTFont(f"{HERE}/Geist.ttf"), {"wght": weight})
    data = io.BytesIO(); font.save(data)
    shaper = hb.Font(hb.Face(data.getvalue())); glyphs, cmap = font.getGlyphSet(), font.getBestCmap()
    def width(text):
        b = hb.Buffer(); b.add_str(text); b.guess_segment_properties(); hb.shape(shaper, b, {"liga": False, "calt": False}); return sum(p.x_advance for p in b.glyph_positions)
    chars = [c for c in CHARS if ord(c) in cmap]
    w = {c: width(c) for c in chars}
    def path(c):
        pen = SVGPathPen(glyphs, lambda v: f"{v:.0f}"); glyphs[cmap[ord(c)]].draw(pen); return pen.getCommands()
    kern = {a + b: k for a in chars for b in chars for k in [width(a + b) - w[a] - w[b]] if k}
    out[weight] = {"em": font["head"].unitsPerEm, "glyphs": {c: [w[c], path(c)] for c in chars}, "kern": kern}
    print(weight, len(chars), "letters", len(kern), "pairs; missing:", [c for c in CHARS if c not in chars])
json.dump(out, open(f"{HERE}/glyphs.json", "w"), ensure_ascii=False, separators=(",", ":"))
