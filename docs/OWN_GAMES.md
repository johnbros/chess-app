# Your own games: mistakes that come back, the report, your level over time

A review says what went wrong in one game. This is what the app does with
all of them: the positions the player got wrong come back as practice, a
report says what keeps costing them, and the level is drawn over the days
they played. It all runs on the device, from reviews already made.

The code is `coach_core::own_games` (positions, schedule), `report.rs`
(`findings`) and `profile.rs` (`level_history`); `OwnGames` in `coach-ffi`;
and in Swift `OwnGamesStore`, `LookThroughModel`, `PracticeModel` and
`ProgressScreen`.

## Which games count

Every finished game in the library with a review and a known side: games
against the bot (reviewed as they end) and chess.com imports. Everything is
told from the side the player had.

An imported game has no review until someone opens it, so **Look through
games** (`LookThroughModel`) reviews the newest ten not looked at yet, one
position at a time, at the depth opening them would use. It is started by the
player, since it is minutes of engine work and battery, and waits while they
are playing, practising or in Learn, because there is one engine and their
move comes first. Each game counts toward the level too, as if it had been
opened.

`OwnGames` keeps what it needs from each review (`own-games.json` in
Application Support), so nothing reads the reviews again. Deleting a game
takes its positions with it. Games that only drop off the end of the library
(it keeps 100 of each kind) leave theirs.

## Mistakes that come back

From each game, the positions before the player's blunders
([JUDGING.md](JUDGING.md)):

- **At most three a game**, the ones that cost most: mostly the winning
  chance lost, then what was given away. Missing a mate in a game that's won
  anyway comes after hanging a queen in a level one. Two blunders within ten
  half-moves are the same trouble going on, so only the worse is kept.
- **Not from a lost position**, or one with a single legal move
  (`practice::score_mistake`).
- The same position gone wrong in another game is one position with a count,
  and starts over.

They are played like any practice stretch ([PRACTICE.md](PRACTICE.md)): the
opponent's last move, "your move", then on against the bot until it settles.
The start card says which game it is from, not what was played.

**What counts as right** is the first move: judged best, excellent or good,
or one of the good moves the game's review found, unless the stretch calls it
a mistake or worse: the headline and the review below it agree. A move only counts as good
there if it is about as good on the board too: in a game that's already won,
the winning chance alone would let the blunder through. The move played in
the game never counts.

**When it comes back:**

| after | next |
|---|---|
| the game | 2 days later |
| right once | 3 days |
| right twice in a row | 10 days |
| right three times in a row | learned |
| wrong | the next day, and the count starts again |

Trying one before it is due doesn't move it on, so nothing is learned in one
sitting. Practice starts with the player's own positions while any are due
(ones tried before first, then new ones from the newest games), and with
other people's games otherwise; a switch on the start card changes it.

These stretches don't count toward the level: the player has seen the
position and its answer, which says as little about them as a move played
after a hint ([SKILL.md](SKILL.md#hints)).

## What keeps costing you

`report::findings` reads the newest 20 games and names patterns in plain
words, with how often, what it decided, and one thing to do about it. The
app shows the top three.

- Kinds of mistake (pieces left hanging, threats missed, tricks, mates
  allowed, chances and mates missed): mistakes and blunders only, at least
  twice. Ordered by the losses each decided (three points), the games it
  showed up in (one) and repeats within a game (a quarter).
- **Letting won games slip:** a position at least 90% won, in hand after the
  player's own move, that wasn't won.
- **Taking long to finish:** four or more moves beyond the shortest mate the
  review saw, on average.
- **Slow starts:** castled by move 10 in fewer than half the games, or fewer
  than 2.5 knights and bishops out by then.

With fewer than three games it says nothing. Each has a button into Practice:
the player's own positions for it, due or not, then bundled positions for the
same skill area.

Big mistakes a game are compared between the newest games and as many before
them (up to 20 each, at least 5), which says more about improving than one
number does.

## Level over time

`SkillProfile::level_history` gives the level after each day of games or
practice, with its 80% range. It isn't a log of what the app showed. It works
out, from the kept games and with today's method, how the estimate would have
read by then:

- games count **by the day they were played**, so two months of chess.com
  games looked through in one evening fill in two months;
- the profile keeps games in the order they were played, so an old game
  looked at late doesn't count as the newest;
- a level set by hand reads back over the games before it instead of showing
  as a jump.

Games recorded before the app noted the time, and pasted ones, count on the
day their PGN gives.

In words, the change over about four weeks is only given with five games on
each side of it, and a move under 30 points reads as "about the same": the
estimate can't tell less.

## The samples

`samples/progress/` holds both files after 24 games by one bot, its level
raised from 600 to 900 as the dates go, for the Swift tests and screenshots.
`scripts/sample-progress.sh` makes them again.
