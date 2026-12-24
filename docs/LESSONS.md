# Lesson format

Lessons for the Learn path live in `lessons/`, one TOML file per unit of the
curriculum in [CURRICULUM.md](CURRICULUM.md). The core reads them
(`coach_core::lesson`), the checker validates them against the engine before
they ship, and the apps show them and grade the player's moves with
`lesson::grade`.

## A unit

```toml
format = 1                 # format version; the core rejects others
id = "blunder-check"       # stable id, used in progress tracking
number = 1                 # place in the path
title = "Blunder check"
summary = "One or two sentences for the unit's card."
level = [400, 1200]        # rating range it is written for

[[lesson]]
id = "their-move"          # unique in the unit; full id is unit/lesson
title = "What does their move do?"
key_idea = "The one sentence to remember."
topics = ["threats"]       # tags from the fixed vocabulary below

[[lesson.step]]
kind = "explain"
# ...
```

Every lesson needs at least one `explain` step and at least one position for
the player to move in: `your_move`, or `read_move` in a lesson about notation.
Two or more is better; the checker warns on one.

## Naming moves

The app shows a lesson in plain words unless the player turned "Show chess
notation" on, so everything a player reads must work both ways. Write it in
plain words, and where a text names a move, give both:

```toml
feedback = "{Nxf7|Taking on f7 with the knight} forks the queen and rook."
```

Inside the braces the notation comes first, then the plain words. Either side
may be empty (`{ with check|}`). With the switch off the player reads "Taking
on f7 with the knight forks the queen and rook." Naming a square is plain
words ("your queen was guarding g2"); naming a move by its square is not
("after d5"), since that only reads as a move to someone who knows notation.

This works in every step's text: `text`, `note`, `prompt`, `hint` and
`feedback`. Titles, the unit's summary and `key_idea` are shown the same
either way, so they never name a move in notation. A lesson with the
`notation` topic is about the notation itself and is left alone. Moves the
app plays (`san`, `lead_in`, `move`) are always written in notation, and
nobody sees them.

The structure check, and so the build's tests, fail on a move in notation in
any plain text (`words::moves_in_notation`). It can't catch every pawn move
named by its square ("your d5 opens the center"), so read a new lesson once
with `coach lessons show`, which prints the plain words.

## Steps

### explain

Text, optionally with a board.

| Field | Required | Meaning |
| --- | --- | --- |
| `text` | yes | The explanation, a short paragraph. |
| `fen` | no | A board to show beside it. |
| `highlight` | no | Squares to mark, e.g. `["e5"]`. |
| `arrows` | no | Arrows as from-to pairs, e.g. `["f3e5"]`. |

### example

A short line played on the board, with a note on any move.

```toml
[[lesson.step]]
kind = "example"
text = "What to watch for."
fen = "..."
[[lesson.step.move]]
san = "Ng5"
note = "The knight and bishop both aim at f7."
```

### your_move

"How would you move here?" The player moves, then gets feedback. This is
the core of every lesson.

| Field | Required | Meaning |
| --- | --- | --- |
| `prompt` | yes | The question, e.g. "Black just played a6. How do you answer?" |
| `fen` | yes | The position before `lead_in`. |
| `lead_in` | no | Moves animated before it's the player's turn, usually the opponent's last move, in SAN. |
| `hint` | no | Shown on request before the player moves. |
| `accept_loss` | no | How much winning chance (0 to 0.30) an accepted move may lose. Default 0.10, the edge of a "good" move. |
| `mate_slack` | no | For positions with a forced mate: an accepted move must keep a mate at most this many moves slower than the fastest (0 to 10). |
| `answer` | yes | Accepted moves, best first, each with `move` (SAN) and `feedback`. |
| `wrong` | no | Tempting moves that go wrong, each with `move`, `feedback` and optionally `miss`. |

`miss` names the kind of mistake the feedback describes: `allowed_mate`,
`hung_piece`, `ignored_threat`, `allowed_tactic`, `missed_mate`,
`missed_tactic` or `positional`. When it is set, the engine's facts must
find the same kind, so the words and the analysis can't drift apart. Leave
it out when the facts describe the move differently from how the lesson
wants to teach it.

A move the player makes that isn't listed still gets graded: accepted if it
loses no more than `accept_loss`, with feedback generated from the engine
facts the same way game review explains a move.

`mate_slack` is for the endgame lessons. In a won position every move that
keeps the win loses no winning chance, so `accept_loss` alone can't tell a
quick mate from a slow one. With `mate_slack = 2`, a move is accepted only if
it keeps a forced mate no more than two moves longer than the fastest, and a
listed wrong move may be one that still wins but too slowly (it then has no
`miss`, since nothing was lost but time).

