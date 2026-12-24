# Curriculum: the Learn path

Six units, in the order a 400 to 1600 player gets the most out of them. Each
lesson teaches one idea, shows it, then asks "how would you move here?" in a
few positions where you have to use it. The lesson files live in `lessons/`,
in the format described in [LESSONS.md](LESSONS.md), and every one is checked
against Stockfish before it ships (`coach lessons check lessons/`).

The order is a suggestion, not a gate. Your own games decide which lesson the
app offers next: a player who keeps hanging pieces sees unit 1 first, a player
who wins the middlegame and then takes forever to mate sees unit 5 early.

Why this order: most games under 1200 are decided by a piece left hanging or
a threat not seen, so the blunder check comes first and every later unit
reuses it. Openings come next because a sound start avoids the early losses, taught by their ideas rather than memorised lines.
Tactics follow because they are the payoff of the blunder check turned around.
Middlegame plans matter once games stop being decided by one-move tactics.
The two endgame units close the path: winning a won position cleanly, and
saving a lost one.

## Unit 1: Blunder check

The habit that saves the most games. Before every move: what does their move
do, what can they take, and what are my checks, captures and threats?

| # | Lesson | What you learn |
| --- | --- | --- |
| 1.1 | What does their move do? | Every move has a reason. Look at what their last move attacks or threatens before you think about your own plan. |
| 1.2 | Hanging pieces | A piece nothing defends can be taken for free. Spot yours before you move, and spot theirs. |
| 1.3 | Counting attackers and defenders | Piece values (1, 3, 3, 5, 9). Count who runs out first in a trade on one square, and when a defended piece still falls. |
| 1.4 | Checks, captures and threats | Forcing moves first, for both sides. Scan them in that order before choosing. |
| 1.5 | The safety check | After you pick a move and before you play it: what can they do next? Catching the reply you didn't look at. |

## Unit 2: Openings by their ideas

