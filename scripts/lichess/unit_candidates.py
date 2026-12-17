"""Candidates for the unit practice sets, from the Lichess open data (CC0).

Two sources, each written as one JSON object per line for
`coach unit-pack` to check with the engine and file by lesson:

  puzzles  rows of the Lichess puzzle database whose themes fit a unit's
           ideas (fork, pin, back rank mate, a draw saved, ...), with the
           whole solution; the opponent's first move is the lead-in.
  games    rated games, blitz or slower, players 400 to 2199, with their
           opening name and moves; `coach unit-pack` looks inside them for
           opening, middlegame-plan and endgame moments.

Reads plain files or straight from the start of a .zst download (a cut-off
end is fine). See docs/UNIT_PRACTICE.md.

Usage:
  python3 -I unit_candidates.py puzzles IN.csv[.zst] OUT.jsonl [PER_THEME]
  python3 -I unit_candidates.py games IN.pgn[.zst] OUT.jsonl [MAX_GAMES]
"""
import importlib.util
import json
import os
import sys

# The streaming zstd reader and PGN helpers live beside this file. Loaded by
# path because `python3 -I` doesn't put this directory on sys.path.
_spec = importlib.util.spec_from_file_location(
    'practice_games', os.path.join(os.path.dirname(os.path.abspath(__file__)), 'practice_games.py'))
pg = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(pg)

# Themes some lesson draws on (docs/UNIT_PRACTICE.md has the mapping).
THEMES = {
    'hangingPiece', 'fork', 'pin', 'skewer', 'discoveredAttack', 'doubleCheck',
    'capturingDefender', 'deflection', 'attraction', 'backRankMate',
    'mateIn1', 'mateIn2', 'mateIn3', 'attackingF2F7', 'kingsideAttack',
    'queensideAttack', 'defensiveMove', 'equality', 'advancedPawn', 'promotion',
    'rookEndgame', 'pawnEndgame', 'queenEndgame', 'trappedPiece', 'exposedKing',
    'intermezzo', 'quietMove', 'zugzwang', 'opening',
}


def lines(path):
    return pg.zstd_lines(path) if path.endswith('.zst') else open(path, errors='replace')


def puzzles(src, dst, per_theme):
    counts = {t: 0 for t in THEMES}
    kept = 0
    with open(dst, 'w') as out:
        for line in lines(src):
            cols = line.rstrip('\n').split(',')
            if len(cols) < 8 or cols[0] == 'PuzzleId':
                continue
            try:
                rating = int(cols[3])
            except ValueError:
                continue
            if rating > 2300:
                continue
            themes = cols[7].split()
            wanted = [t for t in themes if t in THEMES and counts[t] < per_theme]
            if not wanted:
                continue
            for t in themes:
                if t in counts:
                    counts[t] += 1
            moves = cols[2].split()
            if len(moves) < 2:
                continue
            out.write(json.dumps({
                'id': cols[0], 'fen': cols[1], 'moves': moves, 'rating': rating,
                'themes': themes, 'opening': cols[9].split() if len(cols) > 9 else [],
            }) + '\n')
            kept += 1
            if all(c >= per_theme for c in counts.values()):
                break
    print(f'{kept} puzzles', file=sys.stderr)
    print(json.dumps(counts), file=sys.stderr)


def games(src, dst, max_games):
    kept = 0
    with open(dst, 'w') as out:
        for h, text in pg.games(src):
            try:
                we, be = int(h['WhiteElo']), int(h['BlackElo'])
            except (KeyError, ValueError):
                continue
            if abs(we - be) > 200 or not pg.tc_ok(h.get('TimeControl', '-')):
                continue
            avg = (we + be) // 2
            if not 400 <= avg < 2200:
                continue
            moves = []
            for tok in pg.TOKEN.findall(text):
                if tok.startswith('{') or tok.startswith('$'):
                    continue
                if tok in pg.RESULTS:
                    break
                if tok[0].isdigit() and tok.rstrip('.').isdigit():
                    continue
                if tok.endswith('.') and tok[0].isdigit():
                    continue
                moves.append(tok.rstrip('?!'))
            if len(moves) < 20:
                continue
            out.write(json.dumps({
                'site': h.get('Site', ''), 'rating': avg, 'opening': h.get('Opening', ''),
                'moves': moves,
            }) + '\n')
            kept += 1
            if kept >= max_games:
                break
    print(f'{kept} games', file=sys.stderr)


def main():
    kind, src, dst = sys.argv[1], sys.argv[2], sys.argv[3]
    if kind == 'puzzles':
        puzzles(src, dst, int(sys.argv[4]) if len(sys.argv) > 4 else 600)
    elif kind == 'games':
        games(src, dst, int(sys.argv[4]) if len(sys.argv) > 4 else 20000)
    else:
        sys.exit('kind must be puzzles or games')


if __name__ == '__main__':
    main()
