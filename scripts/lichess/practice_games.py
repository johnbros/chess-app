"""Pick practice candidates from a slice of the Lichess open database (CC0).

Reads games with Lichess's computer evaluations ([%eval]) from a PGN, or
straight from the start of a .pgn.zst download (decompressed with the system's
libzstd; a cut-off end is fine), and writes one JSON object per game with the
positions worth scoring for practice:

  chance   the opponent's last move gave something away: punish it
  pitfall  the move played here lost a lot: a real trap to get right
  convert  the side to move is winning late in the game: finish it
  edge     the side to move is clearly better: keep it

`coach practice-pack` scores these with the engine and writes the bundled
data/practice/positions.json. See docs/PRACTICE.md.

Usage: python3 -I practice_games.py IN.pgn[.zst] OUT.jsonl [PER_BAND] [SEED]
"""
import ctypes
import ctypes.util
import json
import math
import random
import re
import sys

BANDS = list(range(400, 2000, 200))  # 400-599, ..., 1800-1999
TOKEN = re.compile(r'\{[^}]*\}|[^\s{}]+')
EVAL = re.compile(r'\[%eval ([^\]\s]+)\]')
RESULTS = {'1-0', '0-1', '1/2-1/2', '*'}


def zstd_lines(path):
    """Lines of a .zst file through libzstd's streaming decoder."""
    lib = ctypes.CDLL(ctypes.util.find_library('zstd') or 'libzstd.so.1')

    class Buf(ctypes.Structure):
        _fields_ = [('ptr', ctypes.c_void_p), ('size', ctypes.c_size_t), ('pos', ctypes.c_size_t)]

    lib.ZSTD_createDStream.restype = ctypes.c_void_p
    lib.ZSTD_initDStream.argtypes = [ctypes.c_void_p]
    lib.ZSTD_decompressStream.restype = ctypes.c_size_t
    lib.ZSTD_decompressStream.argtypes = [ctypes.c_void_p, ctypes.POINTER(Buf), ctypes.POINTER(Buf)]
    lib.ZSTD_isError.argtypes = [ctypes.c_size_t]
    lib.ZSTD_freeDStream.argtypes = [ctypes.c_void_p]
    stream = lib.ZSTD_createDStream()
    lib.ZSTD_initDStream(stream)
    out_size = 1 << 20
    out_mem = ctypes.create_string_buffer(out_size)
    rest = b''
    with open(path, 'rb') as f:
        while True:
            chunk = f.read(1 << 18)
            if not chunk:
                break
            in_mem = ctypes.create_string_buffer(chunk, len(chunk))
            src = Buf(ctypes.cast(in_mem, ctypes.c_void_p), len(chunk), 0)
            while src.pos < src.size:
                dst = Buf(ctypes.cast(out_mem, ctypes.c_void_p), out_size, 0)
                r = lib.ZSTD_decompressStream(stream, ctypes.byref(dst), ctypes.byref(src))
                if lib.ZSTD_isError(r):
                    lib.ZSTD_freeDStream(stream)
                    return
                data = rest + out_mem.raw[:dst.pos]
                lines = data.split(b'\n')
                rest = lines.pop()
                for line in lines:
                    yield line.decode('utf-8', 'replace') + '\n'
    lib.ZSTD_freeDStream(stream)


def games(path):
    lines = zstd_lines(path) if path.endswith('.zst') else open(path, errors='replace')
    headers = {}
    for line in lines:
        if line.startswith('['):
            k, _, v = line[1:].partition(' ')
            headers[k] = v.strip().rstrip(']').strip('"')
        elif line.strip():
            yield headers, line.strip()
            headers = {}


def white_chance(ev):
    """Lichess eval (pawns or #N, White's view) to White's winning chance."""
    if ev.startswith('#'):
        n = int(ev[1:])
        return 1.0 if n > 0 or ev == '#0' else 0.0
    cp = max(-1000, min(1000, float(ev) * 100))
    return 1 / (1 + math.exp(-0.00368208 * cp))


