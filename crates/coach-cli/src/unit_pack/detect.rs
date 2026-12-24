//! Board checks for the unit practice pack: does a move show a lesson's
//! idea? Each check looks at the position, the move and the engine's line
//! after it, and returns the idea in a sentence ("Nc7+ forks the king and
//! the rook") or None.

use shakmaty::attacks;
use shakmaty::san::SanPlus;
use shakmaty::{Bitboard, Chess, Color, Move, Position, Role, Square};

use coach_core::engine::Score;
use coach_core::facts::{PieceKind, parse_uci};
use coach_core::ideas::{MoveIdea, move_idea};

/// One of the engine's lines in a position.
#[derive(Clone, Debug)]
pub struct Line {
    pub mv: Move,
    pub san: String,
    pub chance: f64,
    pub score: Score,
    pub pv: Vec<String>,
}

pub fn value(r: Role) -> i32 {
    match r {
        Role::Pawn => 1,
        Role::Knight | Role::Bishop => 3,
        Role::Rook => 5,
        Role::Queen => 9,
        Role::King => 100,
    }
}

pub fn name(r: Role) -> &'static str {
    match r {
        Role::Pawn => "pawn",
        Role::Knight => "knight",
        Role::Bishop => "bishop",
        Role::Rook => "rook",
        Role::Queen => "queen",
        Role::King => "king",
    }
}

pub fn san(pos: &Chess, mv: Move) -> String {
    SanPlus::from_move(pos.clone(), mv).to_string()
}

pub fn after(pos: &Chess, mv: Move) -> Chess {
    let mut p = pos.clone();
    p.play_unchecked(mv);
    p
}

/// The positions along a line, the start first.
pub fn walk(pos: &Chess, pv: &[String], plies: usize) -> Vec<(Chess, Option<Move>)> {
    let mut out = vec![(pos.clone(), None)];
    let mut p = pos.clone();
    for uci in pv.iter().take(plies) {
        let Some(m) = parse_uci(&p, uci) else { break };
        p.play_unchecked(m);
        out.push((p.clone(), Some(m)));
    }
    out
}

pub fn material(pos: &Chess, c: Color) -> i32 {
    let m = pos.board().material_side(c);
    i32::from(m.pawn) + 3 * i32::from(m.knight) + 3 * i32::from(m.bishop) + 5 * i32::from(m.rook) + 9 * i32::from(m.queen)
}

pub fn balance(pos: &Chess, me: Color) -> i32 {
    material(pos, me) - material(pos, me.other())
}

/// How much material `me` comes out ahead along the line (the best point
/// within `plies`, counted after their reply so a capture that is taken
/// back doesn't count).
pub fn gain(pos: &Chess, pv: &[String], plies: usize) -> i32 {
    let me = pos.turn();
    let start = balance(pos, me);
    let w = walk(pos, pv, plies);
    let mut best = i32::MIN;
    for (i, (p, _)) in w.iter().enumerate() {
        // Count positions where it's my move again (they have answered).
        if i > 0 && i % 2 == 0 {
            best = best.max(balance(p, me) - start);
        }
    }
    if w.len() >= 2 && w.len().is_multiple_of(2) {
        // The line ends on my capture: count it only if it's the last ply.
        best = best.max(balance(&w[w.len() - 1].0, me) - start);
    }
    if best == i32::MIN { 0 } else { best }
}

pub fn defenders(pos: &Chess, sq: Square, owner: Color) -> Bitboard {
    pos.board().attacks_to(sq, owner, pos.board().occupied())
}

fn sq_name(sq: Square) -> String {
    sq.to_string()
}

/// "the king and the rook".
fn list(roles: &[Role]) -> String {
    let names: Vec<String> = roles.iter().map(|r| format!("the {}", name(*r))).collect();
    match names.len() {
        0 => String::new(),
        1 => names[0].clone(),
        2 => format!("{} and {}", names[0], names[1]),
        _ => format!("{} and {}", names[..names.len() - 1].join(", "), names[names.len() - 1]),
    }
}

