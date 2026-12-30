"""Makes icons.ttf: the few Phosphor icons this app uses, outlined and filled. Only run it to change the icons.
Needs fontTools and the unpacked npm package @phosphor-icons/web:  python make.py path/to/package
"""
import re
import sys
from pathlib import Path

from fontTools.fontBuilder import FontBuilder
from fontTools.pens.ttGlyphPen import TTGlyphPen
from fontTools.ttLib import TTFont

FILLED = 0x700  # a filled icon's number is this much lower, see `filled` in paint.rs
NAMES = {
    0xE713: "gear-six",
    0xE72B: "arrow-left",
    0xE71D: "squares-four",
    0xE722: "video-camera",
    0xE720: "microphone",
    0xE7F4: "monitor",
    0xE81D: "map-pin",
    0xE767: "speaker-high",
    0xE708: "moon",
    0xE88E: "usb",
    0xE968: "network",
    0xE72C: "arrows-clockwise",
    0xE8A5: "file",
    0xE8B7: "folder",
    0xEA8F: "bell",
    0xE70F: "pencil-simple",
    0xF847: "eject",
    0xE7EF: "shield-check",
    0xE8BB: "x",
    0xE921: "minus",
    0xE72E: "lock-simple",
    0xE721: "magnifying-glass",
    0xE73E: "check",
    0xE790: "circle-half",
    0xE7E8: "power",
    0xE74D: "trash",
    0xE8DE: "folder-open",
    0xE8AC: "textbox",
    0xE70E: "caret-up",
    0xE70D: "caret-down",
    0xE7C3: "app-window",
    0xECAA: "app-window",
    0xE823: "clock",
    0xE774: "globe-simple",
    0xE890: "eye",
    0xE7C9: "mouse-right-click",
}
package = Path(sys.argv[1]) / "src"
empty = TTGlyphPen(None).glyph()
glyphs, cmap = {".notdef": empty, "space": empty}, {32: "space"}
for style, file, shift in (("regular", "Phosphor", 0), ("fill", "Phosphor-Fill", -FILLED)):
    css = (package / style / "style.css").read_text()
    codes = dict(re.findall(r'\.ph(?:-fill)?\.ph-([a-z0-9-]+):before\s*\{\s*content:\s*"\\([0-9a-f]+)"', css))
    font = TTFont(package / style / f"{file}.ttf")
    shapes, numbers = font.getGlyphSet(), font.getBestCmap()
    for code, name in NAMES.items():
        pen = TTGlyphPen(shapes)
        shapes[numbers[int(codes[name], 16)]].draw(pen)
        cmap[code + shift] = f"{style}{code:X}"
        glyphs[cmap[code + shift]] = pen.glyph()
assert len(cmap) == len(NAMES) * 2 + 1, "two icons share a number"

made = FontBuilder(1024, isTTF=True)
made.setupGlyphOrder(list(glyphs))
made.setupCharacterMap(cmap)
made.setupGlyf(glyphs)
made.setupHorizontalMetrics({name: (1024, getattr(glyph, "xMin", 0)) for name, glyph in glyphs.items()})
made.setupHorizontalHeader(ascent=960, descent=-64)
name = "Phosphor for this app"
# Windows refuses the font without uniqueFontIdentifier and version.
made.setupNameTable({"copyright": "Copyright (c) 2020-2021 Phosphor Icons. MIT License.", "familyName": name, "styleName": "Regular", "uniqueFontIdentifier": f"{name} 1.0", "fullName": name, "version": "Version 1.0", "psName": "PhosphorForThisApp"})
made.setupOS2(sTypoAscender=960, sTypoDescender=-64, usWinAscent=960, usWinDescent=64)
made.setupPost()
made.save(Path(__file__).with_name("icons.ttf"))
print(len(NAMES), "icons")
