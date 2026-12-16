//! Maia: "what would a human rated about N play here?"
//!
//! A pure-Rust forward pass for the Maia-1 networks (maia-1100 to maia-1900)
//! from CSSLab's maia-chess project (<https://github.com/CSSLab/maia-chess>),
//! which are released under GPL-3.0 and so may be used by this
//! GPL-3.0-or-later app. The networks were trained on Lichess games of
//! players around one rating each, and predict the move such a player makes.
//!
//! The weights are Leela Chess Zero (lc0) protobuf files, usually gzipped
//! (`.pb.gz`). The Maia-1 files declare their own format, which this module
//! reads and checks rather than assumes: classical 112-plane input, a
//! residual tower with squeeze-and-excitation (6 blocks of 64 filters), and a
//! convolutional policy head mapped onto lc0's 1858 move outputs. Weights are
//! LINEAR16-quantised; batch norm is folded into the convolutions at load,
//! exactly as lc0's `LegacyWeights` does.
//!
//! Maia is meant to be used without search (lc0's `go nodes 1`), so only the
//! policy head is run; the value head is never decoded. The input encoding,
//! the history fill rule ("fen_only"), the move table and the board flip for
//! black follow lc0 v0.26 (`neural/encoder.cc`, `chess/bitboard.cc`,
//! `neural/shared/policy_map.h`), whose tables are rebuilt here from their
//! rules and checked against lc0's in the tests.
//!
//! The weights are not in the repository: `scripts/fetch-maia.sh` downloads
//! all nine (maia-1100 to maia-1900, every 100) into `nets/`.

use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use shakmaty::{Board, CastlingSide, Chess, Color, EnPassantMode, Move, Position, Role, Square};

/// Number of policy outputs of lc0's legacy move encoding.
pub const POLICY_OUTPUTS: usize = 1858;

const SQUARES: usize = 64;
const INPUT_PLANES: usize = 112;
const HISTORY: usize = 8;
const PLANES_PER_BOARD: usize = 13;
const AUX_BASE: usize = PLANES_PER_BOARD * HISTORY;
const CONV_POLICY_PLANES: usize = 73;
const TAPS: usize = 9;

/// lc0's `kWeightMagic`.
const WEIGHT_MAGIC: u32 = 0x1c0;
/// lc0's batch-norm epsilon (`network_legacy.cc`).
const BN_EPSILON: f32 = 1e-5;

/// lc0 v0.26 encodes castling as the king moving onto its own rook (e1h1,
/// e1a1), the way its move generator represents it. The Maia nets agree:
/// they put their castling mass on e1h1, not on e1g1 (see the tests).
const CASTLE_AS_KING_TAKES_ROOK: bool = true;

// Values of lc0's `NetworkFormat` enums that this module accepts.
const INPUT_CLASSICAL_112_PLANE: u64 = 1;
const NETWORK_CLASSICAL_WITH_HEADFORMAT: u64 = 3;
const NETWORK_SE_WITH_HEADFORMAT: u64 = 4;
const POLICY_CONVOLUTION: u64 = 2;
const DEFAULT_ACTIVATION_RELU: u64 = 0;

// `Weights.Layer.encoding`.
const ENCODING_DEFAULT: u64 = 0;
const ENCODING_LINEAR16: u64 = 1;
const ENCODING_FLOAT16: u64 = 2;
const ENCODING_BFLOAT16: u64 = 3;

