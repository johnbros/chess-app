//! Practice positions: "here's a board, it's your move, play it out against
//! the bot for a few moves, then we review it."
//!
//! Given the engine's top lines for a position, this works out how long the
//! stretch should be (from how many moves the best line needs before it pays
//! off), how hard the position is (how many moves keep the advantage, how
//! far the payoff is, whether the key move is quiet) and whether it's worth
//! practising at all. It runs the same at build time, over a positions
//! database, as on a device, over the player's own key moments.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position};

use crate::engine::{Analysis, Score};
use crate::facts::{Phase, parse_uci, phase, san_line};
use crate::game::{Side, fen};

/// Shortest and longest practice stretch, in the player's own moves.
pub const MIN_LENGTH: u8 = 3;
pub const MAX_LENGTH: u8 = 7;
/// A move within this much winning chance of the best counts as good.
pub const GOOD_MOVE_MARGIN: f64 = 0.07;
/// Material gain (pawns) that counts as the line paying off.
pub const PAYOFF_MATERIAL: i32 = 2;
/// Winning chance from which an endgame counts as won and is practised as
/// converting.
pub const WON: f64 = 0.97;

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tier {
    Easy,
    Medium,
    Hard,
    Expert,
}

impl Tier {
    pub fn name(self) -> &'static str {
        match self {
            Tier::Easy => "easy",
            Tier::Medium => "medium",
            Tier::Hard => "hard",
            Tier::Expert => "expert",
        }
    }
}

/// How the best line pays off.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Payoff {
    /// Checkmate after this many plies.
    Mate { plies: u32 },
    /// Wins this much material, settled after this many plies.
    Material { plies: u32, pawns: i32 },
    /// A won endgame with no mate in sight yet (queen or rook against a lone
    /// king, say): the practice is finishing it efficiently.
    Convert,
    /// No concrete payoff in the line: a positional edge to keep.
    Positional,
}

/// A scored practice position.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PracticePosition {
    pub fen: String,
    /// The side the player takes.
    pub side: Side,
    /// Best move and line in SAN, the line cut a little past the payoff.
    pub best: String,
    pub best_line: Vec<String>,
    /// Every move (in SAN) that keeps the advantage, best first.
    pub good_moves: Vec<String>,
    pub payoff: Payoff,
    /// How many of the player's moves to play before the review.
    pub length: u8,
    /// Winning chance lost by the second-best move (0 to 1).
    pub gap: f32,
    /// Player's winning chance with best play.
    pub chance: f32,
    /// The best move is neither a capture nor a check (harder to see).
    pub quiet_key_move: bool,
    /// Raw difficulty points the tier comes from.
    pub points: f32,
    pub tier: Tier,
    /// A rough rating at which the position is a fair challenge. Calibrate
    /// against rated sources (the Lichess puzzle ratings) before trusting it.
    pub rating_estimate: u16,
    /// A tempting move that goes wrong here, when the position came from a
    /// real mistake (the player's own game).
    pub pitfall: Option<Pitfall>,
}

/// A move that was actually played here and lost a lot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pitfall {
    /// The move, in SAN.
    pub played: String,
    /// Winning chance it lost (0 to 1).
    pub loss: f32,
}

/// A real mistake that makes a position worth practising even when the
/// engine's top moves are all fine: getting it right is the lesson.
pub const PITFALL_LOSS: f32 = 0.15;

/// Score one position from its engine lines (best first, several lines
/// wanted). Returns `None` when it isn't worth practising: one legal move,
/// an already lost position, or nothing that separates good moves from bad.
pub fn score_position(pos: &Chess, analysis: &Analysis) -> Option<PracticePosition> {
    score(pos, analysis, None)
}

/// Score a position where `pitfall` was actually played (from a reviewed
/// game). Defensive positions, where several moves hold but the one played
/// didn't, count as practice positions too.
pub fn score_mistake(pos: &Chess, analysis: &Analysis, pitfall: Pitfall) -> Option<PracticePosition> {
    score(pos, analysis, Some(pitfall))
}

