//! Hints while playing the bot: what the opponent is trying to do, never
//! the move to play.
//!
//! When the player asks, the hint pretends it is the bot's turn (a null
//! move), asks Maia what a player at the bot's level would likely play
//! there, and has the engine check which of those moves really win
//! something: checkmate, material, or a big swing. The most likely real
//! threat, with bigger threats counting more, is looked at again more deeply,
//! and the next one when it falls away: a coach that cries wolf teaches bad
//! habits. What is left goes into one plain sentence; a deeper hint points at
//! the pieces to look at.
//!
//! The player's own best move is worked out too, only so that nothing
//! shown can give it away: [`check_hint`] rejects wording that names it,
//! and the deeper hint never marks the square it goes to. The request
//! follows the explanation pattern (docs/EXPLANATIONS.md): a template that
//! is always there ([`template_hint`]), a prompt for a model
//! ([`hint_prompt`]) that never sees the best move, and the checker. See
//! docs/PLAY.md.

use serde::{Deserialize, Serialize};
use shakmaty::san::SanPlus;
use shakmaty::uci::UciMove;
use shakmaty::{Board, Chess, Color, Move, Position, Role, Square};

use crate::engine::{Engine, EngineError, Score, SearchLimits};
use crate::explain;
use crate::facts::{self, PieceKind, PieceOn, parse_uci};
use crate::game::{self, Side};
use crate::human::{HumanModel, chance_words};
use crate::review::centipawns;
use crate::story;
use crate::ideas::{self, MoveIdea, VerbForm};
use crate::words::{self, Form};

pub const HINT_SCHEMA_VERSION: u32 = 1;

/// What the opponent is up to.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreatKind {
    /// The player is in check: that comes first.
    InCheck,
    /// They could force checkmate.
    Mate,
    /// One of their pieces would attack two of the player's at once, and
    /// win one of them.
    Fork,
    /// They would win material.
    Material,
    /// Their move would make their position much better without winning
    /// anything straight away.
    Strong,
    /// Nothing real is threatened.
    Nothing,
}

/// How the player's own last move let a threat in.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Opened {
    /// The piece that moved was the only one protecting the piece in danger.
    LeftGuard { piece: PieceKind },
    /// The piece that moved stood between the attacker and its target.
    OpenedLine { piece: PieceKind },
}

impl Opened {
    /// The player's piece that moved.
    pub fn piece(self) -> PieceKind {
        match self {
            Opened::LeftGuard { piece } | Opened::OpenedLine { piece } => piece,
        }
    }
}

/// Everything a hint may say, worked out by the engine and Maia.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HintRequest {
    pub schema_version: u32,
    /// The position, with the player to move.
    pub fen: String,
    pub player: Side,
    /// The player's rating, to pitch the words.
    pub player_level: Option<u16>,
    /// The bot's level: the threats are the moves a player at it would see.
    pub bot_level: u16,
    pub kind: ThreatKind,
    /// The opponent's move that carries out the threat, as if it were their
    /// turn now (UCI), and the engine's line after it.
    pub threat_move: Option<String>,
    pub threat_line: Vec<String>,
    /// The threat move in plain words: "They take your knight with their
    /// bishop."
    pub threat_words: Option<String>,
    /// How likely a player at the bot's level is to play the threat move.
    pub chance: Option<f32>,
    /// What the threat move is for.
    pub idea: Option<MoveIdea>,
    /// Moves to checkmate, counting the threat move.
    pub mate_in: Option<u32>,
    /// Material they would win, in pawns.
    pub pawns: i32,
    /// The player's pieces they would win.
    pub won: Vec<PieceKind>,
    /// Their pieces making the threat (the one that moves, or the ones
    /// giving check), where they stand now.
    pub attackers: Vec<PieceOn>,
    /// The player's pieces in danger, where they stand now (the king for a
    /// checkmate or a check).
    pub targets: Vec<PieceOn>,
    /// Set when the threat is there because of the player's own last move.
    #[serde(default)]
    pub opened: Option<Opened>,
    /// The player's best move (UCI). Never shown, never put in a prompt:
    /// only the checker and the deeper hint's squares read it.
    pub avoid: Option<String>,
}

/// A hint ready to show.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hint {
    /// The first tap: one sentence on the threat.
    pub text: String,
    /// The second tap: which pieces to look at. None when there is nothing
    /// more to point at.
    pub deeper: Option<String>,
    /// Squares to mark on the board with the deeper hint.
    pub squares: Vec<String>,
    /// "template", or the model that wrote `text`.
    pub writer: String,
}

/// How hard to look. Shallow, so a phone answers well inside a second.
#[derive(Clone, Debug, PartialEq)]
pub struct HintOptions {
    pub limits: SearchLimits,
    /// Maia's likeliest moves looked at.
    pub candidates: usize,
    /// Maia moves less likely than this are left out.
    pub min_chance: f32,
    /// How hard to look again at a threat before warning of it.
    pub confirm: SearchLimits,
    /// Threats looked at again, the weightiest first, before the hint says
    /// that nothing is threatened.
    pub max_confirms: usize,
    /// Most searches in all (Maia's moves, then captures of pieces in
    /// danger and checkmates in one).
    pub max_searches: usize,
    /// A rise in their winning chances (0 to 1) that counts as a strong
    /// move even when it wins nothing.
    pub swing: f64,
    /// Centipawns a threat to win material must gain them over the player
    /// moving first, when the engine's line wins it back later on. A pawn
    /// that is simply left to take is a threat even if a long line regains
    /// it.
    pub gain_cp: i32,
}

/// A threat that only the engine points out, or that a long line wins back,
/// counts when it lands within this many plies: something the player can be
/// shown, not a long manoeuvre.
const SOON: usize = 5;
/// How many of the engine's own choices for the opponent are looked at
/// besides Maia's.
const ENGINE_CHOICES: u32 = 3;
/// With this many centipawns between the sides, a pawn that a long line wins
/// back isn't worth a warning.
const DECIDED_CP: i32 = 500;
/// Centipawns a trade must gain them to be a strong move: the pieces come
/// out level, but they are better off by a pawn's worth.
const TRADE_CP: i32 = 100;

/// Scores past this, checkmates included, all count as this much, so that
/// putting off a checkmate doesn't look like winning a queen.
const MOST_CP: i32 = 1500;

fn capped(score: Score) -> i32 {
    centipawns(score).clamp(-MOST_CP, MOST_CP)
}

/// The game is as good as won for one side, from its score.
fn is_decided(score: Score) -> bool {
    capped(score).abs() >= DECIDED_CP
}

impl Default for HintOptions {
    fn default() -> Self {
        HintOptions {
            limits: SearchLimits::depth(10),
            confirm: SearchLimits::depth(12),
            max_confirms: 4,
            candidates: 5,
            min_chance: 0.02,
            max_searches: 8,
            swing: 0.25,
            gain_cp: 60,
        }
    }
}

/// One threat looked at.
struct Found {
    mv: Move,
    chance: f32,
    line: Vec<String>,
    mate_in: Option<u32>,
    swing: facts::Swing,
    rise: f64,
    /// Centipawns it gains them over the player moving first.
    gain: i32,
    /// The player's best move takes the piece that would make it. Then much
    /// of the gain is only that piece getting away.
    hunted: bool,
}

impl Found {
    fn is_real(&self, opts: &HintOptions) -> bool {
        self.mate_in.is_some() || self.swing.net >= 1 || self.is_strong(opts)
    }

    /// Much better for them without coming out ahead in pieces: a big swing,
    /// or a trade that is worth a pawn or more to them, as when two pieces
    /// are attacked at once. Not when the player's best move is to take the
    /// piece that would do it: then it is only getting away, and naming it
    /// would point at that move. Queens coming off is only a trade.
    fn is_strong(&self, opts: &HintOptions) -> bool {
        let queens = self.mv.role() == Role::Queen && self.mv.capture() == Some(Role::Queen);
        !self.hunted && (self.rise >= opts.swing || (self.mv.is_capture() && !queens && self.gain >= TRADE_CP))
    }

    /// It lands within [`SOON`] plies.
    fn is_soon(&self) -> bool {
        match self.mate_in {
            Some(n) => 2 * n as usize <= SOON + 1,
            None => self.swing.net >= 1 && self.swing.plies <= SOON,
        }
    }

    /// The engine agrees that it gains them something in keeping with what the
    /// line wins: a line cut off in the middle of a trade doesn't.
    fn pays(&self, opts: &HintOptions) -> bool {
        self.mate_in.is_some() || self.gain >= opts.gain_cp * self.swing.net.clamp(1, 3)
    }

