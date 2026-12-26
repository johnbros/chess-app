//! How a line of moves plays out, in beginner terms.
//!
//! A strong player looks at an engine's score and says "that's winning". A
//! player rated 700 needs to see it happen: the moves until something
//! concrete settles (a piece won, a trade finished, a checkmate), and what
//! changed on the board by then. [`settle_line`] walks a line of moves and
//! stops at that point, however many moves it takes, instead of after a
//! fixed number of moves.

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Color, Move, Position};

use crate::facts::{PieceKind, material, parse_uci};
use crate::game::Side;

/// The longest a line is followed, in plies.
pub const MAX_LINE_PLIES: usize = 24;
/// A line with no capture in its first this-many plies is a quiet line: it
/// is shown this far and no further, since nothing concrete happens.
pub const QUIET_LINE_PLIES: usize = 6;
/// A capture this far into a line still belongs to its story: the line is
/// followed to it (a quiet threat that lands a few moves later).
const CAPTURE_HORIZON: usize = 10;
/// After a capture the line is settled once the next this-many moves are not
/// captures and nobody is in check (so a trade isn't cut in half, and a
/// second tactic right after the first is still shown).
const QUIET_AFTER: usize = 3;

/// How a line ends.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LineEnd {
    /// Someone is checkmated.
    Checkmate,
    /// Captures happened and things calmed down with material changed.
    MaterialChanged,
    /// Captures happened and things calmed down with material level: a trade.
    Trade,
    /// Nothing was captured: a quiet line, shown a few moves deep.
    Quiet,
    /// The line stopped before things calmed down (it ran out mid-exchange
    /// or hit the length limit). Searching on from its end can finish it.
    Unfinished,
    /// One side gives check after check and the other can't get away: the
    /// same position comes back, so the game is a draw whatever the material.
    PerpetualCheck,
    /// The same position comes back without checks: a draw by repetition.
    Repetition,
    /// The side to move has no legal move and isn't in check: a draw.
    Stalemate,
}

impl LineEnd {
    /// True when the line ends in a draw, whatever the material says.
    pub fn is_draw(self) -> bool {
        matches!(self, LineEnd::PerpetualCheck | LineEnd::Repetition | LineEnd::Stalemate)
    }
}

/// One line of moves and how it plays out, from one side's point of view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LineStory {
    /// The side whose gains and losses are counted.
    pub side: Side,
    /// The moves shown, SAN.
    pub san: Vec<String>,
    /// The same moves, UCI, so the line can be searched on from its end.
    pub uci: Vec<String>,
    pub end: LineEnd,
    /// Change in (`side`'s material - the other side's), in pawns, from the
    /// start of the line to its end.
    pub material: i32,
    /// Pieces `side` captured along the line.
    pub won: Vec<PieceKind>,
    /// Pieces `side` lost along the line.
    pub lost: Vec<PieceKind>,
    /// Who is checkmated at the end, if anyone.
    pub mated: Option<Side>,
}

impl LineStory {
    /// True when the line stopped at a concrete point.
    pub fn settled(&self) -> bool {
        self.end != LineEnd::Unfinished
    }

    /// The outcome as one number for comparing lines, from `side`'s view:
    /// material in pawns, or ±100 for a checkmate.
    pub fn value(&self) -> i32 {
        match self.mated {
            Some(s) if s == self.side => -100,
            Some(_) => 100,
            // A draw is a draw: extra material doesn't count for anything.
            None if self.end.is_draw() => 0,
            None => self.material,
        }
    }

    /// How many pawns the line gives up when pawns are all it gives up: the
    /// pieces taken on both sides match, and a pawn or two are missing. None
    /// for a line that loses a piece or the exchange, or isn't settled.
    pub fn pawns_given(&self) -> Option<i32> {
        let pieces = |ps: &[PieceKind]| {
            let mut v: Vec<i32> = ps.iter().map(|&p| crate::facts::kind_value(p)).filter(|&v| v > 1).collect();
            v.sort_unstable();
            v
        };
        let given = -self.value();
        (matches!(given, 1 | 2) && self.settled() && pieces(&self.won) == pieces(&self.lost)).then_some(given)
    }

