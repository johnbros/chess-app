"""Tally what `cargo run --release -p coach-cli --example hint_check` wrote.
Usage: python3 -I hint_tally.py [--dev|--held] [--show N] OUT.jsonl...

A warning holds up when, on the deep look, their move
- mates,
- wins at least a pawn by the point where the line settles, and leaves them
  0.6 of a pawn better off than the player moving first (once the game is
  decided, by five pawns, a capture only has to keep what it takes), or
- takes something there and then and leaves them a whole pawn better off,
  unless the player's best move takes the piece that would do it, or
- for a "strong move", makes them a quarter likelier to win.
"Strictly" leaves out the third: material warnings have to win material and
strong moves need the quarter. Positions where the player has a forced
checkmate are skipped: nothing they do is a threat.
--dev and --held take the even and the odd games."""
import collections, json, sys

args = sys.argv[1:]
half = 0 if '--dev' in args else 1 if '--held' in args else None
show = int(args[args.index('--show') + 1]) if '--show' in args else 0
files = [a for a in args if a.endswith('.jsonl')]
rows = [json.loads(l) for f in files for l in open(f) if l.endswith('\n')]
rows = [r for r in rows if r['base'] > -3000]
if half is not None: rows = [r for r in rows if r['game'] % 2 == half]
SOON = 5

def takes(r, o):
    """Their move takes one of the player's pieces."""
    row = r['fen'].split()[0].split('/')[8 - int(o['mv'][3])]
    squares = ''.join('.' * int(c) if c.isdigit() else c for c in row)
    return squares['abcdefgh'.index(o['mv'][2])] != '.'

def wins(r, o, strictly=False):
    """Their move really wins something."""
    gain = o['cp'] - r['base']
    if o['mate']: return True
    if o['net'] >= 1 and gain >= (-100 if abs(r['base']) >= 500 and takes(r, o) else 60): return True
    return not strictly and takes(r, o) and gain >= 100 and (r.get('best') or '')[2:4] != o['mv'][:2]

def holds(r, strictly=False):
    o = r['hinted']
    if r['kind'] == 'mate': return o['mate']
    if r['kind'] == 'strong' and o['win'] - r['base_win'] >= 0.25: return True
    return wins(r, o, strictly)

def cause(r):
    o = r['hinted']; gain = o['cp'] - r['base']
    if r['kind'] in ('mate', 'strong'): return r['kind']
    if not takes(r, o): return 'a win further on that is not there'
    if o['net'] >= 1: return 'takes it, but is no better off'
    return 'takes it, but gives it back'

warned = [r for r in rows if r['kind'] not in ('nothing', 'in_check')]
false = [r for r in warned if not holds(r)]
real = [r for r in rows if any(wins(r, o) and (o['mate'] or takes(r, o) or o['plies'] <= SOON) for o in r['theirs'])]
missed = [r for r in real if r['kind'] == 'nothing']
wrong = [r for r in real if r['kind'] != 'nothing' and not holds(r)]
pct = lambda a, b: f'{len(a)} of {len(b)} ({100 * len(a) / max(len(b), 1):.1f}%)'
print(f'positions {len(rows)}, warnings {len(warned)}')
print('warnings that do not hold up:', pct(false, warned))
print('  strictly:', pct([r for r in warned if not holds(r, True)], warned))
for k in ('mate', 'fork', 'material', 'strong'):
    print(f'  {k}:', pct([r for r in false if r['kind'] == k], [r for r in warned if r['kind'] == k]))
print('  causes:', dict(collections.Counter(map(cause, false)).most_common()))
print('real threats with no warning:', pct(missed, real))
strict = [r for r in rows if any(wins(r, o, True) and (o['mate'] or takes(r, o) or o['plies'] <= SOON) for o in r['theirs'])]
print('  strictly:', pct([r for r in strict if r['kind'] == 'nothing'], strict))
print('real threats hidden behind a false warning:', pct(wrong, real))
said = [r for r in warned if r['kind'] in ('fork', 'material') and holds(r)]
print('right, but wins less than half of what was said:', pct([r for r in said if not r['hinted']['mate'] and 2 * r['hinted']['net'] < r['pawns']], said))
print('mean ms %.0f, searches %.1f' % (sum(r['ms'] for r in rows) / len(rows), sum(r['searches'] for r in rows) / len(rows)))
for r in false[:show]:
    o = r['hinted']
    print('\n%s\n  %s %s pawns=%d %s\n  quick %s\n  deep  %s  net %d gain %d (base %d) %s' % (r['fen'], r['kind'], r['mv'], r['pawns'], r['text'],
        ' '.join(r['quick_line'][:12]), ' '.join(o['line']), o['net'], o['cp'] - r['base'], r['base'], cause(r)))
