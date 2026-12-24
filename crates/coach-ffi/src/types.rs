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
use coach_core::human as ch;
use coach_core::ideas as ci;
use coach_core::openings as co;
use coach_core::review as cr;
use coach_core::story as cs;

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
    /// Had a won game and let them force a draw.
    LetThemDraw,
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
            cr::MissKind::LetThemDraw => MissKind::LetThemDraw,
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
            MissKind::LetThemDraw => cr::MissKind::LetThemDraw,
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

/// How much an explanation spells out, from the reader's level.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Detail {
    /// Newer players (under 1000): moves walked through, habit tip.
    Full,
    Standard,
    /// 1600 and up: the point and the better idea, no habit tip.
    Brief,
}

impl From<cx::Detail> for Detail {
    fn from(d: cx::Detail) -> Self {
        match d {
            cx::Detail::Full => Detail::Full,
            cx::Detail::Standard => Detail::Standard,
            cx::Detail::Brief => Detail::Brief,
        }
    }
}

impl From<Detail> for cx::Detail {
    fn from(d: Detail) -> Self {
        match d {
            Detail::Full => cx::Detail::Full,
            Detail::Standard => cx::Detail::Standard,
            Detail::Brief => cx::Detail::Brief,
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

/// The kind of moment being explained, which picks the explanation's shape.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MomentKind {
    Blunder,
    Mistake,
    /// A small drop: playable, but something was better.
    Slip,
    /// The only good move, and it was played.
    GreatFind,
    /// A good move with another about as good but a different plan.
    CloseChoice,
    GoodMove,
}

impl From<cx::MomentKind> for MomentKind {
    fn from(k: cx::MomentKind) -> Self {
        match k {
            cx::MomentKind::Blunder => MomentKind::Blunder,
            cx::MomentKind::Mistake => MomentKind::Mistake,
            cx::MomentKind::Slip => MomentKind::Slip,
            cx::MomentKind::GreatFind => MomentKind::GreatFind,
            cx::MomentKind::CloseChoice => MomentKind::CloseChoice,
            cx::MomentKind::GoodMove => MomentKind::GoodMove,
        }
    }
}

impl From<MomentKind> for cx::MomentKind {
    fn from(k: MomentKind) -> Self {
        match k {
            MomentKind::Blunder => cx::MomentKind::Blunder,
            MomentKind::Mistake => cx::MomentKind::Mistake,
            MomentKind::Slip => cx::MomentKind::Slip,
            MomentKind::GreatFind => cx::MomentKind::GreatFind,
            MomentKind::CloseChoice => cx::MomentKind::CloseChoice,
            MomentKind::GoodMove => cx::MomentKind::GoodMove,
        }
    }
}

// ---------- move ideas ----------

/// The main idea behind one move, from the mover's side.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum MoveIdea {
    /// Mated: the move gives checkmate.
    Checkmate,
    /// A pawn reaches the last row and becomes `to`.
    Promote { to: PieceKind },
    Castle,
    /// Takes back on the square the opponent just captured on.
    TakeBack { piece: PieceKind },
    /// Takes a piece and the line shows an even swap.
    Trade { give: PieceKind, get: PieceKind },
    /// Takes a cheaper piece and loses the taker: gives up material.
    GiveUp { give: PieceKind, get: PieceKind },
    /// Takes a piece and comes out ahead.
    WinPiece { piece: PieceKind, with: PieceKind },
    GetOutOfCheck,
    /// Stops the opponent's checkmate threat.
    StopMate,
    /// Moves a piece that was in danger to safety.
    Escape { piece: PieceKind },
    /// Protects another piece that was in danger.
    Protect { piece: PieceKind, with: PieceKind },
    /// Threatens an enemy piece that is now in danger.
    Attack { target: PieceKind, with: PieceKind },
    Check { with: PieceKind },
    /// Opening: a knight or bishop leaves its starting row.
    Develop { piece: PieceKind },
    /// Opening: a pawn takes a square in the middle.
    Center,
    /// Pushes a pawn no enemy pawn can stop.
    PushFreePawn,
    /// Endgame: the king steps toward the middle.
    ActivateKing,
    /// Threatens checkmate next move.
    ThreatenMate { with: PieceKind },
    /// They could have attacked two pieces at once, and now can't.
    StopFork { with: PieceKind, first: PieceKind, second: PieceKind },
    /// Opens a line for another piece to go after an enemy piece.
    Uncover { target: PieceKind, with: PieceKind },
    /// Holds an enemy piece in place in front of a bigger one.
    Pin { piece: PieceKind, behind: PieceKind },
    /// Frees a piece that was held in place in front of the king.
    Unpin { piece: PieceKind },
    /// Covers a piece or pawn that is under attack.
    Guard { piece: PieceKind, square: String, with: PieceKind },
    /// Offers an even trade.
    OfferTrade { give: PieceKind, get: PieceKind },
    /// Steps away from an even trade.
    AvoidTrade { piece: PieceKind },
    /// Stands in front of an enemy pawn no pawn could stop.
    BlockPawn { with: PieceKind },
    /// Supports a pawn no enemy pawn can stop.
    HelpPawn { with: PieceKind },
    /// The king goes where they can't check it.
    AvoidChecks,
    /// Gives a king stuck on its first row somewhere to go.
    KingWayOut,
    /// A rook goes where no pawn (`half`: none of its own) is in its way.
    OpenFile { half: bool },
    /// Newly attacks an enemy piece or pawn.
    Pressure { target: PieceKind, square: String, with: PieceKind },
    /// Opens the way out for a bishop.
    LetOut { piece: PieceKind },
    /// A pawn covers a square an enemy piece could have used.
    KeepOff { piece: PieceKind, square: String },
    /// The piece reaches clearly more squares than before.
    MoreSquares { piece: PieceKind },
    /// None of the above: a piece goes to a better square.
    Improve { piece: PieceKind },
}

impl From<ci::MoveIdea> for MoveIdea {
    fn from(i: ci::MoveIdea) -> Self {
        match i {
            ci::MoveIdea::Checkmate => MoveIdea::Checkmate,
            ci::MoveIdea::Promote { to } => MoveIdea::Promote { to: to.into() },
            ci::MoveIdea::Castle => MoveIdea::Castle,
            ci::MoveIdea::TakeBack { piece } => MoveIdea::TakeBack { piece: piece.into() },
            ci::MoveIdea::Trade { give, get } => MoveIdea::Trade { give: give.into(), get: get.into() },
            ci::MoveIdea::GiveUp { give, get } => MoveIdea::GiveUp { give: give.into(), get: get.into() },
            ci::MoveIdea::WinPiece { piece, with } => MoveIdea::WinPiece { piece: piece.into(), with: with.into() },
            ci::MoveIdea::GetOutOfCheck => MoveIdea::GetOutOfCheck,
            ci::MoveIdea::StopMate => MoveIdea::StopMate,
            ci::MoveIdea::Escape { piece } => MoveIdea::Escape { piece: piece.into() },
            ci::MoveIdea::Protect { piece, with } => MoveIdea::Protect { piece: piece.into(), with: with.into() },
            ci::MoveIdea::Attack { target, with } => MoveIdea::Attack { target: target.into(), with: with.into() },
            ci::MoveIdea::Check { with } => MoveIdea::Check { with: with.into() },
            ci::MoveIdea::Develop { piece } => MoveIdea::Develop { piece: piece.into() },
            ci::MoveIdea::Center => MoveIdea::Center,
            ci::MoveIdea::PushFreePawn => MoveIdea::PushFreePawn,
            ci::MoveIdea::ActivateKing => MoveIdea::ActivateKing,
            ci::MoveIdea::ThreatenMate { with } => MoveIdea::ThreatenMate { with: with.into() },
            ci::MoveIdea::StopFork { with, first, second } => MoveIdea::StopFork { with: with.into(), first: first.into(), second: second.into() },
            ci::MoveIdea::Uncover { target, with } => MoveIdea::Uncover { target: target.into(), with: with.into() },
            ci::MoveIdea::Pin { piece, behind } => MoveIdea::Pin { piece: piece.into(), behind: behind.into() },
            ci::MoveIdea::Unpin { piece } => MoveIdea::Unpin { piece: piece.into() },
            ci::MoveIdea::Guard { piece, square, with } => MoveIdea::Guard { piece: piece.into(), square, with: with.into() },
            ci::MoveIdea::OfferTrade { give, get } => MoveIdea::OfferTrade { give: give.into(), get: get.into() },
            ci::MoveIdea::AvoidTrade { piece } => MoveIdea::AvoidTrade { piece: piece.into() },
            ci::MoveIdea::BlockPawn { with } => MoveIdea::BlockPawn { with: with.into() },
            ci::MoveIdea::HelpPawn { with } => MoveIdea::HelpPawn { with: with.into() },
            ci::MoveIdea::AvoidChecks => MoveIdea::AvoidChecks,
            ci::MoveIdea::KingWayOut => MoveIdea::KingWayOut,
            ci::MoveIdea::OpenFile { half } => MoveIdea::OpenFile { half },
            ci::MoveIdea::Pressure { target, square, with } => MoveIdea::Pressure { target: target.into(), square, with: with.into() },
            ci::MoveIdea::LetOut { piece } => MoveIdea::LetOut { piece: piece.into() },
            ci::MoveIdea::KeepOff { piece, square } => MoveIdea::KeepOff { piece: piece.into(), square },
            ci::MoveIdea::MoreSquares { piece } => MoveIdea::MoreSquares { piece: piece.into() },
            ci::MoveIdea::Improve { piece } => MoveIdea::Improve { piece: piece.into() },
        }
    }
}

impl From<MoveIdea> for ci::MoveIdea {
    fn from(i: MoveIdea) -> Self {
        match i {
            MoveIdea::Checkmate => ci::MoveIdea::Checkmate,
            MoveIdea::Promote { to } => ci::MoveIdea::Promote { to: to.into() },
            MoveIdea::Castle => ci::MoveIdea::Castle,
            MoveIdea::TakeBack { piece } => ci::MoveIdea::TakeBack { piece: piece.into() },
            MoveIdea::Trade { give, get } => ci::MoveIdea::Trade { give: give.into(), get: get.into() },
            MoveIdea::GiveUp { give, get } => ci::MoveIdea::GiveUp { give: give.into(), get: get.into() },
            MoveIdea::WinPiece { piece, with } => ci::MoveIdea::WinPiece { piece: piece.into(), with: with.into() },
            MoveIdea::GetOutOfCheck => ci::MoveIdea::GetOutOfCheck,
            MoveIdea::StopMate => ci::MoveIdea::StopMate,
            MoveIdea::Escape { piece } => ci::MoveIdea::Escape { piece: piece.into() },
            MoveIdea::Protect { piece, with } => ci::MoveIdea::Protect { piece: piece.into(), with: with.into() },
            MoveIdea::Attack { target, with } => ci::MoveIdea::Attack { target: target.into(), with: with.into() },
            MoveIdea::Check { with } => ci::MoveIdea::Check { with: with.into() },
            MoveIdea::Develop { piece } => ci::MoveIdea::Develop { piece: piece.into() },
            MoveIdea::Center => ci::MoveIdea::Center,
            MoveIdea::PushFreePawn => ci::MoveIdea::PushFreePawn,
            MoveIdea::ActivateKing => ci::MoveIdea::ActivateKing,
            MoveIdea::ThreatenMate { with } => ci::MoveIdea::ThreatenMate { with: with.into() },
            MoveIdea::StopFork { with, first, second } => ci::MoveIdea::StopFork { with: with.into(), first: first.into(), second: second.into() },
            MoveIdea::Uncover { target, with } => ci::MoveIdea::Uncover { target: target.into(), with: with.into() },
            MoveIdea::Pin { piece, behind } => ci::MoveIdea::Pin { piece: piece.into(), behind: behind.into() },
            MoveIdea::Unpin { piece } => ci::MoveIdea::Unpin { piece: piece.into() },
            MoveIdea::Guard { piece, square, with } => ci::MoveIdea::Guard { piece: piece.into(), square, with: with.into() },
            MoveIdea::OfferTrade { give, get } => ci::MoveIdea::OfferTrade { give: give.into(), get: get.into() },
            MoveIdea::AvoidTrade { piece } => ci::MoveIdea::AvoidTrade { piece: piece.into() },
            MoveIdea::BlockPawn { with } => ci::MoveIdea::BlockPawn { with: with.into() },
            MoveIdea::HelpPawn { with } => ci::MoveIdea::HelpPawn { with: with.into() },
            MoveIdea::AvoidChecks => ci::MoveIdea::AvoidChecks,
            MoveIdea::KingWayOut => ci::MoveIdea::KingWayOut,
            MoveIdea::OpenFile { half } => ci::MoveIdea::OpenFile { half },
            MoveIdea::Pressure { target, square, with } => ci::MoveIdea::Pressure { target: target.into(), square, with: with.into() },
            MoveIdea::LetOut { piece } => ci::MoveIdea::LetOut { piece: piece.into() },
            MoveIdea::KeepOff { piece, square } => ci::MoveIdea::KeepOff { piece: piece.into(), square },
            MoveIdea::MoreSquares { piece } => ci::MoveIdea::MoreSquares { piece: piece.into() },
            MoveIdea::Improve { piece } => ci::MoveIdea::Improve { piece: piece.into() },
        }
    }
}

/// One of the engine's top moves before the move played, with its line.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Candidate {
    pub san: String,
    pub uci: String,
    /// The engine's line starting with this move (SAN).
    pub line: Vec<String>,
    /// From the mover's point of view.
    pub score: Score,
    pub win_chance: f32,
    pub idea: Option<MoveIdea>,
}

