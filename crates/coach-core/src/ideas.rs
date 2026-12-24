//! What a move is for: its idea, worked out from the board.
//!
//! "Castle and get your king safe", "bring your knight into the game",
//! "go after their queen". Like the facts, every idea is computed in code
//! from the position and the engine's line, so an explainer that names it
//! says something true. It is how the coach tells two good moves apart: as
//! different plans, not as a right and a wrong answer.

use serde::{Deserialize, Serialize};
use shakmaty::{Bitboard, Board, Chess, Color, Move, Position, Rank, Role, Square};

use crate::facts::{PieceKind, parse_uci, value};

/// The main idea behind one move, from the mover's side.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum MoveIdea {
    /// The move is checkmate.
    Checkmate,
    /// A pawn reaches the last row and becomes `to`.
    Promote { to: PieceKind },
    /// Castling: the king goes to safety and a rook comes out.
    Castle,
    /// Takes back on the square the opponent just captured on.
    TakeBack { piece: PieceKind },
    /// Takes a piece, and the line shows it being taken back: a swap.
    Trade { give: PieceKind, get: PieceKind },
    /// Takes a cheaper piece, and the line shows it being taken back: the
    /// mover gives up material on purpose (or by mistake).
    GiveUp { give: PieceKind, get: PieceKind },
    /// Takes a piece that can't be won back for less, or isn't taken back.
    WinPiece { piece: PieceKind, with: PieceKind },
    /// The mover was in check and this gets out of it.
    GetOutOfCheck,
    /// They threatened checkmate next move, and this stops it.
    StopMate,
    /// Moves a piece that was in danger to safety.
    Escape { piece: PieceKind },
    /// Protects another piece that was in danger.
    Protect { piece: PieceKind, with: PieceKind },
    /// The moved piece now threatens an enemy piece that is in danger.
    Attack { target: PieceKind, with: PieceKind },
    /// Gives check.
    Check { with: PieceKind },
    /// Opening: a knight or bishop leaves its starting row.
    Develop { piece: PieceKind },
    /// Opening: a pawn takes a square in the middle of the board.
    Center,
    /// Pushes a pawn that no enemy pawn can stop on its way to the last row.
    PushFreePawn,
    /// Endgame: the king steps toward the middle of the board.
    ActivateKing,
    // Quiet moves: nothing is taken, checked or won at once. What the move
    // does is still read off the board ([`quiet_idea`]).
    /// Threatens checkmate next move with this piece.
    ThreatenMate { with: PieceKind },
    /// They could have attacked two pieces at once with `with`; now they can't.
    StopFork { with: PieceKind, first: PieceKind, second: PieceKind },
    /// Opens a line: another piece now threatens an enemy piece.
    Uncover { target: PieceKind, with: PieceKind },
    /// Lines up on an enemy piece that can't move without exposing `behind`.
    Pin { piece: PieceKind, behind: PieceKind },
    /// A piece that couldn't move without exposing the king now can.
    Unpin { piece: PieceKind },
    /// Covers a piece or pawn that is under attack.
    Guard { piece: PieceKind, square: String, with: PieceKind },
    /// Offers an even trade.
    OfferTrade { give: PieceKind, get: PieceKind },
    /// Steps away from an even trade they were offering.
    AvoidTrade { piece: PieceKind },
    /// Stands in front of an enemy pawn no pawn could stop.
    BlockPawn { with: PieceKind },
    /// Gets behind or beside a pawn of their own that is running.
    HelpPawn { with: PieceKind },
    /// The king leaves the squares where they could check it.
    AvoidChecks,
    /// A pawn move gives a king stuck on its first row somewhere to go.
    KingWayOut,
    /// The rook goes where no pawn (`half`: no pawn of its own) blocks it.
    OpenFile { half: bool },
    /// Newly attacks an enemy piece or pawn.
    Pressure { target: PieceKind, square: String, with: PieceKind },
    /// Opens the way out for a bishop that was shut in.
    LetOut { piece: PieceKind },
    /// A pawn covers a square an enemy piece could have used.
    KeepOff { piece: PieceKind, square: String },
    /// The piece reaches clearly more squares than before.
    MoreSquares { piece: PieceKind },
    /// None of the above: a piece goes to a better square.
    Improve { piece: PieceKind },
}

/// How an idea's verb is written.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum VerbForm {
    /// "castle and get your king safe", for "A better move was to ...".
    Base,
    /// "castles and gets your king safe", for "It ...".
    Third,
    /// "castling and getting your king safe", for "... instead".
    Gerund,
}

