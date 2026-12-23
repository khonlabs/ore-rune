#!/usr/bin/env python3
"""The typeface the layout's test pages are set in: every letter a plain bar of one of a few widths,
so a line's length is arithmetic the tests repeat (`crates/ore-layout/tests/pages/metrics.rs`), the
same on every machine and in every browser. We draw it, so it carries no one's licence.

    python3 scripts/layout-reference/font.py    writes font-400.woff2 and font-700.woff2 beside it

Needs `pip install fonttools brotli`. Run it again only to change the typeface: then every
reference is to be taken again (`measure.js`).
"""

import pathlib

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen

UNITS = 1000
ASCENT, DESCENT = 800, 200
X_HEIGHT, CAP_HEIGHT = 500, 700
# Bold letters are this much wider; what takes no room still takes none.
BOLDER = 50

SPACES = " \u00a0"
NARROW = "ijl.,:;'!|"
WIDE = "mwMW"
NO_ROOM = "\u200b\u200c\u200d\u2060\ufeff\u00ad" + "\u0e31\u0e34\u0e35\u0e36\u0e37\u0e38\u0e39\u0e47\u0e48\u0e49\u0e4a\u0e4b\u0e4c"
IDEOGRAPHS = "注文確認商品発送日時会議予定新着通知"


def letters():
    ranges = [(0x20, 0x7E), (0xA0, 0xFF), (0x5D0, 0x5EA), (0x0E01, 0x0E3A), (0x0E3F, 0x0E5B)]
    listed = [chr(code) for first, last in ranges for code in range(first, last + 1)]
    return sorted(set(listed) | set("–—‘’“”•…€™←→✓★▪◦●○") | set(NO_ROOM) | set(IDEOGRAPHS))


def advance(letter):
    if letter in NO_ROOM:
        return 0
    if letter in SPACES:
        return 250
    if letter in NARROW:
        return 300
    if letter in WIDE:
        return 800
    if letter in IDEOGRAPHS:
        return 1000
    if "A" <= letter <= "Z":
        return 600
    return 500


def bar(width, top):
    """A bar standing on the baseline, with a little room on both sides."""
    pen = TTGlyphPen(None)
    if width:
        for i, point in enumerate([(40, 0), (40, top), (width - 40, top), (width - 40, 0)]):
            pen.lineTo(point) if i else pen.moveTo(point)
        pen.closePath()
    return pen.glyph()


def build(weight, folder):
    bolder = BOLDER if weight > 400 else 0
    # One drawing for each width and height, however many letters share it.
    glyphs, metrics, cmap = {".notdef": bar(500, CAP_HEIGHT)}, {".notdef": (500, 40)}, {}
    for letter in letters():
        width = advance(letter)
        width += bolder if width else 0
        inked = 0 if letter in SPACES or letter in NO_ROOM else width
        top = X_HEIGHT if letter.islower() else CAP_HEIGHT
        name = f"w{width}h{top if inked else 0}"
        glyphs.setdefault(name, bar(inked, top))
        metrics.setdefault(name, (width, 40 if inked else 0))
        cmap[ord(letter)] = name

    font = FontBuilder(UNITS, isTTF=True)
    font.setupGlyphOrder(list(glyphs))
    font.setupCharacterMap(cmap)
    font.setupGlyf(glyphs)
    font.setupHorizontalMetrics(metrics)
    font.setupHorizontalHeader(ascent=ASCENT, descent=-DESCENT, lineGap=0)
    font.setupNameTable({"familyName": "Ore Test", "styleName": "Bold" if bolder else "Regular"})
    font.setupOS2(
        version=4,
        usWeightClass=weight,
        sTypoAscender=ASCENT,
        sTypoDescender=-DESCENT,
        sTypoLineGap=0,
        usWinAscent=ASCENT,
        usWinDescent=DESCENT,
        sxHeight=X_HEIGHT,
        sCapHeight=CAP_HEIGHT,
        fsSelection=0x80 | (0x20 if bolder else 0x40),
    )
    font.setupPost(underlinePosition=-100, underlineThickness=50)
    font.font["head"].macStyle = 1 if bolder else 0
    # The same bytes each time it is drawn.
    font.font["head"].created = font.font["head"].modified = 3_600_000_000
    font.font.recalcTimestamp = False
    font.font.flavor = "woff2"
    font.save(folder / f"font-{weight}.woff2")


if __name__ == "__main__":
    here = pathlib.Path(__file__).resolve().parent
    build(400, here)
    build(700, here)