    /// Enough to warn of: a checkmate, a big swing, or material that the
    /// engine agrees is worth having. In a decided game (`base` is their
    /// score before it) even a whole piece moves the score by little, so
    /// there it is enough that they take something, or queen a pawn, and
    /// keep it.
    fn holds(&self, base: Score, opts: &HintOptions) -> bool {
        let material = self.swing.net >= 1
            && if !is_decided(base) {
                self.pays(opts)
            } else if self.mv.is_capture() || self.mv.is_promotion() {
                self.gain >= -opts.gain_cp
            } else {
                self.gain >= opts.gain_cp
            };
        self.mate_in.is_some() || material || self.is_strong(opts)
    }

    /// Bigger threats count more than likelier small ones.
    fn weight(&self) -> f32 {
        let size = if self.mate_in.is_some() {
            6.0
        } else if self.swing.net >= 3 {
            3.0
        } else {
            1.0
        };
        self.chance.max(0.01) * size
    }
}

/// What the opponent is trying to do in the last position of `history`
/// (the player to move). Searches once for the player's best move, once for
/// each of the opponent's likely moves after a null move, and again, more
/// deeply, for the threat it is about to name.
pub fn hint_request(
    history: &[Chess],
    bot_level: u16,
    player_level: Option<u16>,
    engine: &mut dyn Engine,
    model: &HumanModel,
    opts: &HintOptions,
) -> Result<HintRequest, EngineError> {
    let pos = history
        .last()
        .ok_or_else(|| EngineError::BadPosition("no position".into()))?;
    let me = pos.turn();
    let fen = game::fen(pos);
    let now = engine.analyse(&fen, &opts.limits, 1)?;
    let avoid = now
        .best()
        .and_then(|l| l.pv.first().cloned())
        .filter(|u| parse_uci(pos, u).is_some());
    let mut r = HintRequest {
        schema_version: HINT_SCHEMA_VERSION,
        fen,
        player: me.into(),
        player_level,
        bot_level,
        kind: ThreatKind::Nothing,
        threat_move: None,
        threat_line: Vec::new(),
        threat_words: None,
        chance: None,
        idea: None,
        mate_in: None,
        pawns: 0,
        won: Vec::new(),
        attackers: Vec::new(),
        targets: Vec::new(),
        opened: None,
        avoid: avoid.clone(),
    };
    if pos.legal_moves().is_empty() {
        return Ok(r);
    }
    if pos.is_check() {
        r.kind = ThreatKind::InCheck;
        r.attackers = pos
            .checkers()
            .into_iter()
            .filter_map(|sq| piece_on(pos.board(), sq))
            .collect();
        r.targets = king(pos.board(), me).into_iter().collect();
        return Ok(r);
    }
    // A null move: the same position with the opponent to move.
    let Ok(swapped) = pos.clone().swap_turn() else {
        return Ok(r);
    };
    if swapped.legal_moves().is_empty() {
        return Ok(r);
    }
    // Their chances as things stand, the player moving first.
    let base = now.best().map_or(Score::Cp(0), |l| l.score.flip());

    // Where the player's best move lands: on one of their pieces, it takes it.
    let hunted = avoid.as_deref().and_then(|u| parse_uci(pos, u)).map(|m| m.to());
    let mut threats: Vec<Found> = Vec::new();
    for (mv, chance, engine_only) in candidates(history, &swapped, bot_level, engine, model, opts)? {
        let mut found = weigh(&swapped, mv, chance, base, engine, &opts.limits, opts)?;
        found.hunted = hunted.is_some() && hunted == mv.from();
        if engine_only && !(found.is_soon() && found.holds(base, opts)) {
            continue;
        }
        if found.is_real(opts) {
            threats.push(found);
        }
    }
    let Some(f) = confirm(pos, &swapped, threats, engine, opts)? else { return Ok(r) };
    describe(&mut r, pos, &swapped, f);
    r.opened = opened_by_last_move(history, &r);
    Ok(r)
}

/// The opponent's moves worth checking: Maia's likeliest at the bot's
/// level, then any capture of a piece in danger and any checkmate in one,
/// then the engine's own first choices, so a threat a model misses is still
/// found. The last value marks those engine moves.
fn candidates(
    history: &[Chess],
    swapped: &Chess,
    bot_level: u16,
    engine: &mut dyn Engine,
    model: &HumanModel,
    opts: &HintOptions,
) -> Result<Vec<(Move, f32, bool)>, EngineError> {
    let me = !swapped.turn();
    let mut out: Vec<(Move, f32, bool)> = Vec::new();
    let probs: Vec<(Move, f32)> = if model.is_empty() {
        // No Maia: the engine's top moves stand in, as equally likely.
        let a = engine.analyse(&game::fen(swapped), &opts.limits, 3)?;
        let moves: Vec<Move> = a
            .lines
            .iter()
            .filter_map(|l| parse_uci(swapped, l.pv.first()?))
            .collect();
        let n = moves.len().max(1) as f32;
        moves.into_iter().map(|m| (m, 1.0 / n)).collect()
    } else {
        let mut h = history.to_vec();
        h.push(swapped.clone());
        model.move_probs(&h, bot_level)
    };
    for &(m, p) in probs
        .iter()
        .filter(|(_, p)| *p >= opts.min_chance)
        .take(opts.candidates)
    {
        out.push((m, p, false));
    }
    let chance_of = |m: Move| probs.iter().find(|(x, _)| *x == m).map_or(0.0, |(_, p)| *p);
    let board = swapped.board();
    for m in swapped.legal_moves() {
        if out.len() >= opts.max_searches {
            break;
        }
        if out.iter().any(|(x, ..)| *x == m) {
            continue;
        }
        let takes_loose =
            m.is_capture() && m.role() != Role::King && ideas::in_danger(board, m.to(), me);
        let mut after = swapped.clone();
        after.play_unchecked(m);
        if takes_loose || after.is_checkmate() {
            out.push((m, chance_of(m), false));
        }
    }
    // A quiet move Maia wouldn't expect can still be what the player's last
    // move let in: ask the engine once what it would play for them.
    if !model.is_empty() {
        let a = engine.analyse(&game::fen(swapped), &opts.limits, ENGINE_CHOICES)?;
        for m in a.lines.iter().filter_map(|l| parse_uci(swapped, l.pv.first()?)) {
            if !out.iter().any(|(x, ..)| *x == m) {
                out.push((m, chance_of(m), true));
            }
        }
    }
    Ok(out)
}

/// The weightiest threat that is still there on a deeper look. A shallow
/// line often stops halfway through a trade, or wins something only because
/// the player answers badly: warning of that teaches them to see ghosts. The
/// next one is tried when a threat falls away, so that dropping a false one
/// never hides a real one behind "nothing's threatened".
fn confirm(
    pos: &Chess,
    swapped: &Chess,
    mut threats: Vec<Found>,
    engine: &mut dyn Engine,
    opts: &HintOptions,
) -> Result<Option<Found>, EngineError> {
    // Checkmate on the board comes before anything and needs no second look.
    if let Some(i) = threats.iter().position(|t| t.mate_in == Some(1)) {
        return Ok(Some(threats.swap_remove(i)));
    }
    // Stable, so the first found stays first among equals. The last look goes
    // to the threat that gains them the most of those left over: one that
    // players at the bot's level rarely see would never get its turn.
    threats.sort_by(|a, b| b.weight().total_cmp(&a.weight()));
    if threats.len() > opts.max_confirms {
        let rest = threats.split_off(opts.max_confirms.saturating_sub(1));
        threats.extend(rest.into_iter().max_by_key(|t| t.gain));
    }
    let mut base: Option<Score> = None;
    for t in threats {
        let base = match base {
            Some(b) => b,
            None => {
                let a = engine.analyse(&game::fen(pos), &opts.confirm, 1)?;
                *base.insert(a.best().map_or(Score::Cp(0), |l| l.score.flip()))
            }
        };
        let mut again = weigh(swapped, t.mv, t.chance, base, engine, &opts.confirm, opts)?;
        again.hunted = t.hunted;
        if again.holds(base, opts) {
            return Ok(Some(again));
        }
    }
    Ok(None)
}

