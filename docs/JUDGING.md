# Judging moves the way beginner games play out

Engines judge a move by how much it changes the best player's winning
chances. For players rated 400 to 1600 that misleads in two ways: a game
that is "completely winning" isn't won until someone actually takes the
material, and a mistake only matters if the opponent sees it. So the review
judges moves by what concretely happens on the board, and asks how players at
the reader's level would really play it.

## Lines run until the story ends

`coach_core::story` follows a line of moves until something concrete
settles, instead of cutting every line at six moves:

- a checkmate ends it;
- once something is captured, it ends at the first calm point: nobody is in
  check and the next three moves aren't captures, so a trade stops at the
  recapture and a fork stops once the piece falls;
- with nothing captured in the first ten moves, it is a quiet line, shown six
  moves deep;
- a long line that comes back to even material is cut back to its first calm
  moves, since the trades add nothing;
- a line that runs out mid-exchange is searched on from its end (up to two
  more searches per line, sixty per game) and followed again.

Each line becomes a `LineStory`: the moves, how it ended, the material won and
lost, and who is mated. `outcome_words` puts it in plain words ("you win a
pawn, after trading queens").

## Verdicts by material, not winning chances

`review::concrete_verdict` decides the verdict from the two stories. The
stake is what the better line gets minus what the played line gets, in
pawns (a mate counts as 100):

- allowing a mate is a blunder; missing a short mate (five moves or fewer in
  the line) is a blunder, a longer one at least a mistake;
- a stake of a piece or more (3+) is a blunder, the exchange (2) a mistake, a
  pawn (1) an inaccuracy or mistake;
- nothing concrete at stake: at most an inaccuracy, and fine when the engine
  loss is under 60 centipawns;
- a line that ends in a draw (a perpetual check, a repetition or a
  stalemate) is worth nothing, whatever material it wins on the way. So a
  won game let go to a perpetual check has the whole advantage at stake and
  is a blunder, not a slip. When the engine scores the position after the
  move as a dead draw but its line stops short of the draw, the line is
  searched on until the checks or the repetition show;
- when both lines win material and the engine sees under 40 centipawns for
  each pawn between them, the gap doesn't count: it is only how the other side
  chose to lose the piece (traded in one line, dropped in the other).

- a pawn or two given up soundly isn't at stake (next section).

So hanging a queen while already losing is a blunder (winning chances barely
move, but the queen is gone), and a quiet positional slip no longer gets the
same weight as giving away a piece. A better line that gives material back on
purpose (a sacrifice the engine likes) counts as even, not as a loss.

Key moments are picked by stake first, then engine loss.

### Pawns given up for something

Counting pawns alone marked the King's Gambit (1. e4 e5 2. f4) as an
inaccuracy that "hung a pawn". `review::gives_pawns_soundly` takes the pawns
off the stake when all of these hold:

- the move offers the pawn itself: the pawn that moved is the one taken in
  reply. A pawn left to be taken by a move elsewhere was forgotten, not given;
- the line after the move gives up one or two pawns and nothing else, and
  settles there (`LineStory::pawns_given`); the exchange or a piece never
  counts;
- the better line doesn't win anything itself;
- the engine sees less than a full pawn lost for each pawn given;
- the player still stands about level: no worse than 0.7 of a pawn behind;
- the game isn't already won, the player more than two pawns ahead after the
  move: there a dropped pawn is just dropped.

The verdict then goes by the engine's loss, as for any quiet move. A pawn
left where it is simply taken (1. e4 e5 2. b4, or forgetting to protect e5)
costs the engine's full pawn or leaves the player worse, and is still called
out. In 100 beginner games from Lichess this changed three verdicts, two of
them the King's Gambit, all from inaccuracy to good.

## Realistic replies with Maia

Maia-1 (CSSLab, [maia-chess](https://github.com/CSSLab/maia-chess),
GPL-3.0, the same licence as this project) is a small network trained to
predict the move a human of a given rating plays. `coach_core::maia` runs its
policy head in plain Rust (no ML runtime), about 7 ms a position, so it works
the same on every platform. `scripts/fetch-maia.sh` downloads all nine
networks, 1100 to 1900 (about 1.3 MB each), from the official repository and
checks their SHA-256.

With a level (`ReviewOptions::level`, `coach review --level`) and the
networks (`LiveReview::set_human`, `coach review --maia nets`), each mistake
and key moment gets a `HumanView`:

- how often players at that level play the move, and find the better one;
- for a move that gives something away, how often the opponent takes
  advantage: the likely replies (most of Maia's probability) each followed
  the way players at that level go on, counted when they win back at least
  half of what was given;
- for key moments, the line players at that level would most likely play.

"Most players at your level would miss this" (`find_chance`) and "your
opponent will almost always punish this" (`punish_chance`) are separate
numbers, and the explanation says which one it means. The review also notes
what actually happened next in the game and whether the opponent cashed in.

The level is the player's, from their skill profile, and the punishing
replies are judged at the opponent's level (`ReviewOptions::opponent_level`),
so a game against a strong bot is judged by strong replies. Below Maia-1's
range (1100) the 1100 network is made more random and the view is marked
`approximate`; above it (1900) the 1900 network is blended with the engine.
See [SKILL.md](SKILL.md) for the bands, the profile and Maia-2.

## Saved reviews and the judging version

Every review is marked with the judging that made it
(`review::JUDGING_VERSION`, saved as `judging` in the review and as
`review_judging` on the game). **Bump `JUDGING_VERSION` whenever the
verdicts, the lines' stories, the facts or the kinds of miss change**, and
say what changed in its doc comment.

A saved review with a lower mark (or none, from before reviews were marked)
is out of date. It is made again when its game is opened, with the options
it was made with, and the old one is shown only if that can't be done. The
look-through counts out-of-date reviews as not yet looked through. Nothing
is redone at launch. The skill profile's claim on a game stays as it was, so
a game made again never counts twice toward the level. Own-mistakes practice
and the report take the game in again from the newer review, replacing what
the old one said and keeping how practising each position was going.