// ---------- tactics ----------

/// The moved piece attacks two or more pieces it can win (the king counts).
pub fn fork(pos: &Chess, mv: Move) -> Option<String> {
    let me = pos.turn();
    let a = after(pos, mv);
    let to = mv.to();
    let role = mv.promotion().unwrap_or(mv.role());
    let v = value(role);
    let board = a.board();
    let mut targets: Vec<(i32, Role)> = Vec::new();
    for sq in board.attacks_from(to) & board.by_color(me.other()) {
        let r = board.role_at(sq)?;
        let counts = r == Role::King
            || value(r) > v
            || (r != Role::Pawn && defenders(&a, sq, me.other()).is_empty());
        if counts {
            targets.push((value(r), r));
        }
    }
    if targets.len() < 2 {
        return None;
    }
    targets.sort_by_key(|t| std::cmp::Reverse(t.0));
    let roles: Vec<Role> = targets.iter().take(2).map(|t| t.1).collect();
    Some(format!("{} forks {}", san(pos, mv), list(&roles)))
}

/// A line piece of ours at `from` looks through `front` (theirs) to `back`.
fn behind(a: &Chess, from: Square, front: Square) -> Option<(Square, Role)> {
    let board = a.board();
    let piece = board.piece_at(from)?;
    let occ = board.occupied().without(front);
    let through = attacks::attacks(from, piece, occ) & !attacks::attacks(from, piece, board.occupied());
    for sq in through & board.by_color(piece.color.other()) {
        if attacks::between(from, sq).contains(front) {
            return Some((sq, board.role_at(sq)?));
        }
    }
    None
}

fn line_piece(r: Role) -> bool {
    matches!(r, Role::Bishop | Role::Rook | Role::Queen)
}

/// The moved line piece pins a piece to a bigger one behind it.
pub fn pin(pos: &Chess, mv: Move) -> Option<String> {
    let me = pos.turn();
    let role = mv.promotion().unwrap_or(mv.role());
    if !line_piece(role) {
        return None;
    }
    let a = after(pos, mv);
    let board = a.board();
    let to = mv.to();
    for front in board.attacks_from(to) & board.by_color(me.other()) {
        let fr = board.role_at(front)?;
        if fr == Role::King {
            continue;
        }
        if let Some((_, br)) = behind(&a, to, front)
            && (br == Role::King || value(br) > value(fr))
            && value(fr) >= 3
        {
            return Some(format!("{} pins the {} to the {}", san(pos, mv), name(fr), name(br)));
        }
    }
    None
}

/// The moved line piece hits a big piece with another one behind it.
pub fn skewer(pos: &Chess, mv: Move) -> Option<String> {
    let me = pos.turn();
    let role = mv.promotion().unwrap_or(mv.role());
    if !line_piece(role) {
        return None;
    }
    let a = after(pos, mv);
    let board = a.board();
    let to = mv.to();
    for front in board.attacks_from(to) & board.by_color(me.other()) {
        let fr = board.role_at(front)?;
        if let Some((bsq, br)) = behind(&a, to, front) {
            let worth = value(br) >= 3 || defenders(&a, bsq, me.other()).is_empty();
            if (fr == Role::King || value(fr) > value(br)) && br != Role::King && worth && br != Role::Pawn {
                return Some(format!(
                    "{} skewers the {}: when it moves, the {} behind it falls",
                    san(pos, mv),
                    name(fr),
                    name(br)
                ));
            }
        }
    }
    None
}

