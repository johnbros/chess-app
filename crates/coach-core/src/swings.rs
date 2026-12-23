//! Where a stretch turned: the moves, from either side, that changed who
//! was ahead, and the player's mistakes that went unpunished.
//!
//! A stretch's own review ([`crate::stretch`]) is about the player's moves.
//! That leaves a gap: when the bot slips and lets the player back in, the
//! results only say "you started about equal and finished winning". These
//! swings say whose move did it and what it changed.
//!
//! What counts is judged the way the rest of the review is (docs/JUDGING.md):
//! a move that gives something concrete away ([`Verdict::Mistake`] or worse)
//! and moves the player from one of three states to another: ahead, level or
//! behind. Dropping a second piece in a lost position is still a big mistake,
//! but nothing turned on it.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};

use crate::explain::Explanation;
use crate::facts::{material, parse_uci};
use crate::game::{Side, parse_fen};
use crate::review::{GameReview, MissKind, MoveJudgement, Verdict};

/// The least a move must change the winning chances to be a swing: the same
/// drop the engine's view calls a mistake ([`Verdict::from_loss`]).
const SWING_LOSS: f32 = 0.2;
/// The least drop that has something to win back, so a move can be said to
/// have gone unpunished by the chances alone.
const FELT_LOSS: f32 = 0.1;
/// Their slip undoes the player's mistake when it leaves the player within
/// this much of where they were before it.
const UNDONE: f32 = 0.1;

/// One move the stretch turned on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Swing {
    /// The move, as an index into the review's moves.
    pub ply: usize,
    /// True for the player's own move, false for the bot's.
    pub mine: bool,
    /// The player's move number it belongs to: their own move, or the one
    /// the bot was answering.
    pub number: usize,
    /// Whose move it was and what it did for the player: "Their reply to
    /// your move 3 let you back in".
    pub headline: String,
    /// The player's winning chances before and after the move (0 to 1).
    pub chance_before: f32,
    pub chance_after: f32,
    /// Why, from the templates, told to the player ("they" for the bot): the
    /// fallback when no model explains it. The player's own moves are
    /// explained with the rest of their moves, so they have none here.
    #[serde(default)]
    pub explanation: Option<Explanation>,
}

/// How the player stands, coarsely. The same bounds as the standing words:
/// "clearly better" and up is ahead, "clearly worse" and down is behind.
#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Tide {
    Behind,
    Level,
    Ahead,
}

fn tide(chance: f32) -> Tide {
    match chance {
        c if c >= 0.7 => Tide::Ahead,
        c if c >= 0.3 => Tide::Level,
        _ => Tide::Behind,
    }
}

/// The player's winning chances before and after a move by either side.
fn chances(j: &MoveJudgement, player: Side) -> (f32, f32) {
    if j.mover == player {
        (j.win_chance_before, j.win_chance_after)
    } else {
        (1.0 - j.win_chance_before, 1.0 - j.win_chance_after)
    }
}

fn is_swing(j: &MoveJudgement, player: Side) -> bool {
    let (before, after) = chances(j, player);
    j.verdict >= Verdict::Mistake && j.win_chance_loss >= SWING_LOSS && tide(before) != tide(after)
}

/// For a mistake by the player at `ply`: the index of the opponent's move
/// that let them off, if one did.
///
/// The opponent let it go when one of their next moves (for as long as the
/// punishing line runs) was itself a mistake that gave back at least half of
/// what the player lost: of the winning chances, or, when those hardly moved
/// because the game was already decided, of the material. So it covers a won
/// game nearly let go to a draw and a quiet slip as well as a piece left
/// hanging. With nothing to take, only their very next move counts. A
/// stretch that ends before the punishment could finish says nothing.
pub fn let_off_by(review: &GameReview, ply: usize) -> Option<usize> {
    let j = review.moves.get(ply).filter(|j| j.verdict.is_error())?;
    if j.punished_in_game == Some(true) {
        return None;
    }
    let (before, after) = chances(j, j.mover);
    let lost = before - after;
    // The moves they needed to make them pay, when there was something to take.
    let line = j.played_story.as_ref().filter(|s| s.value() < 0 || s.end.is_draw()).map_or(1, |s| s.san.len().saturating_sub(1).max(1));
    let last = (ply + line).min(review.moves.len().saturating_sub(1));
    (ply + 1..=last).step_by(2).find(|&k| {
        let reply = &review.moves[k];
        if !reply.verdict.is_error() {
            return false;
        }
        if lost >= FELT_LOSS {
            chances(reply, j.mover).1 >= after + lost / 2.0
        } else {
            j.punished_in_game == Some(false) && reply.stake >= (j.stake + 1) / 2
        }
    })
}

