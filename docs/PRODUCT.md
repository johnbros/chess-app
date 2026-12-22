# Offline chess coach: what we're building and why

A free, open source chess coach that runs entirely on your device. No account,
no server, no subscription.

## The test for every feature

Does it make a 400 to 1600 player better? John (about 750) is the first
benchmark. A feature that doesn't help someone at that level improve doesn't
make the cut, however clever it is.

## Goals

1. **Review that teaches.** Each game comes back as 3 to 5 key moments in plain
   words. Never walls of engine lines.
2. **Explanations you can trust.** Every claim traces to an engine fact (a
   line, an evaluation, material that changes hands). The explainer chooses
   words; it never invents chess.
3. **Fully offline on a phone.** A whole game reviewed in about a minute.
4. **A clear learning path** across openings, middlegame and endgame.

## The core loop, everywhere

"How would you move here?" Then feedback:

- "Good, because X" (and why the tempting alternatives fail), or
- "You missed X, which leads to this", with the refuting line played out on
  the board.

Lessons, practice, play and review all use this loop.

## Three modes

### Learn

A guided path. A concept is taught, then positions are built to use it: a fork
or a pin to play out, analysed afterwards.

### Practice

Freeform short reps. You get a position from public databases and "your move",
with no stated goal. You play on against a bot a little above your level until
something consequential happens, then see how it went.

- **Length** isn't set ahead: it starts from how deep the engine's line takes
  to pay off and is worked out again after every move, ending once material
  has changed hands and the position is calm (at most 10 moves). It isn't
  shown, since it can change as you play. Practice counts a little toward your
  rating.
- **Difficulty** comes from how many good moves there are, how deep the payoff
  is, and how much the second-best move costs.
- **Sources:** the Lichess game and puzzle databases (CC0). Puzzle ratings and
  theme tags are starting points.
- Precomputed at build time and shipped with the app.

### Play

Full games against an adaptive bot that plays like a person a little better
than you: likely human moves, with the blunders and missed chances real
players at its level make, leaning toward the chances you're learning to
take, and set so you win a bit under half (see [BOT.md](BOT.md)). Your last N games and chess.com imports live here as game history.

## Review: the layer under all three modes

Review isn't a fourth mode. It runs underneath everything.

- **During play** it runs in the background at moderate depth, without
  revealing any values. When the game ends it deepens only the key moments.
- **Headline:** the move where the game was decided.
- **Mistakes are tagged by type:** hung a piece, missed the opponent's check,
  capture or threat, missed your own tactic.
- **Mistakes come back:** the position before each blunder returns in
  Practice days later until the player gets it right, and a report across
  their games says what keeps costing them ([OWN_GAMES.md](OWN_GAMES.md)).
- **Endgames are split** by the material going in, so "I was winning and took
  too long" is separate from "it was even and I lost".

## Learning content, seeded from John's own play

These show what personalization means in practice.

- **Blunder check habit.** Before each move: what are the opponent's checks,
  captures and threats?
- **Openings are taught by their ideas:** fight for the center, develop,
  castle, don't hand out pawns, then the three opening families (open games,
  closed games, counterattacking defenses) and the plan each pawn structure
  leads to. Named openings are labels, not lines to memorise; review names the
  opening a game was close to. One lesson covers the common early traps. An
  opening report over the last N games shows pieces developed by move 10, the
  castling move, and free pawns lost.
- **Endgames as converting a winning position faster:** queen vs king, rook vs
  king, the ladder, mating nets, stalemate awareness. Measured as moves to mate
  against the tablebase's fastest mate.

A **style profile** built from your games (trades early, rarely castles)
decides which lessons to suggest first. It orders the path; it never narrows
what's covered.

## How the build maps to this

| Goal | Where it lives |
| --- | --- |
| Review that teaches | `coach-core` review: key moments, verdicts, miss types, the opening's name |
| Trustworthy explanations | `coach-core` facts layer, then `ExplainRequest` into any explainer |
| Offline on a phone | Stockfish linked in (`coach-stockfish`); words from templates or a pretrained on-device model (`docs/EXPLANATIONS.md`) |
| Review during play | `LiveReview`: feed moves as they happen, deepen key moments at the end |
| Learning path | Six-unit curriculum (`docs/CURRICULUM.md`), lessons as TOML in `lessons/` (`docs/LESSONS.md`), every lesson checked by the engine with `coach lessons check`; all six units written |
