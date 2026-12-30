"""Makes the small fonts for Chinese in crates/app/fonts, which have only the letters of LoopWin's own texts.

Run it after adding letters to a Chinese text (a test tells you when). It needs `pip install fonttools` and two files:
https://raw.githubusercontent.com/google/fonts/main/ofl/notosanssc/NotoSansSC%5Bwght%5D.ttf
https://raw.githubusercontent.com/google/fonts/main/ofl/notosanstc/NotoSansTC%5Bwght%5D.ttf

    python3 packaging/fonts.py NotoSansSC.ttf NotoSansTC.ttf
"""

import pathlib
import sys

from fontTools import subset
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

root = pathlib.Path(__file__).parent.parent
texts = {file.stem: file.read_text(encoding="utf-8") for file in (root / "languages").glob("*.txt")}

for language, source in zip(("zh-Hans", "zh-Hant"), sys.argv[1:], strict=True):
    letters = {ord(c) for c in texts[language] if c.isprintable()} | set(range(0x20, 0x7F))
    for name, weight in ("regular", 400), ("semibold", 600):
        font = instantiateVariableFont(TTFont(source, recalcTimestamp=False), {"wght": weight})
        options = subset.Options(hinting=False, layout_features=[], notdef_outline=True, name_IDs=[0, 1, 2, 13, 14])
        subsetter = subset.Subsetter(options)
        subsetter.populate(unicodes=letters)
        subsetter.subset(font)
        out = root / "crates/app/fonts" / f"{language}-{name}.ttf"
        font.save(out)
        print(out.name, out.stat().st_size)
