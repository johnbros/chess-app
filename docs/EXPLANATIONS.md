# Explanations: one request, swappable explainers

The coach never lets a language model do chess. The engine and the fact layer
work out what happened; an explainer only puts that into words.

## The request

`coach_core::ExplainRequest` (schema version 4, in `crates/coach-core/src/explain.rs`)
holds everything an explainer may say, and nothing else:

- **The moment:** the position before the move, the move played, the better
  move when there was one, the verdict, the drop in winning chances, and the
  moment's kind (`blunder`, `mistake`, `slip`, `great_find`, `close_choice`,
  `good_move`).
- **Full move sequences:** the engine's line after the move played (what
  happens next) and after the better move, as notation and as one plain
  sentence per move ("They take your knight with their pawn.").
- **What each line comes to:** both lines are followed until something
  concrete settles (see [JUDGING.md](JUDGING.md)), with the pieces won and
  lost along the way (`played_story`, `best_story`) and how much the move
  gave away compared with the better one (`stake`, in pawns).
- **How players at the reader's level play it:** from Maia, how often they'd
  find the better move, how often the opponent takes advantage of a mistake,
  and the line they'd most likely play (`human`); plus what actually
  happened next in the game (`game_next`, `punished_in_game`).
- **Engine facts:** a hung piece, an allowed fork or checkmate, material that
  changes hands along a line, an only move, why the tempting alternative
  fails, and so on.
