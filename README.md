# chess-app

A free, open source chess coach that works fully offline. It reviews your
games, finds the few moments that decided them, and explains in plain words
what you missed and what would have happened, or why your move was good.

See [docs/PRODUCT.md](docs/PRODUCT.md) for the goals,
[docs/CURRICULUM.md](docs/CURRICULUM.md) for the lesson plan,
[docs/EXPLANATIONS.md](docs/EXPLANATIONS.md) for how moves are put into words,
[docs/SKILL.md](docs/SKILL.md) for how the app tracks the player's level,
[docs/OWN_GAMES.md](docs/OWN_GAMES.md) for what it makes of the player's own games,
[docs/DOWNLOADS.md](docs/DOWNLOADS.md) for what the app downloads and how big it is,
[docs/BOT.md](docs/BOT.md) for the bot and the real mistake rates it plays to
and [docs/apple-apps-plan.md](docs/apple-apps-plan.md) for the iOS and Mac apps.
iPhone and Mac come first; Windows, Linux and Android later, on the same core.

## What's here

| Crate | What it does |
| --- | --- |
| `coach-core` | Game parsing (PGN), the engine interface, the fact layer, move judging, game review (batch or move by move), reports across many games, practice position scoring, lessons (format, engine checker, grading), and the explainer interface with template explanations |
| `coach-stockfish` | Stockfish 19 compiled into the process behind the core's `Engine` trait |
| `coach-uci` | Any UCI engine binary behind the same trait (handy for tests and desktop tools) |
| `coach-cli` | The `coach` command: review a PGN, report on many games, score practice positions, judge one move, or check lessons |
| `coach-ffi` | The core as a Swift-callable library (UniFFI) for the iOS and Mac apps: engine, live and batch review, the "your move" judge, PGN import, explanations, and board helpers (legal moves, playing out a line) |

## Build

You need Rust 1.100 or newer and a C++17 compiler.

```sh
git clone --recurse-submodules https://github.com/johnbros/chess-app
cd chess-app
scripts/fetch-net.sh          # Stockfish's network, about 100 MB, into nets/
cargo build --release
```

With the network in `nets/` at build time it's embedded in the binary. Without
it the build still works; pass `--net path/to/nn-....nnue` at run time instead.
If you cloned without `--recurse-submodules`, run `git submodule update --init`.

## Review a game

```sh
cargo run --release -p coach-cli -- review samples/club-game.pgn
```

Useful options:

- `--side white` reviews one player's moves only.
- `--depth 16` or `--movetime 500` sets how hard the engine looks at each position.
- `--deepen 22` looks at the key moments again, deeper, before printing.
- `--json` prints the whole review, with facts and explanations, as JSON.
- `--uci /path/to/stockfish` uses an engine binary you already have.

Judge one move ("how would you move here?"):

```sh
cargo run --release -p coach-cli -- judge \
  --fen "rnbqkbnr/ppp2ppp/3p4/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3" --move Ng5
```

```
3. Ng5??  blunder, hung a piece
    Eval for White: +0.53 before, -4.07 after (winning chances 55% to 18%)
    Better: d4   line: d4 exd4 Qxd4 Nf6 Nc3 Nc6
    What happens after Ng5: Qxg5 d4 Qd8 Bc4 exd4 c3
    - knight on g5 can be taken by queen (Qxg5), undefended
    - loses 4 (pawn units): Ng5 Qxg5 d4 Qd8 Bc4 exd4
    Coach: Ng5 puts your knight where Qxg5 can take it. Nothing defends it. d4 was better, for example d4 exd4 Qxd4 Nf6.
```

## Report on many games

Point it at an export with many games (chess.com and Lichess PGN exports work)
and it reviews each one for one player, then adds them up:

```sh
cargo run --release -p coach-cli -- report samples/games.pgn --player "Sample Player" --depth 10
```