/// Moving a piece opens a line for another of ours onto something big.
pub fn discovered(pos: &Chess, mv: Move) -> Option<String> {
    let me = pos.turn();
    let a = after(pos, mv);
    let before = pos.board();
    let board = a.board();
    let from = mv.from()?;
    for s in board.by_color(me) & board.sliders() {
        if s == mv.to() {
            continue;
        }
        let new = board.attacks_from(s) & !before.attacks_from(s) & board.by_color(me.other());
        for t in new {
            if !attacks::between(s, t).contains(from) {
                continue;
            }
            let tr = board.role_at(t)?;
            let big = tr == Role::King || value(tr) >= 5 || (value(tr) >= 3 && defenders(&a, t, me.other()).is_empty());
            if big {
                let sr = board.role_at(s)?;
                let verb = if tr == Role::King { "gives check".to_owned() } else { format!("attacks the {}", name(tr)) };
                return Some(format!(
                    "{} moves the {} out of the way, and your {} now {}",
                    san(pos, mv),
                    name(mv.role()),
                    name(sr),
                    verb
                ));
            }
        }
    }
    None
}

/// The move takes or drives off a piece that guarded something we take
/// next.
pub fn removes_defender(pos: &Chess, line: &Line) -> Option<String> {
    let me = pos.turn();
    let w = walk(pos, &line.pv, 3);
    if w.len() < 4 {
        return None;
    }
    let next = w[3].1?;
    let target = next.to();
    let captured = next.capture()?;
    if value(captured) < 3 {
        return None;
    }
    // Something of theirs guarded `target` before and doesn't after.
    let guards_before = defenders(pos, target, me.other());
    let p2 = &w[2].0;
    let guards_now = defenders(p2, target, me.other());
    let gone = guards_before & !guards_now;
    let d = gone.first()?;
    let dr = pos.board().role_at(d)?;
    if dr == Role::King {
        return None;
    }
    let first = line.mv;
    let s = san(pos, first);
    if first.to() == d {
        Some(format!(
            "{s} takes the {}, which was guarding the {} on {}",
            name(dr),
            name(captured),
            sq_name(target)
        ))
    } else {
        Some(format!(
            "{s} pulls their {} away from guarding the {} on {}",
            name(dr),
            name(captured),
            sq_name(target)
        ))
    }
}

/// The line mates on the back row, the king shut in by its own pawns.
pub fn back_rank(pos: &Chess, line: &Line) -> Option<String> {
    let Score::Mate(n) = line.score else { return None };
    if n <= 0 || n > 4 {
        return None;
    }
    let me = pos.turn();
    let w = walk(pos, &line.pv, (n as usize) * 2);
    let (last, mv) = w.last()?;
    if !last.is_checkmate() {
        return None;
    }
    let mv = (*mv)?;
    let king = last.board().king_of(me.other())?;
    let back = if me == Color::White { shakmaty::Rank::Eighth } else { shakmaty::Rank::First };
    if king.rank() != back || mv.to().rank() != back || !matches!(mv.role(), Role::Rook | Role::Queen) {
        return None;
    }
    let s = san(pos, line.mv);
    if n == 1 {
        Some(format!("{s} mates on the back row: their king is shut in by its own pawns"))
    } else {
        Some(format!("{s} starts a mate on the back row, where their king is shut in by its own pawns"))
    }
}

/// Takes a piece nothing guards.
pub fn hanging(pos: &Chess, mv: Move) -> Option<String> {
    let me = pos.turn();
    let c = mv.capture()?;
    if value(c) < 3 {
        return None;
    }
    if !defenders(pos, mv.to(), me.other()).is_empty() {
        return None;
    }
    Some(format!("{} takes the {}, and nothing guards it", san(pos, mv), name(c)))
}

/// Takes a guarded piece where we have more attackers, and the line wins
/// the trade.
pub fn counting(pos: &Chess, line: &Line) -> Option<String> {
    let me = pos.turn();
    let mv = line.mv;
    let c = mv.capture()?;
    let to = mv.to();
    let ours = defenders(pos, to, me).count();
    let theirs = defenders(pos, to, me.other()).count();
    if theirs == 0 || ours < 2 || value(c) < value(mv.role()) && ours <= theirs {
        return None;
    }
    // The line keeps trading on that square.
    let w = walk(pos, &line.pv, 4);
    let trades = w.iter().skip(1).filter(|(_, m)| m.is_some_and(|m| m.to() == to && m.is_capture())).count();
    if trades < 2 || gain(pos, &line.pv, 6) < 1 {
        return None;
    }
    Some(format!(
        "{} starts the trades on {}: you have {} pieces on it and they have {}, so you come out ahead",
        san(pos, mv),
        sq_name(to),
        ours,
        theirs
    ))
}