impl MoveIdea {
    /// A short name for the kind of idea, e.g. "develop". Two moves with
    /// different kinds are different plans.
    pub fn kind(&self) -> &'static str {
        match self {
            MoveIdea::Checkmate => "checkmate",
            MoveIdea::Promote { .. } => "promote",
            MoveIdea::Castle => "castle",
            MoveIdea::TakeBack { .. } => "take_back",
            MoveIdea::Trade { .. } => "trade",
            MoveIdea::GiveUp { .. } => "give_up",
            MoveIdea::WinPiece { .. } => "win_piece",
            MoveIdea::GetOutOfCheck => "get_out_of_check",
            MoveIdea::StopMate => "stop_mate",
            MoveIdea::Escape { .. } => "escape",
            MoveIdea::Protect { .. } => "protect",
            MoveIdea::Attack { .. } => "attack",
            MoveIdea::Check { .. } => "check",
            MoveIdea::Develop { .. } => "develop",
            MoveIdea::Center => "center",
            MoveIdea::PushFreePawn => "push_free_pawn",
            MoveIdea::ActivateKing => "activate_king",
            MoveIdea::ThreatenMate { .. } => "threaten_mate",
            MoveIdea::StopFork { .. } => "stop_fork",
            MoveIdea::Uncover { .. } => "uncover",
            MoveIdea::Pin { .. } => "pin",
            MoveIdea::Unpin { .. } => "unpin",
            MoveIdea::Guard { .. } => "guard",
            MoveIdea::OfferTrade { .. } => "offer_trade",
            MoveIdea::AvoidTrade { .. } => "avoid_trade",
            MoveIdea::BlockPawn { .. } => "block_pawn",
            MoveIdea::HelpPawn { .. } => "help_pawn",
            MoveIdea::AvoidChecks => "avoid_checks",
            MoveIdea::KingWayOut => "king_way_out",
            MoveIdea::OpenFile { .. } => "open_file",
            MoveIdea::Pressure { .. } => "pressure",
            MoveIdea::LetOut { .. } => "let_out",
            MoveIdea::KeepOff { .. } => "keep_off",
            MoveIdea::MoreSquares { .. } => "more_squares",
            MoveIdea::Improve { .. } => "improve",
        }
    }

    /// True for the fallback idea that says little beyond "a better square".
    pub fn is_vague(&self) -> bool {
        matches!(self, MoveIdea::Improve { .. })
    }

    /// True for what a quiet move does ([`quiet_idea`]): the reason for that
    /// move, but too small to call a plan of its own or to spell out for
    /// every move of a line.
    pub fn is_quiet(&self) -> bool {
        matches!(
            self,
            MoveIdea::StopFork { .. }
                | MoveIdea::Uncover { .. }
                | MoveIdea::Pin { .. }
                | MoveIdea::Unpin { .. }
                | MoveIdea::Guard { .. }
                | MoveIdea::OfferTrade { .. }
                | MoveIdea::AvoidTrade { .. }
                | MoveIdea::BlockPawn { .. }
                | MoveIdea::HelpPawn { .. }
                | MoveIdea::AvoidChecks
                | MoveIdea::KingWayOut
                | MoveIdea::OpenFile { .. }
                | MoveIdea::Pressure { .. }
                | MoveIdea::LetOut { .. }
                | MoveIdea::KeepOff { .. }
                | MoveIdea::MoreSquares { .. }
        )
    }

    /// True when the words name a square, which hints leave out.
    pub fn names_square(&self) -> bool {
        matches!(self, MoveIdea::Guard { .. } | MoveIdea::Pressure { .. } | MoveIdea::KeepOff { .. })
    }

    /// True for a move that answers or prevents something. Said of the
    /// opponent in a hint, it would tell the player what they have there: "they
    /// want to stop your knight from attacking two pieces".
    pub fn is_defensive(&self) -> bool {
        matches!(
            self,
            MoveIdea::GetOutOfCheck
                | MoveIdea::StopMate
                | MoveIdea::Escape { .. }
                | MoveIdea::Protect { .. }
                | MoveIdea::StopFork { .. }
                | MoveIdea::Unpin { .. }
                | MoveIdea::Guard { .. }
                | MoveIdea::AvoidTrade { .. }
                | MoveIdea::BlockPawn { .. }
                | MoveIdea::AvoidChecks
                | MoveIdea::KingWayOut
                | MoveIdea::KeepOff { .. }
        )
    }

    /// The pieces the idea names, so a checker knows they are involved.
    pub fn pieces(&self) -> Vec<PieceKind> {
        match self {
            MoveIdea::Promote { to: a }
            | MoveIdea::TakeBack { piece: a }
            | MoveIdea::Escape { piece: a }
            | MoveIdea::Check { with: a }
            | MoveIdea::Develop { piece: a }
            | MoveIdea::Improve { piece: a }
            | MoveIdea::ThreatenMate { with: a }
            | MoveIdea::Unpin { piece: a }
            | MoveIdea::AvoidTrade { piece: a }
            | MoveIdea::LetOut { piece: a }
            | MoveIdea::KeepOff { piece: a, .. }
            | MoveIdea::MoreSquares { piece: a } => vec![*a],
            MoveIdea::Trade { give: a, get: b }
            | MoveIdea::GiveUp { give: a, get: b }
            | MoveIdea::WinPiece { piece: a, with: b }
            | MoveIdea::Protect { piece: a, with: b }
            | MoveIdea::Attack { target: a, with: b }
            | MoveIdea::Uncover { target: a, with: b }
            | MoveIdea::Pin { piece: a, behind: b }
            | MoveIdea::Guard { piece: a, with: b, .. }
            | MoveIdea::OfferTrade { give: a, get: b }
            | MoveIdea::Pressure { target: a, with: b, .. } => vec![*a, *b],
            MoveIdea::StopFork { with, first, second } => vec![*with, *first, *second],
            MoveIdea::BlockPawn { with } | MoveIdea::HelpPawn { with } => vec![PieceKind::Pawn, *with],
            MoveIdea::Center => vec![PieceKind::Pawn],
            MoveIdea::PushFreePawn => vec![PieceKind::Pawn, PieceKind::Queen],
            MoveIdea::Castle => vec![PieceKind::Rook],
            MoveIdea::OpenFile { .. } => vec![PieceKind::Rook, PieceKind::Pawn],
            MoveIdea::Checkmate
            | MoveIdea::GetOutOfCheck
            | MoveIdea::StopMate
            | MoveIdea::ActivateKing
            | MoveIdea::AvoidChecks
            | MoveIdea::KingWayOut => vec![],
        }
    }

    /// The idea in plain words. `mine` is true when the reader made the
    /// move ("your knight"), false when the opponent did ("their knight").
    pub fn phrase(&self, mine: bool, form: VerbForm) -> String {
        let own = if mine { "your" } else { "their" };
        let other = if mine { "their" } else { "your" };
        let v = |verb: &str| conjugate(verb, form);
        let p = |k: &PieceKind| k.name();
        match self {
            MoveIdea::Checkmate => format!("{} checkmate", v("give")),
            MoveIdea::Promote { to } => format!("{} a new {}", v("make"), p(to)),
            MoveIdea::Castle => format!("{} and {} {own} king safe", v("castle"), v("get")),
            MoveIdea::TakeBack { piece } => format!("{} back {other} {}", v("take"), p(piece)),
            MoveIdea::Trade { give, get } if give == get => format!("{} {}s", v("trade"), p(give)),
            MoveIdea::Trade { give, get } => format!("{} {own} {} for {other} {}", v("trade"), p(give), p(get)),
            MoveIdea::GiveUp { give, get } => format!("{} {own} {} for {other} {}", v("give up"), p(give), p(get)),
            MoveIdea::WinPiece { piece, .. } => format!("{} {other} {}", v("win"), p(piece)),
            MoveIdea::GetOutOfCheck => format!("{} out of check", v("get")),
            MoveIdea::StopMate => format!("{} {other} checkmate threat", v("stop")),
            MoveIdea::Escape { piece } => format!("{} {own} {} out of danger", v("get"), p(piece)),
            MoveIdea::Protect { piece, with } if piece == with => format!("{} {own} other {}", v("protect"), p(piece)),
            MoveIdea::Protect { piece, with } => format!("{} {own} {} with {own} {}", v("protect"), p(piece), p(with)),
            MoveIdea::Attack { target, with } => format!("{} after {other} {} with {own} {}", v("go"), p(target), p(with)),
            MoveIdea::Check { with } => format!("{} check with {own} {}", v("give"), p(with)),
            MoveIdea::Develop { piece } => format!("{} {own} {} into the game", v("bring"), p(piece)),
            MoveIdea::Center => format!("{} a pawn into the middle of the board", v("push")),
            MoveIdea::PushFreePawn => {
                format!("{} {own} pawn closer to becoming a queen, with no pawn of {} to stop it", v("push"), if mine { "theirs" } else { "yours" })
            }
            MoveIdea::ActivateKing => format!("{} {own} king toward the middle, where it helps", v("bring")),
            MoveIdea::ThreatenMate { with } => format!("{} checkmate next move with {own} {}", v("threaten"), p(with)),
            MoveIdea::StopFork { with, first, second } if first == second => {
                format!("{} {other} {} from attacking two of {own} {}s at once", v("stop"), p(with), p(first))
            }
            MoveIdea::StopFork { with, first, second } => {
                format!("{} {other} {} from attacking {own} {} and {} at once", v("stop"), p(with), p(first), p(second))
            }
            MoveIdea::Uncover { target, with } => {
                format!("{} the way for {own} {} to go after {other} {}", v("open"), p(with), p(target))
            }
            MoveIdea::Pin { piece, behind: PieceKind::King } => {
                format!("{} {other} {}, which can't move because {other} king is behind it", v("pin"), p(piece))
            }
            MoveIdea::Pin { piece, behind } => {
                format!("{} {other} {}, which can't move without exposing the {} behind it", v("pin"), p(piece), p(behind))
            }
            MoveIdea::Unpin { piece } => {
                format!("{} {own} {}, which couldn't move without exposing {own} king", v("free"), p(piece))
            }
            MoveIdea::Guard { piece, square, with } => {
                format!("{} {own} {} on {square} with {own} {}", v("guard"), p(piece), if piece == with { format!("other {}", p(with)) } else { p(with).to_owned() })
            }
            MoveIdea::OfferTrade { give, get } if give == get => format!("{} to trade {}s", v("offer"), p(give)),
            MoveIdea::OfferTrade { give, get } => {
                format!("{} to trade {own} {} for {other} {}", v("offer"), p(give), p(get))
            }
            MoveIdea::AvoidTrade { piece } => format!("{} {own} {} instead of letting it be traded", v("keep"), p(piece)),
            MoveIdea::BlockPawn { with } => {
                format!("{} {other} pawn from getting closer to the last row, with {own} {} in its way", v("stop"), p(with))
            }
            MoveIdea::HelpPawn { with } => {
                format!("{} {own} pawn toward the last row with {own} {}", v("help"), p(with))
            }
            MoveIdea::AvoidChecks => format!("{} {own} king to a square where {} can't check it", v("bring"), if mine { "they" } else { "you" }),
            MoveIdea::KingWayOut => format!("{} {own} king a way out, so it can't get trapped on the back row", v("give")),
            MoveIdea::OpenFile { half: false } => format!("{} {own} rook on an open file, with no pawns in its way", v("put")),
            MoveIdea::OpenFile { half: true } => format!("{} {own} rook on a file where none of {own} pawns block it", v("put")),
            MoveIdea::Pressure { target, square, with } => {
                format!("{} pressure on {other} {} on {square} with {own} {}", v("put"), p(target), p(with))
            }
            MoveIdea::LetOut { piece } => format!("{} the way for {own} {} to come out", v("open"), p(piece)),
            MoveIdea::KeepOff { piece, square } => format!("{} {other} {} from coming to {square}", v("stop"), p(piece)),
            MoveIdea::MoreSquares { piece } => format!("{} {own} {} to where it reaches more of the board", v("move"), p(piece)),
            MoveIdea::Improve { piece: PieceKind::Pawn } => format!("{} a pawn forward", v("push")),
            MoveIdea::Improve { piece } => format!("{} {own} {} to a better square", v("move"), p(piece)),
        }
    }
}