It shows the kinds of mistakes by phase, how the openings go (pieces out and
castling by move 10, queen trips, material after move 15), which move decided
each game, how endgames start (material up, level or down) and how quickly
won games get finished, compared with the fastest mate the engine saw. From
those it suggests an order for lessons; the numbers only order suggestions,
they don't replace any lessons. `--last 20` keeps the most recent 20 games,
`--side white` reports on one colour instead of a name, and `--json` prints it
all as data.

## Practice positions

Practice is "here's a board, your move, play it out against the bot for a few
moves, then review it". `coach practice` scores positions for that: how many
moves to play, how hard it is, the moves that keep the advantage and how the
best line pays off (mate, material, finishing a won endgame, or holding on).

```sh
cargo run --release -p coach-cli -- practice --file samples/practice-positions.txt
cargo run --release -p coach-cli -- practice --pgn samples/games.pgn --player "Sample Player"
cargo run --release -p coach-cli -- practice --file lichess_db_puzzle.csv --limit 1000 --json > practice.jsonl
```

`--file` takes one FEN per line or the Lichess puzzle CSV (CC0), whose ratings
come along for checking the difficulty estimate. `--pgn` takes the positions
just before the player's mistakes, so their own games turn into "your move"
practice. Positions with nothing to play for are skipped.

## The bot

The bot plays like a person a little better than you: moves people actually
play, with the blunders and missed chances real Lichess players at its level
make, leaning toward the chances you're working on
([docs/BOT.md](docs/BOT.md)). `coach bot-games` plays it against itself (or
the old Maia sampling, or Stockfish) and `coach mistake-rates` counts
mistakes the way they were measured on Lichess.

```sh
cargo run --release -p coach-cli -- bot-games --white bot:750 --black bot:750 --games 10 > games.pgn
cargo run --release -p coach-cli -- bot-games --white bot:800 --black bot:800 --teach tactics --games 10 > games.pgn
cargo run --release -p coach-cli -- mistake-rates games.pgn --depth 12
```

## Lessons

The Learn path is a curriculum of six units
([docs/CURRICULUM.md](docs/CURRICULUM.md)): blunder check, openings
by their ideas, tactics, middlegame plans, endgames when ahead and endgames when
behind. Each unit is a TOML file in `lessons/` written in the format in
[docs/LESSONS.md](docs/LESSONS.md): an explanation, an example on the board,
then "your move" positions with the accepted moves, the tempting wrong ones
and feedback for each.

The checker makes sure the chess in every lesson holds up: the accepted moves
really are good, the wrong moves really lose, and the kind of mistake the
feedback names is the one the engine finds.

```sh
cargo run --release -p coach-cli -- lessons check lessons/
cargo run --release -p coach-cli -- lessons check lessons/ -v --uci /usr/games/stockfish
cargo run --release -p coach-cli -- lessons show lessons/01-blunder-check.toml
```

## How a review works

1. Every position is analysed with a few candidate lines (MultiPV).
2. Each move is judged by how much it dropped the mover's winning chances
   (best, excellent, good, inaccuracy, mistake, blunder).
3. The fact layer works out, from the engine's lines, what concretely happened:
   a hung piece, an allowed fork or mate, material lost along the refutation,
   the tactic the best move had, an only move, and for good moves why the
   alternatives fail.
4. The facts go into one structured `ExplainRequest`, with the full lines,
   the idea behind each move and the engine's other good moves. Any explainer
   can turn it into words: the built-in templates everywhere, Apple's
   on-device model where there is one, and later a small open pretrained
   model for other devices (labelled as less proven). Explainers only phrase
   the facts; they never add chess of their own. See
   [docs/EXPLANATIONS.md](docs/EXPLANATIONS.md).

`LiveReview` does the same move by move, so the apps can analyse in the
background during a game and only deepen the key moments at the end.

## Tests

```sh
cargo test --workspace
```

The core's tests use fixed engine lines, so they run in milliseconds without
Stockfish. The Stockfish tests that need the network skip themselves when it
isn't available.

## License

GPL-3.0-or-later, the same as Stockfish. See [LICENSE](LICENSE).