#[derive(Debug, thiserror::Error)]
pub enum MaiaError {
    #[error("could not read the weights file: {0}")]
    Io(#[from] std::io::Error),
    #[error("could not decompress the weights: {0}")]
    Gzip(std::io::Error),
    #[error("malformed weights protobuf: {0}")]
    Protobuf(&'static str),
    #[error("not an lc0 weights file (magic {0:#x})")]
    BadMagic(u32),
    #[error("unsupported network: {0}")]
    Unsupported(String),
    #[error("the weights have no {0} layer")]
    MissingLayer(&'static str),
    #[error("layer {layer} has {got} values where {expected} were expected")]
    Shape { layer: String, got: usize, expected: usize },
}

/// A loaded Maia network. Immutable after loading, so one instance can be
/// shared between threads.
pub struct MaiaNet {
    filters: usize,
    input: Conv,
    blocks: Vec<Block>,
    policy1: Conv,
    policy: Conv,
}

/// A 3x3 convolution with batch norm folded in.
/// `weights` is `[cout][cin][3][3]`, as in lc0.
struct Conv {
    cin: usize,
    cout: usize,
    weights: Vec<f32>,
    biases: Vec<f32>,
}

struct Block {
    conv1: Conv,
    conv2: Conv,
    se: Option<SeUnit>,
}

/// Squeeze-and-excitation: `w1` is `[hidden][filters]`, `w2` is
/// `[2 * filters][hidden]` (first half gates, second half biases).
struct SeUnit {
    hidden: usize,
    w1: Vec<f32>,
    b1: Vec<f32>,
    w2: Vec<f32>,
    b2: Vec<f32>,
}

impl MaiaNet {
    /// From the bytes of a .pb.gz (gzip) or a raw .pb file.
    pub fn from_bytes(bytes: &[u8]) -> Result<MaiaNet, MaiaError> {
        if bytes.starts_with(&[0x1f, 0x8b]) {
            let mut raw = Vec::new();
            flate2::read::GzDecoder::new(bytes).read_to_end(&mut raw).map_err(MaiaError::Gzip)?;
            parse_net(&raw)
        } else {
            parse_net(bytes)
        }
    }

    pub fn load(path: &Path) -> Result<MaiaNet, MaiaError> {
        MaiaNet::from_bytes(&std::fs::read(path)?)
    }

    /// Filters per convolution in the residual tower.
    pub fn filters(&self) -> usize {
        self.filters
    }

    /// Number of residual blocks.
    pub fn blocks(&self) -> usize {
        self.blocks.len()
    }

    /// Probabilities over the legal moves in the last position of `history`
    /// (oldest first; the last entry is the position to move from), summing
    /// to 1, most likely first. Empty when there are no legal moves.
    /// Up to 8 history positions feed the network as lc0 does; with fewer,
    /// lc0's "fen_only" fill rule applies.
    pub fn move_probs(&self, history: &[Chess]) -> Vec<(Move, f32)> {
        self.move_probs_with_temperature(history, 1.0)
    }

    /// Every legal move in the last position of `history` with the
    /// network's raw policy logit (not normalised), in move-generation order.
    pub fn move_logits(&self, history: &[Chess]) -> Vec<(Move, f32)> {
        let Some(pos) = history.last() else { return Vec::new() };
        let legal = pos.legal_moves();
        if legal.is_empty() {
            return Vec::new();
        }
        let logits = self.policy_logits(history);
        let flip = pos.turn() == Color::Black;
        legal.iter().map(|m| (*m, move_index(m, flip).map_or(f32::NEG_INFINITY, |i| logits[i]))).collect()
    }

    /// Same as [`Self::move_probs`], with a softmax temperature (1.0 = as
    /// trained; above 1 flatter, below 1 sharper). A temperature that is not
    /// above zero gives all the mass to the most likely move.
    pub fn move_probs_with_temperature(&self, history: &[Chess], temperature: f32) -> Vec<(Move, f32)> {
        let Some(pos) = history.last() else { return Vec::new() };
        let legal = pos.legal_moves();
        if legal.is_empty() {
            return Vec::new();
        }
        let logits = self.policy_logits(history);
        let flip = pos.turn() == Color::Black;
        let mut scored: Vec<(Move, f32)> = legal
            .iter()
            .map(|m| {
                let logit = move_index(m, flip).map_or(f32::NEG_INFINITY, |i| logits[i]);
                (*m, logit)
            })
            .collect();
        // Stable sort, so ties keep move-generation order.
        scored.sort_by(|a, b| b.1.total_cmp(&a.1));
        let top = scored[0].1;
        if temperature.is_nan() || temperature <= 0.0 || !top.is_finite() {
            for (i, entry) in scored.iter_mut().enumerate() {
                entry.1 = if i == 0 { 1.0 } else { 0.0 };
            }
            return scored;
        }
        let mut sum = 0.0f32;
        for entry in &mut scored {
            entry.1 = ((entry.1 - top) / temperature).exp();
            sum += entry.1;
        }
        for entry in &mut scored {
            entry.1 /= sum;
        }
        scored
    }

    /// Share of the network's raw policy mass (softmax over all 1858 outputs)
    /// that falls on legal moves. Diagnostic: near 1.0 when the encoding and
    /// the move mapping are right.
    pub fn legal_mass(&self, history: &[Chess]) -> f32 {
        let Some(pos) = history.last() else { return 0.0 };
        let legal = pos.legal_moves();
        if legal.is_empty() {
            return 0.0;
        }
        let logits = self.policy_logits(history);
        let max = logits.iter().copied().fold(f32::NEG_INFINITY, f32::max);
        let total: f32 = logits.iter().map(|&l| (l - max).exp()).sum();
        let flip = pos.turn() == Color::Black;
        let on_legal: f32 = legal.iter().filter_map(|m| move_index(m, flip)).map(|i| (logits[i] - max).exp()).sum();
        on_legal / total
    }

    /// Raw policy logits over lc0's 1858 moves, in the frame of the side to
    /// move. `history` must not be empty.
    fn policy_logits(&self, history: &[Chess]) -> Vec<f32> {
        let planes = encode(history);
        let f = self.filters;
        let mut input = vec![0.0f32; INPUT_PLANES * SQUARES];
        let mut active = Vec::with_capacity(INPUT_PLANES);
        for (p, (&mask, &value)) in planes.masks.iter().zip(&planes.values).enumerate() {
            if mask == 0 || value == 0.0 {
                continue;
            }
            active.push(p);
            for sq in 0..SQUARES {
                if mask >> sq & 1 != 0 {
                    input[p * SQUARES + sq] = value;
                }
            }
        }
        let all: Vec<usize> = (0..f).collect();
        let mut cols = vec![0.0f32; INPUT_PLANES.max(f) * TAPS * SQUARES];
        let mut x = vec![0.0f32; f * SQUARES];
        let mut t1 = vec![0.0f32; f * SQUARES];
        let mut t2 = vec![0.0f32; f * SQUARES];

        conv3x3(&self.input, &input, &active, &mut cols, &mut x, true);
        for block in &self.blocks {
            conv3x3(&block.conv1, &x, &all, &mut cols, &mut t1, true);
            conv3x3(&block.conv2, &t1, &all, &mut cols, &mut t2, false);
            match &block.se {
                Some(se) => apply_se(se, f, &t2, &mut x),
                None => {
                    for (r, v) in x.iter_mut().zip(&t2) {
                        *r = (*r + v).max(0.0);
                    }
                }
            }
        }
        conv3x3(&self.policy1, &x, &all, &mut cols, &mut t1, true);
        let mut head = vec![0.0f32; self.policy.cout * SQUARES];
        conv3x3(&self.policy, &t1, &all, &mut cols, &mut head, false);
        tables().idx_to_conv.iter().map(|&c| head[c as usize]).collect()
    }
}

/// `out[o] = bias[o] + sum over input channels and taps`, over the 8x8 board
/// with zero padding. Only the input channels in `active` are read (the rest
/// must be zero). The input is first spread into one shifted 64-square plane
/// per (channel, tap), so the inner loop is a 64-wide multiply-add.
fn conv3x3(conv: &Conv, input: &[f32], active: &[usize], cols: &mut [f32], out: &mut [f32], relu: bool) {
    for &c in active {
        let plane = &input[c * SQUARES..(c + 1) * SQUARES];
        for ky in 0..3 {
            for kx in 0..3 {
                let dst = &mut cols[(c * TAPS + ky * 3 + kx) * SQUARES..][..SQUARES];
                for y in 0..8 {
                    let sy = y + ky;
                    let row = &mut dst[y * 8..y * 8 + 8];
                    if !(1..=8).contains(&sy) {
                        row.fill(0.0);
                        continue;
                    }
                    let src = &plane[(sy - 1) * 8..(sy - 1) * 8 + 8];
                    for (xx, v) in row.iter_mut().enumerate() {
                        let sx = xx + kx;
                        *v = if (1..=8).contains(&sx) { src[sx - 1] } else { 0.0 };
                    }
                }
            }
        }
    }

    let k = conv.cin * TAPS;
    // Four output channels at a time, so each shifted plane is loaded once
    // for four multiply-adds.
    let mut o = 0;
    while o < conv.cout {
        let n = (conv.cout - o).min(4);
        let mut acc = [[0.0f32; SQUARES]; 4];
        for &c in active {
            for t in 0..TAPS {
                let col: &[f32; SQUARES] = cols[(c * TAPS + t) * SQUARES..][..SQUARES].try_into().unwrap();
                for (j, a) in acc.iter_mut().enumerate().take(n) {
                    let w = conv.weights[(o + j) * k + c * TAPS + t];
                    for i in 0..SQUARES {
                        a[i] += w * col[i];
                    }
                }
            }
        }
        for (j, a) in acc.iter().enumerate().take(n) {
            let b = conv.biases[o + j];
            let dst = &mut out[(o + j) * SQUARES..(o + j + 1) * SQUARES];
            for (d, v) in dst.iter_mut().zip(a) {
                let v = v + b;
                *d = if relu { v.max(0.0) } else { v };
            }
        }
        o += n;
    }
}

/// lc0's SE unit: global average pool, FC + ReLU, FC to 2C, then
/// `relu(sigmoid(gamma) * x + beta + residual)`, written into `residual`.
fn apply_se(se: &SeUnit, filters: usize, x: &[f32], residual: &mut [f32]) {
    let pool: Vec<f32> =
        (0..filters).map(|c| x[c * SQUARES..(c + 1) * SQUARES].iter().sum::<f32>() / SQUARES as f32).collect();
    let hidden: Vec<f32> = (0..se.hidden)
        .map(|j| {
            let row = &se.w1[j * filters..(j + 1) * filters];
            (se.b1[j] + row.iter().zip(&pool).map(|(w, p)| w * p).sum::<f32>()).max(0.0)
        })
        .collect();
    let scale: Vec<f32> = (0..2 * filters)
        .map(|k| {
            let row = &se.w2[k * se.hidden..(k + 1) * se.hidden];
            se.b2[k] + row.iter().zip(&hidden).map(|(w, h)| w * h).sum::<f32>()
        })
        .collect();
    for c in 0..filters {
        let gamma = 1.0 / (1.0 + (-scale[c]).exp());
        let beta = scale[filters + c];
        let xs = &x[c * SQUARES..(c + 1) * SQUARES];
        let rs = &mut residual[c * SQUARES..(c + 1) * SQUARES];
        for (r, v) in rs.iter_mut().zip(xs) {
            *r = (gamma * v + beta + *r).max(0.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Input encoding (lc0 INPUT_CLASSICAL_112_PLANE)

/// 112 planes as lc0 builds them: a bit mask over squares and one value.
struct Planes {
    masks: [u64; INPUT_PLANES],
    values: [f32; INPUT_PLANES],
}

impl Planes {
    fn set_all(&mut self, plane: usize) {
        self.masks[plane] = !0;
    }
}

/// Encodes the last position of `history` with up to 7 earlier ones, all from
/// the side to move's point of view (board flipped vertically when black is
/// to move). `history` must not be empty.
fn encode(history: &[Chess]) -> Planes {
    let mut planes = Planes { masks: [0; INPUT_PLANES], values: [1.0; INPUT_PLANES] };
    let current = history.last().expect("history is not empty");
    let us = current.turn();
    let them = !us;
    let flip = us == Color::Black;
    let orient = |bb: u64| if flip { bb.swap_bytes() } else { bb };

    let castles = current.castles();
    if castles.has(us, CastlingSide::QueenSide) {
        planes.set_all(AUX_BASE);
    }
    if castles.has(us, CastlingSide::KingSide) {
        planes.set_all(AUX_BASE + 1);
    }
    if castles.has(them, CastlingSide::QueenSide) {
        planes.set_all(AUX_BASE + 2);
    }
    if castles.has(them, CastlingSide::KingSide) {
        planes.set_all(AUX_BASE + 3);
    }
    if flip {
        planes.set_all(AUX_BASE + 4);
    }
    // The classical format feeds the raw half-move clock, not hectoplies.
    planes.set_all(AUX_BASE + 5);
    planes.values[AUX_BASE + 5] = current.halfmoves() as f32;
    // AUX_BASE + 6 (the old move-count plane) stays zero.
    planes.set_all(AUX_BASE + 7);

    let reps = repetitions(history);
    let n = history.len();
    for i in 0..HISTORY {
        let (index, padding) = if i < n { (n - 1 - i, false) } else { (0, true) };
        let pos = &history[index];
        // "fen_only": with too little history, repeat the oldest position,
        // unless it is the initial position.
        if padding && is_start_position(pos) {
            break;
        }
        let board = pos.board();
        let mut pawns = [u64::from(board.pawns() & board.white()), u64::from(board.pawns() & board.black())];
        if padding && let Some(ep) = pos.ep_square(EnPassantMode::PseudoLegal) {
            // Undo the double push that made the en passant square, so the
            // repeated board doesn't look like a position with en passant.
            let ep = ep.to_usize();
            let (color, now, before) = if ep < 32 { (0, ep + 8, ep - 8) } else { (1, ep - 8, ep + 8) };
            pawns[color] = pawns[color] & !(1 << now) | 1 << before;
        }
        let base = i * PLANES_PER_BOARD;
        for (side, color) in [(0, us), (6, them)] {
            let own = u64::from(board.by_color(color));
            let own_pawns = pawns[if color == Color::White { 0 } else { 1 }];
            let roles = [Role::Knight, Role::Bishop, Role::Rook, Role::Queen, Role::King];
            planes.masks[base + side] = orient(own_pawns);
            for (r, role) in roles.into_iter().enumerate() {
                planes.masks[base + side + 1 + r] = orient(own & u64::from(board.by_role(role)));
            }
        }
        if reps[index] >= 1 {
            planes.set_all(base + 12);
        }
    }
    planes
}

fn is_start_position(pos: &Chess) -> bool {
    let start = Chess::default();
    pos.board() == &Board::default()
        && pos.castles().castling_rights() == start.castles().castling_rights()
        && pos.ep_square(EnPassantMode::PseudoLegal).is_none()
}

/// How often each position occurred before in `history`, counted the way
/// lc0's `ComputeLastMoveRepetitions` does (same side to move, stopping at
/// an irreversible move).
fn repetitions(history: &[Chess]) -> Vec<u32> {
    let same = |a: &Chess, b: &Chess| {
        a.turn() == b.turn()
            && a.board() == b.board()
            && a.castles().castling_rights() == b.castles().castling_rights()
            && a.ep_square(EnPassantMode::PseudoLegal) == b.ep_square(EnPassantMode::PseudoLegal)
    };
    let mut reps = vec![0u32; history.len()];
    for k in 0..history.len() {
        if history[k].halfmoves() < 4 {
            continue;
        }
        let mut j = k;
        while j >= 2 {
            j -= 2;
            if same(&history[j], &history[k]) {
                reps[k] = 1 + reps[j];
                break;
            }
            if history[j].halfmoves() < 2 {
                break;
            }
        }
    }
    reps
}

// ---------------------------------------------------------------------------
// The 1858-move table and the convolutional policy map

/// A move in lc0's frame: squares 0..64 (a1 = 0), promotion code 0 (none or
/// knight), 1 queen, 2 rook, 3 bishop, as in lc0's `Move::as_packed_int`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct NnMove {
    from: u8,
    to: u8,
    promo: u8,
}

struct Tables {
    /// Index to move, in lc0's `kIdxToMove` order (kept for the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    moves: Vec<NnMove>,
    /// `promo * 4096 + from * 64 + to` to index; `u16::MAX` where none.
    packed_to_idx: Vec<u16>,
    /// lc0's `kConvPolicyMap`: conv output `plane * 64 + square` to index,
    /// or -1 (kept for the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    conv_map: Vec<i16>,
    /// Index to conv output position.
    idx_to_conv: Vec<u16>,
}

fn packed(from: usize, to: usize, promo: usize) -> usize {
    promo * 4096 + from * 64 + to
}

fn tables() -> &'static Tables {
    static TABLES: OnceLock<Tables> = OnceLock::new();
    TABLES.get_or_init(build_tables)
}

/// Builds lc0's tables from their rules: every queen-like or knight move
/// from every square, ordered by from-square then to-square, followed by the
/// queen, rook and bishop promotions from the seventh rank (a knight
/// promotion uses the plain pawn move's index). The policy planes are
/// AlphaZero's 56 queen-move planes (N, NE, E, SE, S, SW, W, NW, distance
/// 1 to 7), 8 knight planes and 9 promotion planes (left, straight, right;
/// rook, bishop, queen).
fn build_tables() -> Tables {
    let mut moves = Vec::with_capacity(POLICY_OUTPUTS);
    for from in 0..SQUARES {
        for to in 0..SQUARES {
            let dr = (to / 8) as i32 - (from / 8) as i32;
            let dc = (to % 8) as i32 - (from % 8) as i32;
            let queen = dr == 0 || dc == 0 || dr.abs() == dc.abs();
            let knight = (dr.abs() == 1 && dc.abs() == 2) || (dr.abs() == 2 && dc.abs() == 1);
            if from != to && (queen || knight) {
                moves.push(NnMove { from: from as u8, to: to as u8, promo: 0 });
            }
        }
    }
    for file in 0..8i32 {
        for target in (file - 1)..=(file + 1) {
            if (0..8).contains(&target) {
                for promo in 1..=3 {
                    moves.push(NnMove { from: (48 + file) as u8, to: (56 + target) as u8, promo });
                }
            }
        }
    }
    let mut packed_to_idx = vec![u16::MAX; 4 * 4096];
    for (i, m) in moves.iter().enumerate() {
        packed_to_idx[packed(m.from as usize, m.to as usize, m.promo as usize)] = i as u16;
    }

    const DIRS: [(i32, i32); 8] = [(1, 0), (1, 1), (0, 1), (-1, 1), (-1, 0), (-1, -1), (0, -1), (1, -1)];
    const KNIGHT: [(i32, i32); 8] = [(2, 1), (1, 2), (-1, 2), (-2, 1), (-2, -1), (-1, -2), (1, -2), (2, -1)];
    const PROMOS: [usize; 3] = [2, 3, 1];
    let mut conv_map = vec![-1i16; CONV_POLICY_PLANES * SQUARES];
    let mut idx_to_conv = vec![u16::MAX; moves.len()];
    for plane in 0..CONV_POLICY_PLANES {
        let ((dr, dc), promo) = match plane {
            0..56 => {
                let (r, c) = DIRS[plane / 7];
                let dist = (plane % 7 + 1) as i32;
                ((r * dist, c * dist), 0)
            }
            56..64 => (KNIGHT[plane - 56], 0),
            _ => ((1, (plane - 64) as i32 / 3 - 1), PROMOS[(plane - 64) % 3]),
        };
        for from in 0..SQUARES {
            let r = (from / 8) as i32 + dr;
            let c = (from % 8) as i32 + dc;
            if !(0..8).contains(&r) || !(0..8).contains(&c) {
                continue;
            }
            let idx = packed_to_idx[packed(from, (r * 8 + c) as usize, promo)];
            if idx != u16::MAX {
                conv_map[plane * SQUARES + from] = idx as i16;
                idx_to_conv[idx as usize] = (plane * SQUARES + from) as u16;
            }
        }
    }
    Tables { moves, packed_to_idx, conv_map, idx_to_conv }
}

/// The policy index of a legal move, in the frame of the side to move
/// (`flip` when black is to move).
fn move_index(m: &Move, flip: bool) -> Option<usize> {
    let sq = |s: Square| if flip { s.to_usize() ^ 56 } else { s.to_usize() };
    let (from, to, promo) = match *m {
        Move::Normal { from, to, promotion, .. } => {
            let promo = match promotion {
                None | Some(Role::Knight) => 0,
                Some(Role::Queen) => 1,
                Some(Role::Rook) => 2,
                Some(Role::Bishop) => 3,
                Some(_) => return None,
            };
            (sq(from), sq(to), promo)
        }
        Move::EnPassant { from, to } => (sq(from), sq(to), 0),
        Move::Castle { king, rook } => {
            let to = if CASTLE_AS_KING_TAKES_ROOK {
                sq(rook)
            } else {
                let file = if rook > king { 6 } else { 2 };
                sq(king) / 8 * 8 + file
            };
            (sq(king), to, 0)
        }
        Move::Put { .. } => return None,
    };
    let idx = tables().packed_to_idx[packed(from, to, promo)];
    (idx != u16::MAX).then_some(idx as usize)
}

// ---------------------------------------------------------------------------
// Protobuf reading

/// A minimal protobuf wire-format reader: enough for lc0's net.proto.
mod pb {
    use super::MaiaError;

    #[derive(Debug, PartialEq)]
    pub(super) enum Value<'a> {
        Varint(u64),
        Fixed64(u64),
        Bytes(&'a [u8]),
        Fixed32(u32),
    }

    pub(super) struct Reader<'a> {
        buf: &'a [u8],
        pos: usize,
    }

    impl<'a> Reader<'a> {
        pub(super) fn new(buf: &'a [u8]) -> Self {
            Reader { buf, pos: 0 }
        }

        fn varint(&mut self) -> Result<u64, MaiaError> {
            let mut value = 0u64;
            for shift in (0..64).step_by(7) {
                let &byte = self.buf.get(self.pos).ok_or(MaiaError::Protobuf("truncated varint"))?;
                self.pos += 1;
                value |= u64::from(byte & 0x7f) << shift;
                if byte & 0x80 == 0 {
                    return Ok(value);
                }
            }
            Err(MaiaError::Protobuf("varint too long"))
        }

        fn take(&mut self, n: usize) -> Result<&'a [u8], MaiaError> {
            let end = self
                .pos
                .checked_add(n)
                .filter(|&e| e <= self.buf.len())
                .ok_or(MaiaError::Protobuf("truncated field"))?;
            let bytes = &self.buf[self.pos..end];
            self.pos = end;
            Ok(bytes)
        }

        /// The next field number and value, or `None` at the end.
        pub(super) fn next_field(&mut self) -> Result<Option<(u32, Value<'a>)>, MaiaError> {
            if self.pos >= self.buf.len() {
                return Ok(None);
            }
            let key = self.varint()?;
            let field = u32::try_from(key >> 3).map_err(|_| MaiaError::Protobuf("field number too large"))?;
            if field == 0 {
                return Err(MaiaError::Protobuf("field number 0"));
            }
            let value = match key & 7 {
                0 => Value::Varint(self.varint()?),
                1 => Value::Fixed64(u64::from_le_bytes(self.take(8)?.try_into().unwrap())),
                2 => {
                    let len = usize::try_from(self.varint()?).map_err(|_| MaiaError::Protobuf("length too large"))?;
                    Value::Bytes(self.take(len)?)
                }
                5 => Value::Fixed32(u32::from_le_bytes(self.take(4)?.try_into().unwrap())),
                _ => return Err(MaiaError::Protobuf("unsupported wire type")),
            };
            Ok(Some((field, value)))
        }
    }
}

use pb::{Reader, Value};

fn expect_bytes<'a>(value: Value<'a>) -> Result<&'a [u8], MaiaError> {
    match value {
        Value::Bytes(b) => Ok(b),
        _ => Err(MaiaError::Protobuf("expected a length-delimited field")),
    }
}

fn expect_varint(value: Value<'_>) -> Result<u64, MaiaError> {
    match value {
        Value::Varint(v) => Ok(v),
        _ => Err(MaiaError::Protobuf("expected a varint field")),
    }
}

fn expect_f32(value: Value<'_>) -> Result<f32, MaiaError> {
    match value {
        Value::Fixed32(v) => Ok(f32::from_bits(v)),
        _ => Err(MaiaError::Protobuf("expected a float field")),
    }
}

/// Decodes a `Weights.Layer`. An absent layer decodes to an empty vector.
fn decode_layer(bytes: Option<&[u8]>, default_encoding: u64) -> Result<Vec<f32>, MaiaError> {
    let Some(bytes) = bytes else { return Ok(Vec::new()) };
    let (mut min, mut max, mut params, mut encoding) = (0.0f32, 0.0f32, &[][..], ENCODING_DEFAULT);
    let mut reader = Reader::new(bytes);
    while let Some((field, value)) = reader.next_field()? {
        match field {
            1 => min = expect_f32(value)?,
            2 => max = expect_f32(value)?,
            3 => params = expect_bytes(value)?,
            4 => encoding = expect_varint(value)?,
            _ => {}
        }
    }
    if params.is_empty() {
        return Ok(Vec::new());
    }
    if encoding == ENCODING_DEFAULT {
        encoding = default_encoding;
    }
    if params.len() % 2 != 0 {
        return Err(MaiaError::Protobuf("layer params have an odd length"));
    }
    let words = params.as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c));
    match encoding {
        ENCODING_LINEAR16 => Ok(linear16(words, min, max)),
        ENCODING_FLOAT16 => Ok(words.map(f16_to_f32).collect()),
        ENCODING_BFLOAT16 => Ok(words.map(|w| f32::from_bits(u32::from(w) << 16)).collect()),
        other => Err(MaiaError::Unsupported(format!("weight encoding {other}"))),
    }
}

