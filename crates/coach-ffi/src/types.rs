// SPDX-License-Identifier: GPL-3.0-or-later
//! The core's data types as UniFFI records and enums.
//!
//! These mirror `coach-core` field for field, so Swift gets real structs and
//! enums. The core stays free of UniFFI. Conversions go both ways by hand (no
//! catch-all arms), so a change to a core type fails to compile here instead
//! of silently dropping data at the boundary.

use coach_core::engine as ce;
use coach_core::explain as cx;
use coach_core::facts as cf;
use coach_core::game as cg;
use coach_core::openings as co;
use coach_core::review as cr;

// ---------- small enums ----------

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum Side {
    White,
    Black,
}

impl From<cg::Side> for Side {
    fn from(s: cg::Side) -> Self {
        match s {
            cg::Side::White => Side::White,
            cg::Side::Black => Side::Black,
        }
    }
}

impl From<Side> for cg::Side {
    fn from(s: Side) -> Self {
        match s {
            Side::White => cg::Side::White,
            Side::Black => cg::Side::Black,
        }
    }
}

/// An evaluation from the point of view of the side it belongs to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Score {
    /// Centipawns; positive is good for that side.
    Cp { centipawns: i32 },
    /// Moves to mate; positive: that side mates, negative: it gets mated.
    Mate { moves: i32 },
}

impl From<ce::Score> for Score {
    fn from(s: ce::Score) -> Self {
        match s {
            ce::Score::Cp(centipawns) => Score::Cp { centipawns },
            ce::Score::Mate(moves) => Score::Mate { moves },
        }
    }
}