/// What `mv` would do for them, checked by the engine.
fn weigh(
    swapped: &Chess,
    mv: Move,
    chance: f32,
    base: Score,
    engine: &mut dyn Engine,
    limits: &SearchLimits,
    opts: &HintOptions,
) -> Result<Found, EngineError> {
    let them = swapped.turn();
    let mut after = swapped.clone();
    after.play_unchecked(mv);
    let mut line = vec![UciMove::from_standard(mv).to_string()];
    if after.is_checkmate() {
        return Ok(Found {
            mv,
            chance,
            line,
            mate_in: Some(1),
            swing: facts::Swing::default(),
            rise: 1.0,
            gain: 0,
            hunted: false,
        });
    }
    let a = engine.analyse(&game::fen(&after), limits, 1)?;
    let Some(reply) = a.best() else {
        // Stalemate: nothing for them.
        return Ok(Found {
            mv,
            chance,
            line,
            mate_in: None,
            swing: facts::Swing::default(),
            rise: 0.0,
            gain: 0,
            hunted: false,
        });
    };
    line.extend(reply.pv.iter().cloned());
    // They take something and are checkmated for it: that wins nothing.
    if matches!(reply.score, Score::Mate(n) if n > 0) {
        return Ok(Found {
            mv,
            chance,
            line,
            mate_in: None,
            swing: facts::Swing::default(),
            rise: 0.0,
            gain: 0,
            hunted: false,
        });
    }
    // The score is the player's: a mate against them is negative.
    let mate_in = match reply.score {
        Score::Mate(n) if n < 0 => Some((-n) as u32 + 1),
        _ => None,
    };
    let mut swing = facts::material_swing(swapped, &line, them);
    let theirs = reply.score.flip();
    let rise = theirs.win_chance() - base.win_chance();
    let gain = capped(theirs) - capped(base);
    // The engine agrees it gains them something, but the line wins it back
    // later on: material gone by the first point where the line settles is
    // still a threat, and so is a piece simply left to take. Not when the
    // player gets as much back at once, and not a pawn in a decided game,
    // where the score moves that much for nothing.
    if swing.net < 1 && gain >= opts.gain_cp {
        let board = swapped.board();
        let free = mv.capture().filter(|_| board.attacks_to(mv.to(), !them, board.occupied()).is_empty());
        let s = story::settle_line(swapped, &line, them);
        let found = if s.settled() && s.value() >= 1 && s.mated.is_none() && s.uci.len() <= SOON {
            Some(facts::Swing { net: s.value(), lost: s.lost, won: s.won, plies: s.uci.len() })
        } else {
            // What the player's answer takes, if it takes something: queens
            // that take each other aren't a queen won.
            let back = line.get(1).and_then(|u| parse_uci(&after, u)).and_then(|m| m.capture());
            // Worth no more than the engine sees in it.
            free.map(|victim| facts::Swing {
                net: (facts::value(victim) - back.map_or(0, facts::value)).min((gain / 100).max(1)),
                lost: back.into_iter().map(PieceKind::from).collect(),
                won: vec![victim.into()],
                plies: 1,
            })
        };
        if let Some(f) = found.filter(|f| f.net >= if is_decided(base) { 2 } else { 1 }) {
            swing = f;
        }
    }
    Ok(Found {
        mv,
        chance,
        line,
        mate_in,
        swing,
        rise,
        gain,
        hunted: false,
    })
}

/// Fills in the request from the threat found.
fn describe(r: &mut HintRequest, pos: &Chess, swapped: &Chess, f: Found) {
    let me = pos.turn();
    let board = pos.board();
    let mut after = swapped.clone();
    after.play_unchecked(f.mv);
    let idea = ideas::move_idea(swapped, f.mv, &f.line[1..], None);
    let fork = facts::fork(&after, f.mv.to(), me).filter(|_| f.swing.net >= 1);

    r.threat_move = Some(UciMove::from_standard(f.mv).to_string());
    r.threat_words = Some(words::describe_move(swapped, f.mv, me, None, Form::Narrate));
    r.threat_line = f.line.clone();
    r.chance = Some(f.chance);
    r.idea = Some(idea.clone());
    r.mate_in = f.mate_in;
    r.pawns = f.swing.net.max(0);
    // Pieces swapped off on the way aren't won: "a pawn", not "your knight",
    // when knights are traded and a pawn falls.
    r.won = f.swing.won.clone();
    for lost in &f.swing.lost {
        if let Some(i) = r.won.iter().position(|w| facts::kind_value(*w) == facts::kind_value(*lost)) {
            r.won.remove(i);
        }
    }
    if r.won.is_empty() {
        r.won = f.swing.won.clone();
    }
    r.attackers =
        f.mv.from()
            .and_then(|sq| piece_on(board, sq))
            .into_iter()
            .collect();
    let in_reach = || -> Vec<PieceOn> {
        let reach = after.board().attacks_from(f.mv.to()) & after.board().by_color(me);
        reach
            .into_iter()
            .filter(|&sq| after.board().role_at(sq).is_some_and(|r| r != Role::King))
            .filter(|&sq| ideas::in_danger(after.board(), sq, me))
            .filter_map(|sq| piece_on(board, sq))
            .collect()
    };
    if f.mate_in.is_some() {
        r.kind = ThreatKind::Mate;
        r.targets = king(board, me).into_iter().collect();
    } else if let Some((_, targets)) = fork {
        r.kind = ThreatKind::Fork;
        r.targets = targets
            .iter()
            .filter(|t| t.piece != PieceKind::King)
            .filter_map(|t| {
                t.square
                    .parse::<Square>()
                    .ok()
                    .and_then(|sq| piece_on(board, sq))
            })
            .collect();
        if r.targets.len() < 2 {
            r.kind = ThreatKind::Material;
        }
    } else if f.swing.net >= 1 {
        r.kind = ThreatKind::Material;
        // Where the player's pieces are taken along the line, when they
        // stand there now.
        let mut p = swapped.clone();
        for u in f.line.iter().take(f.swing.plies.max(1)) {
            let Some(m) = parse_uci(&p, u) else { break };
            if p.turn() == !me
                && let Some(victim) = m.capture()
                && board
                    .piece_at(m.to())
                    .is_some_and(|pc| pc.color == me && pc.role == victim)
                && let Some(t) = piece_on(board, m.to())
                && !r.targets.contains(&t)
            {
                r.targets.push(t);
            }
            p.play_unchecked(m);
        }
        // Point at what falls, not at what is only traded.
        if r.targets.iter().any(|t| r.won.contains(&t.piece)) {
            r.targets.retain(|t| r.won.contains(&t.piece));
        }
        if r.targets.is_empty() {
            r.targets = in_reach();
        }
    } else {
        r.kind = ThreatKind::Strong;
        r.targets = in_reach();
    }
}

/// How the player's last move let the threat in: their piece in danger was
/// protected by nothing but the piece that moved, or that piece was in the
/// attacker's way. Read off the board before that move. None when the
/// threat was there already or the opponent's own move made it.
fn opened_by_last_move(history: &[Chess], r: &HintRequest) -> Option<Opened> {
    let [.., before, mid, now] = history else { return None };
    let me = now.turn();
    if before.turn() != me {
        return None;
    }
    // Before the player's move, right after it, and after the reply to it.
    let (old, own, new) = (before.board(), mid.board(), now.board());
    let swapped = now.clone().swap_turn().ok()?;
    let threat = parse_uci(&swapped, r.threat_move.as_deref()?)?;
    let (from, to) = (threat.from()?, threat.to());
    // Only a direct capture of a piece that stood there all along, by a
    // piece that did too.
    if !threat.is_capture() || old.piece_at(to) != new.piece_at(to) || old.piece_at(from) != new.piece_at(from) {
        return None;
    }
    // The squares the player's move left: two when they castled. A piece the
    // opponent took since then isn't one of them.
    let left = old.by_color(me) & !own.by_color(me);
    let piece = |sq: Square| old.role_at(sq).map(PieceKind::from);
    let unguarded = |b: &Board| b.attacks_to(to, me, b.occupied()).is_empty();
    let guards = old.attacks_to(to, me, old.occupied());
    if guards.count() == 1 && (guards & left).any() && unguarded(own) && unguarded(new) {
        return Some(Opened::LeftGuard { piece: piece(guards.first()?)? });
    }
    let reaches = |b: &Board| b.attacks_from(from).contains(to);
    let in_the_way = shakmaty::attacks::between(from, to) & left;
    if !reaches(old) && reaches(own) && reaches(new) && in_the_way.any() {
        return Some(Opened::OpenedLine { piece: piece(in_the_way.first()?)? });
    }
    None
}

fn piece_on(board: &Board, sq: Square) -> Option<PieceOn> {
    Some(PieceOn {
        piece: board.role_at(sq)?.into(),
        square: sq.to_string(),
    })
}

fn king(board: &Board, color: Color) -> Option<PieceOn> {
    piece_on(board, board.king_of(color)?)
}

// ---------- words ----------

