"""Keep the strong players' games from a Lichess monthly file, streamed.

Usage: curl -r 0-5999999999 <monthly .pgn.zst url> | python3 -I stream_strong.py out.pgn 1800

Reads the compressed file from stdin (a range request can stop anywhere; the
games before the cut are kept) and writes the rated games that have Lichess's
evaluations, both players at least MIN (default 1800) and within 200 points of
each other, base + 40 x increment at least 3 minutes, ended normally or on time, no BOT accounts.
Counts go to stderr. Needs the zstandard package. Strong players are few, so
this reads gigabytes without storing them; mistake_rates.py then reads out.pgn.
"""
import sys, io, zstandard
MIN = int(sys.argv[2]) if len(sys.argv) > 2 else 1800
out = open(sys.argv[1], 'w')
d = zstandard.ZstdDecompressor().stream_reader(sys.stdin.buffer, read_across_frames=True)
text = io.TextIOWrapper(d, encoding='utf-8', errors='replace')
games = kept = 0
hdr = []
h = {}
def tc_ok(tc):
    if tc == '-': return False
    try:
        b, i = tc.split('+'); return int(b) + 40 * int(i) >= 180
    except ValueError: return False
try:
    for line in text:
        if line.startswith('['):
            hdr.append(line)
            k, _, v = line[1:].partition(' ')
            h[k] = v.strip().rstrip(']').strip('"')
            continue
        if not line.strip():
            continue
        games += 1
        try:
            we, be = int(h.get('WhiteElo', '0')), int(h.get('BlackElo', '0'))
        except ValueError:
            we = be = 0
        if ('%eval' in line and min(we, be) >= MIN and abs(we - be) <= 200 and tc_ok(h.get('TimeControl', '-'))
                and h.get('Termination') in ('Normal', 'Time forfeit') and 'Rated' in h.get('Event', '')
                and 'BOT' not in (h.get('WhiteTitle'), h.get('BlackTitle'))):
            out.write(''.join(hdr) + '\n' + line + '\n')
            kept += 1
        if games % 500000 == 0:
            print(f"{games} games, {kept} kept", file=sys.stderr, flush=True)
        hdr = []; h = {}
except Exception as e:
    print("stopped:", e, file=sys.stderr)
print(f"done: {games} games, {kept} kept", file=sys.stderr)