/// LINEAR16: `min + u / 65535 * (max - min)`, computed as lc0 does.
fn linear16(words: impl Iterator<Item = u16>, min: f32, max: f32) -> Vec<f32> {
    let range = max - min;
    words.map(|w| f32::from(w) / 65535.0 * range + min).collect()
}

fn f16_to_f32(h: u16) -> f32 {
    let sign = u32::from(h >> 15) << 31;
    let exp = u32::from((h >> 10) & 0x1f);
    let mant = u32::from(h & 0x3ff);
    let bits = match (exp, mant) {
        (0, 0) => sign,
        (0, _) => {
            // Subnormal: normalise.
            let shift = mant.leading_zeros() - 21;
            sign | ((113 - shift) << 23) | ((mant << shift) & 0x3ff) << 13
        }
        (31, 0) => sign | 0x7f80_0000,
        (31, _) => sign | 0x7fc0_0000,
        _ => sign | ((exp + 112) << 23) | mant << 13,
    };
    f32::from_bits(bits)
}

/// The raw layers of one `Weights.ConvBlock`.
#[derive(Default)]
struct RawConv<'a> {
    fields: [Option<&'a [u8]>; 6],
}

fn raw_conv(bytes: &[u8]) -> Result<RawConv<'_>, MaiaError> {
    let mut raw = RawConv::default();
    let mut reader = Reader::new(bytes);
    while let Some((field, value)) = reader.next_field()? {
        if (1..=6).contains(&field) {
            raw.fields[field as usize - 1] = Some(expect_bytes(value)?);
        }
    }
    Ok(raw)
}