impl From<cr::Candidate> for Candidate {
    fn from(c: cr::Candidate) -> Self {
        Candidate {
            san: c.san,
            uci: c.uci,
            line: c.line,
            score: c.score.into(),
            win_chance: c.win_chance,
            idea: c.idea.map(Into::into),
        }
    }
}

impl From<Candidate> for cr::Candidate {
    fn from(c: Candidate) -> Self {
        cr::Candidate {
            san: c.san,
            uci: c.uci,
            line: c.line,
            score: c.score.into(),
            win_chance: c.win_chance,
            idea: c.idea.map(Into::into),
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

/// How a line of moves ends.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum LineEnd {
    /// Someone is checkmated.
    Checkmate,
    /// Captures happened and things calmed down with material changed.
    MaterialChanged,
    /// Captures happened and things calmed down with material level.
    Trade,
    /// Nothing was captured: a quiet line, shown a few moves deep.
    Quiet,
    /// The line stopped before things calmed down.
    Unfinished,
    /// Check after check that can't be escaped: a draw.
    PerpetualCheck,
    /// The same position comes back: a draw.
    Repetition,
    /// No legal move and not in check: a draw.
    Stalemate,
}

impl From<cs::LineEnd> for LineEnd {
    fn from(e: cs::LineEnd) -> Self {
        match e {
            cs::LineEnd::Checkmate => LineEnd::Checkmate,
            cs::LineEnd::MaterialChanged => LineEnd::MaterialChanged,
            cs::LineEnd::Trade => LineEnd::Trade,
            cs::LineEnd::Quiet => LineEnd::Quiet,
            cs::LineEnd::Unfinished => LineEnd::Unfinished,
            cs::LineEnd::PerpetualCheck => LineEnd::PerpetualCheck,
            cs::LineEnd::Repetition => LineEnd::Repetition,
            cs::LineEnd::Stalemate => LineEnd::Stalemate,
        }
    }
}

impl From<LineEnd> for cs::LineEnd {
    fn from(e: LineEnd) -> Self {
        match e {
            LineEnd::Checkmate => cs::LineEnd::Checkmate,
            LineEnd::MaterialChanged => cs::LineEnd::MaterialChanged,
            LineEnd::Trade => cs::LineEnd::Trade,
            LineEnd::Quiet => cs::LineEnd::Quiet,
            LineEnd::Unfinished => cs::LineEnd::Unfinished,
            LineEnd::PerpetualCheck => cs::LineEnd::PerpetualCheck,
            LineEnd::Repetition => cs::LineEnd::Repetition,
            LineEnd::Stalemate => cs::LineEnd::Stalemate,
        }
    }
}

/// A line of moves followed until something concrete settles, and what it
/// comes to in material for `side`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LineStory {
    pub side: Side,
    pub san: Vec<String>,
    pub uci: Vec<String>,
    pub end: LineEnd,
    /// Material change for `side`, in pawns.
    pub material: i32,
    pub won: Vec<PieceKind>,
    pub lost: Vec<PieceKind>,
    /// Who is checkmated at the end, if anyone.
    pub mated: Option<Side>,
}

impl From<cs::LineStory> for LineStory {
    fn from(l: cs::LineStory) -> Self {
        LineStory {
            side: l.side.into(),
            san: l.san,
            uci: l.uci,
            end: l.end.into(),
            material: l.material,
            won: map(l.won),
            lost: map(l.lost),
            mated: l.mated.map(Into::into),
        }
    }
}

impl From<LineStory> for cs::LineStory {
    fn from(l: LineStory) -> Self {
        cs::LineStory {
            side: l.side.into(),
            san: l.san,
            uci: l.uci,
            end: l.end.into(),
            material: l.material,
            won: map(l.won),
            lost: map(l.lost),
            mated: l.mated.map(Into::into),
        }
    }
}

/// Which part of the rating range a level falls in, and so what judges it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Band {
    /// Below the lowest Maia network: that network, softened. A guess.
    BelowMaia,
    /// Inside Maia's range: the nearest network.
    Maia,
    /// Above the highest network: the top network blended with the engine.
    AboveMaia,
}