The checker searches these positions at least 22 ply deep, whatever
`--depth` says, because a shallow search gets mate lengths wrong by a move or
two. It also clears the engine's hash before each move, since a hash left
over from other moves makes mates look longer. A `play_out` with goal
`checkmate` gets the same deeper search. Keep these positions within about
six moves of mate, so that search sees the whole mate. Feedback that says how
slow a wrong move is should round ("about seven moves"), since long mates are
where engines disagree most.

### play_out

Play a few moves against the bot from a position, then review them.

| Field | Required | Meaning |
| --- | --- | --- |
| `prompt` | yes | What to do. |
| `fen` | yes | Start position (before `lead_in`). |
| `lead_in` | no | Moves animated first. |
| `moves` | yes | How many of the player's moves before the review. |
| `goal` | yes | `checkmate`, `win_material`, `convert`, `keep_advantage` or `draw`. |
| `bot` | no | Rough bot strength as a rating. |

### read_move

"Play the move written here." The move is given in chess notation and the
player finds it on the board. There is one right move, the one written, so no
engine is involved: any other move is met with what was misread ("The R is the
rook.", "Right square, but the other rook. You want the one on f1.").

| Field | Required | Meaning |
| --- | --- | --- |
| `prompt` | yes | What to notice, e.g. "Both rooks can go to d1." |
| `fen` | yes | The position before `lead_in`. |
| `lead_in` | no | Moves animated first. |
| `move` | yes | The move to read, written in full: `Rxe8+`, not `Rxe8`. The checker insists, since the writing is the lesson. |
| `hint` | no | Shown on request before the player moves. |
| `feedback` | yes | Shown once they play it. |

## Topics

The tag vocabulary covers the whole curriculum; a tag outside it is a format
error.

- Unit 1: `threats`, `hanging_pieces`, `piece_values`, `counting`,
  `forcing_moves`, `safety_check`
- Unit 2: `center`, `development`, `king_safety`, `tempo`, `gambits`,
  `opening_traps`, `open_games`, `closed_games`, `counterattack`
- Unit 3: `fork`, `pin`, `skewer`, `discovered_attack`,
  `removing_the_defender`, `overloading`, `back_rank`
- Unit 4: `piece_activity`, `trades`, `open_files`, `pawn_structure`,
  `king_attack`
- Unit 5: `basic_mates`, `ladder_mate`, `stalemate`, `conversion`,
  `opposition`, `passed_pawns`
- Unit 6: `perpetual_check`, `insufficient_material`, `drawn_endings`,
  `rook_endgames`, `fortress`
- Extras: `notation`

## The checker

```sh
coach lessons check lessons/                 # structure + engine, depth 18
coach lessons check lessons/ --no-engine     # structure only, instant
coach lessons check lessons/extras/          # the optional lessons
coach lessons check lessons/ -v              # every move with its loss and line
coach lessons show lessons/01-blunder-check.toml --lesson their-move
coach lessons show lessons/01-blunder-check.toml --notation   # with notation on
```

Structure checks: legal FENs, lead-ins and example moves; valid squares;
no duplicate or illegal listed moves; no empty feedback; no moves in notation
in the plain words.

Engine checks, for every `your_move`:

- each answer loses no more than `accept_loss` against the engine's best
  move;
- each wrong move loses at least 0.10 (an inaccuracy or worse);
- a declared `miss` matches the engine's facts;
- with `mate_slack`, the position has a forced mate, every answer keeps one
  within the slack, and each wrong move either loses winning chance or mates
  too slowly;
- the engine's best move is listed, or the best listed answer is within
  0.03 of it, so a lesson never teaches a second-best move.

Warnings (they don't fail the check): a good move that isn't listed, which
will get generated feedback, and positions where five or more moves are all
fine, which may not test the idea.

For every `play_out`, the checker confirms the start position offers the
goal: a forced mate within the stretch for `checkmate`, a material gain the
engine's line reaches within the stretch for `win_material`, a won position
for `convert`, a winning chance of at least 0.60 for `keep_advantage`, and an
evaluation within 0.80 pawns of equal for `draw`.

Run it with the built-in engine, or with any UCI engine through `--uci`.
CI runs it on every change at a lower depth.

## In the app

The lesson files are compiled into the core (`coach_core::learn::units`,
`include_str!`), so every platform has them with no files to ship or find,
and they are parsed once. A test makes sure every built-in unit parses and
passes the structure checks. The apps get them through `coach-ffi`
(`crates/coach-ffi/src/learn.rs`): `learnUnits()` and `learnLesson(id:)`
return the units (title, summary, level, skill area) and lessons (full id
`unit/lesson`, title, key idea, topics, steps), with each step kind mirrored
field for field. A your-move or play-out step also carries `playFen`, the
position after its lead-in.

**Extras.** `lessons/extras/` holds optional lessons, in a unit file whose
`number` is 0. They are compiled in too (`learn::extras()`, `learnExtras()`),
but they are never in `learnUnits()`, the path, "x of 38 lessons done", a
unit's count or its practice set, and leaving one halfway doesn't change the
suggested lesson. The Learn screen shows each as one row under the suggested
lesson, and moves it below the path once it's finished. The first is "Read
chess notation", which ends by offering the app's "Show chess notation"
switch (`NotationOffer`); left alone, reviews and practice keep to plain
words.

**Plain words or notation.** A step's text crosses to the apps as
`LessonText`, with both the `plain` words and the `notation`; the lesson
screens show `shown(notation:)` with the player's "Show chess notation"
switch, the same one reviews and practice use.

**Reading a move.** `readLessonMove(step:played:)` compares the player's move
with a `read_move` step's. `ReadMoveModel` and `ReadMoveView` show it.

**Grading.** `judgeLessonMove(engine:step:played:options:)` judges the
player's move with the engine and grades it with `lesson::grade`: a listed
answer or wrong move gets the lesson's own feedback, anything else is
accepted when it loses no more than `accept_loss` (and, with `mate_slack`,
keeps the mate quick) and is explained from the engine's facts like a
review. Positions with `mate_slack` are searched at least
`MATE_CHECK_DEPTH` deep from a clear hash, as the checker does, because
mate lengths are what they grade on. `gradeLessonMove` grades a judgement
that is already made.

**Unit practice.** The last lesson of a unit (or the last one left) offers
the unit's set of practice positions on its end screen, and every unit card
ends with a "Practice this unit" row ([UNIT_PRACTICE.md](UNIT_PRACTICE.md)).

**The path.** `learn::path` orders the units for the player from their
skill profile (`learnPath(summary:progress:)` in Swift, with
`SkillTracker.summary()`). It orders the path and never narrows it: every
unit and lesson is in it.

1. Units at the player's level come first, then units below it (for
   review), then units above it (for later), with the same thresholds as
   `profile::lesson_plan`: 100 points either side of the unit's `level`.
   With no reviewed game and no rating given, every unit is at their level.
2. Among units at the same fit, those whose skill area the profile says
   needs work come first, weakest first; areas that are a strength come
   last; the rest keep the curriculum's order, so the blunder check leads
   for anyone whose games don't point elsewhere.
3. Each unit's lessons stay in their written order, since they build on
   each other.

The suggested lesson is the one the player left halfway (most recently
touched), else the first unfinished lesson on the path, with a one-line
reason: "Suggested because your games show pieces left hanging and threats
slipping past", "Suggested because most games at your level are decided by
a piece left hanging" (blunder check, under 1200), "Next in tactics", "Pick
up where you left off: step 3 of 7", and so on (`learn::reason`).

**Progress.** `learn::Progress` records, per lesson, the step to reopen it
at, the steps done, whether it was finished, and when it was last touched.
It is JSON with a version (`LearnProgress.toJson()`); records for lessons a
build doesn't have are kept. The Swift `LearnProgressStore` saves it to
Application Support/ChessCoach/learn-progress.json, written atomically, and
moves an unreadable file aside rather than overwrite it. Opening a lesson
saves nothing; going on from a step marks it done (going back records the
step); reaching the end marks the lesson finished, and a finished lesson
opens from the top again.

**Screens** (`apple/ChessCoachKit`). `LearnModel` holds the path, progress
and the suggestion; `LessonModel` steps through one lesson and saves as it
goes; `LessonMoveModel` is a lesson's your-move loop (the lead-in played in,
a hint on request, a choice of piece on promotion, the verdict, the line
that follows, "Try again", "Show me a good move"). `LearnScreen` shows the
suggested lesson with its reason, the player's level, and the units in path
order with their progress; `LessonScreen` shows one step at a time with a
progress bar and ends with the key idea and the next lesson. Play-out steps
are played against the bot with `LessonPlayOutView` (Practice's stretch:
"play a few moves, then review"), which `LearnScreen(model:)` and
`LessonScreen(model:)` use; an app can pass its own screen as `playOut:`.
The player can skip the step either way. Lessons run on the app's shared
engine (`SharedCoach`).