/// Every verb the phrases use, in each form; the first verb of a phrase and
/// any after "and" are conjugated.
fn conjugate(verb: &str, form: VerbForm) -> String {
    let (third, gerund) = match verb {
        "give" => ("gives", "giving"),
        "give up" => ("gives up", "giving up"),
        "make" => ("makes", "making"),
        "castle" => ("castles", "castling"),
        "get" => ("gets", "getting"),
        "take" => ("takes", "taking"),
        "trade" => ("trades", "trading"),
        "win" => ("wins", "winning"),
        "protect" => ("protects", "protecting"),
        "go" => ("goes", "going"),
        "bring" => ("brings", "bringing"),
        "push" => ("pushes", "pushing"),
        "stop" => ("stops", "stopping"),
        "threaten" => ("threatens", "threatening"),
        "open" => ("opens", "opening"),
        "pin" => ("pins", "pinning"),
        "free" => ("frees", "freeing"),
        "guard" => ("guards", "guarding"),
        "offer" => ("offers", "offering"),
        "keep" => ("keeps", "keeping"),
        "help" => ("helps", "helping"),
        "put" => ("puts", "putting"),
        _ => ("moves", "moving"),
    };
    match form {
        VerbForm::Base => verb.to_owned(),
        VerbForm::Third => third.to_owned(),
        VerbForm::Gerund => gerund.to_owned(),
    }
}