    /// The same line counted from the other side.
    pub fn flipped(&self) -> LineStory {
        LineStory {
            side: self.side.other(),
            material: -self.material,
            won: self.lost.clone(),
            lost: self.won.clone(),
            ..self.clone()
        }
    }

    /// The moves after the first `n`, as a story of their own (same counts,
    /// since they are kept for the whole line).
    /// The same story with its first move left out of the moves shown (the
    /// material still counts it): for a line that starts with a move the
    /// reader already knows.
    pub fn without_first_move(mut self) -> LineStory {
        if !self.san.is_empty() {
            self.san.remove(0);
            self.uci.remove(0);
        }
        self
    }

    pub fn san_from(&self, n: usize) -> Vec<String> {
        self.san.iter().skip(n).cloned().collect()
    }
}

/// Follow `line` (UCI moves) from `start` until it settles, counting
/// material for `side`.
///
/// - A checkmate ends it.
/// - Once something has been captured, it ends at the first point where
///   nobody is in check and the next three moves are not captures: the trade
///   or the win is complete. At least the first two moves are always shown
///   (the move and the answer to it).
/// - With no capture in the first ten moves, it is a quiet line and is cut
///   at six moves.
/// - If the moves run out (or hit [`MAX_LINE_PLIES`]) before that, it is
///   [`LineEnd::Unfinished`]: search on from the end and call this again with
///   the longer line.
pub fn settle_line(start: &Chess, line: &[String], side: Color) -> LineStory {
    let mut moves: Vec<Move> = Vec::new();
    let mut positions: Vec<Chess> = vec![start.clone()];
    for uci in line.iter().take(MAX_LINE_PLIES) {
        let pos = positions.last().expect("start");
        let Some(m) = parse_uci(pos, uci) else { break };
        let mut next = pos.clone();
        next.play_unchecked(m);
        moves.push(m);
        positions.push(next);
    }
    let first_capture = moves.iter().position(|m| m.is_capture() || m.is_promotion());
    // A draw anywhere in the line is the story: a stalemate, or a position
    // that comes back (the engine only repeats when it can't do better).
    let draw = draw_in(&positions);

    let quiet_after = |i: usize| -> Option<bool> {
        // Is the position after `i` plies calm? None when we can't tell
        // because the line runs out before we can see.
        if positions[i].is_check() {
            return Some(false);
        }
        for k in i..i + QUIET_AFTER {
            match moves.get(k) {
                Some(m) if m.is_capture() || m.is_promotion() => return Some(false),
                Some(_) => {}
                None if k == i => {
                    // The line ends here. Calm unless the last move was a
                    // capture that can be answered by taking back.
                    let last = moves[i - 1];
                    let recapture = last.is_capture()
                        && positions[i].legal_moves().iter().any(|r| r.is_capture() && r.to() == last.to());
                    return if recapture { None } else { Some(true) };
                }
                None => return Some(true),
            }
        }
        Some(true)
    };

    let mut cut = moves.len();
    let mut end = LineEnd::Unfinished;
    // A checkmate anywhere in the line is the story, however quiet the moves
    // before it.
    let mate_at = positions.iter().position(Chess::is_checkmate);
    for (i, pos) in positions.iter().enumerate().skip(1) {
        if mate_at.is_none()
            && let Some((at, kind)) = draw
        {
            if i == at {
                cut = i;
                end = kind;
                break;
            }
            continue;
        }
        if mate_at.is_some() && Some(i) != mate_at {
            continue;
        }
        if pos.is_checkmate() {
            cut = i;
            end = LineEnd::Checkmate;
            break;
        }
        match first_capture {
            Some(c) if c < CAPTURE_HORIZON.min(moves.len()) => {
                if i > c && i >= 2.min(moves.len()) {
                    match quiet_after(i) {
                        Some(true) => {
                            cut = i;
                            end = LineEnd::Trade; // material decides below
                            break;
                        }
                        None => {
                            cut = i;
                            break;
                        }
                        Some(false) => {}
                    }
                }
            }
            _ => {
                if i >= QUIET_LINE_PLIES.min(moves.len()) && quiet_after(i) != Some(false) {
                    cut = i;
                    end = LineEnd::Quiet;
                    break;
                }
            }
        }
    }
    if moves.is_empty() {
        end = LineEnd::Quiet;
        cut = 0;
    }

    let balance = |p: &Chess| material(p, side) - material(p, !side);
    // A long line that comes back to even material says nothing more than
    // its first few moves: show those, ending at a calm, even point.
    if end != LineEnd::Checkmate
        && !end.is_draw()
        && cut > QUIET_LINE_PLIES
        && balance(&positions[cut]) == balance(start)
        && let Some(i) = (2..=QUIET_LINE_PLIES.min(cut))
            .rev()
            .find(|&i| balance(&positions[i]) == balance(start) && quiet_after(i) == Some(true))
    {
        end = if moves[..i].iter().any(|m| m.is_capture()) { LineEnd::Trade } else { LineEnd::Quiet };
        cut = i;
    }
    let net = balance(&positions[cut]) - balance(start);
    if end == LineEnd::Trade && net != 0 {
        end = LineEnd::MaterialChanged;
    }
    let mut story = LineStory {
        side: side.into(),
        san: Vec::new(),
        uci: Vec::new(),
        end,
        material: net,
        won: Vec::new(),
        lost: Vec::new(),
        mated: positions[cut].is_checkmate().then(|| positions[cut].turn().into()),
    };
    for (pos, m) in positions.iter().zip(&moves).take(cut) {
        if let Some(victim) = m.capture() {
            if pos.turn() == side {
                story.won.push(victim.into());
            } else {
                story.lost.push(victim.into());
            }
        }
        story.san.push(SanPlus::from_move(pos.clone(), *m).to_string());
        story.uci.push(UciMove::from_standard(*m).to_string());
    }
    story
}

