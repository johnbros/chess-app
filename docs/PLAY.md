# Playing the bot, the game list and chess.com import

The apps' Play and Games screens. Everything here works offline except
importing from chess.com, which uses the network only when the player taps
Import.

## Playing a game

The player picks White, Black or Random, and the bot's level: "Matched to
you" (the level `SkillTracker::challenge()` picks, see [SKILL.md](SKILL.md))
or a level from 400 to 1900. The bot is the human-like bot of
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

## Saving and resuming

Code: `coach_core::play`, `coach_core::games`, `coach_ffi::play`.

The game is saved after every move, the bot's included, and after each
position the review analyses. A save holds:

- the moves (UCI), the side the player has, the bot's level and the start
  position (`PlayRecord`);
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
- The bot's levels run from 400 to 1900, in steps of 100.
- Imported games count toward the skill profile when first reviewed, without
  the opponent's chess.com rating (it could be passed as the opponent's
  rating).
- Two months of chess.com games per import.