/// The idea behind `mv` in `pos`. `line` is the engine's line after the
/// move (UCI, starting with the opponent's reply), used to tell a trade from
/// a win; `previous` is the opponent's last move, to spot taking back.
pub fn move_idea(pos: &Chess, mv: Move, line: &[String], previous: Option<Move>) -> MoveIdea {
    let me = pos.turn();
    let mut after = pos.clone();
    after.play_unchecked(mv);
    let role = mv.role();

    if after.is_checkmate() {
        return MoveIdea::Checkmate;
    }
    if let Some(to) = mv.promotion() {
        return MoveIdea::Promote { to: to.into() };
    }
    if mv.is_castle() {
        return MoveIdea::Castle;
    }
    if let Some(victim) = mv.capture() {
        if previous.is_some_and(|p| p.is_capture() && p.to() == mv.to()) {
            return MoveIdea::TakeBack { piece: victim.into() };
        }
        // Follow the captures on that square through the line to see what
        // the swap comes to for the mover.
        // With no line to go by, a piece they attack counts as taken back.
        let (taken_back, net) = match line.first().and_then(|u| parse_uci(&after, u)) {
            Some(r) => (r.is_capture() && r.to() == mv.to(), exchange_net(&after, mv.to(), line) + value(victim)),
            None => {
                let attacked = after.board().attacks_to(mv.to(), !me, after.board().occupied()).any();
                (attacked, value(victim) - if attacked { value(role) } else { 0 })
            }
        };
        return if !taken_back || net >= 1 {
            MoveIdea::WinPiece { piece: victim.into(), with: role.into() }
        } else if net <= -1 && value(role) > value(victim) {
            MoveIdea::GiveUp { give: role.into(), get: victim.into() }
        } else {
            MoveIdea::Trade { give: role.into(), get: victim.into() }
        };
    }
    if pos.is_check() {
        return MoveIdea::GetOutOfCheck;
    }
    if pos.clone().swap_turn().is_ok_and(|p| mates_in_one(&p)) && !mates_in_one(&after) {
        return MoveIdea::StopMate;
    }
    if let Some(with) = new_mate_threat(pos, &after) {
        return MoveIdea::ThreatenMate { with };
    }

    let (before_board, after_board) = (pos.board(), after.board());
    if let Some(from) = mv.from()
        && role != Role::King
        && role != Role::Pawn
        && in_danger(before_board, from, me)
        && !in_danger(after_board, mv.to(), me)
    {
        return MoveIdea::Escape { piece: role.into() };
    }

    // Another of our pieces was in danger and now isn't.
    let saved = before_board
        .by_color(me)
        .into_iter()
        .filter(|&sq| Some(sq) != mv.from() && after_board.piece_at(sq) == before_board.piece_at(sq))
        .filter_map(|sq| {
            let r = before_board.role_at(sq)?;
            (r != Role::King && r != Role::Pawn && in_danger(before_board, sq, me) && !in_danger(after_board, sq, me))
                .then_some(r)
        })
        .max_by_key(|&r| value(r));
    if let Some(piece) = saved {
        return MoveIdea::Protect { piece: piece.into(), with: role.into() };
    }

    // The moved piece now threatens something that wasn't in danger before.
    let reach = after_board.attacks_from(mv.to()) & after_board.by_color(!me);
    let target = reach
        .into_iter()
        .filter_map(|sq| {
            let r = after_board.role_at(sq)?;
            (r != Role::King && in_danger(after_board, sq, !me) && !in_danger(before_board, sq, !me)).then_some(r)
        })
        .max_by_key(|&r| value(r));
    if let Some(target) = target
        && value(target) > 1
    {
        return MoveIdea::Attack { target: target.into(), with: role.into() };
    }
    if after.is_check() {
        return MoveIdea::Check { with: role.into() };
    }

    let opening = pos.fullmoves().get() <= 12;
    if opening
        && matches!(role, Role::Knight | Role::Bishop)
        && mv.from().is_some_and(|f| f.rank() == home_rank(me))
    {
        return MoveIdea::Develop { piece: role.into() };
    }
    if role == Role::Pawn {
        if opening && [Square::D4, Square::E4, Square::D5, Square::E5, Square::C4, Square::C5].contains(&mv.to()) {
            return MoveIdea::Center;
        }
        if is_free_pawn(after_board, mv.to(), me) {
            return MoveIdea::PushFreePawn;
        }
    }
    if role == Role::King
        && crate::facts::phase(pos) == crate::facts::Phase::Endgame
        && mv.from().is_some_and(|f| center_distance(mv.to()) < center_distance(f))
    {
        return MoveIdea::ActivateKing;
    }
    quiet_idea(pos, mv, &after, line).unwrap_or(MoveIdea::Improve { piece: role.into() })
}

