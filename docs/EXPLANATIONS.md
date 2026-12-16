# Explanations: one request, swappable explainers

The coach never lets a language model do chess. The engine and the fact layer
work out what happened; an explainer only puts that into words.

## The request

`coach_core::ExplainRequest` (schema version 2, in `crates/coach-core/src/explain.rs`)
holds everything an explainer may say, and nothing else:

- **The moment:** the position before the move, the move played, the better
  move when there was one, the verdict, the drop in winning chances, and the
  moment's kind (`blunder`, `mistake`, `slip`, `great_find`, `close_choice`,
  `good_move`).
- **Full move sequences:** the engine's line after the move played (what
  happens next) and after the better move, as notation and as one plain
  sentence per move ("They take your knight with their pawn.").
- **Engine facts:** a hung piece, an allowed fork or checkmate, material that
  changes hands along a line, an only move, why the tempting alternative
  fails, and so on.
- **Ideas:** what each move is for, read off the board and the engine's reply
  (`MoveIdea`: castle, develop a piece, take back, trade, give up material,
  win a piece, stop a checkmate threat, get a piece out of danger, and more).
- **Candidates:** the engine's top moves before the move, each with its line,
  winning chances and idea. Two good moves with different ideas are a choice
  of plan, not right and wrong.
- **Who is reading:** `player` is the side the reader played. When the move is
  their opponent's, the words say "they" and "their knight". Left empty, the
  person who made the move is "you".
- **Level:** `player_level`, the reader's rating (the app is for 400 to 1600).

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
   On iPhones and Macs with Apple Intelligence. It rewords the template draft
   so it reads more naturally.
3. **A small open pretrained model, later.** Downloaded to the device, for
   phones and computers without an on-device model of their own (older
   iPhones, Windows, Linux, Android). Its explanations are less proven than
   the other two, and the app must say so wherever it is used, for example
   "This explanation comes from a smaller model, and may be less reliable."

All of these are pretrained models. We don't train or fine-tune our own. That
is only a possible experiment for later, once there are real explanations to
compare against.

## How a model explainer works

The core builds the whole prompt, so every platform sends the same thing:

- `model_prompt(request)` returns the instructions (plain words, no notation,
  no numbers, only what the draft and facts say, who "you" is, the reader's
  level), the prompt for this moment (the template draft, both lines in plain
  words, the ideas, and the request as JSON), and the draft itself.
- `check_plain(request, text)` reads the model's answer and lists problems:
  chess notation, engine symbols or percentages, numbers the facts don't give,
  checkmate the engine didn't see, pieces that aren't involved. If it finds
  any, the app shows the template draft instead.

Through `coach-ffi` these are `modelPrompt`, `checkExplanation`,
`templateExplanation` and `explainRequest(judgement:playerLevel:player:)`.

## Trying it

```sh
cargo run --release -p coach-cli -- review samples/club-game.pgn --you black
```

`--you` says which side you played. Each key moment prints the idea of the
move played and of the better move, the coach's words, and the tip. If the
checker finds a problem in the words, it is printed after them.