Openings are a few goals combined in different ways, so this unit teaches the
goals and the kinds of opening they lead to instead of lines to memorise.
Named openings appear only as examples and labels: the Italian, the Queen's
Gambit or the Sicilian show up in the explanations, and game review is meant
to tell you afterwards which opening your game was close to ("this was close
to the Italian"), so names come up naturally without studying them. Review
names the opening from the Lichess openings list bundled in the core
(`crates/coach-core/data/openings`). The one place
some memory pays off is the handful of early traps that win many games below
1200, which get a lesson of their own.

| # | Lesson | What you learn |
| --- | --- | --- |
| 2.1 | The three jobs of an opening | Take the center, develop knights and bishops, keep your king safe. Every early move should do at least one; the best do two. |
| 2.2 | What a pawn move gives up | Pawns can't move back. Center pawns earn their move; the pawns in front of your king are its shelter. Why f6 and g4 lose games. |
| 2.3 | Tempo: don't waste moves | Moving a piece twice and bringing the queen out early hand the opponent free moves. Developing with an attack gains one. |
| 2.4 | Gambits and giving pawns away | A pawn given for development, the center or open lines is a gambit; a pawn given for nothing is lost. Accepting, declining, and not clinging to a gambit pawn. |
| 2.5 | Early traps against f7 and f2 | Queen and bishop on f7 (Scholar's mate), knight and bishop on f7, Fool's mate. Spotting what their move aims at, and cashing in when they fall for it. |
| 2.6 | Open games | 1.e4 e5 and friends (Italian, Ruy Lopez, Scotch as labels): the center opens early, so develop fast, castle, and expect tactics. Ends with the isolated pawn the center trades often leave, and the plan it gives each side. |
| 2.7 | Closed games | 1.d4 d5 and locked centers (Queen's Gambit, London, French Advance as labels): develop behind your pawns, watch the b-pawn when a bishop leaves early, and plan the pawn break. Ends with the pawn chain and the rule of playing on the side your pawns point to. |
| 2.8 | Counterattacking defenses | Let them have the center, then hit it (Sicilian, French, Caro-Kann, King's Indian, Alekhine as labels). Ends with the Sicilian structure: the half-open c-file and what each side does with it. |

Positions in 2.1 to 2.4 and the family lessons usually accept several moves,
because openings rarely have only one good move; the feedback says which job
or plan each move serves. The trap positions are the exception: there one
move saves the game or wins it.

## Unit 3: Tactics

The blunder check turned around: the ways one move wins material or mates.

| # | Lesson | What you learn |
| --- | --- | --- |
| 3.1 | Forks | One piece attacks two things at once. Knight forks, pawn forks, queen forks, forks with check. |
| 3.2 | Pins | A piece that can't move (or shouldn't) because something more valuable is behind it. Using pins and getting out of them. |
| 3.3 | Skewers | A pin in reverse: attack the valuable piece, take the one behind it. |
| 3.4 | Discovered attacks | Move one piece to unmask another. Discovered check, the strongest version. |
| 3.5 | Removing the defender | Take, chase or overload the piece that guards something, then win what it guarded. |
| 3.6 | Back rank mates | A king boxed in by its own pawns. Delivering it, and the "luft" move that prevents it. |

## Unit 4: Middlegame plans

What to do when there is no tactic.

| # | Lesson | What you learn |
| --- | --- | --- |
| 4.1 | Active and passive pieces | Find your worst piece and improve it. A piece that controls many squares is worth more than its points. |
| 4.2 | When a trade helps you | Trade when you're ahead, trade their best attacker, keep pieces when you're behind or attacking. Trading down is a plan only when the endgame suits you. |
| 4.3 | Rooks on open files | Put rooks where there are no pawns in front of them. Doubling, and the rook on the seventh rank. |
| 4.4 | Weak pawns | Isolated, doubled and backward pawns, and the squares in front of them. Attacking them and avoiding them. |
| 4.5 | Attacking a castled king | Count attackers against defenders near the king. Pawn storms, and why you don't open lines in front of your own king. |

## Unit 5: Endgames when you're ahead

Turning a won position into a win, quickly and without stalemate.

| # | Lesson | What you learn |
| --- | --- | --- |
| 5.1 | Queen and king against king | Shrink the box with the queen, bring the king up, mate on the edge. |
| 5.2 | Rook and king against king | The same box with a rook, using your king to take away squares. |
| 5.3 | The ladder mate | Two heavy pieces taking turns to push the king to the edge. No king needed. |
| 5.4 | Don't stalemate | The king has no moves and isn't in check. Spotting it one move early, and the moves that leave a square. |
| 5.5 | Mating with pieces still on the board | Use the extra material: trade when ahead, push a passed pawn, make a queen, then mate. Don't chase pawns the opponent hands you. |
| 5.6 | King and pawn basics | The square of the pawn, opposition, and getting your king in front of your pawn. |
| 5.7 | Passed pawns | Creating one, escorting it, and the rook behind it. |

As written: the mate positions accept only moves that keep a mate within one or two moves of the fastest (`mate_slack` in [LESSONS.md](LESSONS.md)), so a slow win counts as a miss. Trading when ahead (5.5) and the rook behind the passed pawn (5.7) are taught in the explanation and example; their positions are about mating with pieces on and pawn races.

## Unit 6: Endgames when you're behind

Saving half a point from a lost position.

| # | Lesson | What you learn |
| --- | --- | --- |
| 6.1 | Stalemate tricks | When your king has no moves, give away your last pieces so the opponent has to take or stalemate. The "desperado" rook. |
| 6.2 | Perpetual check | Check forever when you can't win. Queens are best at it; spotting a king with nowhere to hide. |
| 6.3 | What to trade when you're behind | The reverse of lesson 4.2: trade pawns, not pieces. Fewer pawns means fewer ways for them to win. |
| 6.4 | Drawn by too little material | King and knight, king and bishop, two knights: what can't mate. Trading into those endings on purpose. |
| 6.5 | King and pawn defense | Get your king in front of the pawn and keep the opposition. Why king and pawn against king is often a draw. |
| 6.6 | Known drawn endings | Wrong-colored bishop with a rook pawn, opposite-colored bishops, queen against a rook or bishop pawn on the seventh. |
| 6.7 | Basic rook endgame defense | Keep your rook active, cut their king off, check from behind. The third rank defense (Philidor) for the 1200+ end of the path. |

As written: opposite-colored bishops are explained but have no position yet, and the queen against a seventh-rank pawn is practiced with a c-pawn. The build checks this unit's draws by Stockfish's evaluation, since it doesn't ship endgame tablebases yet. Every position in the lessons with seven pieces or fewer was also checked by hand against the Lichess tablebase on December 24, 2026; do that again when one changes.

## Extra: Read chess notation

Optional, beside the path, and never counted in it. It teaches what a move
like Rxg2+ says, one part at a time: the squares, the piece letters (N is the
knight), x, + and #, pawns that take, castling, a pawn becoming a queen, two
pieces that can reach the same square, and numbered moves. After each part the
player plays a move that is written out, the last one a checkmate that ends a
whole written game. It ends by offering to show notation in reviews and
practice; left alone, those keep to plain words.

The path's own lessons name moves in plain words too, and in notation once
the player turns it on ([LESSONS.md](LESSONS.md#naming-moves)).

## How each lesson is built

Every lesson follows the "your move" loop from [PRODUCT.md](PRODUCT.md):

1. **Explain** the idea in a few sentences, with a board.
2. **Show** one example played out move by move.
3. **Your move:** two to four positions where you choose the move. More than
   one move is accepted where the position allows it. Each listed answer and
   each common wrong move has its own feedback naming the idea; any other move
   is judged live by the engine.
4. **Play it out** (optional): a short stretch against the bot from a position
   where the idea matters.

Each unit ends with a **set of real positions** where its ideas come up, mixed
together with one or two from the unit before, played out against the bot like
Practice. Missed ideas come back in later sets, and a lesson counts as
mastered once its idea is found in fresh positions. See
[UNIT_PRACTICE.md](UNIT_PRACTICE.md).

Lesson content is written ahead of time, by a strong model working inside the
format, and checked by the engine: legal positions and moves, the engine agrees
the accepted moves are good and the wrong moves really lose, and the kind of
miss the engine finds matches what the feedback says. Feedback on moves the
lesson didn't anticipate stays live on the device, built from engine facts.