/// What a quiet move does, for one that takes nothing, gives no check and
/// has none of the bigger ideas: the first of these that the board shows,
/// the more pressing ones first. Each is true on the board after the move, so
/// it can be said as it is; `line` only rules out keeping a piece from a trade
/// that comes anyway.
fn quiet_idea(pos: &Chess, mv: Move, after: &Chess, line: &[String]) -> Option<MoveIdea> {
    let me = pos.turn();
    let (from, to, role) = (mv.from()?, mv.to(), mv.role());
    let (old, new) = (pos.board(), after.board());
    let kind = |sq: Square, b: &Board| b.role_at(sq).map(PieceKind::from);
    let safe = !in_danger(new, to, me);
    // The same position with the opponent to move: what they could do.
    let theirs = pos.clone().swap_turn().ok();

    // They had a square to attack two pieces from, and now they have none.
    if let Some(f) = theirs.as_ref().and_then(|p| safe_fork(p, me))
        && safe_fork(after, me).is_none()
        && !still_attacks_both(after, me, &f)
    {
        return Some(f);
    }
    // Another piece's line opens onto something it can win.
    let uncovered = new
        .by_color(!me)
        .into_iter()
        .filter(|&sq| in_danger(new, sq, !me) && !in_danger(old, sq, !me))
        .filter_map(|sq| {
            let fresh = new.attacks_to(sq, me, new.occupied()) & !old.attacks_to(sq, me, old.occupied());
            let with = fresh.into_iter().find(|&a| a != to)?;
            Some((new.role_at(sq)?, new.role_at(with)?))
        })
        .filter(|(target, _)| !matches!(target, Role::King | Role::Pawn))
        .max_by_key(|(target, _)| value(*target));
    if let Some((target, with)) = uncovered {
        return Some(MoveIdea::Uncover { target: target.into(), with: with.into() });
    }
    if safe
        && let Some((piece, behind)) = pin_from(new, to, me)
        && pin_from(old, from, me).is_none()
    {
        return Some(MoveIdea::Pin { piece: piece.into(), behind: behind.into() });
    }
    let freed = (old.by_color(me) & new.by_color(me))
        .into_iter()
        .filter(|&sq| pinned_to_king(old, sq, me) && !pinned_to_king(new, sq, me))
        .filter_map(|sq| new.role_at(sq))
        .filter(|&r| r != Role::Pawn)
        .max_by_key(|&r| value(r));
    if let Some(piece) = freed {
        return Some(MoveIdea::Unpin { piece: piece.into() });
    }

    // Pawns under attack: moved out of it, or covered.
    if role == Role::Pawn && in_danger(old, from, me) && safe {
        return Some(MoveIdea::Escape { piece: PieceKind::Pawn });
    }
    // What the moved piece reaches now and didn't before.
    let reach = new.attacks_from(to) & !old.attacks_from(from);
    let covers = |needed: bool| {
        (reach & new.by_color(me) & old.by_color(me))
            .into_iter()
            .filter(|&sq| new.role_at(sq).is_some_and(|r| r != Role::King))
            .filter(|&sq| {
                let attackers = old.attacks_to(sq, !me, old.occupied()).count();
                let guards = old.attacks_to(sq, me, old.occupied()).count();
                if needed { attackers > 0 && guards == 0 } else { attackers > 0 && guards <= attackers }
            })
            // Still attacked, so the cover matters, and it holds: nothing
            // cheaper takes, and a king can only take back from one attacker.
            .filter(|&sq| {
                let attackers = new.attacks_to(sq, !me, new.occupied()).count();
                attackers > 0 && !in_danger(new, sq, me) && (role != Role::King || attackers == 1)
            })
            .max_by_key(|&sq| new.role_at(sq).map_or(0, value))
    };
    let guard = |sq: Square| {
        Some(MoveIdea::Guard { piece: kind(sq, new)?, square: sq.to_string(), with: role.into() })
    };
    if let Some(sq) = covers(true).filter(|_| safe) {
        return guard(sq);
    }

    let same_worth = |b: &Board, sq: Square| {
        // An enemy piece worth the same that attacks `sq` and can be taken from it.
        (b.attacks_to(sq, !me, b.occupied()) & b.attacks_from(sq))
            .into_iter()
            .filter_map(|a| b.role_at(a))
            .find(|&r| r != Role::King && value(r) == value(role))
    };
    if !matches!(role, Role::Pawn | Role::King) {
        if safe
            && let Some(get) = same_worth(new, to)
            && same_worth(old, from).is_none()
        {
            return Some(MoveIdea::OfferTrade { give: role.into(), get: get.into() });
        }
        if same_worth(old, from).is_some()
            && !new.attacks_to(to, !me, new.occupied()).any()
            && !traded_soon(after, to, line)
        {
            return Some(MoveIdea::AvoidTrade { piece: role.into() });
        }
    }

    // Pawns on the run, theirs and ours.
    let ahead = |sq: Square, color: Color| sq.offset(if color == Color::White { 8 } else { -8 });
    if crate::facts::phase(pos) != crate::facts::Phase::Opening && role != Role::Pawn {
        let runs = |b: &Board, c: Color| {
            let pawns = (b.pawns() & b.by_color(c)).into_iter();
            pawns.filter(|&p| is_free_pawn(b, p, c)).collect::<Vec<_>>()
        };
        if runs(new, !me).into_iter().any(|p| ahead(p, !me) == Some(to)) && safe {
            return Some(MoveIdea::BlockPawn { with: role.into() });
        }
        let helps = |b: &Board, at: Square, p: Square| match role {
            Role::King => at.distance(p) <= 1,
            Role::Rook | Role::Queen => {
                let behind = if me == Color::White { at.rank() < p.rank() } else { at.rank() > p.rank() };
                at.file() == p.file() && behind && b.attacks_from(at).contains(p)
            }
            _ => false,
        };
        let endgame = crate::facts::phase(pos) == crate::facts::Phase::Endgame;
        if endgame && runs(new, me).into_iter().any(|p| helps(new, to, p) && !helps(old, from, p)) {
            return Some(MoveIdea::HelpPawn { with: role.into() });
        }
    }

    if role == Role::King
        && let Some(p) = &theirs
        && has_check(p)
        && !has_check(after)
    {
        return Some(MoveIdea::AvoidChecks);
    }
    if role == Role::Pawn
        && crate::facts::phase(pos) != crate::facts::Phase::Opening
        && (new.by_color(!me) & (new.rooks() | new.queens())).any()
        && stuck_on_first_row(old, me)
        && !stuck_on_first_row(new, me)
    {
        return Some(MoveIdea::KingWayOut);
    }
    if role == Role::Rook && from.file() != to.file() {
        let on = |f: shakmaty::File, c: Color| (new.pawns() & new.by_color(c)).into_iter().any(|p| p.file() == f);
        if !on(to.file(), me) && (on(from.file(), me) || (!on(to.file(), !me) && on(from.file(), !me))) {
            return Some(MoveIdea::OpenFile { half: on(to.file(), !me) });
        }
    }
    let pressed = (reach & new.by_color(!me))
        .into_iter()
        // A pawn does its work even where it can be taken, as in a gambit.
        .filter(|_| safe || role == Role::Pawn)
        .filter_map(|sq| Some((sq, new.role_at(sq)?)))
        .filter(|&(sq, r)| {
            let mine = new.attacks_to(sq, me, new.occupied()).count();
            let guards = new.attacks_to(sq, !me, new.occupied()).count();
            // A king can only take what nothing protects.
            let works = if role == Role::King { guards == 0 } else { value(r) >= value(role) || mine >= guards };
            r != Role::King && works
        })
        .max_by_key(|&(sq, r)| (in_danger(new, sq, !me), value(r)));
    if let Some((sq, target)) = pressed {
        return Some(MoveIdea::Pressure { target: target.into(), square: sq.to_string(), with: role.into() });
    }
    if let Some(sq) = covers(false).filter(|_| safe) {
        return guard(sq);
    }

    let squares = |b: &Board, sq: Square| (b.attacks_from(sq) & !b.by_color(me)).count();
    let let_out = (new.bishops() & new.by_color(me) & old.bishops())
        .into_iter()
        .find(|&b| b.rank() == home_rank(me) && squares(old, b) <= 2 && squares(new, b) >= squares(old, b) + 2);
    if let_out.is_some() {
        return Some(MoveIdea::LetOut { piece: PieceKind::Bishop });
    }
    if role == Role::Pawn {
        // A square one of their knights or bishops could have used to
        // bother a piece, now covered by the pawn.
        let covered = new.attacks_from(to) & !old.attacks_from(from);
        let kept = theirs.as_ref().and_then(|p| {
            p.legal_moves()
                .iter()
                .filter(|m| matches!(m.role(), Role::Knight | Role::Bishop) && !m.is_capture() && covered.contains(m.to()))
                .find(|&&m| {
                    let mut q = p.clone();
                    q.play_unchecked(m);
                    let b = q.board();
                    !in_danger(b, m.to(), !me)
                        && (b.attacks_from(m.to()) & b.by_color(me) & !b.pawns()).any()
                })
                .map(|m| MoveIdea::KeepOff { piece: m.role().into(), square: m.to().to_string() })
        });
        if kept.is_some() {
            return kept;
        }
    } else if role != Role::King && safe && squares(new, to) >= squares(old, from) + 2 {
        return Some(MoveIdea::MoreSquares { piece: role.into() });
    }
    None
}

/// The piece that gives checkmate next move after `after`, when the mover
/// had no checkmate before and the opponent isn't in check.
fn new_mate_threat(pos: &Chess, after: &Chess) -> Option<PieceKind> {
    let again = after.clone().swap_turn().ok()?;
    if mates_in_one(pos) {
        return None;
    }
    again
        .legal_moves()
        .iter()
        .find(|&&m| {
            let mut p = again.clone();
            p.play_unchecked(m);
            p.is_checkmate()
        })
        .map(|m| m.role().into())
}

/// A move of the side to move in `pos` that attacks two of `victim`'s
/// pieces (knight or bigger, or the king) at once from a square where it
/// can't be taken for less, as the idea of stopping it.
fn safe_fork(pos: &Chess, victim: Color) -> Option<MoveIdea> {
    if pos.is_check() {
        return None;
    }
    pos.legal_moves()
        .iter()
        .filter(|m| !m.is_capture() && !m.is_castle() && m.role() != Role::King)
        .filter_map(|&m| {
            let mut p = pos.clone();
            p.play_unchecked(m);
            let (by, targets) = crate::facts::fork(&p, m.to(), victim)?;
            let mut hit: Vec<PieceKind> = targets.iter().map(|t| t.piece).filter(|&k| k != PieceKind::Pawn).collect();
            if hit.len() < 2 || in_danger(p.board(), m.to(), !victim) {
                return None;
            }
            hit.sort_by_key(|&k| std::cmp::Reverse(crate::facts::kind_value(k)));
            Some((crate::facts::kind_value(hit[1]), MoveIdea::StopFork { with: by.piece, first: hit[0], second: hit[1] }))
        })
        .max_by_key(|(worth, _)| *worth)
        .map(|(_, idea)| idea)
}

