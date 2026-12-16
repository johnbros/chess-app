# The bot: a person at your level, mistakes included

The bot you play against should feel like a real opponent a little better
than you: it plays moves people actually play, it makes the mistakes people
at its level make, about as often as they make them, and its mistakes leave
the kind of chances you're learning to take.

This page says how it works, what was measured to tune it, and how well the
bot matches real players. The code is `coach_core::bot`
(`crates/coach-core/src/bot.rs`).

## Why not just Maia?

[Maia-1](https://maiachess.com) predicts the move a human at a rating would
play, and sampling from it plays like that human. Its lowest network is 1100
(Lichess scale). Below that the app used to sample the 1100 network "more
randomly" (a higher temperature). That had two problems:

- An 1100 player is hard on a 700 player: they convert most of what they're
  given, so a beginner loses without getting many chances.
- A higher temperature mostly adds moves nobody plays, not the mistakes
  beginners make. Real 700s blunder because they miss what the other side
  threatens, not because they play random moves.

## How it chooses a move

Each move (`HumanBot::choose`):

1. **Candidates are likely human moves.** The Maia network nearest the bot's
   level (1100 below Maia's range) proposes moves; every move with at least 2%
   of its choice is a candidate, up to 8, until they cover 95% of its choice.
2. **Stockfish scores each candidate** (depth 10) on Lichess's winning-chances
   scale (-1 to 1). A move that loses 0.2 of that is a mistake, 0.3 a
   blunder: Lichess's own thresholds.
3. **Normally it plays a sound candidate,** weighted by how likely Maia finds
   it. Mistakes and blunders are left out of normal play.
4. **Sometimes it slips.** When a likely move is a blunder (or a mistake),
   the bot plays it with a chance set so that, over a game, it blunders about
   as often per move as real players at its level. Slips only ever come from
   moves Maia thinks people play, so a slip looks like a human oversight (a
   piece left where it can be taken, a fork walked into), never a random
   move.
5. **It misses chances like people do.** When you've just blundered, the bot
   fails to take most of what you gave it as often as real players at its
   level do (about 45% of the time at 700, 35% at 1500).
6. **If no likely move is sound** and it isn't time for a slip, it plays the
   engine's move, like a player who sees the one move that holds.

Every move says why it was played (`BotMoveKind`: natural, forced, mistake,
blunder, missed chance, engine move), what kind of chance a slip leaves the player
(hanging piece, fork, other tactic, mate, or positional when it gives no
such chance; what the bot itself failed to do doesn't count) and whether that is a
chance the player is working on.

### Slips that teach

With `Teaching` set (from the profile's areas that need work, or the current
lesson's topics), slips whose punishment is that kind of chance are three
times as likely to be picked among slips, and the bot slips a bit more when
one is on offer and a bit less when none is, so the overall rate stays put.
Blunder checking prefers hanging pieces, tactics prefers forks and other
tactics, converting prefers mates and endgame slips, and so on
(`Teaching::matches`).

### Kept just above you

`challenge_level` puts the bot where you're expected to score a bit under
half (0.45), which is about 35 points above your level on the Elo curve.
Then:

- **Recent results nudge it**: over your last 10 games against the bot,
  each point you score above 0.45 a game moves it up 40, each point below
  moves it down 40 (at most 250 either way).
- **It eases off after losses in a row**: after 3 losses, 100 points easier,
  then 50 more per loss, up to 200, until you score again.

The profile's `bot_challenge` gives the level and the reasons (stretch,
nudge, ease), and `bot_for` gives the bot for that level: this bot up to
1900, Stockfish held to the rating above that.

## What was measured

### Real players (the targets)

From the Lichess open database, only a slice was downloaded: the first 300 MB
of `lichess_db_standard_rated_2026-11.pgn.zst` (an HTTP range request; the
file is about 30 GB). That slice holds 921,677 games, 90,847 of them with
Lichess's computer evaluations (`[%eval]`). The games used:

- rapid or slower (base + 40 × increment at least 8 minutes), because a
  game against the app's bot has no clock,
- both players within 200 points of each other,
- ended normally or on time (no aborts or cheating bans),

then each player's moves were counted in their 200-point band. A move's drop
is the change in the mover's winning chances from Lichess's evaluations.
`scripts/lichess/mistake_rates.py` does this.

| Lichess rating | Blunders per move | Mistakes per move | Chances missed |
|---|---|---|---|
| 400-599 | 12.7% | 3.9% | 49% |
| 600-799 | 12.5% | 4.1% | 45% |
| 800-999 | 10.9% | 3.9% | 42% |
| 1000-1199 | 9.4% | 3.9% | 38% |
| 1200-1399 | 8.5% | 3.9% | 36% |
| 1400-1599 | 7.7% | 3.7% | 35% |
| 1600-1799 | 6.8% | 3.5% | 33% |
| 1800-1999 | 6.2% | 3.4% | 32% |

"Chances missed" counts the times the opponent's last move gave away at least
0.3 of winning chances and the reply took back less than half of it. Blitz
games give much the same rates (600-799: 11.1% blunders, 44% missed).

These are the `MEASURED` table in `bot.rs`; levels in between are
interpolated, and levels outside 500-1900 use the nearest row.

### Checking our engine scores like Lichess

The bot's games have no Lichess evaluations, so they're scored with our own
Stockfish. To check that this counts the same way, 200 of the real games
were also scored with our Stockfish at depth 12
(`coach mistake-rates --by-rating --depth 12`):

| Band | Lichess's evals | Our Stockfish, depth 12 |
|---|---|---|
| 600-799 | 13.8% blunders, 4.2% mistakes, 44% missed | 14.3%, 4.4%, 41% |
| 800-999 | 11.8%, 3.6%, 42% | 11.7%, 4.0%, 42% |

Close enough that depth 12 is used to score the bot's games below.

### The bot against itself

40 games of the bot against itself at each level (80 sets of moves), scored
the same way (`coach bot-games`, then `coach mistake-rates --depth 12`). The
bot aims for scaled versions of the measured rates (`BLUNDER_SCALE`,
`MISTAKE_SCALE`, `MISS_SCALE`), because it can only slip when a likely move
offers a slip, and those scales were set by measuring it:

| Level | Blunders per move | Mistakes per move | Chances missed | Rare moves | Real players (blunders, mistakes, missed) |
|---|---|---|---|---|---|
| 700 | 12.5% | 3.8% | 51% | 0.2% | 12.5%, 4.1%, 45% |
| 900 | 10.0% | 3.3% | 45% | 0.2% | 10.9%, 3.9%, 42% |
| 1100 | 8.8% | 3.2% | 39% | 0.3% | 9.4%, 3.9%, 38% |
| 1500 | 7.3% | 3.5% | 35% | 3.3% | 7.7%, 3.7%, 35% |

(Seed 41. An earlier round with other scales and seed 31 came out about a
point higher on blunders; with 40 games a level, a point either way is
noise.) Blunders land within about a point of real players everywhere.
Mistakes run a little under. At 700 the bot misses about half of the
chances it's given, a few more than real 700s, which errs on the kind side.

"Rare" is the share of moves that the Maia 1100 network gives under 2%:
moves an 1100 player hardly ever plays. Measured the same way:

| Who | Rare moves |
|---|---|
| Real players 600-799 | 11.9% |
| Real players 800-999 | 9.5% |
| The old bot at 700 (Maia 1100 sampled at a higher temperature) | 17.7% |
| This bot at 700 | 0.2% |

So the old approach played too many odd moves (and too few blunders: 9.2% a
move, 2.5% mistakes, 45% missed), while this bot sticks to moves people play
and gets its weakness from oversights instead. Real 700s are a bit less
predictable than that: about 1 move in 8 is one an 1100 player wouldn't
play. Most of those aren't blunders, so the bot's mistake rates still match.
Lowering the 2% cut-off would let in more of them; it hasn't been tried.

### Teaching slips

30 games of the bot at 750 against itself, with and without
`--teach tactics` (same seed):

| | Slips | Tactical (hanging piece, fork, other tactic) | Forks |
|---|---|---|---|
| Without teaching | 450 | 68% | 17 |
| Teaching tactics | 442 | 78% | 32 |

The number of slips stays the same and more of them leave a tactic to find.
The effect is limited by which slips the likely moves offer: the bot never
plays an unlikely move just to set up a lesson.

## Known gaps

- **The bot plays without a clock;** the real games had one. That's why
  rapid and slower games are the targets.
- **Only Lichess games with evaluations were used** (about 1 in 10 in the
  slice): players ask for analysis on some games and not others, which may
  lean a little either way.
- **The bot is more predictable than real beginners:** it only plays moves
  Maia gives at least 2%, and real 700s play more odd moves than that.
- **Bot games run longer** than real ones because the bot never resigns, so
  blunders per game read higher than real players'. Per move is the
  comparison that counts.
- **Ratings are Lichess's.** chess.com ratings at this level run lower.
- **There's no play screen in the apps yet.** The bot is in the core, the
  CLI (`coach bot-games`), and the Swift bindings (`BotOpponent`, which
  can be saved with a game and restored, and `SkillTracker.challenge`) for
  that screen to use.

## Reproducing

```sh
# The slice (about 300 MB):
curl -r 0-299999999 -o slice.pgn.zst \
  https://database.lichess.org/standard/lichess_db_standard_rated_2026-11.pgn.zst
zstd -dc slice.pgn.zst > slice.pgn   # errors at the cut-off end; the games before it are fine
python3 -I scripts/lichess/mistake_rates.py slice.pgn

# A sample of real games to score with our engine:
python3 -I scripts/lichess/sample_games.py slice.pgn sample.pgn 600 1000 200
coach mistake-rates sample.pgn --by-rating --depth 12

# The bot:
coach bot-games --white bot:700 --black bot:700 --games 40 --seed 41 > bot700.pgn
coach mistake-rates bot700.pgn --depth 12 --likely-network 1100
```
