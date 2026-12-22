# Tracking the player's level

The app keeps a skill profile for the player: a rating estimated from the
games they review, and how each area of their play compares with it.
Everything that should depend on how good the player is reads that profile,
not the ratings in a game's headers. The code is `coach_core::profile`; the
CLI shows it with `coach profile`, and the apps use it through
`SkillTracker` (Rust) and `SkillStore` (Swift).

## Who judges what, at each level

A review asks two different questions about a mistake, and they are answered
at two different levels:

- **Would you have found the better move?** (`find_chance`, `played_chance`)
  is judged at the **reader's** level: the profile's rating.
- **Would they have punished it?** (`punish_chance`, the likely line) is
  judged at the **opponent's** level: their rating, or the bot's strength.
  `ReviewOptions::opponent_level` (`coach review --opponent-level`) sets it;
  without it, the opponent is taken to be at the reader's level.

So the same moment in the same game reads differently against a strong bot:
in `samples/club-game.pgn`, 16. Nh4?? gives away a knight. Reviewed for a
750 player, opponents at about 750 punish it about half the time (54%);
against a 2200 opponent it is 85%, and the explanation says "stronger
opponents almost always spot it".

What plays like a person at a level depends on where the level sits against
Maia-1, whose nine networks were trained on Lichess games of players rated
1100 to 1900:

| Band | Ratings | Moves come from | Marked |
|---|---|---|---|
| Below Maia | under 1100 | the 1100 network, made more random (temperature 1 + 0.125 per 100 points below 1100, at most 2) | approximate |
| Maia | 1100 to 1900 | the nearest of the nine networks | |
| Above Maia | over 1900 | the 1900 network blended with the engine: the engine's share grows from 0 at 1900 to all of it at 2600 | approximate |

Above Maia, a blended view moves the chances toward what the engine would
do: the better move is found more often, a mistake is punished more often,
and from an engine share of one half the likely line is the engine's own.
The bot does the same (below).

`scripts/fetch-maia.sh` fetches all nine Maia-1 networks (1100, 1200, ...,
1900; about 1.3 MB each) and checks their SHA-256.

## The estimate

The rating is a belief over a grid from 400 to 2600 in steps of 50, built
from four kinds of evidence:

1. **How the player's moves fit each level.** For every move the player made
   (skipping forced ones), each Maia network gives the chance a player at its
   rating would have made that move. The chances are interpolated between the
   networks, use the softened 1100 network below 1100, and are flat above
   1900 (Maia can't tell stronger players apart). Each move's evidence is
   tempered (weight 0.35), because a game's moves aren't independent, and
   smoothed over about 75 points, because neighbouring networks differ by
   noise as much as by skill.
2. **Results against opponents of known strength.** A win, draw or loss
   against the bot, or an opponent whose rating is on the app's scale, adds
   the usual Elo likelihood. Header ratings are not used: chess.com ratings
   run lower than Lichess's (Maia's scale), so they would pull the estimate
   the wrong way. Pass them only when the player says they're on this scale.
3. **Practice, a little.** A finished practice stretch
   (`SkillTracker::record_practice`, `profile::practice_evidence`) adds its
   moves the same way as a game's, at half a game move's weight
   (`PRACTICE_WEIGHT`), with no result (a stretch stops mid-game). A stretch
   40 stretches ago counts half as much, and the newest 150 are kept. So
   practising nudges the level along as the player gets better, without
   outweighing their games: 40 stretches played like a 1300 player move a
   1000 player who has 20 games to about 1040. Lessons' play-outs don't count.
4. **A level the player gives** (`--seed`, `SkillTracker::set_seed`): their
   chess.com rapid rating, say, or a level they set in the app at first start
   or later to bump it ("Set my level" on Home, `SkillStore.setLevel`): a
   prior centred there with a spread of 250. Without one, the prior is
   centred on 1000 with a spread of 450. Set after games or practice, it's a
   fresh start: what's already kept is read as if played at the level set
   (its evidence moved along the grid by the gap between the level set and
   the old estimate, `Seed::shift`), so the estimate starts at the level set,
   the areas keep their strengths and weaknesses, and games and practice from
   then on move it again.

