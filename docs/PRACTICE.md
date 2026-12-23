# Practice

Practice puts you in a position from a real game, says "your move", and has you
play on against a bot a little stronger than you until something consequential
happens: material changes hands for good, a mate, or the position runs out of
ideas. Then it reviews those moves the way a game review does: a short verdict for each, every move explained in plain
words (the key moment at the top), and the better line to play through. Then
the next position.

The same play-a-stretch-against-the-bot piece is what a lesson's `play_out`
step uses (see [LESSONS.md](LESSONS.md)), so it lives on its own in the core
(`crates/coach-core/src/stretch.rs`) and in Swift (`StretchModel`, `StretchView`).
The sets of positions at the end of each Learn unit play the same stretch
([UNIT_PRACTICE.md](UNIT_PRACTICE.md)).

Positions the player got wrong in their own games come first while any are
due, on a schedule of their own: see [OWN_GAMES.md](OWN_GAMES.md). The rest
of this page is about the bundled ones.

## The positions

`data/practice/positions.json` holds about 430 positions, built into the core
with `include_str!` (`coach_core::practice_pack::bundled()`), so practice works
offline from the first launch. Each one has:

| field | what it is |
|---|---|
| `id` | game id and ply, e.g. `027BGPOv-65` |
| `fen` | the position the player starts from (player to move) |
| `lead_in_fen`, `lead_in` | the position one move earlier and the opponent's move that led here (SAN), so the app can show the move being answered |
| `side`, `phase` | the player's side; opening, middlegame or endgame |
| `band`, `rating` | the game's rating band (400-599 is `400`) and the position's own difficulty as a rating, used to pick |
| `length` | a first guess at how many of the player's moves it takes to settle, from the engine's best line (3 to 7); practice works the real length out as it goes (below) |
| `tier`, `payoff` | `practice.rs`'s difficulty tier and what the best move wins (mate, material, convert, positional) |
| `area` | the skill area it trains (`profile::Focus`), used to favour weak areas |
| `best`, `good_moves`, `pitfall` | the engine's best move, every move as good, and for a pitfall the move played in the game and what it lost |
| `source` | the game on Lichess, `https://lichess.org/{id}#{ply}` |

Ratings run from 400 to about 2100; every level from 450 to 1900 has at least
50 positions in its practice window, across all three phases.

### Source and licence

