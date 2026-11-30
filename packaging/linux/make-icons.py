#!/usr/bin/env python3
"""Draws the file-type icons in mimetypes/ (run: python3 make-icons.py).

A dark page with a folded corner, a few notes on a staff and a colour band
naming the format; each Guitar Pro generation has its own colour. The text is
turned into outlines (needs fonttools and DejaVu Sans Bold) so the icons
don't depend on a font where they are shown."""
import os
from fontTools.ttLib import TTFont
from fontTools.pens.svgPathPen import SVGPathPen
from fontTools.pens.transformPen import TransformPen

FONT = "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf"
OUT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "mimetypes")

# MIME type (as tabby.xml names it, "/" -> "-"), band label, gradient colours.
# The file is "tabby-" and the type, the icon name tabby.xml gives it.
ICONS = [
    ("application-x-guitar-pro",                "GP",   "#9b6bff", "#d04dff"),
    ("application-x-guitar-pro-1",              "GP1",  "#e8e8ff", "#8f96c8"),
    ("application-x-guitar-pro-2",              "GP2",  "#4dffe0", "#4dc8ff"),
    ("application-x-guitar-pro-3",              "GP3",  "#4df0ff", "#4d9bff"),
    ("application-x-guitar-pro-4",              "GP4",  "#4d9bff", "#7a6bff"),
    ("application-x-guitar-pro-5",              "GP5",  "#9b6bff", "#d04dff"),
    ("application-x-guitar-pro-6",              "GP6",  "#ff3df0", "#ff4d9b"),
    ("application-x-guitar-pro-7",              "GP7+", "#ff7a5c", "#ffc94d"),
    ("application-x-ptb",                       "PTB",  "#ff7a9b", "#ffa37a"),
    ("application-x-tef",                       "TEF",  "#ffd84d", "#e3ff5c"),
    ("application-vnd.recordare.musicxml+xml",  "XML",  "#b6ff4d", "#4dffb0"),
    ("application-vnd.recordare.musicxml",      "MXL",  "#4dffb0", "#4df0ff"),
]

font = TTFont(FONT)
glyphs, cmap, hmtx, upm = font.getGlyphSet(), font.getBestCmap(), font["hmtx"], font["head"].unitsPerEm

def outline(text, cx, baseline, size, fill):
    s = size / upm
    width = sum(hmtx[cmap[ord(c)]][0] for c in text) * s
    x, d = cx - width / 2, ""
    for c in text:
        name = cmap[ord(c)]
        pen = SVGPathPen(glyphs, ntos=lambda v: f"{v:.1f}")
        glyphs[name].draw(TransformPen(pen, (s, 0, 0, -s, x, baseline)))
        d += pen.getCommands()
        x += hmtx[name][0] * s
    return f'<path d="{d}" fill="{fill}"/>'

def line(x1, y1, x2, y2, stroke, w, op=1):
    return (f'<line x1="{x1}" y1="{y1}" x2="{x2}" y2="{y2}" stroke="{stroke}" '
            f'stroke-width="{w}" stroke-opacity="{op}" stroke-linecap="round"/>')

def icon(label, c1, c2, zipped):
    A = "url(#a)"
    page, fold = "M52,24 H160 L204,68 V232 H52 Z", "M160,24 V68 H204 Z"
    b = "".join(line(66, 92 + i * 10, 190, 92 + i * 10, A, 1.8, 0.35) for i in range(5))
    for x, y in [(88, 112), (116, 102), (144, 122), (170, 92)]:
        b += (f'<ellipse cx="{x}" cy="{y}" rx="7" ry="5.2" fill="{A}" transform="rotate(-20 {x} {y})"/>'
              + line(x + 6, y - 2, x + 6, y - 26, A, 2.4))
    b += f'<rect x="52" y="160" width="152" height="52" fill="{A}"/>'
    b += outline(label, 128, 198, 38, "#0a0920")
    if zipped:  # a zip's teeth down the page, for the compressed type
        b += "".join(f'<rect x="{122 if i % 2 == 0 else 130}" y="{28 + i * 5.5:.1f}" width="8" height="4" rx="1" fill="{A}"/>'
                     for i in range(8))
    return f'''<svg xmlns="http://www.w3.org/2000/svg" width="256" height="256" viewBox="0 0 256 256">
<defs>
<linearGradient id="a" gradientUnits="userSpaceOnUse" x1="52" y1="232" x2="204" y2="24"><stop offset="0" stop-color="{c1}"/><stop offset="1" stop-color="{c2}"/></linearGradient>
<linearGradient id="p" gradientUnits="userSpaceOnUse" x1="0" y1="24" x2="0" y2="232"><stop offset="0" stop-color="#1c1946"/><stop offset="1" stop-color="#0a0920"/></linearGradient>
</defs>
<path d="{page}" fill="url(#p)"/>
<path d="{page}" fill="none" stroke="{A}" stroke-width="9" stroke-opacity="0.18" stroke-linejoin="round"/>
<path d="{page}" fill="none" stroke="{A}" stroke-width="4" stroke-linejoin="round"/>
<path d="{fold}" fill="#2a2566" stroke="{A}" stroke-width="4" stroke-linejoin="round"/>
{b}
</svg>
'''

os.makedirs(OUT, exist_ok=True)
for name, label, c1, c2 in ICONS:
    with open(os.path.join(OUT, "tabby-" + name + ".svg"), "w") as f:
        f.write(icon(label, c1, c2, name.endswith("musicxml")))