fn score(pos: &Chess, analysis: &Analysis, pitfall: Option<Pitfall>) -> Option<PracticePosition> {
    if pos.legal_moves().len() < 2 {
        return None;
    }
    let best = analysis.best()?;
    let first = parse_uci(pos, best.pv.first()?)?;
    let chance = best.score.win_chance();
    if chance < 0.35 {
        return None;
    }
    let second = analysis.lines.get(1).map(|l| l.score.win_chance());
    let gap = second.map_or(0.0, |s| (chance - s).max(0.0));

    let good: Vec<&crate::engine::EngineLine> =
        analysis.lines.iter().filter(|l| chance - l.score.win_chance() <= GOOD_MOVE_MARGIN).collect();
    let good_moves: Vec<String> =
        good.iter().filter_map(|l| san_line(pos, &l.pv[..l.pv.len().min(1)], 1).pop()).collect();

    let mut payoff = payoff(pos, &best.pv, best.score);
    if payoff == Payoff::Positional && chance >= WON && phase(pos) == Phase::Endgame {
        payoff = Payoff::Convert;
    }
    let real_trap = pitfall.as_ref().is_some_and(|p| p.loss >= PITFALL_LOSS);
    if payoff == Payoff::Positional && gap < 0.10 && !real_trap {
        return None;
    }

    let payoff_plies = match payoff {
        Payoff::Mate { plies } | Payoff::Material { plies, .. } => Some(plies),
        Payoff::Convert | Payoff::Positional => None,
    };
    // Player's own moves until the payoff, plus one to hold on to it.
    let length = match (payoff_plies, payoff) {
        (Some(p), _) => (p.div_ceil(2) + 1) as u8,
        (None, Payoff::Convert) => MAX_LENGTH,
        (None, _) => 5,
    }
    .clamp(MIN_LENGTH, MAX_LENGTH);

    let quiet = !first.is_capture() && !{
        let mut after = pos.clone();
        after.play_unchecked(first);
        after.is_check()
    };

    let mut points = payoff_plies.map_or(1.0, |p| p.div_ceil(2).saturating_sub(1) as f32);
    points += match good_moves.len() {
        0 | 1 => 1.5,
        2 => 0.75,
        _ => 0.0,
    };
    if good_moves.len() <= 1 && gap >= 0.30 {
        points += 0.5;
    }
    if quiet {
        points += 1.0;
    }
    let tier = match points {
        p if p < 1.5 => Tier::Easy,
        p if p < 3.0 => Tier::Medium,
        p if p < 4.5 => Tier::Hard,
        _ => Tier::Expert,
    };
    let rating_estimate = (500.0 + 250.0 * points).clamp(400.0, 2400.0) as u16;

    let shown = payoff_plies.map_or(8, |p| p as usize + 2);
    let best_line = san_line(pos, &best.pv, shown);
    Some(PracticePosition {
        fen: fen(pos),
        side: pos.turn().into(),
        best: best_line.first()?.clone(),
        best_line,
        good_moves,
        payoff,
        length,
        gap: gap as f32,
        chance: chance as f32,
        quiet_key_move: quiet,
        points,
        tier,
        rating_estimate,
        pitfall,
    })
}

/// Where the best line pays off: the first checkmate, or the first quiet
/// point (no capture next) at which the mover is up `PAYOFF_MATERIAL` on
/// where they started.
pub(crate) fn payoff(start: &Chess, pv: &[String], score: Score) -> Payoff {
    let side: Color = start.turn();
    let balance = |p: &Chess| crate::report::material_balance(p, side);
    let base = balance(start);
    let mut pos = start.clone();
    let moves: Vec<_> = {
        let mut p = start.clone();
        let mut out = Vec::new();
        for uci in pv {
            let Some(m) = parse_uci(&p, uci) else { break };
            p.play_unchecked(m);
            out.push(m);
        }
        out
    };
    for (i, &m) in moves.iter().enumerate() {
        pos.play_unchecked(m);
        let plies = i as u32 + 1;
        if pos.is_checkmate() {
            return Payoff::Mate { plies };
        }
        let quiet_next = moves.get(i + 1).is_none_or(|n| !n.is_capture()) && !pos.is_check();
        let gain = balance(&pos) - base;
        if quiet_next && gain >= PAYOFF_MATERIAL {
            return Payoff::Material { plies, pawns: gain };
        }
    }
    match score {
        // A mate the line didn't play out to the end.
        Score::Mate(n) if n > 0 => Payoff::Mate { plies: (2 * n - 1) as u32 },
        _ => Payoff::Positional,
    }
}

/// One row of the Lichess puzzle database (CSV, CC0): the position after the
/// opponent's first move, which is where the solver starts.
#[derive(Clone, Debug, PartialEq)]
pub struct LichessPuzzle {
    pub id: String,
    pub position: Chess,
    pub rating: Option<u16>,
    pub themes: Vec<String>,
}

