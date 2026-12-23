//! The fact layer: concrete, checkable statements about one move.
//!
//! Every fact here is computed in code from the board and the engine's lines,
//! never guessed by a language model. Explainers (templates, Apple's on-device
//! model, a fine-tuned model) only put these facts into words, so whatever
//! they say can be traced back to something true on the board.

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Bitboard, Chess, Color, Move, Position, Role, Square, attacks};

use crate::engine::{EngineLine, Score};

/// How many plies of a mating line we show.
const MATERIAL_HORIZON: usize = 10;
/// How many plies of an engine line we look at when counting material.
/// Long enough to see a quiet threat land (move, threat, defence, capture,
/// recapture), short enough that the engine's later guesses don't count.
const SWING_PLIES: usize = 6;
/// A line is followed past `SWING_PLIES` while an exchange is still going
/// (the next move captures or answers check), up to this many plies, so a
/// trade is never counted half done.
const MAX_SWING_PLIES: usize = 12;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PieceKind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl PieceKind {
    pub fn name(self) -> &'static str {
        match self {
            PieceKind::Pawn => "pawn",
            PieceKind::Knight => "knight",
            PieceKind::Bishop => "bishop",
            PieceKind::Rook => "rook",
            PieceKind::Queen => "queen",
            PieceKind::King => "king",
        }
    }
}

impl From<Role> for PieceKind {
    fn from(role: Role) -> Self {
        match role {
            Role::Pawn => PieceKind::Pawn,
            Role::Knight => PieceKind::Knight,
            Role::Bishop => PieceKind::Bishop,
            Role::Rook => PieceKind::Rook,
            Role::Queen => PieceKind::Queen,
            Role::King => PieceKind::King,
        }
    }
}

/// A piece standing on a square.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PieceOn {
    pub piece: PieceKind,
    pub square: String,
}

/// A concrete statement about the move being reviewed. "You" in the docs
/// below is the player who made the move; "they" is the opponent.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Fact {
    /// After your move they can force checkmate.
    AllowsMate {
        mate_in: u32,
        /// Their first move of the mating line, in SAN.
        first_move: String,
    },
    /// You had a forced checkmate and didn't play it.
    MissedMate { mate_in: u32, line: Vec<String> },
    /// Your move starts (or continues) a forced checkmate.
    ForcesMate { mate_in: u32, line: Vec<String> },
    /// Your move left a piece where their best reply simply takes it.
    HangingPiece {
        piece: PieceOn,
        /// True when the piece is the one you just moved.
        just_moved: bool,
        /// True when the same capture was already possible before your move:
        /// you missed their threat rather than creating it.
        already_attacked: bool,
        /// False: nothing defends it. True: it is defended, but the attacker
        /// is worth less, so the trade still loses material.
        defended: bool,
        captured_by: PieceKind,
        reply: String,
    },
    /// Their best reply attacks two or more of your pieces at once.
    AllowsFork { attacker: PieceOn, targets: Vec<PieceOn>, reply: String },
    /// Your best move would have attacked two or more of their pieces at once.
    MissedFork { attacker: PieceOn, targets: Vec<PieceOn>, best_move: String },
    /// Following the engine's line after your move, you end up down material.
    LosesMaterial {
        /// Net loss in pawns (3 = a knight or bishop).
        pawns: i32,
        lost: Vec<PieceKind>,
        line: Vec<String>,
    },
    /// The best move would have won material. `recapture` is true when it
    /// takes back what the opponent just captured.
    MissedMaterial { pawns: i32, won: Vec<PieceKind>, line: Vec<String>, recapture: bool },
    /// Following the engine's line after your move, you come out ahead.
    WinsMaterial { pawns: i32, won: Vec<PieceKind>, line: Vec<String> },
    /// The best move was far better than any alternative: an only move.
    /// `found` is true when you played it.
    OnlyMove { best_move: String, second_best: String, found: bool },
    /// For a good move: a tempting alternative and what goes wrong after it,
    /// from the engine's line for that alternative.
    AlternativeFails {
        alternative: String,
        line: Vec<String>,
        /// Net material the alternative loses along its line, in pawns (0 = none).
        loses_pawns: i32,
        /// Set when the alternative lets them force mate.
        allows_mate_in: Option<u32>,
        /// How much worse your winning chances are after it, 0.0 to 1.0.
        win_chance_drop: f32,
    },
}