impl From<ch::Band> for Band {
    fn from(b: ch::Band) -> Self {
        match b {
            ch::Band::BelowMaia => Band::BelowMaia,
            ch::Band::Maia => Band::Maia,
            ch::Band::AboveMaia => Band::AboveMaia,
        }
    }
}

impl From<Band> for ch::Band {
    fn from(b: Band) -> Self {
        match b {
            Band::BelowMaia => ch::Band::BelowMaia,
            Band::Maia => ch::Band::Maia,
            Band::AboveMaia => ch::Band::AboveMaia,
        }
    }
}

/// Which model plays like a given rating.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HumanPick {
    pub level: u16,
    pub model_rating: u16,
    pub temperature: f32,
    pub approximate: bool,
    pub band: Band,
    /// Above the networks: how much of the answer is the engine's (0 to 1).
    pub engine_share: f32,
}

impl From<ch::HumanPick> for HumanPick {
    fn from(p: ch::HumanPick) -> Self {
        HumanPick {
            level: p.level,
            model_rating: p.model_rating,
            temperature: p.temperature,
            approximate: p.approximate,
            band: p.band.into(),
            engine_share: p.engine_share,
        }
    }
}

impl From<HumanPick> for ch::HumanPick {
    fn from(p: HumanPick) -> Self {
        ch::HumanPick {
            level: p.level,
            model_rating: p.model_rating,
            temperature: p.temperature,
            approximate: p.approximate,
            band: p.band.into(),
            engine_share: p.engine_share,
        }
    }
}