impl From<Score> for ce::Score {
    fn from(s: Score) -> Self {
        match s {
            Score::Cp { centipawns } => ce::Score::Cp(centipawns),
            Score::Mate { moves } => ce::Score::Mate(moves),
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Verdict {
    Best,
    Excellent,
    Good,
    Inaccuracy,
    Mistake,
    Blunder,
}

impl From<cr::Verdict> for Verdict {
    fn from(v: cr::Verdict) -> Self {
        match v {
            cr::Verdict::Best => Verdict::Best,
            cr::Verdict::Excellent => Verdict::Excellent,
            cr::Verdict::Good => Verdict::Good,
            cr::Verdict::Inaccuracy => Verdict::Inaccuracy,
            cr::Verdict::Mistake => Verdict::Mistake,
            cr::Verdict::Blunder => Verdict::Blunder,
        }
    }
}

impl From<Verdict> for cr::Verdict {
    fn from(v: Verdict) -> Self {
        match v {
            Verdict::Best => cr::Verdict::Best,
            Verdict::Excellent => cr::Verdict::Excellent,
            Verdict::Good => cr::Verdict::Good,
            Verdict::Inaccuracy => cr::Verdict::Inaccuracy,
            Verdict::Mistake => cr::Verdict::Mistake,
            Verdict::Blunder => cr::Verdict::Blunder,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MissKind {
    AllowedMate,
    HungPiece,
    IgnoredThreat,
    AllowedTactic,
    MissedMate,
    MissedTactic,
    Positional,
}

impl From<cr::MissKind> for MissKind {
    fn from(m: cr::MissKind) -> Self {
        match m {
            cr::MissKind::AllowedMate => MissKind::AllowedMate,
            cr::MissKind::HungPiece => MissKind::HungPiece,
            cr::MissKind::IgnoredThreat => MissKind::IgnoredThreat,
            cr::MissKind::AllowedTactic => MissKind::AllowedTactic,
            cr::MissKind::MissedMate => MissKind::MissedMate,
            cr::MissKind::MissedTactic => MissKind::MissedTactic,
            cr::MissKind::Positional => MissKind::Positional,
        }
    }
}

impl From<MissKind> for cr::MissKind {
    fn from(m: MissKind) -> Self {
        match m {
            MissKind::AllowedMate => cr::MissKind::AllowedMate,
            MissKind::HungPiece => cr::MissKind::HungPiece,
            MissKind::IgnoredThreat => cr::MissKind::IgnoredThreat,
            MissKind::AllowedTactic => cr::MissKind::AllowedTactic,
            MissKind::MissedMate => cr::MissKind::MissedMate,
            MissKind::MissedTactic => cr::MissKind::MissedTactic,
            MissKind::Positional => cr::MissKind::Positional,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Concept {
    Checkmate,
    HangingPiece,
    Fork,
    MaterialTactic,
    OnlyMove,
    Positional,
}

impl From<cf::Concept> for Concept {
    fn from(c: cf::Concept) -> Self {
        match c {
            cf::Concept::Checkmate => Concept::Checkmate,
            cf::Concept::HangingPiece => Concept::HangingPiece,
            cf::Concept::Fork => Concept::Fork,
            cf::Concept::MaterialTactic => Concept::MaterialTactic,
            cf::Concept::OnlyMove => Concept::OnlyMove,
            cf::Concept::Positional => Concept::Positional,
        }
    }
}

impl From<Concept> for cf::Concept {
    fn from(c: Concept) -> Self {
        match c {
            Concept::Checkmate => cf::Concept::Checkmate,
            Concept::HangingPiece => cf::Concept::HangingPiece,
            Concept::Fork => cf::Concept::Fork,
            Concept::MaterialTactic => cf::Concept::MaterialTactic,
            Concept::OnlyMove => cf::Concept::OnlyMove,
            Concept::Positional => cf::Concept::Positional,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Phase {
    Opening,
    Middlegame,
    Endgame,
}

impl From<cf::Phase> for Phase {
    fn from(p: cf::Phase) -> Self {
        match p {
            cf::Phase::Opening => Phase::Opening,
            cf::Phase::Middlegame => Phase::Middlegame,
            cf::Phase::Endgame => Phase::Endgame,
        }
    }
}

impl From<Phase> for cf::Phase {
    fn from(p: Phase) -> Self {
        match p {
            Phase::Opening => cf::Phase::Opening,
            Phase::Middlegame => cf::Phase::Middlegame,
            Phase::Endgame => cf::Phase::Endgame,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PieceKind {
    Pawn,
    Knight,
    Bishop,
    Rook,
    Queen,
    King,
}

impl From<cf::PieceKind> for PieceKind {
    fn from(p: cf::PieceKind) -> Self {
        match p {
            cf::PieceKind::Pawn => PieceKind::Pawn,
            cf::PieceKind::Knight => PieceKind::Knight,
            cf::PieceKind::Bishop => PieceKind::Bishop,
            cf::PieceKind::Rook => PieceKind::Rook,
            cf::PieceKind::Queen => PieceKind::Queen,
            cf::PieceKind::King => PieceKind::King,
        }
    }
}

impl From<PieceKind> for cf::PieceKind {
    fn from(p: PieceKind) -> Self {
        match p {
            PieceKind::Pawn => cf::PieceKind::Pawn,
            PieceKind::Knight => cf::PieceKind::Knight,
            PieceKind::Bishop => cf::PieceKind::Bishop,
            PieceKind::Rook => cf::PieceKind::Rook,
            PieceKind::Queen => cf::PieceKind::Queen,
            PieceKind::King => cf::PieceKind::King,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ExplainFocus {
    /// "What did I miss, and what happens next?"
    Miss,
    /// "Why is this move good?"
    GoodMove,
}

impl From<cx::ExplainFocus> for ExplainFocus {
    fn from(f: cx::ExplainFocus) -> Self {
        match f {
            cx::ExplainFocus::Miss => ExplainFocus::Miss,
            cx::ExplainFocus::GoodMove => ExplainFocus::GoodMove,
        }
    }
}

impl From<ExplainFocus> for cx::ExplainFocus {
    fn from(f: ExplainFocus) -> Self {
        match f {
            ExplainFocus::Miss => cx::ExplainFocus::Miss,
            ExplainFocus::GoodMove => cx::ExplainFocus::GoodMove,
        }
    }
}

// ---------- facts ----------

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PieceOn {
    pub piece: PieceKind,
    /// Square name, such as "e4".
    pub square: String,
}

impl From<cf::PieceOn> for PieceOn {
    fn from(p: cf::PieceOn) -> Self {
        PieceOn {
            piece: p.piece.into(),
            square: p.square,
        }
    }
}

impl From<PieceOn> for cf::PieceOn {
    fn from(p: PieceOn) -> Self {
        cf::PieceOn {
            piece: p.piece.into(),
            square: p.square,
        }
    }
}

fn map<A, B: From<A>>(v: Vec<A>) -> Vec<B> {
    v.into_iter().map(B::from).collect()
}

/// A concrete, checkable statement about one move. "You" is the player who
/// moved; "they" is the opponent. See `coach-core`'s `facts.rs` for details.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum Fact {
    AllowsMate {
        mate_in: u32,
        first_move: String,
    },
    MissedMate {
        mate_in: u32,
        line: Vec<String>,
    },
    ForcesMate {
        mate_in: u32,
        line: Vec<String>,
    },
    HangingPiece {
        piece: PieceOn,
        just_moved: bool,
        already_attacked: bool,
        defended: bool,
        captured_by: PieceKind,
        reply: String,
    },
    AllowsFork {
        attacker: PieceOn,
        targets: Vec<PieceOn>,
        reply: String,
    },
    MissedFork {
        attacker: PieceOn,
        targets: Vec<PieceOn>,
        best_move: String,
    },
    LosesMaterial {
        pawns: i32,
        lost: Vec<PieceKind>,
        line: Vec<String>,
    },
    MissedMaterial {
        pawns: i32,
        won: Vec<PieceKind>,
        line: Vec<String>,
        recapture: bool,
    },
    WinsMaterial {
        pawns: i32,
        won: Vec<PieceKind>,
        line: Vec<String>,
    },
    OnlyMove {
        best_move: String,
        second_best: String,
        found: bool,
    },
    AlternativeFails {
        alternative: String,
        line: Vec<String>,
        loses_pawns: i32,
        allows_mate_in: Option<u32>,
        win_chance_drop: f32,
    },
}

impl From<cf::Fact> for Fact {
    fn from(f: cf::Fact) -> Self {
        match f {
            cf::Fact::AllowsMate {
                mate_in,
                first_move,
            } => Fact::AllowsMate {
                mate_in,
                first_move,
            },
            cf::Fact::MissedMate { mate_in, line } => Fact::MissedMate { mate_in, line },
            cf::Fact::ForcesMate { mate_in, line } => Fact::ForcesMate { mate_in, line },
            cf::Fact::HangingPiece {
                piece,
                just_moved,
                already_attacked,
                defended,
                captured_by,
                reply,
            } => Fact::HangingPiece {
                piece: piece.into(),
                just_moved,
                already_attacked,
                defended,
                captured_by: captured_by.into(),
                reply,
            },
            cf::Fact::AllowsFork {
                attacker,
                targets,
                reply,
            } => Fact::AllowsFork {
                attacker: attacker.into(),
                targets: map(targets),
                reply,
            },
            cf::Fact::MissedFork {
                attacker,
                targets,
                best_move,
            } => Fact::MissedFork {
                attacker: attacker.into(),
                targets: map(targets),
                best_move,
            },
            cf::Fact::LosesMaterial { pawns, lost, line } => Fact::LosesMaterial {
                pawns,
                lost: map(lost),
                line,
            },
            cf::Fact::MissedMaterial {
                pawns,
                won,
                line,
                recapture,
            } => Fact::MissedMaterial {
                pawns,
                won: map(won),
                line,
                recapture,
            },
            cf::Fact::WinsMaterial { pawns, won, line } => Fact::WinsMaterial {
                pawns,
                won: map(won),
                line,
            },
            cf::Fact::OnlyMove {
                best_move,
                second_best,
                found,
            } => Fact::OnlyMove {
                best_move,
                second_best,
                found,
            },
            cf::Fact::AlternativeFails {
                alternative,
                line,
                loses_pawns,
                allows_mate_in,
                win_chance_drop,
            } => Fact::AlternativeFails {
                alternative,
                line,
                loses_pawns,
                allows_mate_in,
                win_chance_drop,
            },
        }
    }
}

impl From<Fact> for cf::Fact {
    fn from(f: Fact) -> Self {
        match f {
            Fact::AllowsMate {
                mate_in,
                first_move,
            } => cf::Fact::AllowsMate {
                mate_in,
                first_move,
            },
            Fact::MissedMate { mate_in, line } => cf::Fact::MissedMate { mate_in, line },
            Fact::ForcesMate { mate_in, line } => cf::Fact::ForcesMate { mate_in, line },
            Fact::HangingPiece {
                piece,
                just_moved,
                already_attacked,
                defended,
                captured_by,
                reply,
            } => cf::Fact::HangingPiece {
                piece: piece.into(),
                just_moved,
                already_attacked,
                defended,
                captured_by: captured_by.into(),
                reply,
            },
            Fact::AllowsFork {
                attacker,
                targets,
                reply,
            } => cf::Fact::AllowsFork {
                attacker: attacker.into(),
                targets: map(targets),
                reply,
            },
            Fact::MissedFork {
                attacker,
                targets,
                best_move,
            } => cf::Fact::MissedFork {
                attacker: attacker.into(),
                targets: map(targets),
                best_move,
            },
            Fact::LosesMaterial { pawns, lost, line } => cf::Fact::LosesMaterial {
                pawns,
                lost: map(lost),
                line,
            },
            Fact::MissedMaterial {
                pawns,
                won,
                line,
                recapture,
            } => cf::Fact::MissedMaterial {
                pawns,
                won: map(won),
                line,
                recapture,
            },
            Fact::WinsMaterial { pawns, won, line } => cf::Fact::WinsMaterial {
                pawns,
                won: map(won),
                line,
            },
            Fact::OnlyMove {
                best_move,
                second_best,
                found,
            } => cf::Fact::OnlyMove {
                best_move,
                second_best,
                found,
            },
            Fact::AlternativeFails {
                alternative,
                line,
                loses_pawns,
                allows_mate_in,
                win_chance_drop,
            } => cf::Fact::AlternativeFails {
                alternative,
                line,
                loses_pawns,
                allows_mate_in,
                win_chance_drop,
            },
        }
    }
}

// ---------- moves, judgements, reviews ----------

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct MoveRef {
    pub san: String,
    pub uci: String,
}

impl From<cr::MoveRef> for MoveRef {
    fn from(m: cr::MoveRef) -> Self {
        MoveRef {
            san: m.san,
            uci: m.uci,
        }
    }
}

impl From<MoveRef> for cr::MoveRef {
    fn from(m: MoveRef) -> Self {
        cr::MoveRef {
            san: m.san,
            uci: m.uci,
        }
    }
}

/// The coach's judgement of one move.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct MoveJudgement {
    /// 0-based index of the move in the game.
    pub ply: u32,
    pub move_number: u32,
    pub mover: Side,
    pub fen_before: String,
    pub played: MoveRef,
    /// The engine's choice, when it differs from the move played.
    pub best: Option<MoveRef>,
    /// The engine's line from the position before the move (SAN).
    pub best_line: Vec<String>,
    /// Their best reply to the move played and what follows (SAN).
    pub refutation: Vec<String>,
    /// From the mover's point of view.
    pub eval_before: Score,
    pub eval_after: Score,
    pub win_chance_before: f32,
    pub win_chance_after: f32,
    pub win_chance_loss: f32,
    /// 0 to 100.
    pub accuracy: f32,
    pub verdict: Verdict,
    pub miss: Option<MissKind>,
    pub facts: Vec<Fact>,
    pub concept: Concept,
    pub phase: Phase,
}

impl From<cr::MoveJudgement> for MoveJudgement {
    fn from(j: cr::MoveJudgement) -> Self {
        MoveJudgement {
            ply: j.ply as u32,
            move_number: j.move_number,
            mover: j.mover.into(),
            fen_before: j.fen_before,
            played: j.played.into(),
            best: j.best.map(Into::into),
            best_line: j.best_line,
            refutation: j.refutation,
            eval_before: j.eval_before.into(),
            eval_after: j.eval_after.into(),
            win_chance_before: j.win_chance_before,
            win_chance_after: j.win_chance_after,
            win_chance_loss: j.win_chance_loss,
            accuracy: j.accuracy,
            verdict: j.verdict.into(),
            miss: j.miss.map(Into::into),
            facts: map(j.facts),
            concept: j.concept.into(),
            phase: j.phase.into(),
        }
    }
}

impl From<MoveJudgement> for cr::MoveJudgement {
    fn from(j: MoveJudgement) -> Self {
        cr::MoveJudgement {
            ply: j.ply as usize,
            move_number: j.move_number,
            mover: j.mover.into(),
            fen_before: j.fen_before,
            played: j.played.into(),
            best: j.best.map(Into::into),
            best_line: j.best_line,
            refutation: j.refutation,
            eval_before: j.eval_before.into(),
            eval_after: j.eval_after.into(),
            win_chance_before: j.win_chance_before,
            win_chance_after: j.win_chance_after,
            win_chance_loss: j.win_chance_loss,
            accuracy: j.accuracy,
            verdict: j.verdict.into(),
            miss: j.miss.map(Into::into),
            facts: map(j.facts),
            concept: j.concept.into(),
            phase: j.phase.into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct GameHeaders {
    pub event: Option<String>,
    pub site: Option<String>,
    pub date: Option<String>,
    pub white: Option<String>,
    pub black: Option<String>,
    pub white_elo: Option<u16>,
    pub black_elo: Option<u16>,
    pub result: Option<String>,
    pub time_control: Option<String>,
}

impl From<cg::GameHeaders> for GameHeaders {
    fn from(h: cg::GameHeaders) -> Self {
        GameHeaders {
            event: h.event,
            site: h.site,
            date: h.date,
            white: h.white,
            black: h.black,
            white_elo: h.white_elo,
            black_elo: h.black_elo,
            result: h.result,
            time_control: h.time_control,
        }
    }
}

impl From<GameHeaders> for cg::GameHeaders {
    fn from(h: GameHeaders) -> Self {
        cg::GameHeaders {
            event: h.event,
            site: h.site,
            date: h.date,
            white: h.white,
            black: h.black,
            white_elo: h.white_elo,
            black_elo: h.black_elo,
            result: h.result,
            time_control: h.time_control,
        }
    }
}

/// Limits for one engine search. Set at least one.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct SearchLimits {
    pub depth: Option<u32>,
    pub nodes: Option<u64>,
    pub movetime_ms: Option<u64>,
}

impl From<ce::SearchLimits> for SearchLimits {
    fn from(l: ce::SearchLimits) -> Self {
        SearchLimits {
            depth: l.depth,
            nodes: l.nodes,
            movetime_ms: l
                .movetime
                .map(|d| d.as_millis().min(u128::from(u64::MAX)) as u64),
        }
    }
}

impl From<SearchLimits> for ce::SearchLimits {
    fn from(l: SearchLimits) -> Self {
        ce::SearchLimits {
            depth: l.depth,
            nodes: l.nodes,
            movetime: l.movetime_ms.map(std::time::Duration::from_millis),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReviewOptions {
    pub limits: SearchLimits,
    /// Engine lines per position (2 or more lets the coach spot only-moves).
    pub multipv: u32,
    /// Key moments to pick per reviewed side.
    pub key_moments: u32,
    /// Review one side only, or both when nil.
    pub side: Option<Side>,
    /// Look at the key moments again with these limits before finishing.
    pub deepen: Option<SearchLimits>,
}

impl From<cr::ReviewOptions> for ReviewOptions {
    fn from(o: cr::ReviewOptions) -> Self {
        ReviewOptions {
            limits: o.limits.into(),
            multipv: o.multipv,
            key_moments: o.key_moments as u32,
            side: o.side.map(Into::into),
            deepen: o.deepen.map(Into::into),
        }
    }
}

impl From<ReviewOptions> for cr::ReviewOptions {
    fn from(o: ReviewOptions) -> Self {
        cr::ReviewOptions {
            limits: o.limits.into(),
            multipv: o.multipv,
            key_moments: o.key_moments as usize,
            side: o.side.map(Into::into),
            deepen: o.deepen.map(Into::into),
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SideSummary {
    pub moves: u32,
    /// Mean move accuracy, 0 to 100.
    pub accuracy: f32,
    pub inaccuracies: u32,
    pub mistakes: u32,
    pub blunders: u32,
}

impl From<cr::SideSummary> for SideSummary {
    fn from(s: cr::SideSummary) -> Self {
        SideSummary {
            moves: s.moves as u32,
            accuracy: s.accuracy,
            inaccuracies: s.inaccuracies as u32,
            mistakes: s.mistakes as u32,
            blunders: s.blunders as u32,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Opening {
    /// ECO code, such as "C50".
    pub eco: String,
    /// Such as "Italian Game: Two Knights Defense".
    pub name: String,
    /// How many plies into the game the named position came.
    pub ply: u32,
}

impl From<co::Opening> for Opening {
    fn from(o: co::Opening) -> Self {
        Opening {
            eco: o.eco,
            name: o.name,
            ply: o.ply as u32,
        }
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct GameReview {
    pub headers: GameHeaders,
    pub engine: String,
    pub options: ReviewOptions,
    pub moves: Vec<MoveJudgement>,
    /// Indexes into `moves` of the few moments worth reviewing.
    pub key_moments: Vec<u32>,
    /// Indexes into `moves` where an only move was found.
    pub great_moves: Vec<u32>,
    pub white: SideSummary,
    pub black: SideSummary,
    /// White's evaluation of every position, start included (moves + 1 entries).
    pub evals_white: Vec<Score>,
    pub opening: Option<Opening>,
}

fn indexes(v: Vec<usize>) -> Vec<u32> {
    v.into_iter().map(|i| i as u32).collect()
}

impl From<cr::GameReview> for GameReview {
    fn from(r: cr::GameReview) -> Self {
        GameReview {
            headers: r.headers.into(),
            engine: r.engine,
            options: r.options.into(),
            moves: map(r.moves),
            key_moments: indexes(r.key_moments),
            great_moves: indexes(r.great_moves),
            white: r.white.into(),
            black: r.black.into(),
            evals_white: map(r.evals_white),
            opening: r.opening.map(Into::into),
        }
    }
}

// ---------- explanations ----------

/// Everything an explainer may put into words, and nothing else.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ExplainRequest {
    pub schema_version: u32,
    pub focus: ExplainFocus,
    pub fen: String,
    pub mover: Side,
    pub move_number: u32,
    pub played: MoveRef,
    pub best: Option<MoveRef>,
    pub best_line: Vec<String>,
    pub refutation: Vec<String>,
    pub eval_before: Score,
    pub eval_after: Score,
    pub win_chance_before: f32,
    pub win_chance_after: f32,
    pub verdict: Verdict,
    pub miss: Option<MissKind>,
    pub facts: Vec<Fact>,
    pub concept: Concept,
    pub phase: Phase,
    pub player_level: Option<u16>,
    /// Write moves in chess notation. Off by default: plain words.
    pub notation: bool,
}

impl From<cx::ExplainRequest> for ExplainRequest {
    fn from(r: cx::ExplainRequest) -> Self {
        ExplainRequest {
            schema_version: r.schema_version,
            focus: r.focus.into(),
            fen: r.fen,
            mover: r.mover.into(),
            move_number: r.move_number,
            played: r.played.into(),
            best: r.best.map(Into::into),
            best_line: r.best_line,
            refutation: r.refutation,
            eval_before: r.eval_before.into(),
            eval_after: r.eval_after.into(),
            win_chance_before: r.win_chance_before,
            win_chance_after: r.win_chance_after,
            verdict: r.verdict.into(),
            miss: r.miss.map(Into::into),
            facts: map(r.facts),
            concept: r.concept.into(),
            phase: r.phase.into(),
            player_level: r.player_level,
            notation: r.notation,
        }
    }
}

impl From<ExplainRequest> for cx::ExplainRequest {
    fn from(r: ExplainRequest) -> Self {
        cx::ExplainRequest {
            schema_version: r.schema_version,
            focus: r.focus.into(),
            fen: r.fen,
            mover: r.mover.into(),
            move_number: r.move_number,
            played: r.played.into(),
            best: r.best.map(Into::into),
            best_line: r.best_line,
            refutation: r.refutation,
            eval_before: r.eval_before.into(),
            eval_after: r.eval_after.into(),
            win_chance_before: r.win_chance_before,
            win_chance_after: r.win_chance_after,
            verdict: r.verdict.into(),
            miss: r.miss.map(Into::into),
            facts: map(r.facts),
            concept: r.concept.into(),
            phase: r.phase.into(),
            player_level: r.player_level,
            notation: r.notation,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Explanation {
    pub text: String,
    /// Which explainer wrote it, such as "template".
    pub explainer: String,
}

impl From<cx::Explanation> for Explanation {
    fn from(e: cx::Explanation) -> Self {
        Explanation {
            text: e.text,
            explainer: e.explainer,
        }
    }
}

// ---------- board helpers ----------

/// One move of a game or line, with the position it leads to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LineStep {
    pub uci: String,
    pub san: String,
    /// The move in plain words: "They take your bishop with their knight."
    pub words: String,
    /// The position after this move.
    pub fen_after: String,
}

/// A game read from PGN, ready to step through on a board.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct GameRecord {
    pub headers: GameHeaders,
    pub start_fen: String,
    pub moves: Vec<LineStep>,
}

/// A legal move, with what a board needs to draw and play it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BoardMove {
    pub uci: String,
    pub san: String,
    pub from: String,
    pub to: String,
    pub promotion: Option<PieceKind>,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PlacedPiece {
    pub square: String,
    pub piece: PieceKind,
    pub side: Side,
}

/// What a board view needs to draw one position.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct BoardState {
    pub fen: String,
    pub pieces: Vec<PlacedPiece>,
    pub side_to_move: Side,
    pub in_check: bool,
    pub is_checkmate: bool,
    pub is_stalemate: bool,
    /// The fullmove number, as in FEN.
    pub move_number: u32,
}