/// Decodes a conv block and folds its batch norm in, as lc0's
/// `LegacyWeights::ConvBlock` does: `stddivs` holds variances, gammas and
/// betas default to 1 and 0, conv biases to 0.
fn fold_conv(
    name: &'static str,
    raw: Option<&RawConv<'_>>,
    cin: usize,
    cout: Option<usize>,
    encoding: u64,
) -> Result<Conv, MaiaError> {
    let missing = || MaiaError::MissingLayer(name);
    let raw = raw.ok_or_else(missing)?;
    let layer = |i: usize| decode_layer(raw.fields[i], encoding);
    let (mut weights, mut biases) = (layer(0)?, layer(1)?);
    let (means, vars, mut gammas, mut betas) = (layer(2)?, layer(3)?, layer(4)?, layer(5)?);
    if weights.is_empty() {
        return Err(missing());
    }
    let n = if means.is_empty() { biases.len() } else { means.len() };
    if n == 0 || cout.is_some_and(|c| c != n) {
        return Err(MaiaError::Shape { layer: format!("{name} outputs"), got: n, expected: cout.unwrap_or(1) });
    }
    let check = |what: &str, got: usize, expected: usize| {
        if got == expected { Ok(()) } else { Err(MaiaError::Shape { layer: format!("{name} {what}"), got, expected }) }
    };
    check("weights", weights.len(), n * cin * TAPS)?;
    if biases.is_empty() {
        biases = vec![0.0; n];
    }
    check("biases", biases.len(), n)?;
    if !means.is_empty() {
        if gammas.is_empty() {
            gammas = vec![1.0; n];
        }
        if betas.is_empty() {
            betas = vec![0.0; n];
        }
        check("variances", vars.len(), n)?;
        check("gammas", gammas.len(), n)?;
        check("betas", betas.len(), n)?;
        let k = cin * TAPS;
        for o in 0..n {
            let scale = gammas[o] * (1.0 / (vars[o] + BN_EPSILON).sqrt());
            let mean = means[o] - biases[o];
            for w in &mut weights[o * k..(o + 1) * k] {
                *w *= scale;
            }
            biases[o] = -scale * mean + betas[o];
        }
    }
    Ok(Conv { cin, cout: n, weights, biases })
}