/// A check or capture whose forced replies win material or mate.
pub fn forcing(pos: &Chess, line: &Line) -> Option<String> {
    let mv = line.mv;
    let a = after(pos, mv);
    if !a.is_check() || a.is_checkmate() {
        return None;
    }
    let s = san(pos, mv);
    match line.score {
        Score::Mate(n) if n > 1 => Some(format!("{s} is check, and the forced replies lead to mate")),
        _ => {
            let g = gain(pos, &line.pv, 6);
            if g >= 3 {
                Some(format!("{s} is check, and after the forced replies you win material"))
            } else {
                None
            }
        }
    }
}

/// The move deals with what their last move threatened.
pub fn answers_threat(pos: &Chess, line: &Line) -> Option<String> {
    let s = san(pos, line.mv);
    match move_idea(pos, line.mv, &line.pv[1.min(line.pv.len())..], None) {
        // A quiet pawn step out of danger isn't much of an answer to teach.
        MoveIdea::Escape { piece: PieceKind::Pawn } => None,
        MoveIdea::Escape { piece } => Some(format!("Their last move attacks your {}, and {s} gets it to safety", piece.name())),
        MoveIdea::Protect { piece, .. } => Some(format!("Their last move attacks your {}, and {s} guards it", piece.name())),
        MoveIdea::StopMate => Some(format!("They threaten mate, and {s} stops it")),
        MoveIdea::GetOutOfCheck => None,
        _ => None,
    }
}

// ---------- plans ----------

pub fn mobility(pos: &Chess, sq: Square) -> u32 {
    let board = pos.board();
    let Some(p) = board.piece_at(sq) else { return 0 };
    (board.attacks_from(sq) & !board.by_color(p.color)).count() as u32
}

/// A quiet move that puts a piece on a much better square.
pub fn activates(pos: &Chess, mv: Move) -> Option<String> {
    if mv.is_capture() || !matches!(mv.role(), Role::Knight | Role::Bishop | Role::Rook | Role::Queen) {
        return None;
    }
    let a = after(pos, mv);
    if a.is_check() {
        return None;
    }
    let before = mobility(pos, mv.from()?);
    let now = mobility(&a, mv.to());
    if now < before + 3 || before > 5 {
        return None;
    }
    Some(format!(
        "{} moves your {} from a square where it covered {} squares to one where it covers {}",
        san(pos, mv),
        name(mv.role()),
        before,
        now
    ))
}

fn file_pawns(pos: &Chess, file: shakmaty::File, c: Color) -> u32 {
    (pos.board().by_piece(Role::Pawn.of(c)) & Bitboard::from_file(file)).count() as u32
}

/// A rook (or queen) to an open or half-open file, or to the 7th row.
pub fn open_file(pos: &Chess, mv: Move) -> Option<String> {
    if mv.is_capture() || !matches!(mv.role(), Role::Rook) {
        return None;
    }
    let me = pos.turn();
    let from = mv.from()?;
    let to = mv.to();
    let s = san(pos, mv);
    let seventh = if me == Color::White { shakmaty::Rank::Seventh } else { shakmaty::Rank::Second };
    if to.rank() == seventh && from.rank() != seventh {
        return Some(format!("{s} puts your rook on their second row, where it attacks pawns and boxes in the king"));
    }
    if from.file() == to.file() {
        return None;
    }
    let mine = file_pawns(pos, to.file(), me);
    let theirs = file_pawns(pos, to.file(), me.other());
    if mine > 0 || file_pawns(pos, from.file(), me) == 0 {
        return None;
    }
    let f = to.file().char();
    if theirs == 0 {
        Some(format!("{s} puts your rook on the open {f}-file"))
    } else {
        Some(format!("{s} puts your rook on the half-open {f}-file, aimed at their pawn"))
    }
}

