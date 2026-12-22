# Unit practice

Each Learn unit ends with a set of real positions where the unit's ideas come
up. A lesson teaches an idea on one or two hand-picked boards; the set is
where the player meets it again without being told which idea it is, mixed in
with the unit's other ideas and one or two from the unit before, and plays it
out against the bot exactly like [Practice](PRACTICE.md): a bot a little
above their level, the stretch running until the position settles, every move
judged at their level and explained.

Two rules shape the positions:

- **The idea is the point.** Each position is chosen so that the engine's best
  move (or one as good) is the lesson's idea: the fork really wins, the pin
  really holds, the king really has to step in front of the pawn. A position
  where the idea is merely possible doesn't count.
- **Good chess is never marked down.** A move as strong as the idea that
  isn't the idea counts as a good move. The player is told the idea was there
  too, but it isn't a miss.

Some positions bundle two ideas: a tempting move with another lesson's idea
that fails here (a fork that drops the knight when a pin wins), checked by the
engine, with the feedback naming both.

## The positions

`data/unit_practice/positions.json` is built into the core with
`include_str!` (`coach_core::unit_practice::bundled()`), so the sets work
offline. Each position has:

| field | what it is |
|---|---|
| `id` | `p:` and a Lichess puzzle id, `g:` and a game id and ply, or `m:` and a number for a made-up ending |
| `fen` | the position the player starts from (player to move) |
| `lead_in_fen`, `lead_in` | the position one move earlier and the opponent's move that led here, so the app shows the move being answered |
| `side`, `phase`, `rating` | the player's side, the phase, and about where the position is a fair challenge |
| `length` | a first guess at how many of the player's moves it takes (the stretch works the real length out as it goes) |
| `lesson` | the lesson it practises, `unit/lesson` |
| `best`, `good_moves` | the engine's best move and every move as good |
| `idea_moves` | the good moves that show the lesson's idea |
| `idea` | the idea in a sentence, from the board: "Nxe7+ forks the king and the rook." |
| `goal` | `Checkmate` for a mate to finish, `Draw` for a draw to save, else none |
| `trap`, `note` | for a bundled position: the tempting move, the lesson it looks like, the engine's answer and what it loses; and the two ideas side by side |
| `source` | the puzzle or game on Lichess, empty for a made-up ending |

The bundled pack (`data/unit_practice/positions.json`) holds **1,083
positions in 580 KB**, from 39,833 candidates (13,391 puzzles, 24,000 game
positions and 2,442 made-up endings). Every lesson has between 10 and 30;
the plan lessons that real games show less cleanly are the thinnest (trading
when ahead 20, using the extra material 21, what to trade when behind 13, too
little material to mate 10). 459 positions (42%) bundle a trap. Half are
White to move and half Black.

### Where they come from

- **Lichess puzzles** (CC0), picked by theme (fork, pin, skewer, discovered
  attack, back-rank mate, hanging piece, defensive move, equality and so on)
  by `scripts/lichess/unit_candidates.py`. A puzzle's first move is the
  opponent's lead-in.
- **Lichess games** (CC0), for what puzzles don't cover: the opening ideas
  (development, the centre, tempo, gambits, open, closed and counterattacking
  games, from the game's opening name), the middlegame plans (active pieces,
  trades when ahead, open files, weak pawns), and endings where one side is
  behind and holds. One opening position, one middlegame position and up to
  two endgame positions per game.
- **Made-up endings** (`crates/coach-cli/src/unit_pack/synth.rs`) for what
  real games rarely show cleanly: the queen, rook and ladder mates, a queen
  that must not stalemate, king and pawn against king from both sides, the
  wrong bishop, a queen against a pawn on its last step, and rook and pawn
  against rook, and giving a minor piece for their last pawn. Placed at random with a fixed seed and kept only when the
  engine confirms them.

### How a position is checked

`coach unit-pack` (in `crates/coach-cli/src/unit_pack/`) runs every candidate
through Stockfish (depth 14, four lines, capped at 30 million nodes) and keeps it for a lesson only when:

1. the best move, or a move as good, does what the lesson teaches, by a
   detector that reads the board (`detect.rs`): a fork attacks two things
   worth more than it, a pin has something more valuable behind, a back-rank
   mate mates on the back row, a king-and-pawn defence keeps the king in front,
   and so on; and