fn parse_net(bytes: &[u8]) -> Result<MaiaNet, MaiaError> {
    let mut magic = None;
    let mut format = None;
    let mut weights = None;
    let mut reader = Reader::new(bytes);
    while let Some((field, value)) = reader.next_field()? {
        match field {
            1 => {
                if let Value::Fixed32(m) = value {
                    magic = Some(m);
                }
            }
            4 => format = Some(expect_bytes(value)?),
            10 => weights = Some(expect_bytes(value)?),
            11 => return Err(MaiaError::Unsupported("ONNX networks".into())),
            _ => {}
        }
    }
    if let Some(m) = magic
        && m != WEIGHT_MAGIC
    {
        return Err(MaiaError::BadMagic(m));
    }

    // Format: weights encoding and the network format, which must be there:
    // without it lc0 assumes a classical policy head.
    let mut encoding = ENCODING_DEFAULT;
    let mut net_format = None;
    let mut reader = Reader::new(format.ok_or_else(|| MaiaError::Unsupported("no format field".into()))?);
    while let Some((field, value)) = reader.next_field()? {
        match field {
            1 => encoding = expect_varint(value)?,
            2 => net_format = Some(expect_bytes(value)?),
            _ => {}
        }
    }
    let mut nf = [0u64; 8];
    let mut reader = Reader::new(net_format.ok_or_else(|| MaiaError::Unsupported("no network format".into()))?);
    while let Some((field, value)) = reader.next_field()? {
        if (1..=7).contains(&field) {
            nf[field as usize] = expect_varint(value)?;
        }
    }
    let (input_format, network, policy, activation) = (nf[1], nf[3], nf[4], nf[7]);
    if input_format != INPUT_CLASSICAL_112_PLANE {
        return Err(MaiaError::Unsupported(format!("input format {input_format}")));
    }
    if network != NETWORK_CLASSICAL_WITH_HEADFORMAT && network != NETWORK_SE_WITH_HEADFORMAT {
        return Err(MaiaError::Unsupported(format!("network structure {network}")));
    }
    if policy != POLICY_CONVOLUTION {
        return Err(MaiaError::Unsupported(format!("policy head {policy}")));
    }
    if activation != DEFAULT_ACTIVATION_RELU {
        return Err(MaiaError::Unsupported(format!("default activation {activation}")));
    }

    let weights = weights.ok_or(MaiaError::MissingLayer("weights"))?;
    let mut input = None;
    let mut residual = Vec::new();
    let mut policy1 = None;
    let mut policy = None;
    let mut reader = Reader::new(weights);
    while let Some((field, value)) = reader.next_field()? {
        match field {
            1 => input = Some(raw_conv(expect_bytes(value)?)?),
            2 => residual.push(expect_bytes(value)?),
            3 => policy = Some(raw_conv(expect_bytes(value)?)?),
            11 => policy1 = Some(raw_conv(expect_bytes(value)?)?),
            _ => {}
        }
    }

    let input = fold_conv("input", input.as_ref(), INPUT_PLANES, None, encoding)?;
    let filters = input.cout;
    let mut blocks = Vec::with_capacity(residual.len());
    for bytes in residual {
        let mut conv1 = None;
        let mut conv2 = None;
        let mut se = None;
        let mut reader = Reader::new(bytes);
        while let Some((field, value)) = reader.next_field()? {
            match field {
                1 => conv1 = Some(raw_conv(expect_bytes(value)?)?),
                2 => conv2 = Some(raw_conv(expect_bytes(value)?)?),
                3 => se = Some(expect_bytes(value)?),
                _ => {}
            }
        }
        let conv1 = fold_conv("residual", conv1.as_ref(), filters, Some(filters), encoding)?;
        let conv2 = fold_conv("residual", conv2.as_ref(), filters, Some(filters), encoding)?;
        let se = match se {
            Some(bytes) if network == NETWORK_SE_WITH_HEADFORMAT => Some(parse_se(bytes, filters, encoding)?),
            _ => None,
        };
        blocks.push(Block { conv1, conv2, se });
    }
    if blocks.is_empty() {
        return Err(MaiaError::MissingLayer("residual"));
    }
    let policy1 = fold_conv("policy1", policy1.as_ref(), filters, Some(filters), encoding)?;
    let policy = fold_conv("policy", policy.as_ref(), filters, None, encoding)?;
    if policy.cout < CONV_POLICY_PLANES {
        return Err(MaiaError::Shape {
            layer: "policy outputs".into(),
            got: policy.cout,
            expected: CONV_POLICY_PLANES,
        });
    }
    Ok(MaiaNet { filters, input, blocks, policy1, policy })
}

