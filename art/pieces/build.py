"""Render the piece set to the PNGs the app bundles.

    python3 art/pieces/build.py

Needs cairosvg. Writes apple/ChessCoachKit/Sources/ChessCoachUI/Pieces/<look>/wK.png ... bP.png.
"""
import os
import sys

import cairosvg

here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, here)
from palettes import PALETTES  # noqa: E402
from pieces import PIECES, svg  # noqa: E402

out_root = os.path.join(here, "..", "..", "apple", "ChessCoachKit", "Sources", "ChessCoachUI", "Pieces")

for look, colours in PALETTES.items():
    out = os.path.join(out_root, look)
    os.makedirs(out, exist_ok=True)
    for side, key in (("w", "W"), ("b", "B")):
        for letter in PIECES:
            cairosvg.svg2png(
                bytestring=svg(letter, colours[key]).encode(),
                write_to=os.path.join(out, f"{side}{letter}.png"),
                output_width=256,
                output_height=256,
            )
    print("wrote", out)
