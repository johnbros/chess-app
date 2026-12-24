# Playing the bot, the game list and chess.com import

The apps' Play and Games screens. Everything here works offline except
importing from chess.com, which uses the network only when the player taps
Import.

## Playing a game

The player picks White, Black or Random, and the bot's level: "Matched to
you" (the level `SkillTracker::challenge()` picks, see [SKILL.md](SKILL.md))
or a level from 400 to 2600. The bot is the human-like bot of
[BOT.md](BOT.md), steered toward the player's teaching areas.

While the player thinks, the review runs underneath (`LiveReview`): each
position is analysed while the engine is idle, so when the game ends only
the key moments need a deeper look and the review opens straight away.

The game ends in Rust (`coach_core::play::detect_end`): checkmate,
stalemate, threefold repetition, the fifty-move rule, not enough pieces to
checkmate, or resigning. Repetition and fifty moves end the game as a draw
at once; there is no claim to make.

A finished game counts toward the skill profile (as a game against the bot,
the bot's level as the opponent's rating) once its review is done.

## Hints

Code: `coach_core::hint`, `coach_ffi::hint`, `PlayGame.hint`, `PlayModel`.

On the player's turn the Hint button, next to Resign, tells them what the
bot is trying to do. It never tells them what to play: finding the move is
the point. Two taps:

1. A sentence about the threat: "Your queen is in danger: their knight can
   take it, and your queen is worth more.", "Careful: they're threatening
   checkmate next move with their queen.", or "Nothing's threatened right
   now. Think about what you want to improve." In check, it says so.
2. "Show where": a second sentence naming the pieces involved ("Look at
   your pawn and their knight."), and those squares marked on the board.

The hint goes once the player moves.

**Finding the threat.** The position is turned round as if the bot were to
move now (a null move). Its likely moves come from Maia at the bot's level
(the top five with at least a 2% chance), plus any move that takes one of the
player's pieces in danger and any checkmate in one, eight at most, and then
the engine's own top three, so a threat Maia wouldn't expect is still found.
Those extra ones only count when they land within five plies and the engine
agrees they pay (as under the second look). Without Maia,
it is the engine's top three alone. Each is checked with a shallow search
(depth 10) of the position after it: a threat is worth a second look when it
mates, wins a pawn or more along the search's line, raises the bot's chances to
win by a quarter, or is a trade that leaves the bot a pawn's worth better off.
So is one that takes a piece nothing protects, or wins
material by the line's first calm point, and the engine agrees it gains the
bot at least 0.6 of a pawn: a long engine line often wins such a pawn back
many moves later, which is no help to the player who left it there. (Not when
the player takes as much back at once, and not for a pawn in a game that is
already decided.) A move that gets the bot checkmated is never a threat. The
likeliest threat counts most, with checkmate weighed above
winning a piece, and winning a piece above a pawn.

**The second look.** A shallow line can stop halfway through a trade, or win
something only because the player answers badly, and a warning about nothing
teaches bad habits. So the threat the hint is about to name is searched again
(depth 12, along with the position itself), and it has to hold up. It still

- mates, or
- raises the bot's chances by a quarter, or is a trade that leaves the bot a
  pawn's worth better off, or
- wins material, *and* the engine agrees the bot is better off for it: by 0.6 of
  a pawn for each pawn it wins, up to three. In a game already decided (five
  pawns either way) the score hardly moves, so there a capture or a new queen
  only has to keep what it wins, and anything slower has to gain 0.6 of a pawn.

If it falls away, the next threat gets the second look, up to four (the last of
them the one the engine rates highest among the rest), so dropping a false one
doesn't hide a real one behind "Nothing's threatened". Checkmate next move
always comes first. The hint's words come from the deeper line.

A piece the player's best move would take isn't a strong move when it gets away
or trades itself off: that is the player's chance, not a threat, and naming the
piece would point at it. Queens coming off is only a trade. And a strong move is
never said to "win" a piece, since what it takes comes back.

What is left is one of four kinds: checkmate, a fork (one piece attacking two),
winning material, or a strong move (including those trades). The search runs on
the engine's queue, off the main thread, between the review's searches.

**Measuring it.** `cargo run --release -p coach-cli --example hint_check`
asks for hints through a file of games and checks each against a fresh engine
at depth 16; `scripts/lichess/hint_tally.py` counts the warnings that don't
hold up, the real threats that go unmentioned, and what a hint costs. Run it
before and after changing how threats are found.

**Let in by the player's own move.** `HintRequest.opened` is set when the
player's last move is why the threat is there: the piece that moved was the
only one protecting the piece in danger, or it stood between that piece and
its attacker. The second tap then says so: "their queen can take it, and
nothing protects it since your bishop moved", or "now that your knight is
out of the way". It is read off the board before and after that move, so a
guard that the bot captured isn't said to have moved.

**Never the player's own chance.** A strong move of the bot's is described only
by what it does to the player. When its point is to stop something of the
player's (a fork, a checkmate, a pawn about to queen), the hint just says that
a strong move is coming: naming what it stops would give the move away.

**Never the move.** The player's best move (from the engine, in the real
position) goes along with the request only so the hint can be checked
against it. `check_hint` turns down any words with notation, numbers, the
best move, its square, or the best move in the words the app would use
for it, advice such as "you should" or "the best move", checkmate when
there isn't one, or a piece that isn't involved. The second tap's squares
never include the square the best move goes to. The templates pass the
check; with Apple's on-device model (`AppleHintWriter`) the model writes the
first sentence from `hint_prompt`, which holds the threat and never the best
move, and the template's sentence is shown if the check finds anything. The
second sentence and the squares always come from the templates.