/// The teaching idea a moment is about, derived from its facts.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Concept {
    Checkmate,
    HangingPiece,
    Fork,
    MaterialTactic,
    OnlyMove,
    /// No tactic found: the move was worse for positional or long-term reasons.
    Positional,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Opening,
    Middlegame,
    Endgame,
}

/// Rough game phase from the pieces left on the board.
pub fn phase(pos: &Chess) -> Phase {
    let board = pos.board();
    let pieces = (board.occupied() & !board.pawns() & !board.kings()).count();
    if pieces <= 6 {
        Phase::Endgame
    } else if pos.fullmoves().get() <= 12 && pieces >= 12 {
        Phase::Opening
    } else {
        Phase::Middlegame
    }
}

/// Pick the concept a set of facts is mostly about.
pub fn concept(facts: &[Fact]) -> Concept {
    let has = |f: fn(&Fact) -> bool| facts.iter().any(f);
    if has(|f| matches!(f, Fact::AllowsMate { .. } | Fact::MissedMate { .. } | Fact::ForcesMate { .. })) {
        Concept::Checkmate
    } else if has(|f| matches!(f, Fact::HangingPiece { .. })) {
        Concept::HangingPiece
    } else if has(|f| matches!(f, Fact::AllowsFork { .. } | Fact::MissedFork { .. })) {
        Concept::Fork
    } else if has(|f| {
        matches!(f, Fact::LosesMaterial { .. } | Fact::MissedMaterial { .. } | Fact::WinsMaterial { .. })
    }) {
        Concept::MaterialTactic
    } else if has(|f| matches!(f, Fact::OnlyMove { .. })) {
        Concept::OnlyMove
    } else {
        Concept::Positional
    }
}

/// Everything the fact finder needs about one move.
pub struct MoveContext<'a> {
    pub before: &'a Chess,
    pub played: Move,
    pub after: &'a Chess,
    /// The opponent's previous move, used to spot recaptures.
    pub last_move: Option<Move>,
    /// Engine lines for `before` (the mover to play), best first.
    pub before_lines: &'a [EngineLine],
    /// Engine lines for `after` (the opponent to play), best first.
    pub after_lines: &'a [EngineLine],
}