/// The side to move in `pos` can still attack both pieces of the fork at
/// once, from a square where the attacker is safe: covering one of the two
/// makes the fork harmless, but doesn't stop the attack.
fn still_attacks_both(pos: &Chess, victim: Color, fork: &MoveIdea) -> bool {
    let MoveIdea::StopFork { with, first, second } = fork else { return false };
    pos.legal_moves().iter().filter(|m| PieceKind::from(m.role()) == *with).any(|&m| {
        let mut p = pos.clone();
        p.play_unchecked(m);
        let board = p.board();
        let hit: Vec<PieceKind> = (board.attacks_from(m.to()) & board.by_color(victim))
            .into_iter()
            .filter_map(|sq| board.role_at(sq).map(PieceKind::from))
            .collect();
        let count = |k: &PieceKind| hit.iter().filter(|h| *h == k).count();
        let both = if first == second { count(first) >= 2 } else { count(first) >= 1 && count(second) >= 1 };
        both && !in_danger(board, m.to(), !victim)
    })
}

/// The enemy piece that the bishop, rook or queen on `sq` holds in place,
/// and what stands behind it: the king, or a piece worth more than both.
fn pin_from(board: &Board, sq: Square, color: Color) -> Option<(Role, Role)> {
    let role = board.role_at(sq)?;
    if !matches!(role, Role::Bishop | Role::Rook | Role::Queen) {
        return None;
    }
    let direct = board.attacks_from(sq);
    (direct & board.by_color(!color))
        .into_iter()
        .filter_map(|x| {
            let held = board.role_at(x)?;
            if matches!(held, Role::King | Role::Pawn) || board.attacks_from(x).contains(sq) {
                return None;
            }
            let piece = board.piece_at(sq)?;
            let through = shakmaty::attacks::attacks(sq, piece, board.occupied().without(x));
            let behind = (through & !direct & board.by_color(!color))
                .into_iter()
                .filter_map(|y| board.role_at(y))
                .find(|&y| y == Role::King || (value(y) > value(held) && value(y) > value(role)))?;
            Some((held, behind))
        })
        .max_by_key(|&(held, behind)| (value(behind), value(held)))
}

/// Taking the piece off `sq` would leave its own king attacked, and the piece
/// can't move along the line either (a rook held by a rook still can).
fn pinned_to_king(board: &Board, sq: Square, color: Color) -> bool {
    let Some(king) = board.king_of(color).filter(|&k| k != sq) else { return false };
    let occupied = board.occupied();
    let now = board.attacks_to(king, !color, occupied);
    let held_by = board.attacks_to(king, !color, occupied.without(sq)) & !now;
    held_by.any() && (held_by & board.attacks_from(sq)).is_empty()
}

/// The piece now on `at` is traded for one of the same worth in the first
/// moves of `line` anyway.
fn traded_soon(after: &Chess, at: Square, line: &[String]) -> bool {
    let (mut p, mut at) = (after.clone(), at);
    let Some(role) = p.board().role_at(at) else { return false };
    for u in line.iter().take(4) {
        let Some(m) = parse_uci(&p, u) else { break };
        let ours = m.from() == Some(at);
        if (ours || m.to() == at) && m.capture().is_some() {
            return m.capture().is_some_and(|c| value(c) >= value(role)) && value(m.role()) == value(role);
        }
        if ours {
            at = m.to();
        }
        p.play_unchecked(m);
    }
    false
}

/// The side to move can give a check.
fn has_check(pos: &Chess) -> bool {
    pos.legal_moves().iter().any(|&m| {
        let mut p = pos.clone();
        p.play_unchecked(m);
        p.is_check()
    })
}

/// The king is on its first row, behind its own pieces, with no safe square
/// in front of it.
fn stuck_on_first_row(board: &Board, color: Color) -> bool {
    let Some(king) = board.king_of(color).filter(|k| k.rank() == home_rank(color)) else { return false };
    let front = shakmaty::attacks::king_attacks(king) & !Bitboard::from(king.rank());
    !front.into_iter().any(|sq| {
        !board.by_color(color).contains(sq) && board.attacks_to(sq, !color, board.occupied()).is_empty()
    })
}

/// The idea of a move given as UCI or SAN, with the line after it (UCI or
/// SAN). None if the move isn't legal.
pub fn idea_of(pos: &Chess, mv: &str, line: &[String], previous: Option<Move>) -> Option<MoveIdea> {
    let m = crate::words::parse_any(pos, mv)?;
    let mut after = pos.clone();
    after.play_unchecked(m);
    // Lines may come as SAN; the idea code reads UCI.
    let mut uci = Vec::new();
    for s in line {
        let Some(r) = crate::words::parse_any(&after, s) else { break };
        uci.push(shakmaty::uci::UciMove::from_standard(r).to_string());
        after.play_unchecked(r);
    }
    Some(move_idea(pos, m, &uci, previous))
}

/// Material the side that just moved gains (negative: loses) from the
/// captures on `sq` that open `line`, played from `pos` (UCI moves). Stops at
/// the first move that isn't a capture there.
fn exchange_net(pos: &Chess, sq: Square, line: &[String]) -> i32 {
    let mut p = pos.clone();
    let mut net = 0;
    let mut sign = -1;
    for u in line {
        let Some(m) = parse_uci(&p, u) else { break };
        let Some(victim) = m.capture().filter(|_| m.to() == sq) else { break };
        net += sign * value(victim);
        sign = -sign;
        p.play_unchecked(m);
    }
    net
}

/// The side to move has a checkmate in one.
fn mates_in_one(pos: &Chess) -> bool {
    pos.legal_moves().iter().any(|&m| {
        let mut p = pos.clone();
        p.play_unchecked(m);
        p.is_checkmate()
    })
}

/// A piece of `color` on `sq` that the opponent can win: attacked and
/// undefended, or attacked by something cheaper.
pub(crate) fn in_danger(board: &Board, sq: Square, color: Color) -> bool {
    let Some(role) = board.role_at(sq) else { return false };
    let attackers = board.attacks_to(sq, !color, board.occupied());
    if attackers.is_empty() {
        return false;
    }
    if !board.attacks_to(sq, color, board.occupied()).any() {
        return true;
    }
    attackers.into_iter().filter_map(|a| board.role_at(a)).any(|a| value(a) < value(role))
}

fn home_rank(color: Color) -> Rank {
    if color == Color::White { Rank::First } else { Rank::Eighth }
}

/// No enemy pawn ahead of it on its own file or the files next to it.
fn is_free_pawn(board: &Board, sq: Square, color: Color) -> bool {
    let file = sq.file() as i32;
    let rank = sq.rank() as i32;
    !(board.pawns() & board.by_color(!color)).into_iter().any(|p| {
        let ahead = if color == Color::White { p.rank() as i32 > rank } else { (p.rank() as i32) < rank };
        (p.file() as i32 - file).abs() <= 1 && ahead
    })
}

