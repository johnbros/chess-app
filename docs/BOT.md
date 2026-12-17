# The bot: a person at your level, mistakes included

The bot you play against should feel like a real opponent a little better
than you: it plays moves people actually play, it makes the mistakes people
at its level make, about as often as they make them, and its mistakes leave
the kind of chances you're learning to take.

It runs from 400 to 2600 (Lichess ratings). This page says how it works,
what was measured to tune it, and how well the bot matches real players. The code is `coach_core::bot`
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
   level (1100 below Maia's range, 1900 above it) proposes moves; every move with at least 2%
   of its choice is a candidate, up to 8, until they cover 95% of its choice.
2. **Stockfish scores each candidate** (depth 10, 12 above 1900) on Lichess's winning-chances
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

### Above 1900: stronger, still human

Maia's strongest network is 1900, and sampling it plays like a 1900. A 2500
plays mostly the same kind of moves, just more often the best of them and
with far fewer blunders. So from 1950 to 2600 the bot keeps Maia 1900's
moves and lets Stockfish choose among them more:

- **The candidates are still the moves a 1900 player considers.** Once the
  tilt below is above 0 (from 2150), the engine's choice joins them with at
  least 5% of the pick (`ENGINE_FLOOR`) when Maia gives it less, so the bot
  can find a move a strong player finds.
- **Among the sound candidates it leans towards the engine's favourites.**
  A candidate's weight is its Maia share times `exp(-tilt × drop)`, where
  `drop` is the winning chances it gives up against the best move. The tilt
  (`TILT`, `strong_tilt`) is 0 up to 2100, 2 at 2300, 6 at 2500 and 12 at
  2600, interpolated in between. At 12, a move that gives up 0.05 counts
  about half as much as the best one.
- **It slips at strong players' rates,** measured the same way as below
  (`MEASURED` rows 2100 to 2700), and misses chances at their rates.
- **It scores candidates at depth 12,** because at this level the moves are
  closer together and depth 10 can't always tell them apart.

The first version leaned much harder (tilt 12 to 42), on the idea that
strong players mostly pick better normal moves. Measured, that cut the
bot's inaccuracies to a third of real players' while its blunders stayed
high: an engine between slips, not a person. Real strong players still
make plenty of small inaccuracies; what drops as the rating rises is the
big ones. So the tilt stays small and most of the strength comes from
slipping less.

Above 2600 the app's bot is Stockfish held to the rating with UCI_Elo (it
goes up to 3190) and at full strength above that.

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
2600, Stockfish held to the rating above that. Levels can be set by hand
from 400 to 2600.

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
interpolated, and levels outside 500-2700 use the nearest row.

### Strong players

The slice has too few strong players, so for 1800 and up the same month's
file was streamed instead (`scripts/lichess/stream_strong.py`): the first
17.5 million games, keeping rated, evaluated games with both players at
1800 or more and within 200 points, and dropping Lichess's BOT accounts
(engines). Rapid and slower games, counted as above:

| Lichess rating | Players' games | Blunders per move | Mistakes per move | Inaccuracies per move | Chances missed |
|---|---|---|---|---|---|
| 1800-1999 | 121,110 | 6.0% | 3.4% | 8.1% | 31% |
| 2000-2199 | 75,202 | 5.1% | 3.1% | 7.5% | 29% |
| 2200-2399 | 23,825 | 4.1% | 2.7% | 6.8% | 26% |
| 2400-2599 | 4,455 | 3.2% | 2.1% | 5.8% | 23% |
| 2600-2799 | 127 | 2.2% | 2.0% | 4.6% | 22% |

1800-1999 agrees with the slice (6.2%). Strong players are rare, and they
play mostly blitz: there are only 127 rapid games' worth of players at
2600-2799, so the top row is thin. Blitz has plenty (11,000 at 2600-2799:
4.0% blunders, 2.5% mistakes, 28% missed; 50,789 at 2400-2599: 4.5%), and
it drops about as much from 2400 to 2600 as the rapid numbers do, so the
thin row is in line. Each 200 points takes off about a point of blunders a
move; inaccuracies fall more slowly.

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

At strong levels the two part a little. 100 games from each band, scored
both ways:

| Band | Lichess's evals (blunders, mistakes, inaccuracies) | Our Stockfish, depth 12 |
|---|---|---|
| 2000-2199 | 5.4%, 3.4%, 8.2% | 5.0%, 3.6%, 8.5% |
| 2200-2399 | 4.2%, 3.0%, 7.1% | 3.5%, 3.1%, 8.2% |
| 2400-2599 | 3.1%, 1.6%, 4.9% | 2.5%, 1.9%, 5.8% |