/// How players at about a rating play a moment, from Maia (and the engine
/// above Maia's range).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct HumanView {
    /// The rating asked about.
    pub level: u16,
    /// The rating of the network used.
    pub model_rating: u16,
    /// Softmax temperature applied (1.0 = the network as trained).
    pub temperature: f32,
    /// True when no network was trained at this level: an approximation.
    pub approximate: bool,
    pub band: Band,
    /// Above the networks: how much of the answer is the engine's (0 to 1).
    pub engine_share: f32,
    /// How likely players at this level are to play the move played.
    pub played_chance: f32,
    /// How likely they are to find the better move.
    pub find_chance: Option<f32>,
    /// For a move that gives something away: how likely the opponent is to
    /// take advantage of it.
    pub punish_chance: Option<f32>,
    /// What players at this level would most likely play next (key moments).
    pub likely_line: Option<LineStory>,
    /// How the better move would most likely play out against an opponent
    /// at their level (key moments). The moves start after the better move.
    pub best_likely_line: Option<LineStory>,
    /// The opponent's level, when it differs from the reader's: it decides
    /// `punish_chance`.
    pub opponent: Option<HumanPick>,
}

impl From<ch::HumanView> for HumanView {
    fn from(h: ch::HumanView) -> Self {
        HumanView {
            level: h.pick.level,
            model_rating: h.pick.model_rating,
            temperature: h.pick.temperature,
            approximate: h.pick.approximate,
            band: h.pick.band.into(),
            engine_share: h.pick.engine_share,
            played_chance: h.played_chance,
            find_chance: h.find_chance,
            punish_chance: h.punish_chance,
            likely_line: h.likely_line.map(Into::into),
            best_likely_line: h.best_likely_line.map(Into::into),
            opponent: h.opponent.map(Into::into),
        }
    }
}