/// Parse one line of `lichess_db_puzzle.csv`
/// (PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags).
/// Returns `None` for the header or a line that doesn't parse.
pub fn parse_lichess_puzzle(line: &str) -> Option<LichessPuzzle> {
    let cols: Vec<&str> = line.trim_end().split(',').collect();
    if cols.len() < 3 || cols[0] == "PuzzleId" {
        return None;
    }
    let mut pos: Chess = cols[1]
        .parse::<shakmaty::fen::Fen>()
        .ok()?
        .into_position(shakmaty::CastlingMode::Standard)
        .ok()?;
    let first = parse_uci(&pos, cols[2].split_whitespace().next()?)?;
    pos.play_unchecked(first);
    Some(LichessPuzzle {
        id: cols[0].to_owned(),
        position: pos,
        rating: cols.get(3).and_then(|r| r.parse().ok()),
        themes: cols.get(7).map(|t| t.split_whitespace().map(str::to_owned).collect()).unwrap_or_default(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::review::analysis;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap()
    }

    #[test]
    fn mate_in_one_is_short() {
        // Back rank: Ra8#.
        let p = pos("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1");
        let a = analysis(vec![
            (Score::Mate(1), vec!["a1a8"]),
            (Score::Cp(150), vec!["g1f1"]),
            (Score::Cp(140), vec!["h2h3"]),
        ]);
        let s = score_position(&p, &a).unwrap();
        assert_eq!(s.best, "Ra8#");
        assert_eq!(s.payoff, Payoff::Mate { plies: 1 });
        assert_eq!(s.length, MIN_LENGTH);
        assert_eq!(s.good_moves, vec!["Ra8#"]);
        assert!(!s.quiet_key_move);
        assert_eq!(s.tier, Tier::Medium, "only move, big gap, but immediate: {}", s.points);
    }

    #[test]
    fn knight_fork_pays_off_in_material() {
        // Nc7+ forks king and rook; after the king moves, Nxa8.
        let p = pos("r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1");
        let a = analysis(vec![
            (Score::Cp(600), vec!["d5c7", "e8d7", "c7a8"]),
            (Score::Cp(0), vec!["e1d2", "a8a2"]),
        ]);
        let s = score_position(&p, &a).unwrap();
        assert_eq!(s.best, "Nc7+");
        assert_eq!(s.payoff, Payoff::Material { plies: 3, pawns: 5 });
        assert_eq!(s.length, 3);
        assert_eq!(s.best_line, vec!["Nc7+", "Kd7", "Nxa8"]);
        assert!(s.gap > 0.3);
    }

    #[test]
    fn many_equal_moves_and_no_payoff_is_skipped() {
        let p = Chess::default();
        let a = analysis(vec![
            (Score::Cp(30), vec!["e2e4"]),
            (Score::Cp(28), vec!["d2d4"]),
            (Score::Cp(25), vec!["g1f3"]),
        ]);
        assert!(score_position(&p, &a).is_none());
    }

    #[test]
    fn a_real_mistake_makes_a_defensive_position_worth_practising() {
        // Black must stop Qxf7#; several moves do, Nf6 (played) didn't.
        let p = pos("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3");
        let a = analysis(vec![
            (Score::Cp(-20), vec!["g7g6", "h5f3"]),
            (Score::Cp(-25), vec!["d8e7", "g1f3"]),
            (Score::Cp(-30), vec!["d8f6", "g1f3"]),
        ]);
        assert!(score_position(&p, &a).is_none(), "no payoff, no gap: nothing on its own");
        let s = score_mistake(&p, &a, Pitfall { played: "Nf6".into(), loss: 0.5 }).unwrap();
        assert_eq!(s.good_moves, vec!["g6", "Qe7", "Qf6"]);
        assert_eq!(s.pitfall.unwrap().played, "Nf6");
        assert_eq!(s.length, 5);
    }

    #[test]
    fn won_endgames_are_practised_as_converting() {
        let p = pos("8/8/8/4k3/8/8/8/3QK3 w - - 0 1");
        let a = analysis(vec![
            (Score::Cp(3437), vec!["d1d7", "e5e4"]),
            (Score::Cp(3435), vec!["e1f2", "e5f6"]),
            (Score::Cp(3402), vec!["e1d2", "e5d6"]),
        ]);
        let s = score_position(&p, &a).unwrap();
        assert_eq!(s.payoff, Payoff::Convert);
        assert_eq!(s.length, MAX_LENGTH);
    }

    #[test]
    fn lost_positions_are_skipped() {
        let p = pos("6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1");
        let a = analysis(vec![(Score::Cp(-600), vec!["g1f1"]), (Score::Cp(-900), vec!["h2h3"])]);
        assert!(score_position(&p, &a).is_none());
    }

    #[test]
    fn reads_lichess_puzzle_rows() {
        let header = "PuzzleId,FEN,Moves,Rating,RatingDeviation,Popularity,NbPlays,Themes,GameUrl,OpeningTags";
        assert!(parse_lichess_puzzle(header).is_none());
        let row = "00sHx,q3k1nr/1pp1nQpp/3p4/1P2p3/4P3/B1PP1b2/B5PP/5K2 b k - 0 17,e8d7 a2e6 d7d8 f7f8,1760,80,83,72,mate mateIn2 middlegame short,https://lichess.org/yyznGmXs/black#34,Italian_Game";
        let p = parse_lichess_puzzle(row).unwrap();
        assert_eq!(p.id, "00sHx");
        assert_eq!(p.rating, Some(1760));
        assert_eq!(p.position.turn(), Color::White, "solver moves after the opponent's first move");
        assert!(p.themes.contains(&"mateIn2".to_owned()));
    }
}