/// Where a line runs into a draw, if it does: the first stalemate, or the
/// first position that comes back with the same side to move. A position
/// that comes back while one side checks with every move is a perpetual
/// check; without the checks it is a repetition.
fn draw_in(positions: &[Chess]) -> Option<(usize, LineEnd)> {
    let same = |a: &Chess, b: &Chess| {
        a.board() == b.board() && a.turn() == b.turn() && a.castles().castling_rights() == b.castles().castling_rights()
    };
    for r in 1..positions.len() {
        if positions[r].is_stalemate() {
            return Some((r, LineEnd::Stalemate));
        }
        let Some(k) = (0..r).rev().find(|&k| (r - k) % 2 == 0 && same(&positions[k], &positions[r]))
        else {
            continue;
        };
        // The side that moved first from the repeated position: does every
        // one of its moves until the position comes back give check?
        let checks = |first: usize| (first..r).step_by(2).all(|j| positions[j + 1].is_check());
        let perpetual = checks(k) || checks(k + 1);
        return Some((r, if perpetual { LineEnd::PerpetualCheck } else { LineEnd::Repetition }));
    }
    None
}

/// A line made of the moves a model picks one at a time (for example the
/// moves human players would most likely make), followed until it settles.
/// `pick` gets the positions so far (oldest first) and returns the next
/// move, or None to stop.
pub fn settle_with(
    history: &[Chess],
    side: Color,
    pick: &mut dyn FnMut(&[Chess]) -> Option<Move>,
) -> LineStory {
    let start = history.last().cloned().expect("a position");
    let mut positions: Vec<Chess> = history.to_vec();
    let mut line = Vec::new();
    for _ in 0..MAX_LINE_PLIES {
        let pos = positions.last().expect("position");
        if pos.is_game_over() {
            break;
        }
        // Stop picking once the line so far has settled on its own: more
        // moves would only be the model wandering on.
        if line.len() >= 2 {
            let s = settle_line(&start, &line, side);
            if s.settled() && s.uci.len() < line.len() {
                return s;
            }
        }
        let Some(m) = pick(&positions) else { break };
        let mut next = pos.clone();
        next.play_unchecked(m);
        line.push(UciMove::from_standard(m).to_string());
        positions.push(next);
    }
    settle_line(&start, &line, side)
}