2. it matters: the best move is clearly better than the rest (a tactic must
   win material or mate, and be at least 12 points of winning chance clear of
   the next move; a draw to save must be the only way to hold), with gates per
   lesson in `matches()`. For the plan lessons (central pawn moves, trading
   when ahead, using the extra material, what to trade when behind) the idea
   may be the second or third of the good moves rather than the very best,
   since several moves are usually about as good there. A mate in one is
   never counted as a fork or pin, and a pin made by taking a piece is
   counted as the capture.

Then it looks for a trap: a move that looks like another idea from this unit
or an earlier one (a fork, a pin, a capture, a check, a stalemate when
winning), plays it, and keeps it when the engine's answer costs at least 20
points of winning chance. At most half a lesson's positions carry a trap, so
the set isn't all trick questions (the safety-check lesson, where the trap is
the point, keeps them all). A move that simply hangs the piece it moved
isn't counted as a tempting idea: the next tempting move is tried instead.

Selection fills each lesson up to 30 positions, scarce lessons first, spread
over 200-point rating bands, no position twice.

### Rebuilding

The bundled pack read the first 60 MB of the puzzle database
(`https://database.lichess.org/lichess_db_puzzle.csv.zst`, up to 600 puzzles a
theme, 13,391 in all) and the first 150 MB of
`https://database.lichess.org/standard/lichess_db_standard_rated_2026-11.pgn.zst`
(30,000 games), the same month as Practice's pack.

```sh
python3 -I scripts/lichess/unit_candidates.py puzzles lichess_db_puzzle.csv.zst /tmp/unit/puzzles.jsonl
python3 -I scripts/lichess/unit_candidates.py games lichess_db_standard_rated_2026-11.pgn.zst /tmp/unit/games.jsonl 30000
# Four processes share the cache; then the pack is built from it.
for i in 0 1 2 3; do
  coach unit-pack --puzzles /tmp/unit/puzzles.jsonl --games /tmp/unit/games.jsonl \
    --cache /tmp/unit/cache --shard $i/4 --net nets/ &
done; wait
coach unit-pack --puzzles /tmp/unit/puzzles.jsonl --games /tmp/unit/games.jsonl \
  --cache /tmp/unit/cache --offline
```

The same seed and data give the same pack.

## The set

`unit_practice::pick_set` picks 8 positions for a unit at the player's level:

- from the player's window, weighted toward positions a little above them;
- mixed over the unit's lessons, never the same lesson twice in a row;
- one or two from the unit before, so earlier ideas keep coming back;
- lessons due for review first, then lessons not tried yet;
- at least one bundled position with a trap when the unit has one;
- a missed position back once its time has come, and nothing played in the
  last three days otherwise.

Each position is played with the stretch from Practice (`StretchSetup` with
`until_settled`), the bot at the player's challenge level, the moves judged at
their level, and the lesson's topics passed on so the bot's slips leave
chances in them. A mate to finish is played for its length instead.

## Found, missed and mastered

The player's first move decides how the position counts
(`unit_practice::outcome`):

| outcome | when | what they see |
|---|---|---|
| Found it | the move is one of the lesson's idea moves | the idea, and the lesson's name |
| Strong move | a move judged good or better that isn't the idea | that it's a good move too, and the idea that was also there |
| Tempting, but no | the trap move | both ideas: why the tempting one fails and what works |
| Missed | anything else | the idea, and that the position comes back |

Each lesson has a review box (simple spaced repetition): found moves it up
(due again after 1, 3, 7, 16, 35 days), missed or trapped sends it back to the
start, due in the next set. A missed position itself comes back after about a
day. A lesson counts as **mastered** once its idea has been found in 3
different positions, the last two tries both found. Strong moves that aren't
the idea don't count either way.

The record is `UnitProgress` (JSON in Application Support,
`unit-practice.json`, through `UnitPracticeStore`).

## In the app

- Every unit card on the Learn path ends with **Practice this unit**, with
  how many lessons are mastered and how many positions wait for review.
- The end screen of the lesson that finishes a unit (every other lesson in
  it is done) says so and offers the set first, the next lesson second. The
  unit's last lesson taken on its own doesn't: the unit isn't done.
- A lesson being done (Learn's progress) and its idea being found here are
  two records. The start card is about the second, and says "Lesson done ·
  not practiced yet" where only the first is true.
- `UnitPracticeScreen`: the start card with the unit's lessons, then each
  position on the board ("Position 3 of 8"), the idea card over the move
  review when it's done, and a summary with each lesson's standing and
  **Another set**.