/// The hint in fixed plain words: always there, and the fallback when a
/// model's wording fails [`check_hint`].
pub fn template_hint(r: &HintRequest) -> Hint {
    let attacker = r
        .attackers
        .first()
        .map(|a| a.piece.name())
        .unwrap_or("pieces");
    let first_target = r.targets.first().map(|t| t.piece.name());
    let mine = |ts: &[PieceOn]| {
        list(
            ts.iter()
                .map(|t| format!("your {}", t.piece.name()))
                .collect(),
        )
    };
    let (text, deeper) = match r.kind {
        ThreatKind::Nothing => (
            "Nothing's threatened right now. Think about what you want to improve.".to_owned(),
            None,
        ),
        ThreatKind::InCheck => {
            let look = match r.attackers.as_slice() {
                [one] => format!(
                    "Look at your king and their {} that's giving check.",
                    one.piece.name()
                ),
                _ => "Look at your king and the two pieces giving check.".to_owned(),
            };
            (
                "You're in check: your king is under attack, so that comes first.".to_owned(),
                Some(look),
            )
        }
        ThreatKind::Mate => {
            let text = if r.mate_in == Some(1) {
                format!("Careful: they're threatening checkmate next move with their {attacker}.")
            } else {
                "They're building an attack on your king that could end in checkmate.".to_owned()
            };
            (
                text,
                Some(format!(
                    "Look at the squares around your king, and their {attacker}."
                )),
            )
        }
        ThreatKind::Fork => (
            format!(
                "Their {attacker} is looking for a square where it attacks {} at the same time.",
                mine(&r.targets)
            ),
            Some(format!(
                "Look at {}, and the squares their {attacker} could jump to.",
                mine(&r.targets)
            )),
        ),
        ThreatKind::Material => {
            let threat = r.threat_move.as_deref().and_then(|u| {
                let swapped = game::parse_fen(&r.fen)?.swap_turn().ok()?;
                parse_uci(&swapped, u)
            });
            let direct = threat.and_then(|m| {
                let victim = m.capture()?;
                r.targets
                    .iter()
                    .find(|t| t.square == m.to().to_string())
                    .map(|t| (m, victim, t))
            });
            let text = match (direct, first_target) {
                (Some((m, victim, t)), _) => {
                    let pos = game::parse_fen(&r.fen);
                    let sq = t.square.parse::<Square>().ok();
                    let defended = pos.zip(sq).is_some_and(|(p, sq)| {
                        p.board()
                            .attacks_to(sq, p.turn(), p.board().occupied())
                            .any()
                    });
                    let name = t.piece.name();
                    // The player's own last move let it in: say so.
                    let since = match r.opened {
                        Some(Opened::LeftGuard { piece }) if piece == t.piece => {
                            format!("nothing protects it since your other {} moved", piece.name())
                        }
                        Some(Opened::LeftGuard { piece }) => {
                            format!("nothing protects it since your {} moved", piece.name())
                        }
                        _ => "nothing protects it".to_owned(),
                    };
                    let way = match r.opened {
                        Some(Opened::OpenedLine { piece }) => {
                            let other = if piece == t.piece { "other " } else { "" };
                            format!(" now that your {other}{} is out of the way", piece.name())
                        }
                        _ => String::new(),
                    };
                    if facts::value(m.role()) < facts::value(victim) {
                        format!(
                            "Your {name} is in danger: their {attacker} can take it{way}, and your {name} is worth more."
                        )
                    } else if !defended {
                        format!(
                            "Your {name} is in danger: their {attacker} can take it{way}, and {since}."
                        )
                    } else {
                        format!(
                            "Your {name} is in danger: their {attacker} is lined up to take it{way}."
                        )
                    }
                }
                (None, _)
                    if r.won.first().is_some_and(|w| *w == PieceKind::Pawn) && r.won.len() == 1 =>
                {
                    format!("They're lining up to win a pawn with their {attacker}.")
                }
                (None, _) if !r.won.is_empty() => {
                    let biggest = r
                        .won
                        .iter()
                        .max_by_key(|k| facts::kind_value(**k))
                        .expect("not empty");
                    format!(
                        "They're lining up to win your {} with their {attacker}.",
                        biggest.name()
                    )
                }
                (None, Some(t)) => {
                    format!("Their {attacker} is getting ready to go after your {t}.")
                }
                (None, None) => format!("Their {attacker} has a move coming that wins material."),
            };
            let look = if r.targets.is_empty() {
                format!("Look at their {attacker} and what it could reach.")
            } else {
                let mut items: Vec<String> = r
                    .targets
                    .iter()
                    .map(|t| format!("your {}", t.piece.name()))
                    .collect();
                items.push(format!("their {attacker}"));
                format!("Look at {}.", list(items))
            };
            (text, Some(look))
        }
        ThreatKind::Strong => {
            let text = match spoken_idea(r) {
                Some(i) => format!(
                    "Watch out: they want to {}.",
                    i.phrase(false, VerbForm::Base)
                ),
                None => {
                    format!("Their {attacker} has a strong move coming. See where it could go.")
                }
            };
            let look = if r.targets.is_empty() {
                format!("Look at their {attacker} and where it could go.")
            } else {
                let mut items = vec![format!("their {attacker}")];
                items.extend(r.targets.iter().map(|t| format!("your {}", t.piece.name())));
                format!("Look at {}.", list(items))
            };
            (text, Some(look))
        }
    };
    let squares = if deeper.is_some() {
        hint_squares(r)
    } else {
        Vec::new()
    };
    Hint {
        text,
        deeper,
        squares,
        writer: "template".into(),
    }
}

/// The idea of their strong move, when a hint may say it: concrete, with no
/// square, and something they do to the player. A move that stops the player's
/// own chance stays "a strong move", since saying what it stops would hand the
/// player their best move.
///
/// Nor is "win your pawn" said of a move that comes out level.
fn spoken_idea(r: &HintRequest) -> Option<&MoveIdea> {
    let wins = |i: &MoveIdea| matches!(i, MoveIdea::WinPiece { .. });
    r.idea.as_ref().filter(|i| !i.is_vague() && !i.names_square() && !i.is_defensive() && !wins(i))
}

/// The squares the deeper hint marks: the player's pieces in danger and the
/// pieces making the threat, never the square the player's best move goes
/// to.
pub fn hint_squares(r: &HintRequest) -> Vec<String> {
    let landing = avoid_move(r).map(|(pos, m)| landing(&pos, m).to_string());
    let mut out: Vec<String> = Vec::new();
    for p in r.targets.iter().chain(&r.attackers) {
        if Some(&p.square) != landing.as_ref() && !out.contains(&p.square) {
            out.push(p.square.clone());
        }
    }
    out
}

/// The player's best move, in the position it is for.
fn avoid_move(r: &HintRequest) -> Option<(Chess, Move)> {
    let pos = game::parse_fen(&r.fen)?;
    let m = parse_uci(&pos, r.avoid.as_deref()?)?;
    Some((pos, m))
}

/// Where a move puts its piece (the king's square for castling).
fn landing(pos: &Chess, m: Move) -> Square {
    match m.castling_side() {
        Some(side) => side.king_to(pos.turn()),
        None => m.to(),
    }
}

fn list(items: Vec<String>) -> String {
    match items.len() {
        0 => String::new(),
        1 => items[0].clone(),
        2 => format!("{} and {}", items[0], items[1]),
        n => format!("{} and {}", items[..n - 1].join(", "), items[n - 1]),
    }
}

// ---------- language models ----------

/// What a language model is given for a hint.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HintPrompt {
    pub instructions: String,
    pub prompt: String,
    /// The template hint: shown when the model is missing or its wording
    /// fails [`check_hint`]. Its deeper hint and squares are always used.
    pub draft: Hint,
    /// False when there's nothing for a model to add (nothing threatened,
    /// or a check): show the draft.
    pub use_model: bool,
}

const HINT_INSTRUCTIONS: &str = "You are a friendly chess coach. The player is in a game against a bot \
and asked for a hint. In one or two short, plain sentences, tell them what their opponent is trying to do, \
so they can see the danger for themselves. Never tell them which move to play, which piece to move, or where \
to move it: finding the move is their job. Use only the pieces and threats given, and don't add any. \
Talk to the player as \"you\" and call the opponent \"they\".";

