//! What a move is for: its idea, worked out from the board.
//!
//! "Castle and get your king safe", "bring your knight into the game",
//! "go after their queen". Like the facts, every idea is computed in code
//! from the position and the engine's line, so an explainer that names it
//! says something true. It is how the coach tells two good moves apart: as
//! different plans, not as a right and a wrong answer.

use serde::{Deserialize, Serialize};
use shakmaty::{Board, Chess, Color, Move, Position, Rank, Role, Square};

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
            MoveIdea::Improve { .. } => "improve",
        }
    }

    /// True for the fallback idea that says little beyond "a better square".
    pub fn is_vague(&self) -> bool {
        matches!(self, MoveIdea::Improve { .. })
    }

    /// The pieces the idea names, so a checker knows they are involved.
    pub fn pieces(&self) -> Vec<PieceKind> {
        match self {
            MoveIdea::Promote { to: a }
            | MoveIdea::TakeBack { piece: a }
            | MoveIdea::Escape { piece: a }
            | MoveIdea::Check { with: a }
            | MoveIdea::Develop { piece: a }
            | MoveIdea::Improve { piece: a } => vec![*a],
            MoveIdea::Trade { give: a, get: b }
            | MoveIdea::GiveUp { give: a, get: b }
            | MoveIdea::WinPiece { piece: a, with: b }
            | MoveIdea::Protect { piece: a, with: b }
            | MoveIdea::Attack { target: a, with: b } => vec![*a, *b],
            MoveIdea::PushFreePawn | MoveIdea::Center => vec![PieceKind::Pawn],
            MoveIdea::Castle => vec![PieceKind::Rook],
            MoveIdea::Checkmate | MoveIdea::GetOutOfCheck | MoveIdea::StopMate | MoveIdea::ActivateKing => vec![],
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
    MoveIdea::Improve { piece: role.into() }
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
        assert_eq!(idea(fen, "Ne2", &[]), MoveIdea::Improve { piece: PieceKind::Knight });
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
}
