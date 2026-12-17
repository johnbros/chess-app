"""Mistake rates by rating band from Lichess PGN with [%eval] comments.

Usage: python3 -I mistake_rates.py FILE.pgn [--json out.json]
Win chances on Lichess's -1..1 scale; drop >= 0.1/0.2/0.3 = inaccuracy/mistake/blunder.
"""
import json, math, re, sys
from collections import defaultdict

BANDS = [(lo, lo + 200) for lo in range(400, 3000, 200)]
EVAL = re.compile(r"\[%eval (#?-?[\d.]+)\]")

def wc(cp):
    cp = max(-1000, min(1000, cp))
    return 2 / (1 + math.exp(-0.00368208 * cp)) - 1

def parse_eval(s):
    if s.startswith('#'):
        m = int(s[1:])
        return 1000 if m > 0 else -1000
    return round(float(s) * 100)

def band(r):
    for lo, hi in BANDS:
        if lo <= r < hi:
            return f"{lo}-{hi - 1}"
    return None

def tc_kind(tc):
    if tc == '-':
        return 'corr'
    base, inc = tc.split('+')
    est = int(base) + 40 * int(inc)
    if est < 180: return 'bullet'
    if est < 480: return 'blitz'
    return 'rapid+'

def new():
    return {"games": 0, "moves": 0, "inacc": 0, "mistake": 0, "blunder": 0,
            "chances": 0, "missed": 0, "gave_back_mistake": 0, "player_games": 0, "loss": 0.0}

def main():
    path = sys.argv[1]
    out = defaultdict(new)
    headers = {}
    with open(path, errors='replace') as f:
        for line in f:
            if line.startswith('['):
                k, _, v = line[1:].partition(' ')
                headers[k] = v.strip().rstrip(']').strip('"')
                continue
            if not line.strip() or '%eval' not in line:
                if line.strip():
                    headers = {}
                continue
            h, headers = headers, {}
            try:
                we, be = int(h.get('WhiteElo', '0')), int(h.get('BlackElo', '0'))
                kind = tc_kind(h.get('TimeControl', '-'))
            except ValueError:
                continue
            if kind not in ('blitz', 'rapid+') or abs(we - be) > 200:
                continue
            if h.get('Termination') not in ('Normal', 'Time forfeit'):
                continue
            if 'BOT' in (h.get('WhiteTitle'), h.get('BlackTitle')):
                continue  # Lichess's engine accounts, not people
            evals = [parse_eval(e) for e in EVAL.findall(line)]
            if len(evals) < 10:
                continue
            # white POV evals after each ply; before first ply assume +20
            seq = [20] + evals
            bw, bb = band(we), band(be)
            for b in (bw, bb):
                if b:
                    out[(kind, b)]["player_games"] += 1
            prev_drop = {0: 0.0, 1: 0.0}
            for ply in range(len(evals)):
                side = ply % 2  # 0 white mover
                sign = 1 if side == 0 else -1
                before = wc(sign * seq[ply])
                after = wc(sign * seq[ply + 1])
                drop = before - after
                b = bw if side == 0 else bb
                if b is None:
                    continue
                s = out[(kind, b)]
                s["moves"] += 1
                s["loss"] += max(0.0, drop)
                if drop >= 0.3: s["blunder"] += 1
                elif drop >= 0.2: s["mistake"] += 1
                elif drop >= 0.1: s["inacc"] += 1
                # opponent's previous move blundered: a chance for the mover
                if ply >= 1:
                    opp_before = wc(sign * seq[ply - 1])  # mover POV before opp move
                    gain = before - opp_before
                    if gain >= 0.3:
                        s["chances"] += 1
                        kept = after - opp_before
                        if kept < gain / 2:
                            s["missed"] += 1
                        if drop >= 0.2:
                            s["gave_back_mistake"] += 1
    res = {}
    for (kind, b), s in sorted(out.items()):
        m = max(1, s["moves"])
        res[f"{kind} {b}"] = dict(s,
            blunder_rate=round(s["blunder"] / m, 4),
            mistake_rate=round(s["mistake"] / m, 4),
            inacc_rate=round(s["inacc"] / m, 4),
            miss_rate=round(s["missed"] / max(1, s["chances"]), 3),
            blunders_per_game=round(s["blunder"] / max(1, s["player_games"]), 2),
            mean_loss=round(s["loss"] / m, 4))
    for k, v in res.items():
        print(f"{k:18} players={v['player_games']:6} moves={v['moves']:7} blunder/move={v['blunder_rate']:.3f} mistake/move={v['mistake_rate']:.3f} inacc/move={v['inacc_rate']:.3f} loss/move={v['mean_loss']:.4f} blunders/game={v['blunders_per_game']:.2f} chances={v['chances']:5} missed={v['miss_rate']:.2f}")
    if '--json' in sys.argv:
        json.dump(res, open(sys.argv[sys.argv.index('--json') + 1], 'w'), indent=1)

main()