/// What a line wins and loses with the trades taken out: pieces of the same
/// kind taken on both sides cancel.
pub struct Net {
    pub won: Vec<PieceKind>,
    pub lost: Vec<PieceKind>,
    pub traded: Vec<PieceKind>,
}

impl Net {
    pub fn of(s: &LineStory) -> Net {
        let mut net = Net { won: s.won.clone(), lost: Vec::new(), traded: Vec::new() };
        for &p in &s.lost {
            match net.won.iter().position(|&q| q == p) {
                Some(i) => {
                    net.won.remove(i);
                    net.traded.push(p);
                }
                None => net.lost.push(p),
            }
        }
        net
    }
}

/// The material story of a line in plain words, from `side`'s view:
/// "you win a knight", "you lose a rook for a bishop", "the pieces are
/// traded evenly", "you are checkmated". `you`/`they` are filled by the
/// caller's voice; here the words use {you}, {your}, {they}, {their}.
pub fn outcome_words(s: &LineStory) -> String {
    if let Some(m) = s.mated {
        return if m == s.side { "{they} checkmate {you_obj}".into() } else { "{you} checkmate {them}".into() };
    }
    let names = piece_names;
    let Net { won: won_left, lost: lost_left, traded } = Net::of(s);
    if s.end.is_draw() {
        let why = match s.end {
            LineEnd::PerpetualCheck => "the checks never stop, so the game is a draw",
            LineEnd::Stalemate => "it's stalemate, so the game is a draw",
            _ => "the same moves keep repeating, so the game is a draw",
        };
        // What was won on the way, and why it doesn't count.
        let mut plain = s.clone();
        plain.end = LineEnd::Trade;
        let material = outcome_words(&plain);
        return if s.won.is_empty() && s.lost.is_empty() || plain.material == 0 {
            why.into()
        } else {
            format!("{material}, but {why}")
        };
    }
    if s.won.is_empty() && s.lost.is_empty() {
        return "nothing is won or lost".into();
    }
    let (won, lost) = (names(&won_left), names(&lost_left));
    let tail = |s: &str| if traded.is_empty() { format!(", and come out {s}") } else { String::new() };
    let core = match (s.material.signum(), won.is_empty(), lost.is_empty()) {
        (_, true, true) | (0, _, _) => return "the pieces are traded evenly".into(),
        (1, false, true) => format!("{{you}} win {won}"),
        (-1, true, false) => format!("{{you}} lose {lost}"),
        (1, _, _) => format!("{{you}} win {won} for {lost}{}", tail("ahead")),
        _ => format!("{{you}} lose {lost} for {won}{}", tail("behind")),
    };
    if traded.contains(&PieceKind::Queen) {
        format!("{core}, after trading queens")
    } else if traded.is_empty() {
        core
    } else {
        format!("{core}, after some trades")
    }
}

/// "a knight", "two pawns", "a rook and a pawn": pieces in words, the most
/// valuable first.
pub fn piece_names(ps: &[PieceKind]) -> String {
    let mut counts: Vec<(PieceKind, usize)> = Vec::new();
    for &p in ps {
        match counts.iter_mut().find(|(q, _)| *q == p) {
            Some((_, n)) => *n += 1,
            None => counts.push((p, 1)),
        }
    }
    counts.sort_by_key(|(p, _)| std::cmp::Reverse(crate::facts::kind_value(*p)));
    let parts: Vec<String> = counts
        .iter()
        .map(|(p, n)| match n {
            1 => crate::words::with_article(p.name()),
            n => format!("{} {}s", number(*n), p.name()),
        })
        .collect();
    match parts.len() {
        0 => String::new(),
        1 => parts[0].clone(),
        n => format!("{} and {}", parts[..n - 1].join(", "), parts[n - 1]),
    }
}