The games are from the [Lichess open database](https://database.lichess.org/),
which Lichess releases under **CC0** (public domain), so the positions can ship
with this GPL app. The pack uses only the first 80 MB of
`lichess_db_standard_rated_2026-11.pgn.zst` (about 245,000 games; only those
with Lichess's computer evaluations are used). The pack's `source`
field says the same, and each position links to its game.

### Regenerating

You need the release `coach` binary and the networks in `nets/`
(`scripts/fetch-net.sh`, `scripts/fetch-maia.sh`). Keep the download in a
directory of its own: it is untrusted data.

```sh
mkdir -p /tmp/practice-slice && cd /tmp/practice-slice
# The start of one month's file is enough; a cut-off zstd stream is fine.
curl -r 0-79999999 -o slice.pgn.zst \
  https://database.lichess.org/standard/lichess_db_standard_rated_2026-11.pgn.zst
cd -

# 1. Candidates: games with [%eval], players within 200 of each other, blitz
#    or slower, 90 games per 200-point band from 400 to 1999; up to three
#    positions per game (chance, pitfall, convert, edge). Seed 7.
python3 -I scripts/lichess/practice_games.py /tmp/practice-slice/slice.pgn.zst \
  /tmp/practice-slice/candidates.jsonl 90 7

# 2. Score them with the engine (depth 12, 4 lines, one thread: about ten
#    minutes) and pick 18 per band and phase.
cargo build --release -p coach-cli
target/release/coach practice-pack /tmp/practice-slice/candidates.jsonl \
  --out data/practice/positions.json --cache /tmp/practice-slice/scored.jsonl \
  --depth 12 --threads 1 --net nets/nn-1a298aa575a0.nnue
```

The cache keeps every scored candidate, so changing the selection
(`--per-cell`) or how positions are rated reruns in seconds without the
engine. Each candidate is scored with `practice::score_mistake` (pitfalls) or
`practice::score_position` and kept when `practice.rs` says it's worth
practising. The selection takes up to `--per-cell` positions per rating band
and phase, round-robin over kind and tier so no one kind fills a cell, at most
two per game. The output has one position per line so diffs stay readable.

`cargo test -p coach-core practice_pack` checks the pack covers every level.

## Picking

`practice_pack::pick` (FFI `pick_practice_position`) chooses within the
player's practice window from `SkillTracker::practice_window()` (level - 100 to
level + 200):

- **Weak areas first.** An area marked *needs work* weighs 2.5, others less by
  rank. Phases the last few positions didn't cover get a boost.
- **No repeats.** The last 60 positions done are left out (and anything seen
  before is less likely). The history is a small JSON file
  (`PracticeHistory`, last 300 records), saved by the app in Application
  Support as `ChessCoach/practice-history.json`.
- **Difficulty.** *Right for you* uses the window, and the bot plays a little
  above you: your level + `PRACTICE_ABOVE` (50), so an 1100 player meets an
  1150 bot, plus any nudge from recent results against the bot
  (`SkillTracker::challenge()`, docs/BOT.md). *Easier* moves the window down
  200 and the bot to 150 below your level; *Harder* moves the window up 200
  and the bot 150 above *Right for you*. Bots run 400 to 2600.

## The stretch

`stretch::Stretch` plays the lead-in, then alternates the player's moves with
`HumanBot` answers, and reviews each player move with `LiveReview` in the
background while the player thinks. It ends at mate, stalemate or a draw, and
otherwise in one of two ways:

- **Practice (`until_settled`).** The length isn't fixed ahead: there's too
  much variation in what the player and the bot actually play. The position's
  `length` is only the first guess. After each of the bot's moves the stretch
  looks at the position again (one engine line at the review's depth) and
  works it out again, the way review lines settle in
  [JUDGING.md](JUDGING.md):
  - if material has changed hands by `PAYOFF_MATERIAL` (2 pawns) or more
    since the start and the position is calm (no check, the best move isn't
    a capture), it has **settled** (`StretchEnd::Settled`) and goes to the
    review;
  - otherwise, if the engine's line wins material or mates, the length
    becomes the moves played so far plus the player's moves until that
    payoff, plus one to hold on to it;
  - with nothing concrete in the line, the guess stays.

  The length never goes past `SETTLE_CAP` (10 of the player's moves), so a
  quiet position still ends, and the player isn't shown it ("Move 2", no
  total): it can change after every move.
- **A lesson's play-out.** Exactly the step's number of moves, shown as "Move
  2 of 5" with dots. `finish` returns a `StretchReport`:
each player move with its judgement, a short note and its plain-words
explanation (template explainer), the key moment, a headline and summary, the
chances before and after, and whether a lesson goal was met.

### Where it turned

The player's own moves aren't the whole story: a bot's slip can let them back
in, and a mistake of theirs can go unpunished. `coach_core::swings` reads both
from the review, which judges the bot's moves too:

- **Swings** (`StretchReport.swings`). A move by either side that is a mistake
  or worse, costs its side at least 20 points of winning chances, and moves
  the player between ahead (clearly better and up), level and behind (clearly
  worse and down). So a second blunder in a lost position isn't one, and
  neither is a slip nobody could point to on the board. Each has a line for the
  player ("Their reply to your move 3 let you back in") and the chances before
  and after, shown as standing words.
- **Let off** (`StretchMove.let_off`). For the player's mistake, whether the
  bot's next move (or, when there was something to take, any move while the
  punishing line would run) was itself a mistake that gave back at least half
  of what was lost. It covers what `punished_in_game` doesn't: a won game
  nearly let go to a draw, or a quiet slip. When the bot hands back just
  what the player had lost, the two are one swing, the player's; when it hands
  back less or more, both are listed, and the words say whether the player got
  away with it or it only cost them less. A round that ends before the
  punishment could come says nothing either way, and the explanations claim
  "they took advantage" only when something was really lost.

The results list the swings under "Where it turned", each opening on the
board. The bot's slips are explained there by the same explainer as every
other move, told as "they"; the player's own moves keep their explanation in
their own place. When the only swing is the key move, its card says so instead
of a list, and a round where nothing turned has neither. Lesson play-outs and
the sets at the end of a unit show the same results view, so they have it too.

When a practice stretch is reviewed, its moves also count a little toward the
player's rating (`SkillTracker::record_practice`, see [SKILL.md](SKILL.md)):
half a game move each, no result, so practising nudges the level along as the
player gets better without outweighing their games. A lesson's play-out
doesn't count.

The app's `StretchModel` then asks its explainer (Apple's model where there is
one) for the key move first, shows the results, and writes the other moves'
words one by one in the background. Each move shows its template words until
the model's arrive, and keeps them if the model fails the check.

### For a lesson's play-out

A `PlayOut { prompt, fen, lead_in, moves, goal, bot }` maps onto the FFI
`StretchSetup`:

| StretchSetup | from the lesson |
|---|---|
| `fen`, `lead_in`, `moves` | `fen`, `lead_in`, `moves` |
| `bot_level` | `bot`, else the player's `SkillTracker.challenge().level` |
| `goal` | `goal` as `StretchGoal` |
| `teach_topics`, `teach` | the lesson's topics and skill areas, so the bot gives the lesson's ideas chances |
| `seed`, `options` | any seed; `StretchModel.defaultOptions` (depth 12) |

In Swift, `StretchSetup.playOut(step, skill: skill, topics: lesson.topics)`
fills it in, and `LessonPlayOutView(step:skill:topics:done:)` shows it (the
lesson screens use it). By hand:

```swift
let model = StretchModel(setup: setup, service: service) { report in
    // report.goalMet, report.errors, report.blunders, report.moves …
}
StretchView(model: model, prompt: playOut.prompt, continueTitle: "Continue") { next() }
```

`StretchView` shows the board with tap-to-move (legal-move dots, promotion
choice, flipped for Black), the move count ("Move 2 of 5" for a play-out,
just "Move 2" for practice: `StretchModel.showsLength`), and then the results
in place. Practice's `StretchModel(pick:…)` sets `untilSettled`, and its
`target` follows the core's after each of the bot's moves.
