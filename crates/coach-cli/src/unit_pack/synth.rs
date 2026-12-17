//! Made-up endings for the lessons real games rarely show cleanly: the
//! basic mates, a queen that must not stalemate, king and pawn against
//! king from both sides, the wrong bishop, and a queen against a pawn on
//! its last step. Each one is placed at random (with a fixed seed, so every
//! run makes the same ones) and kept only when the engine confirms it.

use shakmaty::{Bitboard, Board, CastlingMode, Chess, Color, FromSetup, Piece, Position, Rank, Role, Setup, Square};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Made {
    QueenMate,
    RookMate,
    LadderMate,
    DontStalemate,
    KingAndPawn,
    KingPawnDefense,
    WrongBishop,
    QueenVsPawn,
    RookDefense,
    LastPawn,
}

impl Made {
    pub const ALL: [Made; 10] = [
        Made::QueenMate,
        Made::RookMate,
        Made::LadderMate,
        Made::DontStalemate,
        Made::KingAndPawn,
        Made::KingPawnDefense,
        Made::WrongBishop,
        Made::QueenVsPawn,
        Made::RookDefense,
        Made::LastPawn,
    ];

    pub fn lesson(self) -> &'static str {
        match self {
            Made::QueenMate => "endgames-ahead/queen-mate",
            Made::RookMate => "endgames-ahead/rook-mate",
            Made::LadderMate => "endgames-ahead/ladder-mate",
            Made::DontStalemate => "endgames-ahead/dont-stalemate",
            Made::KingAndPawn => "endgames-ahead/king-and-pawn",
            Made::KingPawnDefense => "endgames-behind/king-pawn-defense",
            Made::WrongBishop => "endgames-behind/known-draws",
            Made::QueenVsPawn => "endgames-behind/stalemate-tricks",
            Made::RookDefense => "endgames-behind/rook-defense",
            Made::LastPawn => "endgames-behind/too-little-material",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Made::QueenMate => "qk",
            Made::RookMate => "rk",
            Made::LadderMate => "ladder",
            Made::DontStalemate => "stale",
            Made::KingAndPawn => "kp",
            Made::KingPawnDefense => "kpd",
            Made::WrongBishop => "wb",
            Made::QueenVsPawn => "qp",
            Made::RookDefense => "rd",
            Made::LastPawn => "lp",
        }
    }

    /// A rough rating for where the position is a fair test.
    pub fn rating(self) -> u16 {
        match self {
            Made::QueenMate => 500,
            Made::RookMate => 650,
            Made::LadderMate => 450,
            Made::DontStalemate => 600,
            Made::KingAndPawn => 900,
            Made::KingPawnDefense => 1000,
            Made::WrongBishop => 1300,
            Made::QueenVsPawn => 1400,
            Made::RookDefense => 1350,
            Made::LastPawn => 1150,
        }
    }

    /// How many to try.
    pub fn tries(self) -> usize {
        match self {
            Made::QueenMate | Made::LadderMate => 160,
            Made::RookMate => 400,
            Made::DontStalemate => 2500,
            Made::KingAndPawn | Made::KingPawnDefense => 400,
            Made::WrongBishop | Made::QueenVsPawn => 300,
            Made::RookDefense => 900,
            Made::LastPawn => 1200,
        }
    }
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    fn square(&mut self, allowed: Bitboard, used: Bitboard) -> Option<Square> {
        let free: Vec<Square> = (allowed & !used).into_iter().collect();
        if free.is_empty() {
            return None;
        }
        Some(free[self.below(free.len() as u64) as usize])
    }
}

fn build(pieces: &[(Piece, Square)], turn: Color) -> Option<Chess> {
    let mut board = Board::empty();
    for (p, sq) in pieces {
        board.set_piece_at(*sq, *p);
    }
    let mut setup = Setup::empty();
    setup.board = board;
    setup.turn = turn;
    let pos = Chess::from_setup(setup, CastlingMode::Standard).ok()?;
    if pos.is_game_over() { None } else { Some(pos) }
}

