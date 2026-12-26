# Explanations: one request, swappable explainers

The coach never lets a language model do chess. The engine and the fact layer
work out what happened; an explainer only puts that into words.

## The request

`coach_core::ExplainRequest` (schema version 6, in `crates/coach-core/src/explain.rs`)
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
  spell out: `full` under 1000 (the simplest words), `standard`, or `brief` from 1600 (no habit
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

The request is not shaped as training data. It holds everything known about
the move; a pretrained model already on the device is given only the part that
explains it (see [below](#how-a-model-explainer-works)).

## Explainers

Every explainer takes the same request, so they can be swapped and compared.
The same choice exists on every platform the apps will run on: iPhone and Mac
first, then Windows, Linux and Android.

1. **Templates** (`TemplateExplainer`, in the core). Fixed plain-word
   sentences for each kind of moment, plus a short habit tip ("Before you let
   go of a piece, ask: can they take it, and what protects it?"). Always
   there, fully offline, on every device. The fallback for everything else.
2. **Apple's on-device model** (`AppleExplainer`, Swift, Foundation Models).
   On iPhones and Macs with Apple Intelligence. It words the few things the
   core picks out, the way a coach would say them.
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

On-device models are small, and a small model copies what it is shown. An
earlier prompt gave it a page of rules and both lines move by move under
headings, and the headings, the rules' own phrases and the move lists came
back on the screen. So the core does the choosing and the model only does the
wording (`crates/coach-core/src/explain/model.rs`). The same prompt serves
every platform, and reviews, "Explain this move" and practice alike. Hints
have a prompt of their own (`hint_prompt`), and "Where it turned" is written
by the core with no model.

- `notes(request)` picks the one to three things that explain the move, most
  important first, each a plain sentence a coach could say:
  - a mistake: what it allows or misses, what that costs when the first
    sentence doesn't already say it, and the better move with its point;
  - a good move: what it does, and what it brings. No other move is
    mentioned.

  Everything is told from the reader's side ("You can win a rook for a
  pawn", also when it was the opponent who gave it away). What a line comes
  to leaves out even trades, and a swap that comes to a single pawn is
  "slightly ahead", not a queen for a rook and a knight. How often players at
  this level find a move stays in the request and the templates; the model
  isn't given it.
- `model_prompt(request)` returns short instructions (who it is talking to,
  its own words, start with what happened, add nothing), the prompt ("Tell
  them this, in two or three short sentences", then the notes), and the
  template draft. It doesn't say how good the move was: the app shows that
  above the words, and the explanation should open with the reason. There are no headings, no numbered moves and no examples:
  each of those has come back as if it were about the move. The model never
  sees the draft.
- A model that copies the notes outright still gives a short, right
  explanation: the notes joined up always pass the check below.
- `check_plain(request, text)` lists problems with any wording: move
  notation ("Rxg2+", "exd5"; a plain square like "g2" is fine), engine
  symbols or percentages, numbers the facts don't give, checkmate no line
  has, pieces that none of the moves use, take or guard, any mention of an
  engine, a computer or analysis, and guesses at what the player was thinking
  or hoping.
- `check_model(request, text)` holds a model's answer to more: three
  sentences and 60 words at most, no headings, none of the prompt's phrases
  and no run of six words from the instructions, what is won or lost said at
  most twice, no piece lost or won that no line takes ("costing you a rook"
  when it is the opponent's rook that goes), and an opponent's move never
  told as the player's own ("you made", "your move was"), and a mistake
  never praised. The template drafts may
  run longer.
- `check_model_answer(request, text)` returns the answer as one paragraph,
  its problems sorted into `wrong` and `style`, and `ask_again`: what to ask
  next when there is any problem. That is a shorter question, with fewer
  notes and what to do differently in plain words, for a fresh conversation:
  a small model that can still see its bad answer mostly repeats it.
- `best_of_answers(request, answers)`: when every try had a problem, the
  opening sentences of an answer are shown if they pass the check by
  themselves. The template draft shows only when nothing can be saved, or the
  model can't run.
- In the app, `ModelAnswers` runs those steps (three tries) for any model and
  `AppleExplainer` puts Apple's behind it. Model errors are retried where that
  can help (busy, a refused turn). Every answer, retry, shortened answer and
  fallback, with the reason, is counted on the device (`ModelStats`) and shown
  in the settings menu under "On-device model"; debug builds also label each
  explanation with who wrote it. Nothing is sent anywhere.
- The moves themselves are for the board, a move at a time, each with its own
  words (`narrate_line`). The better move is followed there with the replies
  a player at the reader's level would most likely make
  (`HumanView.best_likely_line`, from Maia).

For a rook given away for a pawn by the opponent, the prompt is:

```text
Tell them this, in two or three short sentences of your own.

They took your pawn with their rook, but your knight can take that rook and nothing protects it.
You can win a rook for a pawn.
They'd have done better to guard their pawn on f7 with their bishop.
```

- A won game let go to a draw (a perpetual check, a repetition or a
  stalemate in the line after the move) is told as that: what the move
  stopped guarding and the reply that goes after it, how the draw comes, and
  what the better move keeps, in the templates and in the notes.

Through `coach-ffi` these are `modelPrompt`, `checkModelAnswer`,
`bestModelAnswer`, `checkExplanation`,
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
explained moment, so you can paste it into a model by hand. If the checker
wouldn't accept the notes themselves, that is flagged under them.

`prompt_check` does the same over many games, and counts the notes that the
checker would refuse:

```sh
cargo run --release -p coach-cli --example prompt_check -- games.pgn reviews.jsonl 5
```