def moves_and_evals(text):
    moves, evals = [], []
    for tok in TOKEN.findall(text):
        if tok.startswith('{'):
            m = EVAL.search(tok)
            if m and len(evals) == len(moves) - 1:
                evals.append(white_chance(m.group(1)))
        elif tok in RESULTS:
            break
        elif tok[0].isdigit() and tok.rstrip('.').isdigit():
            continue
        else:
            if len(evals) < len(moves):
                return moves[:len(evals)], evals  # an eval is missing: stop there
            moves.append(tok.rstrip('?!'))
    return moves[:len(evals)], evals


def tc_ok(tc):
    """Blitz or slower (3+0 and up), no correspondence."""
    if tc == '-':
        return False
    base, inc = tc.split('+')
    return int(base) + 40 * int(inc) >= 180


def candidates(moves, evals):
    """Plies (positions after that many moves) worth scoring, with why."""
    out = []
    n = len(moves)
    # chance[p]: the side to move's winning chance in the position after p plies.
    chance = [None] + [evals[p - 1] if p % 2 == 0 else 1 - evals[p - 1] for p in range(1, n + 1)]
    for p in range(6, n):
        c = chance[p]
        before = 1 - chance[p - 1]  # the side to move's chance before the opponent's move
        after_played = 1 - chance[p + 1]  # after the move actually played here
        if c - before >= 0.25 and c >= 0.6:
            out.append({'ply': p, 'kind': 'chance'})
        elif c - after_played >= 0.25 and 0.3 <= c <= 0.9:
            out.append({'ply': p, 'kind': 'pitfall', 'played': moves[p], 'loss': round(c - after_played, 3)})
        elif c >= 0.85 and p >= 50:
            out.append({'ply': p, 'kind': 'convert'})
        elif 0.62 <= c < 0.85 and p >= 8:
            out.append({'ply': p, 'kind': 'edge'})
    return out


def main():
    src, dst = sys.argv[1], sys.argv[2]
    per_band = int(sys.argv[3]) if len(sys.argv) > 3 else 120
    rng = random.Random(int(sys.argv[4]) if len(sys.argv) > 4 else 7)
    kept = {b: 0 for b in BANDS}
    seen = 0
    with open(dst, 'w') as out:
        for h, text in games(src):
            seen += 1
            if '%eval' not in text or h.get('Termination') not in ('Normal', 'Time forfeit'):
                continue
            try:
                we, be = int(h['WhiteElo']), int(h['BlackElo'])
            except (KeyError, ValueError):
                continue
            if abs(we - be) > 200 or not tc_ok(h.get('TimeControl', '-')):
                continue
            avg = (we + be) // 2
            band = next((b for b in BANDS if b <= avg < b + 200), None)
            if band is None or kept[band] >= per_band:
                continue
            moves, evals = moves_and_evals(text)
            found = candidates(moves, evals)
            if not found:
                continue
            # At most one of each kind and three per game, the rarer kinds
            # first, so one game (or one long won ending) can't fill a band.
            order = {'chance': 0, 'pitfall': 1, 'convert': 2, 'edge': 3}
            rng.shuffle(found)
            found.sort(key=lambda c: order[c['kind']])
            picked, plies, kinds = [], set(), set()
            for c in found:
                if c['kind'] not in kinds and all(abs(c['ply'] - p) > 6 for p in plies):
                    picked.append(c)
                    plies.add(c['ply'])
                    kinds.add(c['kind'])
                if len(picked) == 3:
                    break
            kept[band] += 1
            out.write(json.dumps({
                'site': h.get('Site', ''),
                'white_elo': we,
                'black_elo': be,
                'time_control': h.get('TimeControl', ''),
                'moves': moves,
                'candidates': sorted(picked, key=lambda c: c['ply']),
            }) + '\n')
            if all(v >= per_band for v in kept.values()):
                break
    print(f'{seen} games read; kept per band: ' + ', '.join(f'{b}: {kept[b]}' for b in BANDS), file=sys.stderr)


if __name__ == '__main__':
    main()