/// Compute the facts for a move.
pub fn find_facts(ctx: &MoveContext<'_>) -> Vec<Fact> {
    let mut facts = Vec::new();
    let mover = ctx.before.turn();
    let best = ctx.before_lines.first();
    let reply = ctx.after_lines.first();
    let best_move = best.and_then(|l| parse_uci(ctx.before, l.pv.first()?));
    let played_is_best = best_move == Some(ctx.played);

    // Mates.
    if let Some(reply) = reply {
        let already_lost = matches!(best.map(|b| b.score), Some(Score::Mate(m)) if m < 0);
        if let Score::Mate(n) = reply.score
            && n > 0 && !already_lost
                && let Some(first) = san_line(ctx.after, &reply.pv, 1).into_iter().next() {
                    facts.push(Fact::AllowsMate { mate_in: n as u32, first_move: first });
                }
    }
    if let (Some(best), false) = (best, played_is_best) {
        let still_mating = ctx.after.is_checkmate()
            || matches!(reply.map(|r| r.score), Some(Score::Mate(m)) if m < 0);
        if let Score::Mate(n) = best.score
            && n > 0 && !still_mating {
                facts.push(Fact::MissedMate {
                    mate_in: n as u32,
                    line: san_line(ctx.before, &best.pv, (2 * n as usize).min(MATERIAL_HORIZON)),
                });
            }
    }

    if let Some(reply) = reply {
        if let Score::Mate(m) = reply.score
            && m < 0 {
                let mut line = vec![UciMove::from_standard(ctx.played).to_string()];
                line.extend(reply.pv.iter().cloned());
                let mate_in = (-m) as u32 + 1;
                facts.push(Fact::ForcesMate {
                    mate_in,
                    line: san_line(ctx.before, &line, (2 * mate_in as usize).min(MATERIAL_HORIZON)),
                });
            }
    } else if ctx.after.is_checkmate() {
        facts.push(Fact::ForcesMate { mate_in: 1, line: vec![san(ctx.before, ctx.played)] });
    }

    // Material along the line that follows the played move.
    let reply_moves: Vec<String> = reply.map(|r| r.pv.clone()).unwrap_or_default();
    let mut played_line = vec![UciMove::from_standard(ctx.played).to_string()];
    played_line.extend(reply_moves.iter().cloned());
    let played_swing = material_swing(ctx.before, &played_line, mover);

    // Material along the best line.
    let best_swing = match (best, played_is_best) {
        (Some(best), false) => Some(material_swing(ctx.before, &best.pv, mover)),
        _ => None,
    };

    // Hanging piece: their best reply captures something of ours that was
    // undefended or attacked by a cheaper piece, and we come out behind.
    if let Some(reply_move) = reply.and_then(|r| parse_uci(ctx.after, r.pv.first()?)) {
        if let Some(victim) = reply_move.capture() {
            let sq = reply_move.to();
            let board = ctx.after.board();
            let defenders = board.attacks_to(sq, mover, board.occupied());
            let attacker_value = value(reply_move.role());
            let defended = defenders.any();
            let hanging = !defended || attacker_value < value(victim);
            if hanging && played_swing.net < 0 && victim != Role::King {
                let just_moved = sq == ctx.played.to();
                // Was the same piece already attacked by the same enemy piece?
                let already_attacked = !just_moved
                    && reply_move.from().is_some_and(|from| {
                        ctx.before.board().piece_at(from) == ctx.after.board().piece_at(from)
                            && ctx.before.board().piece_at(sq) == ctx.after.board().piece_at(sq)
                            && ctx.before.board().attacks_from(from).contains(sq)
                    });
                facts.push(Fact::HangingPiece {
                    piece: PieceOn { piece: victim.into(), square: sq.to_string() },
                    just_moved,
                    already_attacked,
                    defended,
                    captured_by: reply_move.role().into(),
                    reply: san(ctx.after, reply_move),
                });
            }
        }

        // Fork by their reply.
        let mut after_reply = ctx.after.clone();
        after_reply.play_unchecked(reply_move);
        if (played_swing.net <= -2 || matches!(reply.map(|r| r.score), Some(Score::Mate(n)) if n > 0))
            && let Some((attacker, targets)) = fork(&after_reply, reply_move.to(), mover) {
                facts.push(Fact::AllowsFork { attacker, targets, reply: san(ctx.after, reply_move) });
            }
    }

    // Fork the best move would have made.
    if let (Some(bm), false) = (best_move, played_is_best)
        && best_swing.as_ref().is_some_and(|s| s.net >= 2) {
            let mut after_best = ctx.before.clone();
            after_best.play_unchecked(bm);
            if let Some((attacker, targets)) = fork(&after_best, bm.to(), !mover) {
                facts.push(Fact::MissedFork { attacker, targets, best_move: san(ctx.before, bm) });
            }
        }

    if played_swing.net < 0 {
        facts.push(Fact::LosesMaterial {
            pawns: -played_swing.net,
            lost: played_swing.lost.clone(),
            line: san_line(ctx.before, &played_line, played_swing.plies),
        });
    }
    // Taking back what the opponent just took restores the balance; it isn't a win.
    let recapture_credit = |m: Move| match ctx.last_move {
        Some(last) if m.is_capture() && m.to() == last.to() => last.capture().map_or(0, value),
        _ => 0,
    };
    let played_gain = played_swing.net - recapture_credit(ctx.played);
    if played_gain > 0 {
        facts.push(Fact::WinsMaterial {
            pawns: played_gain,
            won: played_swing.won.clone(),
            line: san_line(ctx.before, &played_line, played_swing.plies),
        });
    }
    if let (Some(best), Some(swing)) = (best, best_swing.as_ref())
        && swing.net >= 1 && swing.net > played_swing.net {
            facts.push(Fact::MissedMaterial {
                pawns: swing.net,
                won: swing.won.clone(),
                line: san_line(ctx.before, &best.pv, swing.plies),
                recapture: best_move.is_some_and(|m| recapture_credit(m) > 0),
            });
        }

    // Only move: the best move is far ahead of the second best.
    if let (Some(best), Some(second)) = (best, ctx.before_lines.get(1)) {
        let gap = best.score.win_chance() - second.score.win_chance();
        let best_san = san_line(ctx.before, &best.pv, 1);
        let second_san = san_line(ctx.before, &second.pv, 1);
        // Taking back a piece is "only" in the obvious sense; not worth a fact.
        let obvious = best_move.is_some_and(|m| recapture_credit(m) > 0);
        if gap >= 0.20 && !obvious
            && let (Some(b), Some(s)) = (best_san.first(), second_san.first()) {
                facts.push(Fact::OnlyMove {
                    best_move: b.clone(),
                    second_best: s.clone(),
                    found: played_is_best,
                });
            }
    }

    // For a good move, say why the other candidates fall short.
    let played_chance = reply.map(|r| r.score.flip().win_chance());
    let best_chance = best.map(|b| b.score.win_chance());
    let played_is_good = played_is_best
        || matches!((played_chance, best_chance), (Some(p), Some(b)) if b - p < 0.05);
    if played_is_good {
        let reference = played_chance.or(best_chance).unwrap_or(0.5);
        for alt in ctx.before_lines.iter() {
            let Some(alt_move) = alt.pv.first().and_then(|u| parse_uci(ctx.before, u)) else {
                continue;
            };
            if alt_move == ctx.played {
                continue;
            }
            let drop = reference - alt.score.win_chance();
            if drop < 0.10 {
                continue;
            }
            let swing = material_swing(ctx.before, &alt.pv, mover);
            let allows_mate_in = match alt.score {
                Score::Mate(m) if m < 0 => Some((-m) as u32),
                _ => None,
            };
            let plies = if allows_mate_in.is_some() { MATERIAL_HORIZON } else { swing.plies.max(2) };
            facts.push(Fact::AlternativeFails {
                alternative: san(ctx.before, alt_move),
                line: san_line(ctx.before, &alt.pv, plies),
                loses_pawns: (-swing.net).max(0),
                allows_mate_in,
                win_chance_drop: drop as f32,
            });
        }
    }

    // When mate is on the board, material counts and "why not X" are noise.
    let mates = facts.iter().any(|f| matches!(f, Fact::AllowsMate { .. } | Fact::MissedMate { .. }));
    let forces = facts.iter().any(|f| matches!(f, Fact::ForcesMate { .. }));
    if mates || forces {
        facts.retain(|f| {
            !matches!(f, Fact::LosesMaterial { .. } | Fact::WinsMaterial { .. } | Fact::MissedMaterial { .. })
                && !(forces && matches!(f, Fact::AlternativeFails { .. }))
        });
    }
    facts
}

