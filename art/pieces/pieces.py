"""The coach's own piece set, drawn as SVG in a 100x100 box.

Chunky outlined pieces with a shaded side and a coloured detail on each
(the knight's mane, the queen's jewels). build.py renders them per look.
Part of Chess Coach, GPLv3.
"""

# Each piece returns (parts back to front, extra details drawn on top).
BASE = "M18,92 Q18,82 26,81 L74,81 Q82,82 82,92 Z"          # plinth
def pawn():
    body = ("M31,81 C33,70 40,62 41,54 L59,54 C60,62 67,70 69,81 Z")
    collar = "M33,56 Q33,49 40,49 L60,49 Q67,49 67,56 Q67,58 64,58 L36,58 Q33,58 33,56 Z"
    head = "M50,20 A15,15 0 1 1 49.9,20 Z"
    return [BASE, body, collar, head], '<path d="M41,28 Q43,24 47,23" class="h"/>'

def rook():
    body = "M30,81 L34,42 L66,42 L70,81 Z"
    band = "M28,44 Q28,38 33,38 L67,38 Q72,38 72,44 L72,46 L28,46 Z"
    top = ("M26,38 L26,16 L36,16 L36,24 L44,24 L44,16 L56,16 L56,24 L64,24 L64,16 L74,16 L74,38 Z")
    door = '<path d="M44,81 L44,66 Q50,58 56,66 L56,81 Z" class="d"/>'
    return [BASE, body, band, top], door + '<path d="M31,22 L31,32" class="h"/><path d="M39,50 L37,70" class="h"/>'

def bishop():
    body = "M33,81 C37,71 43,66 43,58 L57,58 C57,66 63,71 67,81 Z"
    collar = "M32,59 Q32,52 39,52 L61,52 Q68,52 68,59 Q68,61 65,61 L35,61 Q32,61 32,59 Z"
    mitre = "M50,14 C64,24 68,36 63,46 Q60,52 50,52 Q40,52 37,46 C32,36 36,24 50,14 Z"
    ball = "M50,3 A6,6 0 1 1 49.9,3 Z"
    slit = '<path d="M57,24 L47,38" class="l"/>'
    return [BASE, body, collar, mitre, ball], slit + '<path d="M41,30 Q42,25 45,22" class="h"/>'

def queen():
    body = "M31,81 C35,70 42,64 42,56 L58,56 C58,64 65,70 69,81 Z"
    collar = "M31,58 Q31,51 38,51 L62,51 Q69,51 69,58 Q69,60 66,60 L34,60 Q31,60 31,58 Z"
    crown = ("M34,52 L24,22 L39,36 L42,15 L50,32 L58,15 L61,36 L76,22 L66,52 Z")
    balls = "".join(f'<circle cx="{x}" cy="{y}" r="5" class="j"/>' for x, y in
                    [(24,20),(42,13),(58,13),(76,20)])
    top = '<circle cx="50" cy="26" r="5.5" class="j"/>'
    return [BASE, body, collar, crown], balls + top + '<path d="M43,65 Q42,71 40,76" class="h"/>'

def king():
    body = "M31,81 C35,70 42,64 42,56 L58,56 C58,64 65,70 69,81 Z"
    collar = "M31,58 Q31,51 38,51 L62,51 Q69,51 69,58 Q69,60 66,60 L34,60 Q31,60 31,58 Z"
    crown = "M34,52 C24,44 24,30 34,28 C42,26 46,32 50,36 C54,32 58,26 66,28 C76,30 76,44 66,52 Z"
    cross = "M46,8 L54,8 L54,15 L61,15 L61,22 L54,22 L54,33 L46,33 L46,22 L39,22 L39,15 L46,15 Z"
    band = '<path d="M33,45 Q50,40 67,45" class="l"/>'
    return [BASE, body, collar, crown, cross], band + '<path d="M31,38 Q31,33 35,31" class="h"/><path d="M43,65 Q42,71 40,76" class="h"/>'

def knight():
    # horse head facing left
    body = ("M25,81 C25,70 33,64 40,58 C44,55 44,52 40,50 "
            "C34,52 27,55 21,55 C14,55 11,49 13,44 "
            "C16,36 26,28 34,22 L33,12 L40,18 L45,10 L49,18 "
            "C64,20 75,32 76,50 C77,62 74,72 75,81 Z")
    eye = '<ellipse cx="40" cy="31" rx="3.2" ry="3.6" class="e"/><circle cx="41" cy="30" r="1.1" class="w"/>'
    nostril = '<path d="M17,45 Q19,43 21,45" class="l"/>'
    mane = '<path d="M52,19 C62,26 68,38 68,52 C68,62 66,72 67,80" class="m"/>'
    mouth = '<path d="M14,50 Q20,52 26,50" class="l"/>'
    return [BASE, body], mane + eye + nostril + mouth + '<path d="M30,30 Q34,26 38,24" class="h"/>'

PIECES = {"K": king, "Q": queen, "R": rook, "B": bishop, "N": knight, "P": pawn}

STYLE = """
.o {{ stroke:{outline}; stroke-width:4.2; stroke-linejoin:round; fill:{fill}; }}
.s {{ fill:{shade}; }}
.x {{ fill:none; stroke:{outline}; stroke-width:4.2; stroke-linejoin:round; }}
.h {{ fill:none; stroke:{hi}; stroke-width:3; stroke-linecap:round; opacity:.8 }}
.l {{ fill:none; stroke:{outline}; stroke-width:3.4; stroke-linecap:round; }}
.m {{ fill:none; stroke:{accent}; stroke-width:5; stroke-linecap:round; }}
.d {{ fill:{outline}; opacity:.85 }}
.j {{ fill:{accent}; stroke:{outline}; stroke-width:3.4; }}
.e {{ fill:{outline}; }}
.w {{ fill:{fill}; }}
"""

def svg(letter, c):
    """One piece as an SVG document, in the colours `c` (see palettes.py)."""
    parts, details = PIECES[letter]()
    clip = " ".join(parts)
    # Each part filled and outlined, back to front.
    body = "".join(f'<path d="{p}" class="o"/>' for p in parts)
    # The right-hand side in shadow, clipped to the piece.
    shade = (
        f'<clipPath id="c"><path d="{clip}"/></clipPath>'
        '<path d="M62,0 L100,0 L100,100 L58,100 Z" class="s" clip-path="url(#c)"/>'
    )
    # Outlines again on top of the shadow.
    lines = "".join(f'<path d="{p}" class="x"/>' for p in parts)
    return (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="3 1 94 94">'
        f"<style>{STYLE.format(**c)}</style>{body}{shade}{lines}{details}</svg>"
    )