/// Whether the opponent's move `k` put the player all the way back where
/// they were before their mistake at `ply`, not only part of the way.
fn undone(review: &GameReview, ply: usize, k: usize) -> bool {
    let me = review.moves[ply].mover;
    chances(&review.moves[k], me).1 >= chances(&review.moves[ply], me).0 - UNDONE
}

/// What to say to the player about a mistake of theirs the opponent let go,
/// or None when they didn't (or nobody can tell).
pub fn let_off_words(review: &GameReview, ply: usize) -> Option<String> {
    let k = let_off_by(review, ply)?;
    let all = undone(review, ply, k);
    Some(
        match (review.moves[ply].miss, all) {
            (Some(MissKind::AllowedMate), true) => "They missed the checkmate, so you got away with this one.",
            (Some(MissKind::AllowedMate), false) => "They missed the checkmate, so it cost you less than it could have.",
            (Some(MissKind::LetThemDraw), true) => "They missed the draw, so you got away with this one.",
            (Some(MissKind::LetThemDraw), false) => "They missed the draw, so it cost you less than it could have.",
            // Nothing for them to take: the chance the player missed came back.
            (Some(MissKind::MissedMate | MissKind::MissedTactic), true) => {
                "They slipped right after, so it didn't cost you."
            }
            (Some(MissKind::MissedMate | MissKind::MissedTactic), false) => {
                "They slipped right after, so it cost you less than it could have."
            }
            (_, true) => "They didn't make you pay for it, so you got away with this one.",
            (_, false) => "They didn't make the most of it, so it cost you less than it could have.",
        }
        .into(),
    )
}

/// The position after a judged move.
fn position_after(j: &MoveJudgement) -> Option<Chess> {
    let mut pos = parse_fen(&j.fen_before)?;
    let m = parse_uci(&pos, &j.played.uci)?;
    pos.play_unchecked(m);
    Some(pos)
}

/// Whether the player at `ply` really came out behind: checkmated, or down
/// material once they had answered (or when the round stopped before that).
fn paid_for(review: &GameReview, ply: usize) -> bool {
    let j = &review.moves[ply];
    let me: Color = j.mover.into();
    let balance = |p: &Chess| material(p, me) - material(p, !me);
    let Some(before) = parse_fen(&j.fen_before).map(|p| balance(&p)) else { return false };
    let line = j.played_story.as_ref().map_or(0, |s| s.san.len());
    let last = (ply + line + 1).min(review.moves.len() - 1);
    (ply + 1..=last).any(|k| {
        let Some(pos) = position_after(&review.moves[k]) else { return false };
        let settled = review.moves[k].mover == j.mover || k == review.moves.len() - 1;
        (pos.is_checkmate() && pos.turn() == me) || (settled && balance(&pos) < before)
    })
}

/// Keeps what a stretch's review says happened after a mistake
/// ([`MoveJudgement::punished_in_game`]) only where the moves played show it.
/// A game's review reads a line that was never played out one way or the
/// other; a stretch stops after a few moves, often right after the mistake.
/// So "they missed it" needs a move that let it go, "they took advantage"
/// needs something lost, and otherwise nothing is said.
pub fn only_what_happened(review: &mut GameReview) {
    for ply in 0..review.moves.len() {
        let seen = match review.moves[ply].punished_in_game {
            Some(true) => paid_for(review, ply),
            Some(false) => let_off_by(review, ply).is_some(),
            None => continue,
        };
        if !seen {
            review.moves[ply].punished_in_game = None;
        }
    }
}

/// The swings of a reviewed stretch, in order. The player moves first, so
/// their moves are the even ones. A slip by the opponent that only hands
/// back what the player had just given away isn't a swing of its own: the
/// player's mistake is, with [`let_off_words`]. One that hands back less, or
/// more, is. Explanations are left out.
pub fn swings(review: &GameReview, player: Side) -> Vec<Swing> {
    let handed_back: Vec<usize> = (0..review.moves.len())
        .filter(|&i| review.moves[i].mover == player && is_swing(&review.moves[i], player))
        .filter_map(|i| {
            let k = let_off_by(review, i)?;
            let had = chances(&review.moves[i], player).0;
            let has = chances(&review.moves[k], player).1;
            ((has - had).abs() <= UNDONE).then_some(k)
        })
        .collect();
    review
        .moves
        .iter()
        .enumerate()
        .filter(|(i, j)| is_swing(j, player) && !handed_back.contains(i))
        .map(|(ply, j)| {
            let (chance_before, chance_after) = chances(j, player);
            let mine = j.mover == player;
            let number = ply / 2 + 1;
            Swing {
                ply,
                mine,
                number,
                headline: headline(j, mine, number, tide(chance_before), tide(chance_after)),
                chance_before,
                chance_after,
                explanation: None,
            }
        })
        .collect()
}