/// A weak pawn: no pawn of its own on the files beside it, or two on a
/// file.
fn weak_pawn(pos: &Chess, sq: Square, c: Color) -> Option<&'static str> {
    let f = sq.file();
    let side = |d: i32| shakmaty::File::try_from(i32::from(f as u8) + d).ok().map_or(0, |ff: shakmaty::File| file_pawns(pos, ff, c));
    if side(-1) == 0 && side(1) == 0 {
        Some("lonely")
    } else if file_pawns(pos, f, c) >= 2 {
        Some("doubled")
    } else {
        None
    }
}

/// The move goes after a weak pawn and the line wins it.
pub fn hits_weak_pawn(pos: &Chess, line: &Line) -> Option<String> {
    let me = pos.turn();
    let mv = line.mv;
    let s = san(pos, mv);
    if mv.capture() == Some(Role::Pawn) {
        let kind = weak_pawn(pos, mv.to(), me.other())?;
        return Some(format!("{s} takes their {kind} pawn on {}, which no pawn could guard", sq_name(mv.to())));
    }
    if mv.is_capture() {
        return None;
    }
    let a = after(pos, mv);
    let board = a.board();
    for t in board.attacks_from(mv.to()) & board.by_piece(Role::Pawn.of(me.other())) {
        if let Some(kind) = weak_pawn(&a, t, me.other())
            && gain(pos, &line.pv, 8) >= 1
        {
            return Some(format!("{s} goes after their {kind} pawn on {}, which no pawn can guard", sq_name(t)));
        }
    }
    None
}

/// A move near their king that the line turns into mate or a big win.
pub fn king_attack(pos: &Chess, line: &Line) -> Option<String> {
    let me = pos.turn();
    let king = pos.board().king_of(me.other())?;
    let mv = line.mv;
    let near = mv.to().distance(king) <= 2;
    let a = after(pos, mv);
    if !(near || a.is_check()) || mv.role() == Role::King {
        return None;
    }
    let s = san(pos, mv);
    match line.score {
        Score::Mate(n) if n > 1 => Some(format!("{s} brings another attacker to their king, and it leads to mate")),
        Score::Mate(_) => None,
        _ if gain(pos, &line.pv, 8) >= 3 => Some(format!("{s} hits their king's cover, and the attack wins material")),
        _ => None,
    }
}

/// While ahead, trade a piece for an equal one.
pub fn trades_when_ahead(pos: &Chess, line: &Line) -> Option<String> {
    let me = pos.turn();
    if balance(pos, me) < 2 {
        return None;
    }
    match move_idea(pos, line.mv, &line.pv[1.min(line.pv.len())..], None) {
        MoveIdea::Trade { give, get } if coach_core::facts::kind_value(give) == coach_core::facts::kind_value(get) => Some(format!(
            "You're ahead, and {} trades a {} for a {}: with fewer pieces left, your extra material counts for more",
            san(pos, line.mv),
            give.name(),
            get.name()
        )),
        _ => None,
    }
}

// ---------- openings ----------

pub fn opening_idea(pos: &Chess, line: &Line) -> Option<(&'static str, String)> {
    let s = san(pos, line.mv);
    match move_idea(pos, line.mv, &line.pv[1.min(line.pv.len())..], None) {
        MoveIdea::Develop { piece } => Some(("develop", format!("{s} brings your {} into the game", piece.name()))),
        MoveIdea::Castle => Some(("castle", format!("{s} gets your king safe and brings a rook toward the middle"))),
        MoveIdea::Center => Some(("center", format!("{s} puts a pawn in the middle and opens lines for your pieces"))),
        _ => None,
    }
}