/// The instructions and prompt for a model to word the first hint. The
/// prompt holds the opponent's threat and what it comes to, never the
/// player's best move.
pub fn hint_prompt(r: &HintRequest) -> HintPrompt {
    let draft = template_hint(r);
    let level = r
        .player_level
        .map(|l| format!(" The player is rated about {l}; pitch the words for that level."))
        .unwrap_or_default();
    let instructions = format!(
        "{HINT_INSTRUCTIONS}\n\n{}{level}",
        explain::MODEL_PLAIN_RULES
    );
    let attacker = r
        .attackers
        .first()
        .map(|a| a.piece.name())
        .unwrap_or("pieces");
    let mut p = String::from("What the opponent is up to:\n");
    if let Some(w) = &r.threat_words {
        p.push_str(&format!(
            "- If it were their turn now, they would most likely play this: {w}\n"
        ));
    }
    match r.kind {
        ThreatKind::Mate if r.mate_in == Some(1) => p.push_str("- That would be checkmate.\n"),
        ThreatKind::Mate => p.push_str("- It starts an attack that ends in checkmate.\n"),
        ThreatKind::Fork => p.push_str(&format!(
            "- Their {attacker} would then attack {} at the same time, and they would win one of them.\n",
            list(r.targets.iter().map(|t| format!("your {}", t.piece.name())).collect())
        )),
        ThreatKind::Material => {
            if !r.won.is_empty() {
                p.push_str(&format!(
                    "- They would win {}.\n",
                    list(r.won.iter().map(|k| format!("your {}", k.name())).collect())
                ));
            }
            p.push_str(&format!("- In all they would come out {} ahead.\n", explain::material(r.pawns)));
        }
        ThreatKind::Strong => {
            if let Some(i) = spoken_idea(r) {
                p.push_str(&format!("- The idea: it {}.\n", i.phrase(false, VerbForm::Third)));
            }
            p.push_str("- It would leave them clearly better off.\n");
        }
        ThreatKind::InCheck => p.push_str("- The player is in check.\n"),
        ThreatKind::Nothing => p.push_str("- Nothing is threatened right now.\n"),
    }
    match r.opened {
        Some(Opened::LeftGuard { piece }) => p.push_str(&format!(
            "- Your {} was the only piece protecting it, and it has just moved away.\n",
            piece.name()
        )),
        Some(Opened::OpenedLine { piece }) => {
            p.push_str(&format!("- Your {} was in the way until it moved.\n", piece.name()))
        }
        None => {}
    }
    if let Some(c) = r.chance.filter(|_| r.threat_move.is_some()) {
        p.push_str(&format!(
            "- Players at the bot's level would {} play it.\n",
            chance_words(c)
        ));
    }
    if !r.targets.is_empty() {
        p.push_str(&format!(
            "- The player's pieces in danger: {}.\n",
            list(
                r.targets
                    .iter()
                    .map(|t| format!("your {}", t.piece.name()))
                    .collect()
            )
        ));
    }
    let use_model = !matches!(r.kind, ThreatKind::Nothing | ThreatKind::InCheck);
    HintPrompt {
        instructions,
        prompt: p,
        draft,
        use_model,
    }
}

/// Words that give advice about the player's own move.
const ADVICE: [&str; 8] = [
    "best move",
    "you should",
    "the move to play",
    "the right move",
    "winning move",
    "you could play",
    "try moving",
    "your best",
];

/// Problems with a hint's wording. Empty means it can be shown; otherwise
/// show the template hint. Above all, a hint never gives away the player's
/// best move: not in notation (the move, its squares), not in words ("take
/// their bishop with your knight", "castle"), and not as advice ("the best
/// move is..."). Like explanations, it has no notation, numbers, checkmate
/// unless one is threatened, or pieces the threat doesn't involve.
pub fn check_hint(r: &HintRequest, text: &str) -> Vec<String> {
    let mut problems = Vec::new();
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = text
        .split(|c: char| c.is_whitespace() || ",.;:()\"'!?".contains(c))
        .filter(|t| !t.is_empty())
        .collect();
    if text.trim().is_empty() {
        problems.push("empty".into());
    }

    for t in &tokens {
        let b = t.as_bytes();
        let square = b
            .windows(2)
            .any(|w| (b'a'..=b'h').contains(&w[0]) && (b'1'..=b'8').contains(&w[1]));
        if (square && t.len() <= 7) || t.starts_with("O-O") || t.starts_with("0-0") {
            problems.push(format!("chess notation: {t}"));
        }
        if t.chars().any(|c| c.is_ascii_digit()) {
            problems.push(format!("a number: {t}"));
        }
    }
    for sym in ["?!", "!?", "??", "!!", "%", "#"] {
        if text.contains(sym) {
            problems.push(format!("symbol: {sym}"));
        }
    }

    if let Some((pos, m)) = avoid_move(r) {
        let uci = UciMove::from_standard(m).to_string();
        let san = SanPlus::from_move(pos.clone(), m).to_string();
        let bare = san.trim_end_matches(['+', '#']);
        if lower.contains(&uci)
            || tokens
                .iter()
                .any(|t| t.trim_end_matches(['+', '#']) == bare)
        {
            problems.push("names the move to play".into());
        }
        let you = pos.turn();
        let mut phrases: Vec<String> = [Form::Infinitive, Form::Gerund]
            .iter()
            .map(|&f| words::describe_move(&pos, m, you, None, f))
            .collect();
        let narrated = words::describe_move(&pos, m, you, None, Form::Narrate);
        phrases.push(
            narrated
                .trim_start_matches("You ")
                .split('.')
                .next()
                .unwrap_or("")
                .to_owned(),
        );
        for phrase in phrases {
            let phrase = phrase.split(',').next().unwrap_or("").trim().to_lowercase();
            if !phrase.is_empty() && contains_words(&lower, &phrase) {
                problems.push(format!("gives away the move to play: \"{phrase}\""));
            }
        }
        if m.is_castle() && lower.contains("castl") {
            problems.push("gives away the move to play: castling".into());
        }
    }
    for advice in ADVICE {
        if lower.contains(advice) {
            problems.push(format!("advice on what to play: \"{advice}\""));
        }
    }

    let mate_known =
        r.kind == ThreatKind::Mate || matches!(spoken_idea(r), Some(MoveIdea::ThreatenMate { .. }));
    if !mate_known
        && lower.split(|c: char| !c.is_alphabetic()).any(|w| {
            matches!(
                w,
                "checkmate" | "checkmates" | "mate" | "mates" | "checkmating"
            )
        })
    {
        problems.push("talks about checkmate, but none is threatened".into());
    }

    let involved = involved_pieces(r);
    for kind in [
        PieceKind::Pawn,
        PieceKind::Knight,
        PieceKind::Bishop,
        PieceKind::Rook,
        PieceKind::Queen,
    ] {
        let name = kind.name();
        let named = lower
            .split(|c: char| !c.is_alphabetic())
            .any(|w| w == name || w.strip_suffix('s') == Some(name));
        if named && !involved.contains(&kind) {
            problems.push(format!("names a {name}, which the threat doesn't involve"));
        }
    }
    problems
}

/// `phrase` appears in `text` as whole words.
fn contains_words(text: &str, phrase: &str) -> bool {
    text.match_indices(phrase).any(|(i, _)| {
        let before = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric());
        let after = text[i + phrase.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric());
        before && after
    })
}