Games are kept in the order they were played, whenever they are looked at, so
the level can be drawn over time ([OWN_GAMES.md](OWN_GAMES.md#level-over-time)).
Newer games count more (a game 25 games ago counts half as much) and the
newest 100 are kept. The summary gives the average of the belief, to the
nearest 10, and an 80% range. When the moves fit the 1900 network best and
there are no results, the rating reads "1900 or more": only games against a
strong bot can say how much more.

**Areas.** Each move also counts toward the areas its position belongs to,
which depend only on the position, never on whether the move was good:

| Area | Position |
|---|---|
| Blunder check | one of the player's pieces (a knight or more) is attacked and undefended, or attacked by something worth less |
| Openings | the opening phase |
| Tactics | the best line wins at least two pawns' worth (or mates), and the last move wasn't a capture (so recaptures don't count) |
| Converting | the player is at least 85% to win, out of the opening |
| Endgames | an endgame the player isn't already winning |

Each area gets its own estimate, pulled toward the overall rating (spread
250) so a few moves can't swing it, once it has 25 moves. An area is a
strength or needs work when it is at least 75 points from the overall rating
and the overall rating sits outside the area's 80% range; otherwise it is
"about your level". Areas are listed weakest first.

### Hints

Hints in a game against the bot ([PLAY.md](PLAY.md#hints)) mustn't lift the
rating, so a game with hints counts like this
(`game_evidence_with_hints`):

- A move the player asked for a hint on counts only when it went wrong (an
  inaccuracy or worse). A good move after a hint says nothing about the
  player, so it's left out; a bad one still counts against them. Help can
  only count against the player, never for them.
- With any hint in the game, the result counts half: a win counts as a draw,
  a draw as a quarter, and a loss stays a loss.

Moves without a hint count as usual. Imported games have no hints.

### How well it works

On Maia's own games (eight games per level, from `coach maia-games`, so the
moves are as Maia-like as moves get) the estimate lands close: games played
at 700 read as 710 (600 to 850), 1100 as 1050, 1500 as 1410, 1900 as "1900 or
more". Real players will be noisier, and there are known limits:

- Below 1100 the estimate leans on the softened 1100 network, which nothing
  was trained to match, and on the prior. A seed helps most there. The three
  sample games (33 of Sample Player's moves) read as about 1210 (900 to
  1650) with no seed, and about 960 (700 to 1200) seeded at 750.
- Above 1900 the moves can't place the player; results against the bot can.
- Ratings in the app are on Lichess's scale.

## What reads the profile

- **Reviews** are pitched at the profile's level (`ReviewOptions::level`),
  once it has a game or a seed. The Swift `ReviewModel` does this and adds
  each reviewed game to the profile when the player says which side they
  played.
- **Profile changes**: picking the other side after a review swaps the
  game over, and picking "Both" takes it back out. A profile file the app
  can't read is moved aside, not overwritten.
- **Explanations** spell out more or less (`explain::Detail`): under 1000, a
  move that gives something away (a piece, a mate, a tactic) gets its line
  walked through one move at a time, unless the text already sends them to
  the board or notation is on; 1600 and up get the point and the better idea without
  the habit tip. The model prompt is told the same.
- **Lessons** (`profile::lesson_plan`): units whose level range fits the
  player come first, weakest area first; units well below their level are
  for review, well above for later.
- **Practice** (`profile::practice_window`, `rank_practice`): positions rated
  from 100 below to 200 above the player, nearest to just above them first,
  weak areas earlier, against a bot about 50 above them
  ([PRACTICE.md](PRACTICE.md#picking)).
- **The bot** (`profile::bot_challenge`, `bot_for`): set where the player
  scores a bit under half (about 35 above their level), nudged by recent
  results against it and eased after 3 losses in a row. Up to 1900 it is
  `bot::HumanBot`: likely human moves from Maia, with blunders and missed
  chances at the rates measured for real Lichess players at its level, and
  slips that leave the chances the player is working on; see
  [BOT.md](BOT.md). Above 1900, up to 2600, it is the same bot with the 1900
  network's moves, leaning more towards the engine's choices the higher
  its level, with the slips real players at that level make. Above 2600
  it is Stockfish held to the rating with `UCI_LimitStrength`/`UCI_Elo`
  (up to 3190), then full strength. Reviewing
  a game against it, pass its level as `opponent_level`.

The apps' Learn, Practice and Play screens all follow the level: Learn
orders the lessons by it ([LESSONS.md](LESSONS.md)), Practice picks
stretches and the bot's level from it ([PRACTICE.md](PRACTICE.md)), and Play
starts the bot at `SkillTracker.challenge` ([PLAY.md](PLAY.md)). Home shows
the level.

## Maia-2 and lower ratings

Maia-2 ([paper](https://arxiv.org/abs/2409.20553),
[code](https://github.com/CSSLab/maia2)) is one model for every rating, with
the player's and opponent's ratings as inputs. Looked at in December 2026 as
a way to judge and play below 1100. It is not used, for these reasons.

- **It doesn't go lower than the app already does.** The released code puts
  every rating under 1100 in one bucket (`create_elo_dict` in `utils.py`:
  "<1100", then 100-point steps to "≥2000"). A 600 and a 1050 get the same
  prediction, so the app would still need its own way to tell them apart.
  The paper describes a "0 to 1000" first bin; the code is what runs.
- **Its edge is small where it overlaps.** On the paper's test set, in the
  group rated up to 1600, Maia-2 predicts 51.7% of moves and Maia-1100
  51.5%. The paper gives no figures below 1100 for either model.
- **Its one advantage below 1100 is real but untested here.** That bucket is
  trained on games by players under 1100, which Maia-1's 1100 network never
  saw (it was trained on 1100 to 1199). It could fit beginner play better
  than the softened 1100 network. Checking that needs its weights (on Google
  Drive) and a sample of sub-1100 games (the Lichess database), and neither
  site can be reached from where this was built.
- **It is much bigger and needs a runtime.** About 23 million parameters, a
  ResNet with attention, saved as PyTorch: about 93 MB as float32, about
  47 MB as float16. Maia-1's nine networks are 11.6 MB together. On Apple
  devices it would run through Core ML after a conversion; elsewhere through
  ONNX Runtime. Either is a new dependency in a core that is plain Rust
  today. A phone can run a model this size in tens of milliseconds a move,
  so speed is not the obstacle; size and the extra runtime are.
- **Licence:** MIT, for the code and the released weights. It fits the
  app's GPL.

**If it is tried later:** fetch its rapid model, convert it to ONNX, and
compare, on a few thousand positions from Lichess games by players rated
600 to 1100, how likely each model finds the move actually played: Maia-2's
"<1100" bucket against Maia-1100 at the temperature the app uses for that
rating. If Maia-2 wins clearly, it belongs as an optional download for
players under 1100 (see [DOWNLOADS.md](DOWNLOADS.md)), not in the base app.

## The CLI

```
coach profile samples/games.pgn --player "Sample Player" --seed 750 --seed-source "chess.com rapid"
coach profile my-games.pgn --side white --save profile.json
coach review samples/club-game.pgn --side white --level 750 --opponent-level 2200
coach maia-games --white 1500 --black 1500 --games 8    # games to calibrate with
```