**Counting.** Hints are counted per move: asking on a move counts once
however many taps (the second tap is kept as a mark on that move). The count
is saved with the game, so it survives closing the app and resuming, and
the finished game shows "2 hints used" on the result card and at the top of
the saved game. How hints touch the level is in [SKILL.md](SKILL.md#hints).

## Saving and resuming

Code: `coach_core::play`, `coach_core::games`, `coach_ffi::play`.

The game is saved after every move, the bot's included, and after each
position the review analyses. A save holds:

- the moves (UCI), the side the player has, the bot's level, the start
  position and the moves the player asked for a hint on (`PlayRecord`);
- the bot's own state (`HumanBot`), so it carries on with the same plan;
- the review's options and every analysis done so far (`LiveProgress`), so
  resuming doesn't analyse the game again.

There is at most one unfinished game. Starting a new one when one is
unfinished asks first, then ends the old one as resigned (a loss) and keeps
it in the list to review. "Resume your game" puts the board, the bot and
the review back as they were.

## The game store

One folder (`Application Support/ChessCoach/games` in the apps), one file
per game:

- `<id>.game.json`: the game (`SavedGame`, `format: 1`): its PGN, the
  player's side, the opponent, the result and how it ended, the dates, and
  for a game in play the saved play state above.
- `<id>.review.json`: the finished review, once made, so opening the game
  again shows it at once.

Writes are atomic: a temporary file in the same folder (named for that
one write: process, counter and a random part), flushed to disk, then
renamed over the old one, so a crash leaves the old file or the new one,
never half of either. A change that reads a file and writes it back (a
move saved, the review kept, the "recorded" mark) holds the folder's lock,
one per folder however many times it's opened, so two never undo each
other. A game deleted from the list stays deleted: a bot move finishing
afterwards doesn't write it back. Unreadable files are skipped, not fatal.
Ids are letters, digits, `-` and `_` only.

The list keeps the newest 100 finished games against the bot and, counted
apart, the newest 100 imported games; older ones are deleted when a game
ends or games are imported. Imports never push out games against the bot.
The unfinished game is never deleted this way, nor a game whose recording
into the skill profile is under way.

A game counts toward the skill profile once: before recording it, a screen
claims it (`GameLibrary.claim_recording`), which marks it recorded under the
lock; a second screen's claim then says no. A recording that fails takes
the mark off again (`finish_recording`), so it's tried the next time the
game is opened.

## Importing from chess.com

The player types their chess.com username. The app asks chess.com's public
API (`https://api.chess.com/pub/player/<name>/games/archives`) for the list
of months, then the newest two months' games, and nothing else. The request
carries a generic User-Agent, `OfflineChessCoach/0.1 (open source)`. The
username is remembered on the device for next time.

Rust parses the replies (`coach_core::chesscom`; tests use hand-written
fixtures in the shape chess.com documents). The player's side comes from
the username, compared without case. Games are kept by their chess.com
address, so importing again adds only new games. Both months are imported
together, and a new game older than the newest 100 imports isn't added at
all (so it isn't added, deleted and counted again on every import); "Added
N games" counts only new games that stay. Variants (Chess960 and
the like) are left out. An imported game is reviewed the first time it's
opened, and then counts toward the skill profile.

Errors in plain words: "No chess.com player called …", "No internet
connection", and "chess.com didn't answer".

## Choices to revisit

- Ending an unfinished game by starting a new one counts as a loss.
- Draws by repetition and fifty moves are automatic.
- The bot's levels run from 400 to 2600, in steps of 100.
- Imported games count toward the skill profile when first reviewed, without
  the opponent's chess.com rating (it could be passed as the opponent's
  rating).
- Two months of chess.com games per import.
- A hint counts once a move, whatever the taps; a hint on the bot's move
  isn't offered.
- The threat search is a null move, from the position the player's last move
  left, so it sees what that move let in. It can't see zugzwang-like
  positions, where passing helps the bot, and it gives no hint while the
  player is in check. Threats that take the bot several quiet moves to set
  up are left out on purpose.