fn number(n: usize) -> &'static str {
    match n {
        2 => "two",
        3 => "three",
        4 => "four",
        5 => "five",
        6 => "six",
        7 => "seven",
        _ => "several",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap()
    }

    fn uci(moves: &str) -> Vec<String> {
        moves.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn checks_that_never_stop_make_a_draw_whatever_the_material() {
        // Up a rook and more, the queen takes on a7 and leaves g2 unguarded:
        // the rook takes there and the queen checks forever.
        let p = pos("5kr1/pQ5p/4pp2/2p2n2/2P4q/P1B5/P4PPP/R4RK1 w - - 0 26");
        let s = settle_line(&p, &uci("b7a7 g8g2 g1g2 h4g4 g2h1 g4f3 h1g1 f3g4 g1h1 g4f3"), Color::White);
        assert_eq!(s.end, LineEnd::PerpetualCheck);
        assert!(s.material > 0, "the rook is still won on the way");
        assert_eq!(s.value(), 0, "but a draw is a draw");
        assert_eq!(outcome_words(&s), "{you} win a rook, after some trades, but the checks never stop, so the game is a draw");
    }

    #[test]
    fn a_stalemate_is_a_draw() {
        let p = pos("k7/8/8/8/8/8/8/1Q5K w - - 0 1");
        let s = settle_line(&p, &uci("b1b6"), Color::White);
        assert_eq!(s.end, LineEnd::Stalemate);
        assert_eq!(s.value(), 0);
        assert_eq!(outcome_words(&s), "it's stalemate, so the game is a draw");
    }

    fn line(s: &str) -> Vec<String> {
        s.split_whitespace().map(str::to_owned).collect()
    }

    #[test]
    fn mate_ends_the_line() {
        // Scholar's mate: Qxf7# ends it, whatever the engine says after.
        let p = pos("r1bqkb1r/pppp1ppp/2n2n2/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR w KQkq - 4 4");
        let s = settle_line(&p, &line("h5f7"), Color::White);
        assert_eq!(s.end, LineEnd::Checkmate);
        assert_eq!(s.san, vec!["Qxf7#"]);
        assert_eq!(s.mated, Some(Side::Black));
        assert_eq!(s.value(), 100);
        assert_eq!(s.flipped().value(), -100);
    }

    #[test]
    fn a_trade_runs_to_the_recapture_and_stops() {
        // 1.e4 e5 2.Nf3 Nc6 3.Bb5 a6: Bxc6 dxc6 then quiet moves.
        let p = pos("r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4");
        let s = settle_line(&p, &line("b5c6 d7c6 e1g1 f7f6 d2d4 e5d4 f3d4 c6c5"), Color::White);
        assert_eq!(s.end, LineEnd::Trade);
        assert_eq!(s.san, vec!["Bxc6", "dxc6"]);
        assert_eq!(s.material, 0);
        assert_eq!(outcome_words(&s), "the pieces are traded evenly");
    }

    #[test]
    fn a_fork_is_shown_until_the_piece_falls() {
        // Check and attack the rook at once, then take it: three plies.
        let p = pos("r3k3/8/8/3N4/8/8/8/4K3 w - - 0 1");
        let s = settle_line(&p, &line("d5c7 e8d7 c7a8 d7c6 e1e2 c6b7 e2e3 h7h6"), Color::White);
        assert_eq!(s.end, LineEnd::MaterialChanged);
        assert_eq!(s.san, vec!["Nc7+", "Kd7", "Nxa8"]);
        assert_eq!(s.material, 5);
        assert_eq!(outcome_words(&s), "{you} win a rook");
        // A free piece: the take and the answer to it.
        let p = pos("r3k2r/ppp2ppp/2n5/3q4/3P4/2N5/PPP2PPP/R2QK2R w KQkq - 0 1");
        let s = settle_line(&p, &line("c3d5 e8c8 c2c4 h8e8 e1g1 c6d4"), Color::White);
        assert_eq!(s.san, vec!["Nxd5", "O-O-O"]);
        assert_eq!(outcome_words(&s), "{you} win a queen");
    }

    #[test]
    fn quiet_lines_stop_at_six() {
        let p = Chess::default();
        let s = settle_line(&p, &line("e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 d2d3 f8c5 e1g1 d7d6"), Color::White);
        assert_eq!(s.end, LineEnd::Quiet);
        assert_eq!(s.san.len(), 6);
    }

    #[test]
    fn a_mate_after_quiet_moves_is_still_shown() {
        // Six quiet moves, then the queen mates: the line is not cut at six.
        let p = Chess::default();
        let s = settle_line(&p, &line("f2f3 e7e5 a2a3 d7d5 b2b3 f8c5 g2g4 d8h4"), Color::Black);
        assert_eq!(s.end, LineEnd::Checkmate);
        assert_eq!(s.san.len(), 8);
        assert_eq!(s.value(), 100);
    }

    #[test]
    fn long_even_lines_are_cut_to_their_first_moves() {
        // A quiet start, then trades from move seven that settle even: the
        // trades add nothing, so the line stops at the last calm point in
        // its first six moves (before the trades come into view).
        let p = Chess::default();
        let s = settle_line(&p, &line("e2e4 e7e5 g1f3 b8c6 f1c4 g8f6 d2d4 e5d4 f3d4 c6d4 d1d4 d7d6"), Color::White);
        assert_eq!(s.value(), 0);
        assert_eq!(s.san, ["e4", "e5", "Nf3", "Nc6"]);
        assert_eq!(s.end, LineEnd::Quiet);
    }

    #[test]
    fn trades_are_left_out_of_what_is_won() {
        let story = |won: Vec<PieceKind>, lost: Vec<PieceKind>| LineStory {
            side: Side::White,
            san: vec![],
            uci: vec![],
            end: LineEnd::MaterialChanged,
            material: won.iter().map(|&p| crate::facts::kind_value(p)).sum::<i32>()
                - lost.iter().map(|&p| crate::facts::kind_value(p)).sum::<i32>(),
            won,
            lost,
            mated: None,
        };
        use PieceKind::*;
        assert_eq!(outcome_words(&story(vec![Queen, Pawn], vec![Queen])), "{you} win a pawn, after trading queens");
        assert_eq!(outcome_words(&story(vec![Pawn, Pawn], vec![Knight])), "{you} lose a knight for two pawns, and come out behind");
        assert_eq!(
            outcome_words(&story(vec![Rook, Pawn], vec![Rook, Queen, Pawn, Pawn])),
            "{you} lose a queen and a pawn, after some trades"
        );
        assert_eq!(outcome_words(&story(vec![Bishop], vec![Knight])), "the pieces are traded evenly");
    }

    #[test]
    fn running_out_mid_exchange_is_unfinished() {
        // White takes on c6 and the line stops: black can take back.
        let p = pos("r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4");
        let s = settle_line(&p, &line("b5c6"), Color::White);
        assert_eq!(s.end, LineEnd::Unfinished);
        assert_eq!(s.material, 3);
        let s = settle_line(&p, &line("b5c6 d7c6"), Color::White);
        assert_eq!(s.end, LineEnd::Trade);
    }

    #[test]
    fn model_lines_stop_when_settled() {
        let p = pos("r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4");
        let script = line("b5c6 d7c6 e1g1 f7f6 d2d4 g8e7 c1e3 c8g4");
        let mut k = 0;
        let s = settle_with(&[p], Color::White, &mut |h| {
            let m = parse_uci(h.last().unwrap(), &script[k]);
            k += 1;
            m
        });
        assert_eq!(s.san, vec!["Bxc6", "dxc6"]);
        assert!(k <= 5, "stopped asking soon after it settled ({k})");
    }
}