Our depth 12 finds about half a point fewer blunders and a point more
inaccuracies than Lichess's deeper evaluations here: strong players' errors
are subtler. So the strong bot was aimed at the right-hand column (real
games scored the same way as the bot's), not at Lichess's.

### The bot against itself

40 games of the bot against itself at each level (80 sets of moves), scored
the same way (`coach bot-games`, then `coach mistake-rates --depth 12`). The
bot aims for scaled versions of the measured rates (`BLUNDER_SCALE`,
`MISTAKE_SCALE`, `MISS_SCALE`), because it can only slip when a likely move
offers a slip, and those scales were set by measuring it:

| Level | Blunders per move | Mistakes per move | Chances missed | Rare moves | Real players (blunders, mistakes, missed) |
|---|---|---|---|---|---|
| 700 | 13.3% | 3.9% | 51% | 0.3% | 12.5%, 4.1%, 45% |
| 900 | 10.5% | 3.3% | 45% | 0.2% | 10.9%, 3.9%, 42% |
| 1100 | 9.3% | 3.2% | 39% | 0.3% | 9.4%, 3.9%, 38% |
| 1500 | 7.8% | 3.7% | 36% | 3.4% | 7.7%, 3.7%, 35% |

(Seed 41; games stop at a threefold repetition or the 50-move rule. With 40
games a level, a point either way is noise.) Blunders land within about a point of real players everywhere.
Mistakes run a little under. At 700 the bot misses about half of the
chances it's given, a few more than real 700s, which errs on the kind side.

"Rare" is the share of moves that the Maia 1100 network gives under 2%:
moves an 1100 player hardly ever plays. Measured the same way:

| Who | Rare moves |
|---|---|
| Real players 600-799 | 11.9% |
| Real players 800-999 | 9.5% |
| The old bot at 700 (Maia 1100 sampled at a higher temperature) | 17.7% |
| This bot at 700 | 0.3% |

So the old approach played too many odd moves (and too few blunders: 9.1% a
move, 2.6% mistakes, 45% missed), while this bot sticks to moves people play
and gets its weakness from oversights instead. Real 700s are a bit less
predictable than that: about 1 move in 8 is one an 1100 player wouldn't
play, and the bot plays almost none of those. Lowering the 2% cut-off would let in more of them; it hasn't been tried.

### The strong bot against itself

40 games of the bot against itself at each level (seed 41), scored with our
Stockfish at depth 12, against real games scored the same way (the table
above; 2600 is between the 2400-2599 sample and the thin 2600-2799 row, as
nothing better exists):

| Level | Tilt | Blunders per move | Mistakes | Inaccuracies | Loss per move | Chances missed | Real players, same scoring (blunders, mistakes, inaccuracies, loss) |
|---|---|---|---|---|---|---|---|
| 2100 | 0 | 4.8% | 3.5% | 7.3% | 0.065 | 29% | 2000-2199: 5.0%, 3.6%, 8.5%, 0.064 |
| 2300 | 2 | 3.5% | 3.3% | 6.9% | 0.053 | 25% | 2200-2399: 3.5%, 3.1%, 8.2%, 0.052 |
| 2500 | 6 | 2.7% | 2.3% | 6.3% | 0.045 | 20% | 2400-2599: 2.5%, 1.9%, 5.8%, 0.040 |
| 2600 | 12 | 2.1% | 2.3% | 4.6% | 0.038 | 21% | between 2400-2599 above and 2600-2799 (Lichess's evals 2.2%, 2.0%, 4.6%, 0.036 on 127 players' games) |

"Loss per move" is the average winning chances given up a move. Real
players in these samples miss 27% to 30% of chances. The same level with
another seed can land about half a point away (2300 with seed 43: 3.9%
blunders).

Blunders land within about half a point everywhere and the loss per move
is close. Mistakes run a little high at the top, and inaccuracies a point
or so low at 2100 and 2300: the bot rarely plays the odd moves real players
do (see the gaps below). The scales for the slip rates above 1900
(`STRONG_SCALES`) and the tilt were set from these runs; the first tries
are in the section on the tilt above.

**The levels differ in strength.** 20 games of 2600 against 2100 (2100
with White): 2600 scored 18 points (17 wins, 2 draws, 1 loss), 90%. The
Elo curve gives 95% for 500 points, less White's edge.

**Thinking time.** About 0.1 s a move at 2600 and 0.07 s at 2100 on one
core of a cloud server, against 0.03 s at 1500: the deeper search and the
extra candidate make the strong levels about three times slower. Not yet
timed on a phone.

### Teaching slips

30 games of the bot at 750 against itself, with and without
`--teach tactics` (same seed):

| | Slips | Tactical (hanging piece, fork, other tactic) | Forks |
|---|---|---|---|
| Without teaching | 433 | 46% | 8 |
| Teaching tactics | 431 | 64% | 26 |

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
  The same holds at the top: about 6% of real 2000-2600 players' moves are
  ones Maia 1900 gives under 2%, against 0.2% to 1.7% for the strong bot.
  Some of real strong players' moves are ones a 1900 never considers, and
  the bot finds only the engine's.
- **2600 rests on little rapid data** (127 players' games); the blitz trend
  backs it up.
- **The strong levels were scored at depth 12,** which sees fewer of strong
  players' blunders than Lichess's own evaluations do (above).
- **Bot games run longer** than real ones because the bot never resigns, so
  blunders per game read higher than real players'. Per move is the
  comparison that counts.
- **Ratings are Lichess's.** chess.com ratings at this level run lower.
- **The play screen is new** ([PLAY.md](PLAY.md)): it has run on the Mac
  and in the iPhone simulator, not yet on a phone.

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

# Strong players, streamed (needs `pip install zstandard`; stop it any time):
curl -s -r 0-5999999999 \
  https://database.lichess.org/standard/lichess_db_standard_rated_2026-11.pgn.zst \
  | python3 -I scripts/lichess/stream_strong.py strong.pgn 1800
python3 -I scripts/lichess/mistake_rates.py strong.pgn
python3 -I scripts/lichess/sample_games.py strong.pgn real2400.pgn 2400 2600 100
coach mistake-rates real2400.pgn --by-rating --depth 12 --likely-network 1900

# The bot:
coach bot-games --white bot:700 --black bot:700 --games 40 --seed 41 > bot700.pgn
coach mistake-rates bot700.pgn --depth 12 --likely-network 1100
coach bot-games --white bot:2500 --black bot:2500 --games 40 --seed 41 > bot2500.pgn
coach mistake-rates bot2500.pgn --depth 12 --likely-network 1900
```