fn center_distance(sq: Square) -> i32 {
    let f = sq.file() as i32;
    let r = sq.rank() as i32;
    let df = if f < 4 { 3 - f } else { f - 4 };
    let dr = if r < 4 { 3 - r } else { r - 4 };
    df.max(dr)
}

#[cfg(test)]
mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;

    fn idea(fen: &str, mv: &str, line: &[&str]) -> MoveIdea {
        let pos: Chess = fen.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap();
        let line: Vec<String> = line.iter().map(|s| s.to_string()).collect();
        idea_of(&pos, mv, &line, None).unwrap()
    }

    const START: &str = "rnbqkbnr/pppppppp/8/8/8/8/PPPPPPPP/RNBQKBNR w KQkq - 0 1";

    #[test]
    fn phrases_name_only_the_pieces_of_the_idea() {
        // The word checker reads `pieces()`: a phrase that names any other
        // would have the app's own words turned down.
        use PieceKind::*;
        let sq = "e4".to_owned();
        let ideas = [
            MoveIdea::Checkmate,
            MoveIdea::Promote { to: Queen },
            MoveIdea::Castle,
            MoveIdea::TakeBack { piece: Bishop },
            MoveIdea::Trade { give: Knight, get: Bishop },
            MoveIdea::GiveUp { give: Rook, get: Bishop },
            MoveIdea::WinPiece { piece: Knight, with: Bishop },
            MoveIdea::GetOutOfCheck,
            MoveIdea::StopMate,
            MoveIdea::Escape { piece: Knight },
            MoveIdea::Protect { piece: Knight, with: Bishop },
            MoveIdea::Attack { target: Knight, with: Bishop },
            MoveIdea::Check { with: Knight },
            MoveIdea::Develop { piece: Knight },
            MoveIdea::Center,
            MoveIdea::PushFreePawn,
            MoveIdea::ActivateKing,
            MoveIdea::ThreatenMate { with: Knight },
            MoveIdea::StopFork { with: Knight, first: Queen, second: Rook },
            MoveIdea::Uncover { target: Knight, with: Bishop },
            MoveIdea::Pin { piece: Knight, behind: King },
            MoveIdea::Pin { piece: Knight, behind: Queen },
            MoveIdea::Unpin { piece: Knight },
            MoveIdea::Guard { piece: Knight, square: sq.clone(), with: Bishop },
            MoveIdea::OfferTrade { give: Knight, get: Bishop },
            MoveIdea::AvoidTrade { piece: Knight },
            MoveIdea::BlockPawn { with: Knight },
            MoveIdea::HelpPawn { with: Rook },
            MoveIdea::AvoidChecks,
            MoveIdea::KingWayOut,
            MoveIdea::OpenFile { half: false },
            MoveIdea::OpenFile { half: true },
            MoveIdea::Pressure { target: Knight, square: sq.clone(), with: Bishop },
            MoveIdea::LetOut { piece: Bishop },
            MoveIdea::KeepOff { piece: Knight, square: sq },
            MoveIdea::MoreSquares { piece: Knight },
            MoveIdea::Improve { piece: Pawn },
        ];
        for i in &ideas {
            let words = i.phrase(true, VerbForm::Base);
            for k in [Pawn, Knight, Bishop, Rook, Queen] {
                let named = words.split(|c: char| !c.is_alphabetic()).any(|w| w.trim_end_matches('s') == k.name());
                assert!(!named || i.pieces().contains(&k), "{words:?} names a {}", k.name());
            }
        }
    }

    #[test]
    fn a_quiet_idea_that_does_not_hold_is_not_said() {
        // The king covers the knight, but the queen still hits both from f7.
        let i = idea("q3k3/p1p3pp/1p2n3/1P2p3/N1P5/4B1P1/P4Q1P/5RKb b - - 2 21", "Kd7", &[]);
        assert!(!matches!(i, MoveIdea::StopFork { .. }), "{i:?}");
        // The rook on e2 could always slide along the file.
        let i = idea("4r1k1/5ppp/8/8/8/8/3PRPPP/4K3 w - - 0 1", "Kf1", &[]);
        assert!(!matches!(i, MoveIdea::Unpin { .. }), "{i:?}");
        // Two pieces attack c7: the king can't take back.
        let i = idea("8/2P5/1k6/3RK3/2r1Pp1p/5P1P/8/8 w - - 3 49", "Kd6", &[]);
        assert!(!matches!(i, MoveIdea::Guard { .. }), "{i:?}");
        // The rook on f6 is protected, so a king puts no pressure on it.
        let i = idea("8/3k4/5R2/4P3/7K/5P1P/8/5r2 b - - 0 1", "Ke7", &[]);
        assert!(!matches!(i, MoveIdea::Pressure { .. }), "{i:?}");
    }

    #[test]
    fn opening_ideas() {
        assert_eq!(idea(START, "e4", &[]), MoveIdea::Center);
        assert_eq!(idea(START, "Nf3", &[]), MoveIdea::Develop { piece: PieceKind::Knight });
        assert_eq!(idea(START, "a3", &[]), MoveIdea::Improve { piece: PieceKind::Pawn });
        let castle = "r1bqk2r/pppp1ppp/2n2n2/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4";
        assert_eq!(idea(castle, "O-O", &[]), MoveIdea::Castle);
        assert_eq!(MoveIdea::Castle.phrase(true, VerbForm::Base), "castle and get your king safe");
        assert_eq!(MoveIdea::Castle.phrase(false, VerbForm::Third), "castles and gets their king safe");
    }

    #[test]
    fn captures_trades_and_threats() {
        // Bishop takes knight, pawn takes back: a trade.
        let fen = "r1bqkbnr/pppp1ppp/2n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 2 3";
        assert_eq!(
            idea(fen, "Bxc6", &["dxc6"]),
            MoveIdea::Trade { give: PieceKind::Bishop, get: PieceKind::Knight }
        );
        assert_eq!(
            MoveIdea::Trade { give: PieceKind::Bishop, get: PieceKind::Knight }.phrase(true, VerbForm::Base),
            "trade your bishop for their knight"
        );
        // Not taken back in the line: a win.
        assert_eq!(idea(fen, "Bxc6", &["a6"]), MoveIdea::WinPiece { piece: PieceKind::Knight, with: PieceKind::Bishop });
        // Knight attacks an undefended rook.
        let fen = "4k3/8/8/8/8/8/r7/4K1N1 w - - 0 30";
        assert_eq!(idea(fen, "Ne2", &[]), MoveIdea::MoreSquares { piece: PieceKind::Knight });
        let fen = "4k3/8/8/8/8/2r5/8/4K1N1 w - - 0 30";
        assert_eq!(idea(fen, "Ne2", &[]), MoveIdea::Attack { target: PieceKind::Rook, with: PieceKind::Knight });
    }

    #[test]
    fn swaps_are_counted_to_the_end() {
        // Knight takes a pawn, knight takes back, bishop takes back: a pawn up.
        let fen = "4k3/8/5n2/3p4/8/1BN5/8/4K3 w - - 0 30";
        assert_eq!(idea(fen, "Nxd5", &["Nxd5", "Bxd5"]), MoveIdea::WinPiece { piece: PieceKind::Pawn, with: PieceKind::Knight });
        // The queen takes a pawn and the king takes the queen.
        let fen = "4k3/3p4/8/8/8/8/8/3QK3 w - - 0 30";
        let given = idea(fen, "Qxd7+", &["Kxd7"]);
        assert_eq!(given, MoveIdea::GiveUp { give: PieceKind::Queen, get: PieceKind::Pawn });
        assert_eq!(given.phrase(false, VerbForm::Third), "gives up their queen for your pawn");
        // No line: the king can take the queen, so it is still given up.
        assert_eq!(idea(fen, "Qxd7+", &[]), MoveIdea::GiveUp { give: PieceKind::Queen, get: PieceKind::Pawn });
    }

    #[test]
    fn escape_protect_and_endgame() {
        // A knight attacked by a pawn moves away.
        let fen = "4k3/8/8/2p5/3N4/8/8/4K3 w - - 0 30";
        assert_eq!(idea(fen, "Nf5", &[]), MoveIdea::Escape { piece: PieceKind::Knight });
        // A bishop attacked by a rook gets a pawn to protect it.
        let fen = "1r4k1/8/8/1B6/8/2P5/8/4K3 w - - 0 30";
        assert_eq!(idea(fen, "c4", &[]), MoveIdea::Protect { piece: PieceKind::Bishop, with: PieceKind::Pawn });
        // Endgame king walk and a free pawn.
        let fen = "8/8/4k3/8/1P6/8/8/K7 w - - 0 40";
        assert_eq!(idea(fen, "Kb2", &[]), MoveIdea::ActivateKing);
        assert_eq!(idea(fen, "b5", &[]), MoveIdea::PushFreePawn);
    }

    #[test]
    fn quiet_moves_say_what_they_do() {
        use PieceKind::*;
        let on = |s: &str| s.to_owned();
        // Real positions from beginners' games, most of them.
        for (fen, mv, want, words) in [
            (
                "r2qk2r/ppp2ppp/2np1n2/b3p3/2BPP3/2P2Q1P/P4PP1/RNB2RK1 w kq - 1 10",
                "Bb5",
                MoveIdea::Pin { piece: Knight, behind: King },
                "pin their knight, which can't move because their king is behind it",
            ),
            (
                "r1b1q3/ppp2pkp/2n3p1/3p4/3P4/2N2N2/PPP2PPP/R2Q2K1 b - - 1 14",
                "Bg4",
                MoveIdea::Pin { piece: Knight, behind: Queen },
                "pin their knight, which can't move without exposing the queen behind it",
            ),
            (
                "2k4r/2p1q1p1/p1nrpn1p/1pp5/4PP2/2NPQ2B/PPP4P/2KR3R b - - 2 18",
                "Rdd8",
                MoveIdea::StopFork { with: Pawn, first: Rook, second: Knight },
                "stop their pawn from attacking your rook and knight at once",
            ),
            (
                "3r3r/2p2kpp/p4n2/1pb5/8/5P2/PPP3PP/RNB1R2K b - - 4 17",
                "Rhe8",
                MoveIdea::ThreatenMate { with: Rook },
                "threaten checkmate next move with your rook",
            ),
            (
                "1q1k1b1r/r2P1pp1/p1n1p2p/2N1P2P/1p3P2/4B3/PP2N2P/R2Q1RK1 w - - 1 25",
                "Nb3",
                MoveIdea::Uncover { target: Rook, with: Bishop },
                "open the way for your bishop to go after their rook",
            ),
            (
                "8/R7/2pk2r1/4p3/2P5/1P1P2N1/P5K1/8 w - - 0 43",
                "Kf2",
                MoveIdea::Unpin { piece: Knight },
                "free your knight, which couldn't move without exposing your king",
            ),
            (
                "r1b1k2r/pppp1ppp/2n2q2/8/7P/8/PPPPPPPN/R1BQKB2 w Qkq - 0 9",
                "g3",
                MoveIdea::Guard { piece: Pawn, square: on("h4"), with: Pawn },
                "guard your pawn on h4 with your other pawn",
            ),
            (
                "6k1/5p1p/2Bb4/p1p5/P1Pp1P2/6P1/r6P/3R2K1 w - - 0 27",
                "Rb1",
                MoveIdea::OpenFile { half: false },
                "put your rook on an open file, with no pawns in its way",
            ),
            (
                "rn1q1rk1/ppp2ppp/3p1n2/2b2Q2/8/2NB4/PPP3PP/R1B2R1K b - - 3 12",
                "Qd7",
                MoveIdea::OfferTrade { give: Queen, get: Queen },
                "offer to trade queens",
            ),
            (
                "rnbq1rk1/pp2ppbp/3p1np1/2p5/3P1B2/4P1P1/PPP1NPBP/RN1QK2R w KQ - 0 7",
                "h3",
                MoveIdea::KeepOff { piece: Bishop, square: on("g4") },
                "stop their bishop from coming to g4",
            ),
            (
                "r1bqk1nr/pppp1ppp/2n5/2b1p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4",
                "d3",
                MoveIdea::LetOut { piece: Bishop },
                "open the way for your bishop to come out",
            ),
            (
                "rnbqkbnr/pppp1ppp/8/4p3/4P3/8/PPPP1PPP/RNBQKBNR w KQkq - 0 2",
                "f4",
                MoveIdea::Pressure { target: Pawn, square: on("e5"), with: Pawn },
                "put pressure on their pawn on e5 with your pawn",
            ),
            (
                "8/3kP3/3B3p/5N1P/8/8/PP5P/6K1 b - - 2 51",
                "Ke8",
                MoveIdea::BlockPawn { with: King },
                "stop their pawn from getting closer to the last row, with your king in its way",
            ),
            (
                "3r2k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 30",
                "h3",
                MoveIdea::KingWayOut,
                "give your king a way out, so it can't get trapped on the back row",
            ),
        ] {
            let got = idea(fen, mv, &[]);
            assert_eq!(got, want, "{mv} in {fen}");
            assert_eq!(got.phrase(true, VerbForm::Base), words);
            assert!(!got.is_vague());
            // Every verb is known in the other forms ("moves" is what an
            // unknown one falls back to).
            assert!(!got.phrase(false, VerbForm::Third).starts_with("moves"), "{got:?}");
            assert!(!got.phrase(false, VerbForm::Gerund).starts_with("moving"), "{got:?}");
        }
        // In the opening a pawn move isn't about the back row.
        assert_ne!(idea(START, "e3", &[]), MoveIdea::KingWayOut);
    }
}