impl From<HumanView> for ch::HumanView {
    fn from(h: HumanView) -> Self {
        ch::HumanView {
            pick: ch::HumanPick {
                level: h.level,
                model_rating: h.model_rating,
                temperature: h.temperature,
                approximate: h.approximate,
                band: h.band.into(),
                engine_share: h.engine_share,
            },
            played_chance: h.played_chance,
            find_chance: h.find_chance,
            punish_chance: h.punish_chance,
            likely_line: h.likely_line.map(Into::into),
            best_likely_line: h.best_likely_line.map(Into::into),
            opponent: h.opponent.map(Into::into),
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
    /// The engine's top moves before the move, best first: the plans there were.
    pub candidates: Vec<Candidate>,
    /// What the move played is for.
    pub played_idea: Option<MoveIdea>,
    /// The move played and the best reply, followed until it settles.
    pub played_story: Option<LineStory>,
    /// The better line, followed until it settles.
    pub best_story: Option<LineStory>,
    /// Pawns given away compared with the better move (100 for a mate).
    pub stake: i32,
    /// Engine loss in centipawns.
    pub cp_loss: i32,
    /// What actually happened next in the game (SAN), until it settled.
    pub game_next: Vec<String>,
    /// For a move that gave something away: did the opponent cash it in?
    pub punished_in_game: Option<bool>,
    /// How players at the reader's level play this moment.
    pub human: Option<HumanView>,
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
            candidates: map(j.candidates),
            played_idea: j.played_idea.map(Into::into),
            played_story: j.played_story.map(Into::into),
            best_story: j.best_story.map(Into::into),
            stake: j.stake,
            cp_loss: j.cp_loss,
            game_next: j.game_next,
            punished_in_game: j.punished_in_game,
            human: j.human.map(Into::into),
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
            candidates: map(j.candidates),
            played_idea: j.played_idea.map(Into::into),
            played_story: j.played_story.map(Into::into),
            best_story: j.best_story.map(Into::into),
            stake: j.stake,
            cp_loss: j.cp_loss,
            game_next: j.game_next,
            punished_in_game: j.punished_in_game,
            human: j.human.map(Into::into),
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
    /// The reader's rating, for how players at that level would play each
    /// mistake (needs `LiveReview::set_human_players`).
    pub level: Option<u16>,
    /// The opponent's rating (or the bot's strength), when it differs from
    /// the reader's: it decides how likely a mistake is to be punished.
    /// Needs `side`.
    pub opponent_level: Option<u16>,
}

impl From<cr::ReviewOptions> for ReviewOptions {
    fn from(o: cr::ReviewOptions) -> Self {
        ReviewOptions {
            limits: o.limits.into(),
            multipv: o.multipv,
            key_moments: o.key_moments as u32,
            side: o.side.map(Into::into),
            deepen: o.deepen.map(Into::into),
            level: o.level,
            opponent_level: o.opponent_level,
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
            level: o.level,
            opponent_level: o.opponent_level,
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
    /// The judging version that made it (0: before reviews were marked).
    /// Older than `judging_version()` means it should be made again.
    pub judging: u32,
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
            judging: r.judging,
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
    /// How much to spell out, from `player_level`.
    pub detail: Detail,
    /// Write moves in chess notation. Off by default: plain words.
    pub notation: bool,
    pub kind: MomentKind,
    /// The side the reader played. None: whoever moved is "you".
    pub player: Option<Side>,
    pub played_idea: Option<MoveIdea>,
    pub best_idea: Option<MoveIdea>,
    /// The engine's top moves before the move, best first.
    pub candidates: Vec<Candidate>,
    /// The move played and what follows, one plain sentence per move.
    pub played_line_words: Vec<String>,
    /// The better line, the same way.
    pub best_line_words: Vec<String>,
    pub played_story: Option<LineStory>,
    pub best_story: Option<LineStory>,
    pub stake: i32,
    pub human: Option<HumanView>,
    pub game_next: Vec<String>,
    pub punished_in_game: Option<bool>,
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
            detail: r.detail.into(),
            notation: r.notation,
            kind: r.kind.into(),
            player: r.player.map(Into::into),
            played_idea: r.played_idea.map(Into::into),
            best_idea: r.best_idea.map(Into::into),
            candidates: map(r.candidates),
            played_line_words: r.played_line_words,
            best_line_words: r.best_line_words,
            played_story: r.played_story.map(Into::into),
            best_story: r.best_story.map(Into::into),
            stake: r.stake,
            human: r.human.map(Into::into),
            game_next: r.game_next,
            punished_in_game: r.punished_in_game,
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
            detail: r.detail.into(),
            notation: r.notation,
            kind: r.kind.into(),
            player: r.player.map(Into::into),
            played_idea: r.played_idea.map(Into::into),
            best_idea: r.best_idea.map(Into::into),
            candidates: map(r.candidates),
            played_line_words: r.played_line_words,
            best_line_words: r.best_line_words,
            played_story: r.played_story.map(Into::into),
            best_story: r.best_story.map(Into::into),
            stake: r.stake,
            human: r.human.map(Into::into),
            game_next: r.game_next,
            punished_in_game: r.punished_in_game,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct Explanation {
    pub text: String,
    /// Which explainer wrote it, such as "template".
    pub explainer: String,
    /// A habit to take away, for the moments a habit would have changed.
    pub tip: Option<String>,
}

impl From<cx::Explanation> for Explanation {
    fn from(e: cx::Explanation) -> Self {
        Explanation {
            text: e.text,
            explainer: e.explainer,
            tip: e.tip,
        }
    }
}

impl From<Explanation> for cx::Explanation {
    fn from(e: Explanation) -> Self {
        cx::Explanation {
            text: e.text,
            explainer: e.explainer,
            tip: e.tip,
        }
    }
}

/// What a language-model explainer sends to its model: fixed instructions,
/// the prompt for one moment, and the template's draft to fall back on.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ModelPrompt {
    pub instructions: String,
    pub prompt: String,
    pub draft: Explanation,
}

impl From<cx::ModelPrompt> for ModelPrompt {
    fn from(m: cx::ModelPrompt) -> Self {
        ModelPrompt {
            instructions: m.instructions,
            prompt: m.prompt,
            draft: m.draft.into(),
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