fn parse_se(bytes: &[u8], filters: usize, encoding: u64) -> Result<SeUnit, MaiaError> {
    let mut fields = [None; 4];
    let mut reader = Reader::new(bytes);
    while let Some((field, value)) = reader.next_field()? {
        if (1..=4).contains(&field) {
            fields[field as usize - 1] = Some(expect_bytes(value)?);
        }
    }
    let [w1, b1, w2, b2] = fields.map(|f| decode_layer(f, encoding));
    let (w1, b1, w2, b2) = (w1?, b1?, w2?, b2?);
    let hidden = b1.len();
    let check = |what: &str, got: usize, expected: usize| {
        if got == expected && got > 0 {
            Ok(())
        } else {
            Err(MaiaError::Shape { layer: format!("se {what}"), got, expected })
        }
    };
    check("w1", w1.len(), hidden * filters)?;
    check("w2", w2.len(), 2 * filters * hidden)?;
    check("b2", b2.len(), 2 * filters)?;
    Ok(SeUnit { hidden, w1, b1, w2, b2 })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use shakmaty::CastlingMode;
    use shakmaty::fen::Fen;
    use shakmaty::uci::UciMove;

    fn fen(s: &str) -> Chess {
        s.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap()
    }

    /// The positions after each of `moves` (UCI), starting from `start`.
    fn line(start: Chess, moves: &str) -> Vec<Chess> {
        let mut history = vec![start];
        for uci in moves.split_whitespace() {
            let pos = history.last().unwrap();
            let m = uci.parse::<UciMove>().unwrap().to_move(pos).unwrap();
            history.push(pos.clone().play(m).unwrap());
        }
        history
    }

    fn uci(m: &Move) -> String {
        m.to_uci(CastlingMode::Standard).to_string()
    }

    fn fnv1a(bytes: impl IntoIterator<Item = u8>) -> u64 {
        bytes.into_iter().fold(0xcbf2_9ce4_8422_2325, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))
    }

    fn square_name(sq: u8) -> String {
        format!("{}{}", (b'a' + sq % 8) as char, sq / 8 + 1)
    }

    #[test]
    fn protobuf_reader_reads_each_wire_type() {
        let mut bytes = vec![0x08, 0x96, 0x01]; // field 1, varint 150
        bytes.extend([0x12, 0x02, b'h', b'i']); // field 2, "hi"
        bytes.push(0x1d); // field 3, fixed32
        bytes.extend(1.5f32.to_le_bytes());
        bytes.push(0x21); // field 4, fixed64
        bytes.extend(7u64.to_le_bytes());
        let mut r = Reader::new(&bytes);
        assert_eq!(r.next_field().unwrap(), Some((1, Value::Varint(150))));
        assert_eq!(r.next_field().unwrap(), Some((2, Value::Bytes(b"hi"))));
        assert_eq!(r.next_field().unwrap(), Some((3, Value::Fixed32(1.5f32.to_bits()))));
        assert_eq!(r.next_field().unwrap(), Some((4, Value::Fixed64(7))));
        assert_eq!(r.next_field().unwrap(), None);
    }

    #[test]
    fn protobuf_reader_rejects_bad_input() {
        assert!(Reader::new(&[0x12, 0x05, 1, 2]).next_field().is_err()); // truncated bytes
        assert!(Reader::new(&[0x08, 0x80]).next_field().is_err()); // truncated varint
        assert!(Reader::new(&[0x0b]).next_field().is_err()); // group start
        assert!(Reader::new(&[0x00, 0x00]).next_field().is_err()); // field 0
        assert!(MaiaNet::from_bytes(&[0x0d, 1, 2, 3, 4]).is_err());
        assert!(matches!(MaiaNet::from_bytes(&[0x0d, 1, 0, 0, 0]), Err(MaiaError::BadMagic(1))));
    }

    #[test]
    fn linear16_and_half_floats_decode() {
        let v = linear16([0u16, 65535, 32768].into_iter(), -1.0, 3.0);
        assert_eq!(v[0], -1.0);
        assert_eq!(v[1], 3.0);
        assert!((v[2] - (32768.0 / 65535.0 * 4.0 - 1.0)).abs() < 1e-6);

        // A layer message: min -2, max 2, params [0, 65535], LINEAR16.
        let mut layer = vec![0x0d];
        layer.extend((-2.0f32).to_le_bytes());
        layer.push(0x15);
        layer.extend(2.0f32.to_le_bytes());
        layer.extend([0x1a, 0x04, 0x00, 0x00, 0xff, 0xff, 0x20, 0x01]);
        assert_eq!(decode_layer(Some(&layer), ENCODING_DEFAULT).unwrap(), vec![-2.0, 2.0]);
        // Without its own encoding it takes the file's.
        let without = &layer[..layer.len() - 2];
        assert_eq!(decode_layer(Some(without), ENCODING_LINEAR16).unwrap(), vec![-2.0, 2.0]);
        assert!(decode_layer(Some(without), ENCODING_DEFAULT).is_err());

        assert_eq!(f16_to_f32(0x3c00), 1.0);
        assert_eq!(f16_to_f32(0xc000), -2.0);
        assert_eq!(f16_to_f32(0x3555), 0.333_251_95);
        assert_eq!(f16_to_f32(0x0001), 5.960_464_5e-8);
        assert_eq!(f16_to_f32(0x7c00), f32::INFINITY);
    }

    #[test]
    fn batch_norm_folds_like_lc0() {
        // One output, one input, all nine taps 1.0; mean 1, variance 4,
        // gamma 2, beta 0.5, no conv bias.
        let layer = |values: &[f32]| {
            let mut b = Vec::new();
            b.push(0x0d);
            b.extend(values.iter().copied().fold(f32::INFINITY, f32::min).to_le_bytes());
            b.push(0x15);
            b.extend(values.iter().copied().fold(f32::NEG_INFINITY, f32::max).to_le_bytes());
            b.push(0x1a);
            b.push((values.len() * 2) as u8);
            for _ in values {
                b.extend([0xff, 0xff]);
            }
            b
        };
        let weights = layer(&[1.0; 9]);
        let (mean, var, gamma, beta) = (layer(&[1.0]), layer(&[4.0]), layer(&[2.0]), layer(&[0.5]));
        let raw = RawConv { fields: [Some(&weights), None, Some(&mean), Some(&var), Some(&gamma), Some(&beta)] };
        let conv = fold_conv("input", Some(&raw), 1, Some(1), ENCODING_LINEAR16).unwrap();
        let scale = 2.0 / (4.0f32 + 1e-5).sqrt();
        assert!(conv.weights.iter().all(|&w| (w - scale).abs() < 1e-6));
        assert!((conv.biases[0] - (-scale + 0.5)).abs() < 1e-6);
    }

    #[test]
    fn policy_table_matches_lc0() {
        let t = tables();
        assert_eq!(t.moves.len(), POLICY_OUTPUTS);
        let names: Vec<String> = t
            .moves
            .iter()
            .map(|m| {
                let promo = ["", "q", "r", "b"][m.promo as usize];
                format!("{}{}{promo}", square_name(m.from), square_name(m.to))
            })
            .collect();
        let unique: std::collections::HashSet<&String> = names.iter().collect();
        assert_eq!(unique.len(), POLICY_OUTPUTS);
        assert_eq!(&names[..3], ["a1b1", "a1c1", "a1d1"]);
        assert_eq!(names[POLICY_OUTPUTS - 1], "h7h8b");
        // FNV-1a hashes of lc0 v0.26.3's kIdxToMove (joined with commas) and
        // kConvPolicyMap (as little-endian i32s).
        assert_eq!(fnv1a(names.join(",").into_bytes()), 0xc743_24cc_36d3_d33f);
        assert_eq!(fnv1a(t.conv_map.iter().flat_map(|&v| i32::from(v).to_le_bytes())), 0xa76e_81bf_9a30_828c);
        // Every output comes from exactly one conv position.
        assert!(t.idx_to_conv.iter().all(|&c| c != u16::MAX));
        let conv: std::collections::HashSet<u16> = t.idx_to_conv.iter().copied().collect();
        assert_eq!(conv.len(), POLICY_OUTPUTS);
    }

    fn index_name(i: usize) -> String {
        let m = tables().moves[i];
        format!("{}{}{}", square_name(m.from), square_name(m.to), ["", "q", "r", "b"][m.promo as usize])
    }

    #[test]
    fn every_legal_move_has_a_policy_index() {
        let positions = [
            Chess::default(),
            fen("r3k2r/pppq1ppp/2n2n2/2bpp1B1/2BPP1b1/2N2N2/PPPQ1PPP/R3K2R w KQkq - 0 1"),
            fen("r3k2r/pppq1ppp/2n2n2/2bpp1B1/2BPP1b1/2N2N2/PPPQ1PPP/R3K2R b KQkq - 0 1"),
            fen("rnbqkbnr/ppp1p1pp/8/3pPp2/8/8/PPPP1PPP/RNBQKBNR w KQkq f6 0 3"),
            fen("rnbqkbnr/pppp1ppp/8/8/3PpP2/8/PPP1P1PP/RNBQKBNR b KQkq f3 0 3"),
            fen("1r2k3/2P5/8/8/8/8/5p2/K5R1 w - - 0 1"),
            fen("1r2k3/2P5/8/8/8/8/5p2/K5R1 b - - 0 1"),
        ];
        for pos in &positions {
            let flip = pos.turn() == Color::Black;
            let mut seen = std::collections::HashSet::new();
            for m in pos.legal_moves() {
                let i = move_index(&m, flip).unwrap_or_else(|| panic!("no index for {}", uci(&m)));
                assert!(i < POLICY_OUTPUTS);
                assert!(seen.insert(i), "two moves share index {i}");
            }
        }
        let name = |pos: &Chess, m: &str| {
            let m = m.parse::<UciMove>().unwrap().to_move(pos).unwrap();
            index_name(move_index(&m, pos.turn() == Color::Black).unwrap())
        };
        // Castling is king-takes-rook in lc0's frame, for black too.
        assert_eq!(name(&positions[1], "e1g1"), "e1h1");
        assert_eq!(name(&positions[1], "e1c1"), "e1a1");
        assert_eq!(name(&positions[2], "e8g8"), "e1h1");
        assert_eq!(name(&positions[2], "e8c8"), "e1a1");
        assert_eq!(name(&positions[2], "d7d6"), "d2d3");
        assert_eq!(name(&positions[3], "e5f6"), "e5f6");
        assert_eq!(name(&positions[4], "e4f3"), "e5f6");
        // Queen promotion has its own entry; a knight promotion is the plain move.
        assert_eq!(name(&positions[5], "c7c8q"), "c7c8q");
        assert_eq!(name(&positions[5], "c7b8r"), "c7b8r");
        assert_eq!(name(&positions[5], "c7b8b"), "c7b8b");
        assert_eq!(name(&positions[5], "c7c8n"), "c7c8");
        assert_eq!(name(&positions[6], "f2g1q"), "f7g8q");
        assert_eq!(name(&positions[6], "f2f1n"), "f7f8");
    }

    #[test]
    fn encoder_flips_for_black_and_fills_history() {
        // From the initial position no history is invented.
        let start = encode(&[Chess::default()]);
        assert_eq!(start.masks[0], 0xff00);
        assert_eq!(start.masks[5], 0x10);
        assert_eq!(start.masks[6], 0x00ff_0000_0000_0000);
        assert!(start.masks[PLANES_PER_BOARD..AUX_BASE].iter().all(|&m| m == 0));
        assert!(start.masks[AUX_BASE..AUX_BASE + 4].iter().all(|&m| m == !0));
        assert_eq!(start.masks[AUX_BASE + 4], 0);
        assert_eq!(start.masks[AUX_BASE + 7], !0);

        // After 1.e4, black to move: black's pieces are "ours", on ranks 1-2.
        let history = line(Chess::default(), "e2e4");
        let p = encode(&history);
        assert_eq!(p.masks[0], 0xff00);
        assert_eq!(p.masks[5], 0x10); // black king on e8, flipped to e1
        assert_eq!(p.masks[6], 0x00ef_0010_0000_0000); // white e-pawn on e4 -> e5
        assert_eq!(p.masks[PLANES_PER_BOARD + 6], 0x00ff_0000_0000_0000); // previous board
        assert!(p.masks[2 * PLANES_PER_BOARD..AUX_BASE].iter().all(|&m| m == 0));
        assert_eq!(p.masks[AUX_BASE + 4], !0);

        // A lone FEN fills all eight boards, undoing the double push in the
        // repeated copies.
        let pos = fen("rnbqkbnr/pp2pppp/8/2ppP3/8/8/PPPP1PPP/RNBQKBNR w KQkq d6 0 3");
        let p = encode(std::slice::from_ref(&pos));
        let d5 = 1u64 << 35;
        let d7 = 1u64 << 51;
        assert_ne!(p.masks[6] & d5, 0);
        for i in 1..HISTORY {
            let theirs = p.masks[i * PLANES_PER_BOARD + 6];
            assert_eq!(theirs & d5, 0);
            assert_ne!(theirs & d7, 0);
        }
        assert_eq!(p.values[AUX_BASE + 5], 0.0);
    }

    #[test]
    fn repetitions_are_counted() {
        let history = line(Chess::default(), "g1f3 g8f6 f3g1 f6g8 g1f3 g8f6 f3g1 f6g8");
        let reps = repetitions(&history);
        assert_eq!(reps, vec![0, 0, 0, 0, 1, 1, 1, 1, 2]);
        let p = encode(&history);
        assert_eq!(p.masks[12], !0);
        assert_eq!(p.masks[PLANES_PER_BOARD + 12], !0);
        assert_eq!(p.values[AUX_BASE + 5], 8.0);
    }

    // --- Tests with the real weights (skipped when nets/ lacks them) ---

    fn net(name: &str) -> Option<&'static MaiaNet> {
        static NETS: OnceLock<std::sync::Mutex<Vec<(String, &'static MaiaNet)>>> = OnceLock::new();
        let nets = NETS.get_or_init(Default::default);
        let mut nets = nets.lock().unwrap();
        if let Some((_, n)) = nets.iter().find(|(n, _)| n == name) {
            return Some(n);
        }
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nets").join(format!("{name}.pb.gz"));
        if !path.exists() {
            eprintln!("skipping: {} not found (run scripts/fetch-maia.sh)", path.display());
            return None;
        }
        let loaded: &'static MaiaNet = Box::leak(Box::new(MaiaNet::load(&path).unwrap()));
        nets.push((name.to_string(), loaded));
        Some(loaded)
    }

    /// A human model with these networks from `nets/`, or None (and a note)
    /// when any of them is missing.
    pub(crate) fn test_model(ratings: &[u16]) -> Option<crate::human::HumanModel> {
        let mut model = crate::human::HumanModel::new();
        for r in ratings {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../nets").join(format!("maia-{r}.pb.gz"));
            if !path.exists() {
                eprintln!("skipping: {} not found (run scripts/fetch-maia.sh)", path.display());
                return None;
            }
            model.add(*r, MaiaNet::load(&path).unwrap());
        }
        Some(model)
    }

    fn top(net: &MaiaNet, history: &[Chess], n: usize) -> Vec<(String, f32)> {
        net.move_probs(history).iter().take(n).map(|(m, p)| (uci(m), *p)).collect()
    }

    fn sample_positions() -> Vec<(&'static str, Vec<Chess>)> {
        vec![
            ("start", vec![Chess::default()]),
            ("ruy lopez, white to move", line(Chess::default(), "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6")),
            ("ruy lopez, black to move", line(Chess::default(), "e2e4 e7e5 g1f3 b8c6 f1b5 a7a6 b5a4 g8f6 e1g1")),
            (
                "italian, white castling likely",
                line(Chess::default(), "e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 c2c3 g8f6 d2d3 d7d6"),
            ),
            (
                "italian, black castling likely",
                line(Chess::default(), "e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 c2c3 g8f6 d2d3 d7d6 e1g1 a7a6 a2a4"),
            ),
            ("white takes en passant", line(Chess::default(), "e2e4 c7c5 e4e5 d7d5")),
            ("black takes en passant", line(Chess::default(), "g1f3 d7d5 g2g3 d5d4 e2e4")),
            ("lone fen, promotion", vec![fen("8/4P1k1/8/8/8/8/2K5/8 w - - 0 60")]),
            ("lone fen, black promotes", vec![fen("8/2k5/8/8/8/8/3p2K1/8 b - - 0 60")]),
            ("white wins a queen", line(Chess::default(), "e2e4 e7e5 g1f3 d8g5")),
            ("black wins a queen", line(Chess::default(), "e2e4 g8f6 d1h5")),
        ]
    }

    #[test]
    fn real_weights_put_their_mass_on_legal_moves() {
        let Some(net) = net("maia-1100") else { return };
        assert_eq!((net.filters(), net.blocks()), (64, 6));
        for (name, history) in sample_positions() {
            let mass = net.legal_mass(&history);
            let probs = net.move_probs(&history);
            let sum: f32 = probs.iter().map(|(_, p)| p).sum();
            println!("{name}: legal mass {mass:.4}, top {:?}", top(net, &history, 3));
            assert!(mass > 0.9, "{name}: legal mass {mass}");
            assert!((sum - 1.0).abs() < 1e-4, "{name}: sum {sum}");
            assert!(probs.windows(2).all(|w| w[0].1 >= w[1].1));
        }
    }

    #[test]
    fn real_weights_pick_human_moves() {
        let Some(net) = net("maia-1100") else { return };
        let best = |history: &[Chess]| uci(&net.move_probs(history)[0].0);
        let start = best(&[Chess::default()]);
        assert!(start == "e2e4" || start == "d2d4", "start: {start}");
        assert_eq!(best(&line(Chess::default(), "e2e4 e7e5 g1f3 d8g5")), "f3g5");
        assert_eq!(best(&line(Chess::default(), "e2e4 g8f6 d1h5")), "f6h5");
        assert_eq!(best(&line(Chess::default(), "e2e4 c7c5 e4e5 d7d5")), "e5d6");
        assert_eq!(best(&line(Chess::default(), "g1f3 d7d5 g2g3 d5d4 e2e4")), "d4e3");
        assert_eq!(best(&[fen("8/4P1k1/8/8/8/8/2K5/8 w - - 0 60")]), "e7e8q");
        assert_eq!(best(&[fen("8/2k5/8/8/8/8/3p2K1/8 b - - 0 60")]), "d2d1q");
        // Castling gets real mass under lc0's king-takes-rook encoding (with
        // e1g1 the mass would land off the legal moves).
        let castle = |moves: &str| {
            let history = line(Chess::default(), moves);
            net.move_probs(&history).into_iter().find(|(m, _)| matches!(m, Move::Castle { .. })).unwrap().1
        };
        assert!(castle("e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 c2c3 g8f6 d2d3 d7d6") > 0.1);
        assert!(castle("e2e4 e7e5 g1f3 b8c6 f1c4 f8c5 c2c3 g8f6 d2d3 d7d6 e1g1 a7a6 a2a4") > 0.2);
    }

    #[test]
    fn temperature_flattens_and_sharpens() {
        let Some(net) = net("maia-1100") else { return };
        let history = [Chess::default()];
        let p1 = net.move_probs(&history)[0].1;
        let hot = net.move_probs_with_temperature(&history, 2.0);
        let cold = net.move_probs_with_temperature(&history, 0.5);
        assert!(hot[0].1 < p1 && cold[0].1 > p1);
        assert!((hot.iter().map(|(_, p)| p).sum::<f32>() - 1.0).abs() < 1e-4);
        let greedy = net.move_probs_with_temperature(&history, 0.0);
        assert_eq!(greedy[0].1, 1.0);
        assert_eq!(uci(&greedy[0].0), uci(&net.move_probs(&history)[0].0));
        // No legal moves: empty.
        let mate = line(Chess::default(), "f2f3 e7e5 g2g4 d8h4");
        assert!(net.move_probs(&mate).is_empty());
        assert_eq!(net.legal_mass(&mate), 0.0);
        assert!(net.move_probs(&[]).is_empty());
    }

    #[test]
    fn real_weights_report() {
        let (Some(low), Some(high)) = (net("maia-1100"), net("maia-1900")) else { return };
        if let Some(mid) = net("maia-1500") {
            println!("maia-1500 start: {:?}", top(mid, &[Chess::default()], 3));
            assert!(mid.legal_mass(&[Chess::default()]) > 0.9);
        }
        for (name, history) in sample_positions().into_iter().take(3) {
            println!("{name}\n  1100: {:?}\n  1900: {:?}", top(low, &history, 3), top(high, &history, 3));
        }
        let history = &sample_positions()[1].1;
        let runs = 200;
        let started = std::time::Instant::now();
        for _ in 0..runs {
            std::hint::black_box(low.move_probs(std::hint::black_box(history)));
        }
        println!("{:.2} ms per move_probs call", started.elapsed().as_secs_f64() * 1000.0 / runs as f64);
    }
}
