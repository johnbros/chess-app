"""Write a PGN sample: rapid+ evaluated games, both players in [lo, hi), names removed.
Usage: python3 -I sample_games.py IN.pgn OUT.pgn LO HI N"""
import re, sys
src, dst, lo, hi, n = sys.argv[1], sys.argv[2], int(sys.argv[3]), int(sys.argv[4]), int(sys.argv[5])
headers = {}; out = open(dst, 'w'); count = 0
def tc_ok(tc):
    if tc == '-': return False
    b, i = tc.split('+'); return int(b) + 40 * int(i) >= 480
for line in open(src, errors='replace'):
    if line.startswith('['):
        k, _, v = line[1:].partition(' '); headers[k] = v.strip().rstrip(']').strip('"'); continue
    if not line.strip(): continue
    h, headers = headers, {}
    if '%eval' not in line: continue
    try: we, be = int(h['WhiteElo']), int(h['BlackElo'])
    except Exception: continue
    if not (lo <= we < hi and lo <= be < hi) or abs(we - be) > 200 or not tc_ok(h.get('TimeControl', '-')): continue
    if h.get('Termination') not in ('Normal', 'Time forfeit'): continue
    if 'BOT' in (h.get('WhiteTitle'), h.get('BlackTitle')): continue  # engine accounts
    count += 1
    out.write(f'[Event "Lichess rapid sample {count}"]\n[White "W{count}"]\n[Black "B{count}"]\n[WhiteElo "{we}"]\n[BlackElo "{be}"]\n[Result "{h.get("Result","*")}"]\n[TimeControl "{h["TimeControl"]}"]\n[Termination "{h["Termination"]}"]\n\n{line.strip()}\n\n')
    if count >= n: break
print(count)