/// Material count in pawns (king excluded).
pub fn material(pos: &Chess, color: Color) -> i32 {
    let m = pos.board().material_side(color);
    i32::from(m.pawn)
        + 3 * i32::from(m.knight)
        + 3 * i32::from(m.bishop)
        + 5 * i32::from(m.rook)
        + 9 * i32::from(m.queen)
}

/// What a piece kind is worth, in pawns (the king counts as 100).
pub fn kind_value(kind: PieceKind) -> i32 {
    match kind {
        PieceKind::Pawn => 1,
        PieceKind::Knight | PieceKind::Bishop => 3,
        PieceKind::Rook => 5,
        PieceKind::Queen => 9,
        PieceKind::King => 100,
    }
}

pub(crate) fn value(role: Role) -> i32 {
    match role {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 100,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Swing {
    /// Change in (our material - their material), in pawns.
    pub net: i32,
    pub lost: Vec<PieceKind>,
    pub won: Vec<PieceKind>,
    /// How many plies of the line were counted.
    pub plies: usize,
}

/// Material change for `side` along a line of UCI moves starting at `start`.
///
/// Stops at a quiet point: the first ply (from the second on) after which the
/// next move is not a capture and nobody is in check, so we don't count half
/// of an exchange.
pub(crate) fn material_swing(start: &Chess, line: &[String], side: Color) -> Swing {
    let balance = |p: &Chess| material(p, side) - material(p, !side);
    let base = balance(start);
    let mut pos = start.clone();
    let mut moves = Vec::new();
    for uci in line.iter().take(MAX_SWING_PLIES) {
        let Some(m) = parse_uci(&pos, uci) else { break };
        // Past the horizon, only finish an exchange already under way: a
        // recapture on the square just taken on, or a reply to check. A
        // fresh capture there is the engine guessing, not this exchange.
        if moves.len() >= SWING_PLIES {
            let recapture = moves.last().is_some_and(|(_, prev): &(Chess, Move)| {
                prev.is_capture() && m.is_capture() && m.to() == prev.to()
            });
            if !recapture && !pos.is_check() {
                break;
            }
        }
        moves.push((pos.clone(), m));
        pos.play_unchecked(m);
    }

    // Quiet points: after ply i (from the second on), the next move is not a
    // capture and nobody is in check; the end of the line also counts. The
    // swing is the material at the last quiet point, reported at the first
    // quiet point that already shows it, so lines stay short.
    let mut balances = Vec::with_capacity(moves.len() + 1);
    let mut end = start.clone();
    balances.push(base);
    for (_, m) in &moves {
        end.play_unchecked(*m);
        balances.push(balance(&end));
    }
    let quiet: Vec<usize> = (2.min(moves.len())..=moves.len())
        .filter(|&i| i == moves.len() || (!moves[i].1.is_capture() && !moves[i].0.is_check()))
        .collect();
    let final_net = quiet.last().map_or(0, |&i| balances[i] - base);
    let cut = quiet.iter().copied().find(|&i| balances[i] - base == final_net).unwrap_or(moves.len());

    let mut swing = Swing { plies: cut, net: final_net, ..Default::default() };
    for (p, m) in moves.iter().take(cut) {
        if let Some(victim) = m.capture() {
            if p.turn() == side {
                swing.won.push(victim.into());
            } else {
                swing.lost.push(victim.into());
            }
        }
    }
    swing
}

/// If the piece on `from` attacks two or more valuable pieces of `victim`,
/// return it and its targets. A target is valuable when it is the king, is
/// worth more than the attacker, or is undefended.
pub(crate) fn fork(pos: &Chess, from: Square, victim: Color) -> Option<(PieceOn, Vec<PieceOn>)> {
    let board = pos.board();
    let piece = board.piece_at(from)?;
    if piece.color == victim {
        return None;
    }
    let hits: Bitboard = attacks::attacks(from, piece, board.occupied()) & board.by_color(victim);
    let mut targets = Vec::new();
    for sq in hits {
        let Some(target) = board.piece_at(sq) else { continue };
        let undefended = !board.attacks_to(sq, victim, board.occupied()).any();
        if (target.role == Role::King || value(target.role) > value(piece.role) || undefended)
            && (target.role != Role::Pawn || undefended) {
                targets.push(PieceOn { piece: target.role.into(), square: sq.to_string() });
            }
    }
    (targets.len() >= 2).then(|| (PieceOn { piece: piece.role.into(), square: from.to_string() }, targets))
}

/// Parse one UCI move in a position, or None if it is not legal there.
/// What a move stopped guarding that the answer then goes after: the
/// square the reply lands on, if the moved piece covered it before the move
/// and doesn't after. `.1` is the reader's piece that stood there, if any
/// (a pawn the reply takes); `.0` is the piece that moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LeftGuard {
    pub piece: PieceKind,
    pub square: Square,
    pub guarded: Option<PieceKind>,
}

/// [`LeftGuard`] for `mv` from `before`, answered by `reply`.
pub fn left_guard(before: &Chess, mv: Move, reply: Move) -> Option<LeftGuard> {
    let from = mv.from()?;
    let to = mv.to();
    let square = reply.to();
    if square == to {
        // Taking the piece that moved is another story (a hanging piece).
        return None;
    }
    let mover = before.turn();
    let board = before.board();
    let occupied = board.occupied();
    let covered_before = attacks::attacks(from, mv.role().of(mover), occupied).contains(square);
    let mut after = before.clone();
    after.play_unchecked(mv);
    let role_after = mv.promotion().unwrap_or(mv.role());
    let covered_after = attacks::attacks(to, role_after.of(mover), after.board().occupied()).contains(square);
    if !covered_before || covered_after {
        return None;
    }
    let guarded = board.piece_at(square).filter(|p| p.color == mover).map(|p| PieceKind::from(p.role));
    Some(LeftGuard { piece: mv.role().into(), square, guarded })
}

pub fn parse_uci(pos: &Chess, uci: &str) -> Option<Move> {
    uci.parse::<UciMove>().ok()?.to_move(pos).ok()
}

fn san(pos: &Chess, m: Move) -> String {
    SanPlus::from_move(pos.clone(), m).to_string()
}

/// Convert up to `max` UCI moves to SAN, stopping at the first illegal one.
pub fn san_line(start: &Chess, line: &[String], max: usize) -> Vec<String> {
    let mut pos = start.clone();
    let mut out = Vec::new();
    for uci in line.iter().take(max) {
        let Some(m) = parse_uci(&pos, uci) else { break };
        out.push(SanPlus::from_move_and_play_unchecked(&mut pos, m).to_string());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn pos(fen: &str) -> Chess {
        fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap()
    }

    fn line(score: Score, pv: &[&str]) -> EngineLine {
        EngineLine {
            rank: 1,
            depth: 10,
            score,
            pv: pv.iter().map(|s| s.to_string()).collect(),
            wdl: None,
        }
    }

    fn after(before: &Chess, uci: &str) -> (Move, Chess) {
        let m = parse_uci(before, uci).unwrap();
        let mut p = before.clone();
        p.play_unchecked(m);
        (m, p)
    }

    #[test]
    fn hanging_knight() {
        // 1. e4 e5 2. Nf3 d6 3. Ng5?? and black's queen on d8 takes it for free.
        let before = pos("rnbqkbnr/ppp2ppp/3p4/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R w KQkq - 0 3");
        let (played, after_pos) = after(&before, "f3g5");
        let facts = find_facts(&MoveContext {
            before: &before,
            played,
            after: &after_pos,
            last_move: None,
            before_lines: &[line(Score::Cp(40), &["d2d4", "e5d4"])],
            after_lines: &[line(Score::Cp(300), &["d8g5", "d2d4", "g5g6"])],
        });
        let hanging = facts.iter().find_map(|f| match f {
            Fact::HangingPiece { piece, just_moved, defended, captured_by, reply, .. } => {
                Some((piece.clone(), *just_moved, *defended, *captured_by, reply.clone()))
            }
            _ => None,
        });
        let (piece, just_moved, defended, by, reply) = hanging.expect("hanging piece fact");
        assert_eq!(piece, PieceOn { piece: PieceKind::Knight, square: "g5".into() });
        assert!(just_moved);
        assert!(!defended);
        assert_eq!(by, PieceKind::Queen);
        assert_eq!(reply, "Qxg5");
        assert!(facts.iter().any(|f| matches!(f, Fact::LosesMaterial { pawns: 3, .. })));
        assert_eq!(concept(&facts), Concept::HangingPiece);
    }

    #[test]
    fn allows_mate_and_missed_mate() {
        // Scholar's mate setup: black plays ...Nf6?? allowing Qxf7#.
        let before = pos("r1bqkbnr/pppp1ppp/2n5/4p2Q/2B1P3/8/PPPP1PPP/RNB1K1NR b KQkq - 3 3");
        let (played, after_pos) = after(&before, "g8f6");
        let facts = find_facts(&MoveContext {
            before: &before,
            played,
            after: &after_pos,
            last_move: None,
            before_lines: &[line(Score::Cp(-50), &["g7g6"])],
            after_lines: &[line(Score::Mate(1), &["h5f7"])],
        });
        assert!(facts.contains(&Fact::AllowsMate { mate_in: 1, first_move: "Qxf7#".into() }));
        assert_eq!(concept(&facts), Concept::Checkmate);

        // From White's side the same position is a missed mate if White plays something else.
        let before = after_pos.clone();
        let (played, after_pos) = after(&before, "d2d3");
        let facts = find_facts(&MoveContext {
            before: &before,
            played,
            after: &after_pos,
            last_move: None,
            before_lines: &[line(Score::Mate(1), &["h5f7"])],
            after_lines: &[line(Score::Cp(-100), &["f6h5"])],
        });
        assert!(facts.iter().any(|f| matches!(f, Fact::MissedMate { mate_in: 1, .. })));
    }

    #[test]
    fn knight_fork() {
        // Black to move plays ...Kf8?, allowing Nd7+ forking king and queen on b8... use a
        // simple constructed position: white knight e5, black king g8, black queen b8.
        let before = pos("1q4k1/8/8/4N3/8/8/8/6K1 b - - 0 1");
        let (played, after_pos) = after(&before, "g8f8");
        let facts = find_facts(&MoveContext {
            before: &before,
            played,
            after: &after_pos,
            last_move: None,
            before_lines: &[line(Score::Cp(600), &["b8b2"])],
            after_lines: &[line(Score::Cp(900), &["e5d7", "f8e7", "d7b8"])],
        });
        let fork = facts.iter().find(|f| matches!(f, Fact::AllowsFork { .. }));
        match fork {
            Some(Fact::AllowsFork { attacker, targets, reply }) => {
                assert_eq!(attacker.piece, PieceKind::Knight);
                assert_eq!(reply, "Nd7+");
                assert_eq!(targets.len(), 2);
            }
            _ => panic!("expected a fork in {facts:?}"),
        }
    }

    #[test]
    fn swing_stops_at_quiet_point() {
        // White takes a defended pawn with the queen and loses the queen.
        let start = pos("4k3/8/2p5/3p4/8/8/3Q4/4K3 w - - 0 1");
        let s = material_swing(
            &start,
            &["d2d5".into(), "c6d5".into(), "e1e2".into(), "e8e7".into()],
            Color::White,
        );
        assert_eq!(s.net, -8);
        assert_eq!(s.plies, 2);
        assert_eq!(s.lost, vec![PieceKind::Queen]);
    }

    #[test]
    fn swing_finishes_an_exchange_past_the_horizon() {
        // Black's bishop gets chased and traded for a knight on the sixth
        // and seventh plies: a fair trade, not a lost piece.
        let start = pos("4k3/2p5/1b6/8/P7/2N5/1P6/4K3 b - - 0 1");
        let line: Vec<String> =
            ["e8d7", "a4a5", "d7e6", "c3d5", "e6f7", "d5b6", "c7b6", "e1e2"].iter().map(|s| s.to_string()).collect();
        let s = material_swing(&start, &line, Color::Black);
        assert_eq!(s.net, 0, "{s:?}");
        // An even result is reported at the first quiet point.
        assert_eq!(s.plies, 2);
        // Cut off at six plies, the same line used to read as a lost bishop.
        let s = material_swing(&start, &line[..6], Color::Black);
        assert_eq!(s.net, -3);
    }

    #[test]
    fn swing_ignores_a_fresh_capture_past_the_horizon() {
        // Six quiet plies, then a capture that starts nothing earlier in the
        // line set up: the engine's later guess, so it isn't counted.
        let start = pos("4k3/8/8/3p4/8/8/8/R3K3 w - - 0 1");
        let line: Vec<String> =
            ["a1a2", "e8e7", "a2a3", "e7e6", "a3a4", "e6e5", "a4d4", "e5d4"].iter().map(|s| s.to_string()).collect();
        let s = material_swing(&start, &line, Color::White);
        assert_eq!(s.net, 0, "{s:?}");
    }

    #[test]
    fn phases() {
        assert_eq!(phase(&Chess::default()), Phase::Opening);
        assert_eq!(phase(&pos("4k3/8/8/8/8/8/4P3/4K3 w - - 0 40")), Phase::Endgame);
    }
}