/// The pieces the hint may name: the king, the pieces making the threat or
/// in danger, the pieces moved or taken by the threat move, and those its
/// idea names.
fn involved_pieces(r: &HintRequest) -> Vec<PieceKind> {
    let mut out = vec![PieceKind::King];
    let mut add = |k: PieceKind| {
        if !out.contains(&k) {
            out.push(k);
        }
    };
    r.attackers
        .iter()
        .chain(&r.targets)
        .for_each(|p| add(p.piece));
    r.won.iter().for_each(|k| add(*k));
    r.opened.iter().for_each(|o| add(o.piece()));
    if let Some(i) = &r.idea {
        i.pieces().into_iter().for_each(&mut add);
        if matches!(i, MoveIdea::PushFreePawn | MoveIdea::Promote { .. }) {
            add(PieceKind::Queen);
        }
        if matches!(i, MoveIdea::Center) {
            add(PieceKind::Pawn);
        }
    }
    let threat = r.threat_move.as_deref().and_then(|u| {
        let swapped = game::parse_fen(&r.fen)?.swap_turn().ok()?;
        parse_uci(&swapped, u)
    });
    if let Some(m) = threat {
        add(m.role().into());
        if let Some(c) = m.capture() {
            add(c.into());
        }
    }
    // "two pawns ahead", "a rook's worth".
    explain::material_names(r.pawns).into_iter().for_each(&mut add);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Analysis, EngineLine};
    use shakmaty::san::San;

    /// A tiny engine for tests: every move, every reply, then the best
    /// capture (or a checkmate in one), scored by material. Enough to see a
    /// piece left hanging, a fork landing and a checkmate in one.
    struct Material;

    fn balance(pos: &Chess, side: Color) -> i32 {
        facts::material(pos, side) - facts::material(pos, !side)
    }

    const MATE: i32 = 10_000;

    /// Score for the side to move, and the moves that get there.
    fn search(pos: &Chess, depth: u32) -> (i32, Vec<Move>) {
        let moves = pos.legal_moves();
        if moves.is_empty() {
            return (if pos.is_check() { -MATE } else { 0 }, Vec::new());
        }
        let me = pos.turn();
        if depth == 0 {
            // Stand pat, or the best capture that isn't taken back for
            // more, or a checkmate.
            let mut best = (balance(pos, me) * 100, Vec::new());
            for &m in &moves {
                let mut p = pos.clone();
                p.play_unchecked(m);
                let score = if p.is_check() && p.is_checkmate() {
                    MATE
                } else if let Some(victim) = m.capture() {
                    let lost = if p
                        .board()
                        .attacks_to(m.to(), !me, p.board().occupied())
                        .any()
                    {
                        facts::value(m.role())
                    } else {
                        0
                    };
                    (balance(pos, me) + (facts::value(victim) - lost).max(0)) * 100
                } else {
                    continue;
                };
                if score > best.0 {
                    best = (score, vec![m]);
                }
            }
            return best;
        }
        let mut best = (i32::MIN, Vec::new());
        for &m in &moves {
            let mut p = pos.clone();
            p.play_unchecked(m);
            let (s, pv) = search(&p, depth - 1);
            if -s > best.0 {
                let mut line = vec![m];
                line.extend(pv);
                best = (-s, line);
            }
        }
        best
    }

    impl Engine for Material {
        fn name(&self) -> String {
            "material".into()
        }
        fn analyse(
            &mut self,
            fen: &str,
            _: &SearchLimits,
            multipv: u32,
        ) -> Result<Analysis, EngineError> {
            let pos = game::parse_fen(fen).ok_or_else(|| EngineError::BadPosition(fen.into()))?;
            let mut lines: Vec<(i32, Vec<Move>)> = pos
                .legal_moves()
                .into_iter()
                .map(|m| {
                    let mut p = pos.clone();
                    p.play_unchecked(m);
                    let (s, pv) = search(&p, 1);
                    let mut line = vec![m];
                    line.extend(pv);
                    (-s, line)
                })
                .collect();
            lines.sort_by_key(|(s, _)| -s);
            Ok(Analysis {
                lines: lines
                    .into_iter()
                    .take(multipv.max(1) as usize)
                    .enumerate()
                    .map(|(i, (s, pv))| EngineLine {
                        rank: i as u32 + 1,
                        depth: 3,
                        score: if s >= MATE / 2 {
                            Score::Mate(1)
                        } else if s <= -MATE / 2 {
                            Score::Mate(-1)
                        } else {
                            Score::Cp(s)
                        },
                        pv: pv
                            .iter()
                            .map(|m| UciMove::from_standard(*m).to_string())
                            .collect(),
                        wdl: None,
                    })
                    .collect(),
            })
        }
    }

    fn history(sans: &[&str]) -> Vec<Chess> {
        let mut h = vec![Chess::default()];
        for s in sans {
            let pos = h.last().unwrap().clone();
            let m = s
                .parse::<San>()
                .unwrap()
                .to_move(&pos)
                .unwrap_or_else(|e| panic!("{s}: {e}"));
            let mut next = pos;
            next.play_unchecked(m);
            h.push(next);
        }
        h
    }

    fn from_fen(fen: &str) -> Vec<Chess> {
        vec![game::parse_fen(fen).unwrap()]
    }

    fn model() -> HumanModel {
        crate::maia::tests::test_model(&[1100]).unwrap_or_default()
    }

    fn ask(history: &[Chess], model: &HumanModel) -> (HintRequest, Hint) {
        let r = hint_request(
            history,
            800,
            Some(750),
            &mut Material,
            model,
            &HintOptions::default(),
        )
        .unwrap();
        let h = template_hint(&r);
        let problems = check_hint(&r, &h.text);
        assert!(problems.is_empty(), "{}: {problems:?}", h.text);
        if let Some(d) = &h.deeper {
            assert!(check_hint(&r, d).is_empty(), "{d}: {:?}", check_hint(&r, d));
        }
        // The prompt's lines pass too, so a model repeating them passes.
        let prompt = hint_prompt(&r);
        for line in prompt.prompt.lines().skip(1) {
            let line = line.trim_start_matches("- ");
            assert!(
                check_hint(&r, line).is_empty(),
                "{line}: {:?}",
                check_hint(&r, line)
            );
        }
        assert!(
            !prompt.prompt.contains(r.avoid.as_deref().unwrap_or("-")),
            "{}",
            prompt.prompt
        );
        let landing = avoid_move(&r).map(|(p, m)| landing(&p, m).to_string());
        assert!(
            landing.is_none_or(|l| !h.squares.contains(&l)),
            "{:?} {:?}",
            h.squares,
            r.avoid
        );
        println!("{:?}: {} / {:?} {:?}", r.kind, h.text, h.deeper, h.squares);
        (r, h)
    }

    #[test]
    fn a_loose_piece_is_the_threat() {
        // 1.e4 e5 2.Nf3 Nc6 3.Bb5 a6: the bishop on b5 is attacked by a pawn.
        let h = history(&["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
        for model in [HumanModel::new(), model()] {
            let (r, hint) = ask(&h, &model);
            assert_eq!(r.kind, ThreatKind::Material, "{r:?}");
            assert_eq!(
                r.targets,
                vec![PieceOn {
                    piece: PieceKind::Bishop,
                    square: "b5".into()
                }]
            );
            assert_eq!(r.attackers[0].square, "a6");
            assert_eq!(
                hint.text,
                "Your bishop is in danger: their pawn can take it, and your bishop is worth more."
            );
            assert_eq!(
                hint.deeper.as_deref(),
                Some("Look at your bishop and their pawn.")
            );
            assert!(hint.squares.contains(&"b5".to_owned()));
        }
    }

    /// [`Material`], but the shallow look sees a ghost: `line` stops halfway
    /// through a trade, so it seems to win something. The deeper look
    /// doesn't see it.
    struct Ghost {
        line: Vec<&'static str>,
        deep_looks: u32,
    }

    impl Engine for Ghost {
        fn name(&self) -> String {
            "ghost".into()
        }
        fn analyse(&mut self, fen: &str, limits: &SearchLimits, multipv: u32) -> Result<Analysis, EngineError> {
            let mut real = Material.analyse(fen, limits, multipv)?;
            if *limits == HintOptions::default().confirm {
                self.deep_looks += 1;
                return Ok(real);
            }
            let line = |from: usize, cp: i32| EngineLine {
                rank: 1,
                depth: 10,
                score: Score::Cp(cp),
                pv: self.line[from..].iter().map(|u| (*u).to_owned()).collect(),
                wdl: None,
            };
            let pos = game::parse_fen(fen).unwrap();
            // The bot's choices, the ghost first, or the answer to it.
            if multipv > 1 {
                real.lines.insert(0, line(0, 100));
            } else if parse_uci(&pos, self.line[1]).is_some() && pos.board().piece_at(Square::F6).is_some() {
                real.lines = vec![line(1, -100)];
            }
            Ok(real)
        }
    }

    #[test]
    fn a_threat_that_a_deeper_look_does_not_see_is_dropped() {
        // ...Nf6 and ...Nxe4 looks like a pawn won, but the knight on c3
        // takes back. Nothing else is threatened.
        let h = history(&["e4", "e5", "Nf3", "Nc6", "Nc3", "d6"]);
        let ghost = || Ghost { line: vec!["g8f6", "a2a3", "f6e4"], deep_looks: 0 };
        let hint = |h: &[Chess], e: &mut Ghost, o: &HintOptions| hint_request(h, 800, None, e, &HumanModel::new(), o).unwrap();
        // Looking again no harder than the first time, the ghost is a warning.
        let same = HintOptions { confirm: HintOptions::default().limits, ..Default::default() };
        let r = hint(&h, &mut ghost(), &same);
        assert_eq!((r.kind, r.threat_move.as_deref()), (ThreatKind::Material, Some("g8f6")));
        let mut e = ghost();
        let r = hint(&h, &mut e, &HintOptions::default());
        assert_eq!(r.kind, ThreatKind::Nothing, "{r:?}");
        assert_eq!(e.deep_looks, 2, "the position and the ghost, no more");
        assert!(template_hint(&r).text.starts_with("Nothing's threatened"));

        // With a real threat behind the ghost, that is what the hint says.
        let h = history(&["e4", "e5", "Nc3", "Nc6", "Bb5", "a6"]);
        let r = hint(&h, &mut ghost(), &HintOptions::default());
        assert_eq!((r.kind, r.threat_move.as_deref()), (ThreatKind::Material, Some("a6b5")), "{r:?}");
    }

    #[test]
    fn taking_something_and_being_checkmated_for_it_is_no_threat() {
        // Black's queen can take the rook on h2, and Qe6 is checkmate.
        let h = from_fen("5b1r/5Q2/8/3Bk1pp/5N2/1PP1B1qP/7R/3R1K2 w - - 2 30");
        let (r, _) = ask(&h, &HumanModel::new());
        assert_ne!(r.threat_move.as_deref(), Some("g3h2"), "{r:?}");
    }

    fn found(fen: &str, uci: &str, net: i32, gain: i32) -> Found {
        let pos = game::parse_fen(fen).unwrap();
        let swing = facts::Swing { net, ..Default::default() };
        let mv = parse_uci(&pos, uci).unwrap();
        Found { mv, chance: 0.5, line: Vec::new(), mate_in: None, swing, rise: 0.05, gain, hunted: false }
    }

    #[test]
    fn what_holds_up_on_the_deeper_look() {
        let opts = HintOptions::default();
        let (even, won) = (Score::Cp(30), Score::Cp(700));
        // The king takes a loose pawn. In an even game the engine has to
        // agree that it's worth having; in a decided one the score hardly
        // moves, and the pawn is gone all the same.
        let pawn = |gain| found("8/p3b3/8/1K6/8/1PPk4/8/r7 b - - 0 1", "d3c3", 1, gain);
        assert!(pawn(80).holds(even, &opts) && !pawn(10).holds(even, &opts));
        assert!(pawn(10).holds(won, &opts) && !pawn(-200).holds(won, &opts));
        // So is a new queen.
        assert!(found("8/7P/8/8/8/3P4/PP4k1/2K5 w - - 0 1", "h7h8q", 8, 0).holds(won, &opts));
        // A win further on always needs the engine's word, and more of it
        // the more it claims to win.
        let later = |net, gain| found("4k3/8/2n5/8/8/8/3P4/4K3 b - - 0 1", "c6b4", net, gain);
        assert!(!later(1, 10).holds(even, &opts) && !later(1, 10).holds(won, &opts));
        assert!(later(1, 70).holds(even, &opts) && !later(9, 70).holds(even, &opts));
        // Level in pieces but a pawn better off: a strong move, when it
        // takes something. Queens coming off isn't one, nor is a piece
        // getting away from the player's best move.
        let trade = |gain| found("4k3/8/2n5/4N3/8/8/8/4K3 b - - 0 1", "c6e5", 0, gain);
        assert!(trade(150).holds(even, &opts) && !trade(60).holds(even, &opts));
        assert!(!Found { hunted: true, ..trade(150) }.holds(even, &opts));
        assert!(!found("4k3/8/2q5/8/4Q3/8/8/4K3 b - - 0 1", "c6e4", 0, 150).holds(even, &opts));
        // Putting off a checkmate isn't winning a queen's worth.
        assert_eq!(capped(Score::Mate(-4)), capped(Score::Cp(-1600)));
    }

    #[test]
    fn a_pawn_about_to_queen_is_a_threat_even_when_the_game_is_decided() {
        let (r, _) = ask(&from_fen("8/7P/8/8/8/3P4/PP4k1/2K5 b - - 0 1"), &HumanModel::new());
        assert!(r.threat_move.as_deref().is_some_and(|m| m.starts_with("h7h8")), "{r:?}");
    }

    #[test]
    fn a_checkmate_is_never_crowded_out() {
        // Five likelier threats, none of them real, and then a checkmate in
        // one that hardly anyone at the bot's level would see.
        let pos = game::parse_fen("6k1/5ppp/8/8/8/8/5PPP/R5K1 b - - 0 1").unwrap();
        let swapped = pos.clone().swap_turn().unwrap();
        let of = |uci: &str, chance, mate_in| {
            let mv = parse_uci(&swapped, uci).unwrap();
            let swing = facts::Swing { net: 1, ..Default::default() };
            Found { mv, chance, line: vec![uci.into()], mate_in, swing, rise: 0.0, gain: 60, hunted: false }
        };
        let mut threats: Vec<Found> = ["a1a2", "a1a3", "a1a4", "a1a5", "a1a6"].iter().map(|u| of(u, 0.2, None)).collect();
        threats.push(of("a1a8", 0.0, Some(1)));
        let opts = HintOptions::default();
        let f = confirm(&pos, &swapped, threats, &mut Material, &opts).unwrap().unwrap();
        assert_eq!(f.mate_in, Some(1));
    }

    #[test]
    fn a_strong_move_that_wins_nothing_does_not_claim_to() {
        // 1.e4 e5 2.Nf3 d5: Black's pawn can take on e4, and White takes one
        // back on e5.
        let h = history(&["e4", "e5", "Nf3", "d5"]);
        let (mut r, _) = ask(&h, &HumanModel::new());
        r.kind = ThreatKind::Strong;
        r.threat_move = Some("d5e4".into());
        r.attackers = vec![PieceOn { piece: PieceKind::Pawn, square: "d5".into() }];
        r.idea = Some(MoveIdea::WinPiece { piece: PieceKind::Pawn, with: PieceKind::Pawn });
        assert_eq!(template_hint(&r).text, "Their pawn has a strong move coming. See where it could go.");
        assert!(!hint_prompt(&r).prompt.contains("The idea"));
    }

    #[test]
    fn a_threat_the_players_own_last_move_let_in() {
        // Black's bishop left c8, where it guarded b7, and White castled:
        // the queen can take the pawn. The engine's long line wins pawns
        // back, which used to hide the threat.
        let h = [
            "r1bq2kr/ppp3pp/8/3pN3/1Q1Pn3/8/PP3PPP/RN2K2R b KQ - 0 12",
            "r2q2kr/ppp3pp/8/3pNb2/1Q1Pn3/8/PP3PPP/RN2K2R w KQ - 1 13",
            "r2q2kr/ppp3pp/8/3pNb2/1Q1Pn3/8/PP3PPP/RN3RK1 b - - 2 13",
        ]
        .map(|f| game::parse_fen(f).unwrap());
        let b7 = PieceOn { piece: PieceKind::Pawn, square: "b7".into() };
        for model in [HumanModel::new(), model()] {
            let (r, hint) = ask(&h, &model);
            assert_eq!(r.kind, ThreatKind::Material, "{r:?}");
            assert_eq!(r.targets, vec![b7.clone()]);
            assert_eq!(r.opened, Some(Opened::LeftGuard { piece: PieceKind::Bishop }));
            assert_eq!(
                hint.text,
                "Your pawn is in danger: their queen can take it, and nothing protects it since your bishop moved."
            );
            assert!(hint_prompt(&r).prompt.contains("Your bishop was the only piece protecting it"));
        }
        // Without the move before, the threat is the same and nothing is
        // said of a last move.
        let (r, hint) = ask(&h[2..], &HumanModel::new());
        assert_eq!(r.opened, None);
        assert!(hint.text.ends_with("and nothing protects it."), "{}", hint.text);
    }

    #[test]
    fn a_line_the_players_own_last_move_opened() {
        // White's knight left c3, between the bishop on b4 and the rook on
        // e1, and Black pushed a pawn.
        let h = [
            "5k2/7p/8/8/1b6/2N5/8/4R1K1 w - - 0 30",
            "5k2/7p/8/8/Nb6/8/8/4R1K1 b - - 1 30",
            "5k2/8/8/7p/Nb6/8/8/4R1K1 w - - 0 31",
        ]
        .map(|f| game::parse_fen(f).unwrap());
        let (r, hint) = ask(&h, &HumanModel::new());
        assert_eq!(r.opened, Some(Opened::OpenedLine { piece: PieceKind::Knight }));
        assert_eq!(
            hint.text,
            "Your rook is in danger: their bishop can take it now that your knight is out of the way, and your rook is worth more."
        );
    }

    #[test]
    fn a_guard_that_was_taken_did_not_move_away() {
        // White moves the other knight, and Black takes the one on c3 that
        // guarded e4: it was captured, it didn't move away.
        let h = [
            "6k1/5ppp/5n2/N7/1b2P3/2N5/5PPP/6K1 w - - 0 30",
            "6k1/1N3ppp/5n2/8/1b2P3/2N5/5PPP/6K1 b - - 1 30",
            "6k1/1N3ppp/5n2/8/4P3/2b5/5PPP/6K1 w - - 0 31",
        ]
        .map(|f| game::parse_fen(f).unwrap());
        let (r, hint) = ask(&h, &HumanModel::new());
        assert_eq!(r.targets, vec![PieceOn { piece: PieceKind::Pawn, square: "e4".into() }]);
        assert_eq!(r.opened, None);
        assert!(hint.text.ends_with("and nothing protects it."), "{}", hint.text);
    }

    #[test]
    fn a_hint_never_says_what_the_player_could_do() {
        // From a real game: White's knight forks from f4 next move, and what
        // Black would do with a free move is stop it. That is not a threat
        // to describe, it is the move to find.
        let pos = game::parse_fen("5rk1/pp3ppp/1b2r3/2p5/1PPp4/P2P2Nq/5PN1/R2QR1K1 w - - 0 25").unwrap();
        let (mut r, _) = ask(std::slice::from_ref(&pos), &HumanModel::new());
        r.kind = ThreatKind::Strong;
        r.attackers = vec![PieceOn { piece: PieceKind::Rook, square: "e6".into() }];
        for idea in [
            MoveIdea::StopFork { with: PieceKind::Knight, first: PieceKind::Queen, second: PieceKind::Rook },
            MoveIdea::StopMate,
            MoveIdea::BlockPawn { with: PieceKind::Rook },
            MoveIdea::AvoidChecks,
        ] {
            r.idea = Some(idea);
            assert_eq!(template_hint(&r).text, "Their rook has a strong move coming. See where it could go.");
            assert!(!hint_prompt(&r).prompt.contains("The idea"), "{}", hint_prompt(&r).prompt);
        }
        // What they do to the player is said, and passes the check.
        r.idea = Some(MoveIdea::ThreatenMate { with: PieceKind::Queen });
        let text = template_hint(&r).text;
        assert_eq!(text, "Watch out: they want to threaten checkmate next move with their queen.");
        assert!(check_hint(&r, &text).is_empty(), "{:?}", check_hint(&r, &text));
    }

    #[test]
    fn pieces_traded_on_the_way_are_not_the_threat() {
        // Knights come off and a pawn falls: a pawn is what they win.
        let swing = facts::Swing {
            net: 1,
            lost: vec![PieceKind::Knight],
            won: vec![PieceKind::Knight, PieceKind::Pawn],
            plies: 3,
        };
        let pos = game::parse_fen("r1bqkbnr/pppp1ppp/2n5/4p3/4P3/5N2/PPPP1PPP/RNBQKB1R b KQkq - 1 2").unwrap();
        let swapped = pos.clone().swap_turn().unwrap();
        let mv = parse_uci(&swapped, "f3e5").unwrap();
        let (mut r, _) = ask(std::slice::from_ref(&pos), &HumanModel::new());
        let line = vec!["f3e5".to_owned(), "c6e5".to_owned()];
        describe(&mut r, &pos, &swapped, Found { mv, chance: 0.5, line, mate_in: None, swing, rise: 0.1, gain: 100, hunted: false });
        assert_eq!(r.won, vec![PieceKind::Pawn]);
        assert_eq!(r.targets, vec![PieceOn { piece: PieceKind::Pawn, square: "e5".into() }]);
    }

    #[test]
    fn a_checkmate_threat() {
        // 1.e4 e5 2.Bc4 Nc6 3.Qh5, Black to move: Qxf7 is checkmate.
        let h = history(&["e4", "e5", "Bc4", "Nc6", "Qh5"]);
        let (r, hint) = ask(&h, &model());
        assert_eq!(r.kind, ThreatKind::Mate, "{r:?}");
        assert_eq!(r.mate_in, Some(1));
        assert_eq!(
            hint.text,
            "Careful: they're threatening checkmate next move with their queen."
        );
        assert!(
            hint.squares.contains(&"e8".to_owned()),
            "{:?}",
            hint.squares
        );
        assert!(
            hint.squares.contains(&"h5".to_owned()),
            "{:?}",
            hint.squares
        );
        // The best defence (Qe7, Qf6 or g6) never shows: no square of it.
        assert!(check_hint(&r, "Look at your king.").is_empty());
    }

    #[test]
    fn a_fork_threat() {
        // White's knight on e5 could jump to f7, hitting the queen on d8
        // and the rook on h8.
        let h = from_fen("1k1q3r/ppp3pp/8/4N3/8/8/PPP1PPPP/R3K2R b KQ - 0 12");
        for model in [HumanModel::new(), model()] {
            let (r, hint) = ask(&h, &model);
            assert_eq!(r.kind, ThreatKind::Fork, "{r:?}");
            assert_eq!(
                hint.text,
                "Their knight is looking for a square where it attacks your queen and your rook at the same time."
            );
            assert_eq!(
                hint.squares,
                vec!["d8".to_owned(), "h8".to_owned(), "e5".to_owned()]
            );
        }
    }

    #[test]
    fn every_hint_in_a_game_passes_the_checker() {
        // Each position of a real game, for the side to move: whatever the
        // threat, the template's words pass and the squares are safe (see
        // `ask`).
        let pgn = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../samples/club-game.pgn"
        ))
        .unwrap();
        let game = crate::Game::from_pgn(&pgn).unwrap();
        let positions = game.positions();
        let model = model();
        let mut kinds = Vec::new();
        for i in 1..positions.len().min(40) {
            let (r, _) = ask(&positions[..=i], &model);
            kinds.push(r.kind);
        }
        assert!(kinds.contains(&ThreatKind::Nothing), "{kinds:?}");
        assert!(kinds.iter().any(|k| *k != ThreatKind::Nothing), "{kinds:?}");
    }

    #[test]
    fn nothing_threatened_and_in_check() {
        let start = vec![Chess::default()];
        let (r, hint) = ask(&start, &model());
        assert_eq!(r.kind, ThreatKind::Nothing, "{r:?}");
        assert_eq!(
            hint.text,
            "Nothing's threatened right now. Think about what you want to improve."
        );
        assert_eq!(hint.deeper, None);
        assert!(hint.squares.is_empty());
        assert!(!hint_prompt(&r).use_model);

        // 1.e4 d5 2.Bb5+: Black is in check.
        let h = history(&["e4", "d5", "Bb5+"]);
        let (r, hint) = ask(&h, &model());
        assert_eq!(r.kind, ThreatKind::InCheck);
        assert_eq!(
            hint.text,
            "You're in check: your king is under attack, so that comes first."
        );
        assert_eq!(
            hint.deeper.as_deref(),
            Some("Look at your king and their bishop that's giving check.")
        );
        assert!(hint.squares.contains(&"e8".to_owned()));
    }

    #[test]
    fn the_checker_never_lets_the_move_through() {
        // The bishop on b5 is attacked; the engine's move for White moves it.
        let h = history(&["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
        let (r, _) = ask(&h, &HumanModel::new());
        let (pos, m) = avoid_move(&r).expect("a best move");
        let san = SanPlus::from_move(pos.clone(), m).to_string();
        let to = m.to().to_string();
        let words = words::describe_move(&pos, m, pos.turn(), None, Form::Infinitive);
        for bad in [
            format!("Play {san}."),
            format!("Your bishop should go to {to}."),
            format!("Try {}.", UciMove::from_standard(m)),
            format!("You could {words}."),
            "The best move saves your bishop.".to_owned(),
            "You should look after your bishop.".to_owned(),
            "They're threatening checkmate.".to_owned(),
            "Their queen wants your bishop.".to_owned(),
            "They want 2 of your pieces.".to_owned(),
        ] {
            assert!(!check_hint(&r, &bad).is_empty(), "let through: {bad}");
        }
        for good in [
            "Their pawn is after your bishop.",
            "Your bishop is under attack from a pawn, and it's worth more.",
        ] {
            assert!(
                check_hint(&r, good).is_empty(),
                "{good}: {:?}",
                check_hint(&r, good)
            );
        }

        // Castling as the best move is never named in words either.
        let mut castle = r.clone();
        castle.fen = "r1bqkbnr/pppp1ppp/2n5/4p3/2B1P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 4 4".into();
        castle.avoid = Some("e1g1".into());
        assert!(!check_hint(&castle, "Castle and get your king safe.").is_empty());
        assert!(!check_hint(&castle, "Think about castling.").is_empty());
        assert!(!hint_squares(&castle).contains(&"g1".to_owned()));
    }

    #[test]
    fn the_deeper_hint_never_marks_the_best_moves_square() {
        // White's bishop on b5 is attacked by the pawn on a6, and the best
        // move takes the knight on c6: the knight's square isn't marked
        // even when it is in the threat.
        let r = HintRequest {
            schema_version: HINT_SCHEMA_VERSION,
            fen: "r1bqkbnr/1ppp1ppp/p1n5/1B2p3/4P3/5N2/PPPP1PPP/RNBQK2R w KQkq - 0 4".into(),
            player: Side::White,
            player_level: None,
            bot_level: 800,
            kind: ThreatKind::Material,
            threat_move: Some("a6b5".into()),
            threat_line: vec!["a6b5".into()],
            threat_words: None,
            chance: Some(0.9),
            idea: None,
            mate_in: None,
            pawns: 3,
            won: vec![PieceKind::Bishop],
            attackers: vec![
                PieceOn {
                    piece: PieceKind::Pawn,
                    square: "a6".into(),
                },
                PieceOn {
                    piece: PieceKind::Knight,
                    square: "c6".into(),
                },
            ],
            targets: vec![PieceOn {
                piece: PieceKind::Bishop,
                square: "b5".into(),
            }],
            opened: None,
            avoid: Some("b5c6".into()),
        };
        assert_eq!(hint_squares(&r), vec!["b5".to_owned(), "a6".to_owned()]);
    }

    #[test]
    fn requests_round_trip_as_json() {
        let h = history(&["e4", "e5", "Nf3", "Nc6", "Bb5", "a6"]);
        let (r, _) = ask(&h, &HumanModel::new());
        let back: HintRequest = serde_json::from_str(&serde_json::to_string(&r).unwrap()).unwrap();
        assert_eq!(back, r);
    }
}