/// Mirror the board top to bottom and swap colours, so the same idea is
/// practised with Black.
fn mirrored(pos: &Chess) -> Option<Chess> {
    let mut board = pos.board().clone();
    board.flip_vertical();
    board.swap_colors();
    let mut setup = Setup::empty();
    setup.board = board;
    setup.turn = pos.turn().other();
    Chess::from_setup(setup, CastlingMode::Standard).ok()
}

fn centre() -> Bitboard {
    let mut b = Bitboard::EMPTY;
    for f in 1..7u32 {
        for r in 1..7u32 {
            b = b.with(Square::from_coords(shakmaty::File::new(f), Rank::new(r)));
        }
    }
    b
}

fn one(rng: &mut Rng, made: Made) -> Option<Chess> {
    let wk = Piece { color: Color::White, role: Role::King };
    let bk = Piece { color: Color::Black, role: Role::King };
    let w = |role| Piece { color: Color::White, role };
    let b = |role| Piece { color: Color::Black, role };
    let all = Bitboard::FULL;
    let mut used = Bitboard::EMPTY;
    let put = |rng: &mut Rng, allowed: Bitboard, used: &mut Bitboard| -> Option<Square> {
        let s = rng.square(allowed, *used)?;
        *used = used.with(s);
        Some(s)
    };
    let pieces: Vec<(Piece, Square)>;
    let turn;
    match made {
        Made::QueenMate | Made::DontStalemate => {
            let near_edge = if made == Made::DontStalemate { !centre() } else { all };
            let k2 = put(rng, near_edge, &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            let q = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Queen), q), (bk, k2)];
            turn = Color::White;
        }
        Made::RookMate => {
            let k2 = put(rng, all, &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            let r = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Rook), r), (bk, k2)];
            turn = Color::White;
        }
        Made::LadderMate => {
            let k2 = put(rng, centre(), &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            let r1 = put(rng, all, &mut used)?;
            let r2 = put(rng, all, &mut used)?;
            let second = if rng.below(2) == 0 { Role::Rook } else { Role::Queen };
            pieces = vec![(wk, k1), (w(Role::Rook), r1), (w(second), r2), (bk, k2)];
            turn = Color::White;
        }
        Made::KingAndPawn | Made::KingPawnDefense => {
            let pawn_rows = Bitboard::from_rank(Rank::Second)
                | Bitboard::from_rank(Rank::Third)
                | Bitboard::from_rank(Rank::Fourth)
                | Bitboard::from_rank(Rank::Fifth)
                | Bitboard::from_rank(Rank::Sixth);
            let p = put(rng, pawn_rows, &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            // Not beside the pawn, where taking it would end the lesson.
            let mut near = Bitboard::EMPTY;
            for s in shakmaty::attacks::king_attacks(p) {
                near = near.with(s);
            }
            let k2 = put(rng, !near, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Pawn), p), (bk, k2)];
            turn = if made == Made::KingAndPawn { Color::White } else { Color::Black };
        }
        Made::WrongBishop => {
            // An a- or h-pawn and a bishop that doesn't cover the corner
            // it runs to: the a-pawn queens on a8 (light), so a dark-squared
            // bishop; the h-pawn on h8 (dark), so a light-squared one.
            let a_file = rng.below(2) == 0;
            let file = if a_file { shakmaty::File::A } else { shakmaty::File::H };
            let rank = Rank::new(2 + rng.below(4) as u32);
            let p = Square::from_coords(file, rank);
            used = used.with(p);
            let wrong = if a_file { Bitboard::DARK_SQUARES } else { Bitboard::LIGHT_SQUARES };
            let bish = put(rng, wrong, &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            let k2 = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Bishop), bish), (w(Role::Pawn), p), (bk, k2)];
            turn = Color::Black;
        }
        Made::QueenVsPawn => {
            // Black's a-, c-, f- or h-pawn one step from queening, Black's
            // king beside it, White's queen and king away from it.
            let files = [shakmaty::File::A, shakmaty::File::C, shakmaty::File::F, shakmaty::File::H];
            let file = files[rng.below(4) as usize];
            let p = Square::from_coords(file, Rank::Second);
            used = used.with(p);
            let mut near = Bitboard::EMPTY;
            for s in shakmaty::attacks::king_attacks(p) {
                near = near.with(s);
            }
            let k2 = put(rng, near & !Bitboard::from_rank(Rank::First), &mut used)?;
            let far = !(Bitboard::from_rank(Rank::First) | Bitboard::from_rank(Rank::Second) | Bitboard::from_rank(Rank::Third));
            let k1 = put(rng, far, &mut used)?;
            let q = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Queen), q), (bk, k2), (b(Role::Pawn), p)];
            turn = Color::Black;
        }
        Made::RookDefense => {
            // Rook and pawn against rook, the side a pawn down to move.
            let pawn_rows = Bitboard::from_rank(Rank::Third)
                | Bitboard::from_rank(Rank::Fourth)
                | Bitboard::from_rank(Rank::Fifth)
                | Bitboard::from_rank(Rank::Sixth);
            let p = put(rng, pawn_rows, &mut used)?;
            let k1 = put(rng, all, &mut used)?;
            let r1 = put(rng, all, &mut used)?;
            let k2 = put(rng, all, &mut used)?;
            let r2 = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(Role::Rook), r1), (w(Role::Pawn), p), (bk, k2), (b(Role::Rook), r2)];
            turn = Color::Black;
        }
        Made::LastPawn => {
            // A minor piece and their last pawn against a minor piece: the
            // side behind gives its piece for the pawn, and a lone knight
            // or bishop can't mate.
            let pawn_rows = Bitboard::from_rank(Rank::Fourth) | Bitboard::from_rank(Rank::Fifth) | Bitboard::from_rank(Rank::Sixth) | Bitboard::from_rank(Rank::Seventh);
            let p = put(rng, pawn_rows, &mut used)?;
            let minor = |rng: &mut Rng| if rng.below(2) == 0 { Role::Knight } else { Role::Bishop };
            let (wm, bm) = (minor(rng), minor(rng));
            let k1 = put(rng, all, &mut used)?;
            let m1 = put(rng, all, &mut used)?;
            let k2 = put(rng, all, &mut used)?;
            let m2 = put(rng, all, &mut used)?;
            pieces = vec![(wk, k1), (w(wm), m1), (w(Role::Pawn), p), (bk, k2), (b(bm), m2)];
            turn = Color::Black;
        }
    }
    build(&pieces, turn)
}

/// The made-up positions of one kind, before the engine checks them; every
/// other one mirrored so Black gets them too.
pub fn positions(made: Made) -> Vec<Chess> {
    let mut rng = Rng(0x5eed_0000 + made as u64);
    let mut out = Vec::new();
    for i in 0..made.tries() {
        if let Some(pos) = one(&mut rng, made) {
            if made == Made::DontStalemate && crate::unit_pack::detect::stalemating_moves(&pos).is_empty() {
                continue;
            }
            // Nothing to take straight away, so the lesson is the defence.
            if made == Made::RookDefense && pos.legal_moves().iter().any(|m| m.is_capture()) {
                continue;
            }
            // Their pawn can be taken, and only the pawn.
            if made == Made::LastPawn
                && !pos.legal_moves().iter().any(|m| m.capture() == Some(Role::Pawn) && m.role() != Role::Pawn)
            {
                continue;
            }
            if made == Made::LastPawn && pos.legal_moves().iter().any(|m| matches!(m.capture(), Some(r) if r != Role::Pawn)) {
                continue;
            }
            if i % 2 == 1
                && let Some(m) = mirrored(&pos)
            {
                out.push(m);
            } else {
                out.push(pos);
            }
        }
    }
    out
}
