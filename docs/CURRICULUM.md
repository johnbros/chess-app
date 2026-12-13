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
reuses it. Openings come next because a sound start avoids the early losses.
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

## Unit 2: Opening principles

Good starts without memorising lines.

| # | Lesson | What you learn |
| --- | --- | --- |
| 2.1 | Fight for the center | Pawns and pieces on e4, d4, e5 and d5 give your pieces room and take it from theirs. |
| 2.2 | Develop knights and bishops | Get your minor pieces out early, toward the center, before moving the same piece again. |
| 2.3 | Castle and keep your king safe | Castle early, keep the pawns in front of your king, don't leave it in the middle once lines open. |
| 2.4 | Don't move one piece twice or bring the queen out early | Tempo: every wasted move is a move they spend developing. Why an early queen gets chased. |
| 2.5 | Gambits versus giving pawns away | A pawn given for fast development and open lines is a gambit; a pawn given for nothing is a loss. How to tell. |
| 2.6 | Your first setup | One plan to play every game: the Italian (e4, Nf3, Bc4, c3, d3, castle) as White; 1...e5 against e4 and a solid ...d5, ...e6, ...Nf6, ...Be7 against d4 as Black. |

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

Lesson content is written ahead of time, by a strong model working inside the
format, and checked by the engine: legal positions and moves, the engine agrees
the accepted moves are good and the wrong moves really lose, and the kind of
miss the engine finds matches what the feedback says. Feedback on moves the
lesson didn't anticipate stays live on the device, built from engine facts.