/// Develops (or pushes) and attacks a bigger piece, so they lose time.
pub fn tempo(pos: &Chess, mv: Move) -> Option<String> {
    if mv.is_capture() || mv.role() == Role::King || mv.role() == Role::Queen {
        return None;
    }
    let me = pos.turn();
    let a = after(pos, mv);
    let board = a.board();
    for t in board.attacks_from(mv.to()) & board.by_color(me.other()) {
        let tr = board.role_at(t)?;
        if tr != Role::King && value(tr) > value(mv.role()) {
            return Some(format!(
                "{} attacks the {}, so they spend a move saving it while you keep developing",
                san(pos, mv),
                name(tr)
            ));
        }
    }
    None
}

/// A pawn move that hits their pawn in the middle.
pub fn pawn_break(pos: &Chess, mv: Move) -> Option<String> {
    if mv.role() != Role::Pawn {
        return None;
    }
    let me = pos.turn();
    let central = |sq: Square| matches!(sq.file(), shakmaty::File::C | shakmaty::File::D | shakmaty::File::E | shakmaty::File::F);
    if !central(mv.to()) {
        return None;
    }
    let s = san(pos, mv);
    if mv.capture() == Some(Role::Pawn) {
        return Some(format!("{s} trades off one of their middle pawns and opens lines for your pieces"));
    }
    let a = after(pos, mv);
    let hit = attacks::pawn_attacks(me, mv.to()) & a.board().by_piece(Role::Pawn.of(me.other()));
    if hit.is_empty() {
        return None;
    }
    Some(format!("{s} hits their pawn in the middle, so they can't keep it there for free"))
}

// ---------- endgames ----------

/// Pushes a pawn no enemy pawn can stop, or promotes.
pub fn passed_push(pos: &Chess, line: &Line) -> Option<String> {
    let s = san(pos, line.mv);
    match move_idea(pos, line.mv, &line.pv[1.min(line.pv.len())..], None) {
        MoveIdea::Promote { .. } => Some(format!("{s} makes a new queen")),
        MoveIdea::PushFreePawn => Some(format!("{s} pushes your passed pawn: nothing of theirs can stop it by just standing in front")),
        _ => None,
    }
}

pub fn only_kings_and_pawns(pos: &Chess) -> bool {
    let b = pos.board();
    (b.knights() | b.bishops() | b.rooks() | b.queens()).is_empty()
}

pub fn only_rooks_and_pawns(pos: &Chess) -> bool {
    let b = pos.board();
    (b.knights() | b.bishops() | b.queens()).is_empty()
        && (b.rooks() & b.white()).count() == 1
        && (b.rooks() & b.black()).count() == 1
}

/// Along the line, the side to move after us has no legal move and isn't
/// in check.
pub fn line_stalemates(pos: &Chess, pv: &[String]) -> bool {
    walk(pos, pv, 16).iter().any(|(p, _)| p.is_stalemate())
}

/// Along the line, they're left without enough to mate.
pub fn line_insufficient(pos: &Chess, pv: &[String]) -> Option<String> {
    let me = pos.turn();
    let w = walk(pos, pv, 6);
    for (p, _) in w.iter().skip(1) {
        if p.has_insufficient_material(me.other()) && !pos.has_insufficient_material(me.other()) {
            let b = p.board();
            let theirs = b.by_color(me.other()) & !b.kings();
            let what = match theirs.first().and_then(|s| b.role_at(s)) {
                Some(r) => format!("a lone {}", name(r)),
                None => "a lone king".to_owned(),
            };
            return Some(what);
        }
    }
    None
}

/// Our moves along the line that give check, from the start.
pub fn checks_in_a_row(pos: &Chess, pv: &[String]) -> usize {
    let w = walk(pos, pv, 12);
    let mut n = 0;
    let mut i = 1;
    while i < w.len() {
        if w[i].0.is_check() {
            n += 1;
        } else {
            break;
        }
        i += 2;
    }
    n
}

/// Every legal move that stalemates them.
pub fn stalemating_moves(pos: &Chess) -> Vec<Move> {
    pos.legal_moves().into_iter().filter(|m| after(pos, *m).is_stalemate()).collect()
}