- **Ideas:** what each move is for, read off the board and the engine's reply
  (`MoveIdea`: castle, develop a piece, take back, trade, give up material,
  win a piece, stop a checkmate threat, get a piece out of danger, and more).
  Quiet moves, the ones that take and threaten nothing, have ideas of their
  own; see [below](#quiet-moves).
- **Candidates:** the engine's top moves before the move, each with its line,
  winning chances and idea. Two good moves with different ideas are a choice
  of plan, not right and wrong.
- **Who is reading:** `player` is the side the reader played. When the move is
  their opponent's, the words say "they" and "their knight". Left empty, the
  person who made the move is "you". An opponent's good move is explained as
  theirs and good: why it works and what it leaves the reader to deal with,
  not as a mistake the reader made.
- **Level:** `player_level`, the reader's rating (the app is for 400 to 1600),
  from their skill profile ([SKILL.md](SKILL.md)), and `detail`, how much to
  spell out: `full` under 1000 (the moves walked through when the text doesn't
  already send them to the board), `standard`, or `brief` from 1600 (no habit
  tip). The punishing replies are judged at the opponent's level, so "stronger
  opponents almost always spot it" against a strong bot.

### Quiet moves

"A better move was to move your rook" teaches nothing. When no louder idea
fits, `quiet_idea` in `ideas.rs` looks for what the move changes on the board,
in this order of interest: it threatens checkmate, stops a fork, uncovers an
attack, pins or unpins a piece, gets a pawn out of danger, protects something
that was in danger, offers or avoids a trade, stops or helps a pawn on its way to
queening, gets the king away from checks or gives it a way out, puts a rook on
an open file, puts pressure on a piece, lets another piece out, keeps a piece
off a square, or gives the piece more squares. Each is checked on the board
before and after the move, and one that doesn't hold isn't said. Only when
none holds is the idea `Improve`, and then the words just name the move. In
100 beginner games from Lichess, better moves left with only `Improve` fell
from 446 to 123 of about 1,420.

Quiet ideas explain the move being asked about. In the steps of a line they are left
out, so a line of moves doesn't fill up with small reasons. The one exception
is the reply to a mistake: a slip that loses nothing says what it lets the
other side do, "It lets them go after your knight with their pawn", but only
when the better move wouldn't have allowed the same. When the better move's
point is that nothing falls, it says so: "and then nothing is lost".

A sound pawn sacrifice ([JUDGING.md](JUDGING.md#pawns-given-up-for-something))
is told as one: "They can win a pawn after this, but it's worth it: your pawns
hold the middle of the board", or "but your position stays about equal" when
nothing on the board shows what they got and the balance really didn't move.
It isn't said when the pawn only gives back one they had won.

The request is not shaped as training data. It is shaped so a pretrained model
already on the device can word it: with the full sequence and the facts in
front of it, a chess move is usually easy to explain.

## Explainers

Every explainer takes the same request, so they can be swapped and compared.
The same choice exists on every platform the apps will run on: iPhone and Mac
first, then Windows, Linux and Android.

1. **Templates** (`TemplateExplainer`, in the core). Fixed plain-word
   sentences for each kind of moment, plus a short habit tip ("Before you let
   go of a piece, ask: can they take it, and what protects it?"). Always
   there, fully offline, on every device. The fallback for everything else.
2. **Apple's on-device model** (`AppleExplainer`, Swift, Foundation Models).
   On iPhones and Macs with Apple Intelligence. It writes the explanation
   itself from the full move sequences and the engine's facts, the way a coach
   would talk you through the moves.
3. **A small open pretrained model, later.** Downloaded to the device, for
   phones and computers without an on-device model of their own (older
   iPhones, Windows, Linux, Android). Its explanations are less proven than
   the other two, and the app must say so wherever it is used, for example
   "This explanation comes from a smaller model, and may be less reliable."

All of these are pretrained models. We don't train or fine-tune our own. That
is only a possible experiment for later, once there are real explanations to
compare against.

## Which moves get explained

- **Practice:** every move the player makes in a stretch. The core writes
  template words for each one (`StretchMove.explanation`); the app asks the
  explainer for the key move first, then the rest in order, and shows each
  as it arrives. The template stays as the fallback for each move.
- **Game review:** the key moments are explained as soon as the review
  finishes. "Watch the whole game" plays the game with the board fixed at
  the top, stops at each key moment (whose words are already there), and has
  buttons to jump between key moments. "Explain this move" works on any move,
  either side's, a key moment or not, so a good reply by the opponent can be
  explained even when the player was the other side. Its words are a short
  summary. On a mistake, "See how a better move plays out" (or the Your game /
  Better move switch above the board, as in practice) turns the same board to
  the better move, each move with its own words under the board, and Your
  game goes back to the same spot. Good and best moves get no better move. Those words are written only when asked, so a long game
  costs nothing until the player is curious, and they are rewritten with the
  others when the player changes side or turns notation on.

## How a model explainer works

The core builds the whole prompt, so every platform sends the same thing:

- `model_prompt(request)` returns the instructions (two or three short
  sentences that lead with the reason, plain words, no notation, no numbers, nothing the
  moves and facts don't support, who "you" is, the reader's level), the
  prompt for this moment, and the template draft.
- When there was a better move, the words say why the move played falls
  short and what it costs, then name the better move and why it works. They
  don't walk through the moves: the board does, a move at a time, each with
  its own words (`narrate_line`: the move, its point, like "going after their
  queen", and after a capture where the material stands). What is won or
  lost is said only from each line's "How it ends up", once. When the move
  was good or best, no other line is sent at all, so the words stay on the
  move the player can see. The proof is the moves themselves: the model is told never
  to mention an engine, a computer or analysis, and never to guess what the
  player was thinking or trying to do.
- The better move is followed with the replies a player at the reader's level
  would most likely make (`HumanView.best_likely_line`, from Maia), not only
  the engine's perfect defence, so the line shows how it would really go. When
  the likely replies give away more than the strongest ones, the prompt adds
  what the strongest replies would still leave. The app's "See how a better
  move plays out" steps through the same line on the board.
- The prompt is everything the model needs, already in words: what kind of
  moment it is ("Your move was a blunder"), how the position changed
  ("slightly better before the move and is losing after it"), what happens
  after the move played and, for a mistake, after the better move, move by
  move, with whose move each is and its idea ("Their move: They move their
  knight. The idea: to go after your queen with their knight."), how
  each line ends up ("You win a bishop, after trading queens."), what the two
  moves are for, and the other facts about the position as sentences.
- The model does not see the template draft, so it doesn't just reword it.
  The draft is kept for when the model is missing or its answer fails the
  check, and the habit tip always comes from the templates. When a better
  move wins something in a short line, the template draft says what it comes
  to ("A better move was to take their queen with your pawn. Played out, you
  win a bishop, after trading queens.").
- `check_model(request, text)` holds a model's answer to more than
  `check_plain`: at most four sentences (three when brief) and 75 words, and
  what is won or lost said at most twice, and an opponent's move never told
  as the player's own ("you made", "your move"). The template drafts may run
  longer.
- `check_plain(request, text)` reads the model's answer and lists problems:
  move notation ("Rxg2+", "exd5"; a plain square like "g2" is fine), engine
  symbols or percentages, numbers the facts don't give, checkmate no line
  has, pieces that none of the moves use, take or guard, any mention of an
  engine, a computer or analysis, and guesses at what the player was thinking
  or hoping. The prompt's own sentences are written to pass this check, so a
  model that only repeats what it is told passes too.
- `check_model_answer(request, text)` sorts those problems into `wrong`
  (something the moves don't back: a checkmate, piece or number, a good move
  called a mistake, the opponent's move told as the player's) and `style`
  (how it reads). The Apple explainer shows an answer with only style
  problems as it is. A wrong one gets the model asked again in the same
  conversation, with the problem named, up to three answers in all; only then
  does the template draft show. Model errors are retried where that can help
  (busy, a refused turn). Every answer, retry and fallback, with the reason,
  is counted on the device (`ModelStats`) and shown in the settings menu
  under "On-device model"; debug builds also label each explanation with who
  wrote it. Nothing is sent anywhere.
- A won game let go to a draw (a perpetual check, a repetition or a
  stalemate in the line after the move) is told as that: what the move
  stopped guarding and the reply that goes after it, how the draw comes, and
  what the better move keeps. The prompt gets the same under "What decides
  it".

Through `coach-ffi` these are `modelPrompt`, `checkExplanation`,
`templateExplanation` and `explainRequest(judgement:playerLevel:player:)`.

## Trying it

```sh
cargo run --release -p coach-cli -- review samples/club-game.pgn --you black
```

`--you` says which side you played. Each key moment prints the idea of the
move played and of the better move, the coach's words, and the tip. If the
checker finds a problem in the words, it is printed after them.

`--explain 11,12...` explains moves that aren't key moments too, like the
app's "Explain this move": "11" is White's 11th move, "12..." Black's.

`--model-prompt` also prints what a model explainer is given for each
explained moment, so you can paste it into a model by hand. Any line of the
prompt that the checker wouldn't accept is flagged under it.