fn headline(j: &MoveJudgement, mine: bool, number: usize, from: Tide, to: Tide) -> String {
    let draw = j.miss == Some(MissKind::LetThemDraw);
    let did = match (mine, from, to) {
        (true, Tide::Ahead, Tide::Level) if draw => "let a win go to a draw",
        (true, Tide::Ahead, Tide::Level) => "let them back in",
        (true, Tide::Ahead, _) => "turned it around for them",
        (true, ..) => "put them clearly ahead",
        (false, Tide::Behind, Tide::Level) if draw => "let you escape with a draw",
        (false, Tide::Behind, Tide::Level) => "let you back in",
        (false, Tide::Behind, _) => "turned it around for you",
        (false, ..) => "put you clearly ahead",
    };
    if mine {
        format!("Your move {number} {did}")
    } else {
        format!("Their reply to your move {number} {did}")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;
    use crate::engine::{Analysis, Engine, EngineError, Score, SearchLimits};
    use crate::game::{Game, fen};
    use crate::review::{ReviewOptions, analysis, review_game};

    /// An engine that answers from a fixed table keyed by FEN.
    struct Table(HashMap<String, Analysis>);

    impl Engine for Table {
        fn name(&self) -> String {
            "table".into()
        }
        fn analyse(&mut self, fen: &str, _: &SearchLimits, _: u32) -> Result<Analysis, EngineError> {
            Ok(self.0.get(fen).cloned().unwrap_or_default())
        }
    }

    /// Reviews `moves` from `start`, with the engine's score (side to move)
    /// and line at each position in turn.
    fn reviewed(start: &str, moves: &str, says: Vec<(Score, Vec<&str>)>) -> GameReview {
        let game = Game::from_pgn(&format!("[FEN \"{start}\"]\n\n{moves} *")).unwrap();
        let positions = game.positions();
        assert_eq!(positions.len(), says.len(), "one answer per position");
        let table = positions.iter().zip(says).map(|(p, s)| (fen(p), analysis(vec![s]))).collect();
        review_game(&mut Table(table), &game, &ReviewOptions::default(), &mut |_, _| {}).unwrap()
    }

    #[test]
    fn a_slip_by_the_bot_that_turns_the_round_is_named() {
        // Down a queen for a rook, the player makes a quiet move, and the
        // bot puts its queen where the rook takes it.
        let r = reviewed(
            "6k1/2q4p/8/8/8/8/P7/3RK3 w - - 0 1",
            "1. a3 Qd7 2. Rxd7",
            vec![
                (Score::Cp(-400), vec!["a2a3", "c7e5"]),
                (Score::Cp(400), vec!["c7e5", "e1f2"]),
                (Score::Cp(500), vec!["d1d7", "h7h6"]),
                (Score::Cp(-500), vec!["h7h6", "a3a4"]),
            ],
        );
        let s = swings(&r, Side::White);
        assert_eq!(s.len(), 1, "{s:?}");
        assert!(!s[0].mine);
        assert_eq!((s[0].ply, s[0].number), (1, 1));
        assert_eq!(s[0].headline, "Their reply to your move 1 turned it around for you");
        assert!(s[0].chance_before < 0.3 && s[0].chance_after > 0.7, "from the player's side: {s:?}");

    }

    #[test]
    fn a_mistake_that_goes_unpunished_is_still_one_and_says_so() {
        // The player puts their queen where the rook takes it for free, and
        // the bot makes a quiet move instead.
        let r = reviewed(
            "3r2k1/7p/8/8/8/8/P1Q5/4K3 w - - 0 1",
            "1. Qd3 h6 2. Qxd8+",
            vec![
                (Score::Cp(400), vec!["c2c4", "g8g7"]),
                (Score::Cp(500), vec!["d8d3", "a2a4"]),
                (Score::Cp(900), vec!["d3d8", "g8g7"]),
                (Score::Cp(-900), vec!["g8g7", "a2a4"]),
            ],
        );
        assert_eq!(r.moves[0].verdict, Verdict::Blunder);
        assert_eq!(let_off_by(&r, 0), Some(1));
        assert_eq!(
            let_off_words(&r, 0).as_deref(),
            Some("They didn't make you pay for it, so you got away with this one.")
        );
        // The bot's answer left them better off than before, so it counts too.
        let s = swings(&r, Side::White);
        assert_eq!(s.iter().map(|w| w.mine).collect::<Vec<_>>(), [true, false], "{s:?}");
        assert_eq!(s[0].headline, "Your move 1 turned it around for them");

        // The round ends on it: nobody can say they missed it.
        let mut r = reviewed(
            "3r2k1/7p/8/8/8/8/P1Q5/4K3 w - - 0 1",
            "1. Qd3",
            vec![(Score::Cp(400), vec!["c2c4", "g8g7"]), (Score::Cp(500), vec!["d8d3", "a2a4"])],
        );
        assert_eq!(let_off_words(&r, 0), None);
        only_what_happened(&mut r);
        assert_eq!(r.moves[0].punished_in_game, None);

        // Taken, it's punished: nothing to add.
        let r = reviewed(
            "3r2k1/7p/8/8/8/8/P1Q5/4K3 w - - 0 1",
            "1. Qd3 Rxd3",
            vec![
                (Score::Cp(400), vec!["c2c4", "g8g7"]),
                (Score::Cp(500), vec!["d8d3", "a2a4"]),
                (Score::Cp(-500), vec!["a2a4", "g8g7"]),
            ],
        );
        assert_eq!(let_off_words(&r, 0), None);
        assert_eq!(swings(&r, Side::White).len(), 1);
    }

    #[test]
    fn a_won_game_nearly_let_go_to_a_draw_says_they_missed_it() {
        // John's queen takes on a7 and stops guarding g2 (docs/JUDGING.md):
        // the rook could take there and check forever. Here they don't.
        let r = reviewed(
            "5kr1/pQ5p/4pp2/2p2n2/2P4q/P1B5/P4PPP/R4RK1 w - - 0 26",
            "26. Qxa7 h5",
            vec![
                (Score::Cp(959), vec!["f1d1", "g8g2", "b7g2", "h4g5", "g2g5", "f6g5"]),
                (Score::Cp(0), vec!["g8g2", "g1g2", "h4g4", "g2h1", "g4f3", "h1g1", "f3g4", "g1h1", "g4f3"]),
                (Score::Cp(959), vec!["f1d1", "h4g4", "g2g3", "g4g5"]),
            ],
        );
        assert_eq!(r.moves[0].miss, Some(MissKind::LetThemDraw));
        assert_eq!(r.moves[0].punished_in_game, None, "nothing was there to take");
        assert_eq!(
            let_off_words(&r, 0).as_deref(),
            Some("They missed the draw, so you got away with this one.")
        );
        // Their slip only hands the win back: one swing, the player's.
        let s = swings(&r, Side::White);
        assert_eq!(s.len(), 1, "{s:?}");
        assert_eq!(s[0].headline, "Your move 1 let a win go to a draw");
    }

    #[test]
    fn a_steady_round_has_no_swings() {
        let r = reviewed(
            "6k1/2q4p/8/8/8/8/P7/3RK3 w - - 0 1",
            "1. a3 Qe5+ 2. Kf2",
            vec![
                (Score::Cp(-400), vec!["a2a3", "c7e5"]),
                (Score::Cp(400), vec!["c7e5", "e1f2"]),
                (Score::Cp(-400), vec!["e1f2", "g8g7"]),
                (Score::Cp(400), vec!["g8g7", "a3a4"]),
            ],
        );
        assert!(swings(&r, Side::White).is_empty());
    }

    #[test]
    fn a_slip_that_gives_back_only_part_is_a_swing_too() {
        // Winning, then losing the queen, then only level again: the bot let
        // the player back in, but the player didn't get away with it.
        let r = reviewed(
            "3r2k1/7p/8/8/8/8/P1Q5/4K3 w - - 0 1",
            "1. Qd3 h6 2. Qxd8+",
            vec![
                (Score::Cp(900), vec!["c2c4", "g8g7"]),
                (Score::Cp(900), vec!["d8d3", "a2a4"]),
                (Score::Cp(0), vec!["d3d8", "g8g7"]),
                (Score::Cp(0), vec!["g8g7", "a2a4"]),
            ],
        );
        let s = swings(&r, Side::White);
        assert_eq!(s.len(), 2, "{s:?}");
        assert_eq!(s[1].headline, "Their reply to your move 1 let you back in");
        assert_eq!(
            let_off_words(&r, 0).as_deref(),
            Some("They didn't make the most of it, so it cost you less than it could have.")
        );
    }

    #[test]
    fn they_took_advantage_only_when_something_was_lost() {
        // The player leaves a rook untaken and a pawn hanging: most of what's
        // at stake is the missed rook, and the bot hasn't answered.
        let start = "3r2k1/8/8/8/6p1/7P/3Q4/4K3 w - - 0 1";
        let before = (Score::Cp(900), vec!["d2d8", "g8f7"]);
        let after = (Score::Cp(200), vec!["g4h3", "e2f2"]);
        let mut r = reviewed(start, "1. Qe2", vec![before.clone(), after.clone()]);
        r.moves[0].punished_in_game = Some(true);
        only_what_happened(&mut r);
        assert_eq!(r.moves[0].punished_in_game, None, "nobody has answered yet");

        let mut r = reviewed(start, "1. Qe2 gxh3", vec![before, after, (Score::Cp(-200), vec!["e2f2", "g8g7"])]);
        r.moves[0].punished_in_game = Some(true);
        only_what_happened(&mut r);
        assert_eq!(r.moves[0].punished_in_game, Some(true), "the pawn went");
    }
}
