//! The bot to play against: a person at a level, mistakes included.
//!
//! Sampling a Maia network plays like a person at the network's level, but
//! the lowest network is 1100 (Lichess), which beats a beginner without
//! giving them much to learn from, and making it "more random" below that
//! mostly adds moves nobody would play. [`HumanBot`] works the other way
//! round:
//!
//! 1. **Only moves a person would play.** The candidates are the moves the
//!    Maia network gives a real chance (see [`BotOptions`]). Everything the
//!    bot plays comes from them, except when none of them is sound and it
//!    isn't time for a slip: then it plays the engine's move, as a player
//!    who sees the one move that holds.
//! 2. **Slips at the rate real players make them.** Stockfish scores each
//!    candidate. Moves that throw away a lot (Lichess's mistake and blunder:
//!    0.2 and 0.3 of winning chances on its -1 to 1 scale) are left out of
//!    normal play and played only as a slip, at the rates measured from
//!    Lichess games at the bot's level ([`measured_rates`], docs/BOT.md).
//!    When the player has just blundered, the bot misses the chance as often
//!    as real players at its level do.
//! 3. **Slips that teach.** With [`Teaching`] set, slips whose punishment is
//!    the kind of chance the player is working on (a fork in the tactics
//!    unit, a hanging piece for blunder checking) are preferred.
//! 4. **Kept just above the player.** [`challenge_level`] puts the bot where
//!    the player scores a bit under half, nudged by recent results against
//!    it, and eases off after a run of losses.
//! 5. **Stronger than Maia, still human.** Above Maia's top network (1900)
//!    the candidates still come from the 1900 network, it searches deeper,
//!    and its slips follow strong players' rates. From 2150 it also leans
//!    towards the candidates the engine likes, more the higher its level
//!    ([`strong_tilt`]), with the engine's choice always among them at a
//!    small share. Up to [`BOT_HIGHEST`].

use serde::{Deserialize, Serialize};
use shakmaty::uci::UciMove;
use shakmaty::{Chess, Move, Position, san::San};

use crate::engine::{Analysis, Engine, EngineError, Score, SearchLimits};
use crate::facts::{Concept, MoveContext, Phase, concept, find_facts, parse_uci, phase};
use crate::game::fen;
use crate::human::HumanModel;
use crate::lesson::Topic;
use crate::profile::{GameEvidence, MAIA_HIGHEST, Standing, SkillSummary, expected_score};
use crate::report::Focus;

/// The human-like bot's highest level. Above it the app's bot is Stockfish
/// (see [`crate::profile::bot_for`]).
pub const BOT_HIGHEST: u16 = 2600;

/// Lichess's thresholds on its winning-chances scale (-1 to 1): a move that
/// loses this much is an inaccuracy, a mistake, a blunder.
pub const INACCURACY: f32 = 0.1;
pub const MISTAKE: f32 = 0.2;
pub const BLUNDER: f32 = 0.3;

/// How often real players at a level go wrong. Rates are per move; `miss`
/// is per chance (the opponent's last move was a blunder).
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MistakeRates {
    /// Moves that lose at least [`BLUNDER`] of winning chances.
    pub blunder: f32,
    /// Moves that lose [`MISTAKE`] to [`BLUNDER`].
    pub mistake: f32,
    /// After the opponent blunders: replies that take less than half of
    /// what was given.
    pub miss: f32,
}

/// Measured on Lichess rated games, November 2026 (the first 300 MB of the
/// month's file: 921,677 games, 90,847 with Lichess's engine evaluations).
/// Rapid and classical games (8 minutes or longer, counting 40 moves of
/// increment), both players within 200 points, evaluated games only, by the
/// mover's rating. Centre of each 200-point band, then blunder, mistake and
/// miss rate. The rows from 2100 come from the same month's first 17.5
/// million games, streamed for players of 1800 and up (2700 rests on only
/// 127 players' games). See docs/BOT.md for the method and the blitz numbers.
pub const MEASURED: [(u16, f32, f32, f32); 12] = [
    (500, 0.127, 0.039, 0.49),
    (700, 0.125, 0.041, 0.45),
    (900, 0.109, 0.039, 0.42),
    (1100, 0.094, 0.039, 0.38),
    (1300, 0.085, 0.039, 0.36),
    (1500, 0.077, 0.037, 0.35),
    (1700, 0.068, 0.035, 0.33),
    (1900, 0.062, 0.034, 0.32),
    (2100, 0.051, 0.031, 0.29),
    (2300, 0.041, 0.027, 0.26),
    (2500, 0.032, 0.021, 0.23),
    (2700, 0.022, 0.020, 0.22),
];

/// Real players' rates at `level`, interpolated between the measured bands
/// and held flat outside them.
pub fn measured_rates(level: u16) -> MistakeRates {
    let at = |i: usize| MistakeRates { blunder: MEASURED[i].1, mistake: MEASURED[i].2, miss: MEASURED[i].3 };
    if level <= MEASURED[0].0 {
        return at(0);
    }
    for i in 0..MEASURED.len() - 1 {
        let (r0, r1) = (MEASURED[i].0, MEASURED[i + 1].0);
        if level <= r1 {
            let f = f32::from(level - r0) / f32::from(r1 - r0);
            let (a, b) = (at(i), at(i + 1));
            return MistakeRates {
                blunder: a.blunder + (b.blunder - a.blunder) * f,
                mistake: a.mistake + (b.mistake - a.mistake) * f,
                miss: a.miss + (b.miss - a.miss) * f,
            };
        }
    }
    at(MEASURED.len() - 1)
}

/// What the bot asks of the engine and of Maia.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotOptions {
    /// Search depth for scoring the candidates.
    pub depth: u32,
    /// At most this many candidate moves.
    pub max_candidates: usize,
    /// A move needs at least this share of Maia's choice to be a candidate
    /// (the most likely move always is).
    pub min_share: f32,
    /// Stop adding candidates once they cover this much of Maia's choice.
    pub coverage: f32,
}

impl Default for BotOptions {
    fn default() -> Self {
        BotOptions { depth: 10, max_candidates: 8, min_share: 0.02, coverage: 0.95 }
    }
}

impl BotOptions {
    /// The options for a level: the default up to Maia's range, a deeper
    /// search above it, where the moves the bot weighs are closer together.
    pub fn for_level(level: u16) -> BotOptions {
        let mut o = BotOptions::default();
        if level > MAIA_HIGHEST {
            o.depth = STRONG_DEPTH;
        }
        o
    }
}

/// Search depth for scoring candidates above Maia's range.
pub const STRONG_DEPTH: u32 = 12;

/// When the bot leans towards the engine ([`strong_tilt`] above 0), the
/// engine's choice is always a candidate, with at least this share of the
/// choice when the 1900 network gives it less: a strong player finds moves a
/// 1900 player rarely would.
pub const ENGINE_FLOOR: f32 = 0.05;

/// How strongly the bot leans towards the candidates the engine likes, by
/// level: a sound candidate's weight is its Maia share times
/// `exp(-tilt × drop)`, `drop` being the winning chances it gives up
/// against the best (Lichess's -1 to 1 scale). 0 up to Maia's range, so the
/// bot there is unchanged; set above it by matching the bot's inaccuracies
/// and average loss per move to real players' (docs/BOT.md).
pub const TILT: [(u16, f32); 5] = [(1900, 0.0), (2100, 0.0), (2300, 2.0), (2500, 6.0), (2600, 12.0)];

/// [`TILT`] at `level`, interpolated, 0 at and below Maia's range.
pub fn strong_tilt(level: u16) -> f32 {
    if level <= TILT[0].0 {
        return 0.0;
    }
    for w in TILT.windows(2) {
        let ((r0, t0), (r1, t1)) = (w[0], w[1]);
        if level <= r1 {
            return t0 + (t1 - t0) * f32::from(level - r0) / f32::from(r1 - r0);
        }
    }
    TILT[TILT.len() - 1].1
}

/// What the player is working on, so the bot's slips can leave those
/// chances open.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Teaching {
    pub areas: Vec<Focus>,
    /// The current lesson's topics, when the game follows a lesson.
    #[serde(default)]
    pub topics: Vec<Topic>,
}

impl Teaching {
    /// The areas the profile says need work, or the weakest area when none
    /// stands out yet.
    pub fn from_summary(summary: &SkillSummary) -> Teaching {
        let mut areas: Vec<Focus> =
            summary.areas.iter().filter(|a| a.standing == Standing::NeedsWork).map(|a| a.area).collect();
        if areas.is_empty()
            && let Some(first) = summary.areas.first()
        {
            areas.push(first.area);
        }
        Teaching { areas, topics: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.areas.is_empty() && self.topics.is_empty()
    }

    /// Whether a slip whose punishment is `concept`, in a position of this
    /// `phase`, is the kind of chance being worked on.
    pub fn matches(&self, concept: Concept, phase: Phase) -> bool {
        let tactic = matches!(concept, Concept::Fork | Concept::MaterialTactic | Concept::HangingPiece);
        let area_hit = self.areas.iter().any(|a| match a {
            Focus::BlunderCheck => concept == Concept::HangingPiece,
            Focus::Tactics => tactic,
            Focus::Converting => concept == Concept::Checkmate || phase == Phase::Endgame,
            Focus::Endgames => phase == Phase::Endgame,
            Focus::OpeningPrinciples => phase == Phase::Opening && concept != Concept::Positional,
        });
        let topic_hit = self.topics.iter().any(|t| {
            use Topic::*;
            match t {
                Fork => concept == Concept::Fork,
                Threats | HangingPieces | PieceValues | Counting | ForcingMoves | SafetyCheck => {
                    concept == Concept::HangingPiece
                }
                Pin | Skewer | DiscoveredAttack | RemovingTheDefender | Overloading => {
                    matches!(concept, Concept::MaterialTactic | Concept::Fork)
                }
                BackRank | BasicMates | LadderMate | KingAttack => concept == Concept::Checkmate,
                Center | Development | KingSafety | Tempo | Gambits | OpeningTraps | OpenGames | ClosedGames
                | Counterattack => phase == Phase::Opening && concept != Concept::Positional,
                Conversion | Opposition | PassedPawns | Stalemate | PerpetualCheck | InsufficientMaterial
                | DrawnEndings | RookEndgames | Fortress => phase == Phase::Endgame,
                PieceActivity | Trades | OpenFiles | PawnStructure | Notation => false,
            }
        });
        area_hit || topic_hit
    }
}

/// Why the bot played its move.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BotMoveKind {
    /// A sound move a person at the level would play.
    Natural,
    /// The only legal move.
    Forced,
    /// A slip that loses a mistake's worth.
    Mistake,
    /// A slip that loses a blunder's worth.
    Blunder,
    /// The player had just blundered and the bot didn't take the chance.
    MissedChance,
    /// None of the likely moves was sound, so the engine's move: the player
    /// sees the one move that holds.
    EngineMove,
}

/// The bot's move and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotMove {
    pub uci: String,
    pub san: String,
    pub kind: BotMoveKind,
    /// Maia's chance that a person at the level plays it (0 for an engine
    /// move it didn't list).
    pub human_chance: f32,
    /// Winning chances it gives up against the best move found, on
    /// Lichess's -1 to 1 scale.
    pub drop: f32,
    /// For a slip: what the punishment is (a fork, a hanging piece...).
    pub concept: Option<Concept>,
    /// For a slip: true when it is the kind of chance the player is working
    /// on.
    pub teaches: bool,
}

/// One game's worth of bot: the level, its rates, and what it has seen so
/// far in the game (how often a slip was there to make). Keep one per game
/// and save it with the game if the game is put away.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HumanBot {
    /// The level it plays at, on the app's (Lichess) scale.
    pub level: u16,
    /// The Maia network its candidates come from.
    pub network: u16,
    /// The rates it aims for.
    pub rates: MistakeRates,
    pub teaching: Teaching,
    pub options: BotOptions,
    /// How much it leans towards the engine's favourites among sound
    /// candidates ([`strong_tilt`]); 0 up to Maia's range.
    #[serde(default)]
    pub tilt: f32,
    state: BotState,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct BotState {
    rng: u64,
    /// Bot moves so far, and how many of them had a plausible slip of each
    /// kind on offer, counted from a prior of [`PRIOR_MOVES`] moves with
    /// half of them offering one.
    moves: f32,
    blunder_offers: f32,
    mistake_offers: f32,
}

const PRIOR_MOVES: f32 = 6.0;
/// With a teaching slip on offer the chance of slipping goes up this much,
/// and without one it goes down to keep the rate about the same.
const TEACH_BOOST: f32 = 1.5;
const NO_TEACH: f32 = 0.75;
/// The chance of a slip on a move where one is on offer never goes above
/// this, so slips don't come back to back on schedule.
const MAX_SLIP_CHANCE: f32 = 0.6;

/// Scales from the measured rates to what the bot aims for, chosen by
/// measuring the bot's games the same way as the real ones (docs/BOT.md).
/// Slips are only taken where a likely move offers one, and a missed chance
/// also happens when no likely move takes it, so the aims differ a little
/// from the rates that come out.
pub const BLUNDER_SCALE: f32 = 1.35;
pub const MISTAKE_SCALE: f32 = 2.6;
pub const MISS_SCALE: f32 = 0.7;

/// Above Maia's range the same scales, set again by measuring the strong
/// bot (level, blunder, mistake, miss), interpolated, starting from the
/// ones above at 1900. Its games are scored with our Stockfish at depth 12,
/// which counts fewer blunders than Lichess's deeper evaluations at these
/// levels, so the aims are set against real games scored the same way
/// (docs/BOT.md).
pub const STRONG_SCALES: [(u16, f32, f32, f32); 5] = [
    (1900, BLUNDER_SCALE, MISTAKE_SCALE, MISS_SCALE),
    (2100, 1.35, 3.4, 0.7),
    (2300, 1.0, 3.0, 0.75),
    (2500, 1.05, 2.2, 1.2),
    (2700, 1.0, 1.8, 1.2),
];

/// The scales from real players' rates to the bot's aims at `level`.
pub fn rate_scales(level: u16) -> (f32, f32, f32) {
    let s = &STRONG_SCALES;
    if level <= s[0].0 {
        return (s[0].1, s[0].2, s[0].3);
    }
    for w in s.windows(2) {
        let (a, b) = (w[0], w[1]);
        if level <= b.0 {
            let f = f32::from(level - a.0) / f32::from(b.0 - a.0);
            return (a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f, a.3 + (b.3 - a.3) * f);
        }
    }
    let last = s[s.len() - 1];
    (last.1, last.2, last.3)
}

impl HumanBot {
    /// A bot at `level`, its candidates from the nearest Maia network (the
    /// lowest one below Maia's range, the 1900 one above it). None without
    /// networks, above Maia's range without the 1900 network, or above
    /// [`BOT_HIGHEST`] (play Stockfish there, see
    /// [`crate::profile::bot_for`]).
    pub fn new(level: u16, model: &HumanModel, seed: u64) -> Option<HumanBot> {
        let (lowest, highest) = model.range()?;
        // Above Maia's range only with the 1900 network to propose moves.
        if level > BOT_HIGHEST || (level > MAIA_HIGHEST && highest < MAIA_HIGHEST) {
            return None;
        }
        let network = model.ratings().into_iter().min_by_key(|r| r.abs_diff(level.max(lowest)))?;
        let m = measured_rates(level);
        let scale = rate_scales(level);
        let rates = MistakeRates {
            blunder: m.blunder * scale.0,
            mistake: m.mistake * scale.1,
            miss: (m.miss * scale.2).min(0.9),
        };
        Some(HumanBot {
            level,
            network,
            rates,
            teaching: Teaching::default(),
            options: BotOptions::for_level(level),
            tilt: strong_tilt(level),
            state: BotState {
                rng: seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1,
                moves: PRIOR_MOVES,
                blunder_offers: PRIOR_MOVES / 2.0,
                mistake_offers: PRIOR_MOVES / 2.0,
            },
        })
    }

    pub fn with_teaching(mut self, teaching: Teaching) -> HumanBot {
        self.teaching = teaching;
        self
    }

    pub fn with_rates(mut self, rates: MistakeRates) -> HumanBot {
        self.rates = rates;
        self
    }

    pub fn with_options(mut self, options: BotOptions) -> HumanBot {
        self.options = options;
        self
    }

    fn random(&mut self) -> f32 {
        // xorshift64*: small, and the same game for the same seed everywhere.
        let s = &mut self.state.rng;
        *s ^= *s >> 12;
        *s ^= *s << 25;
        *s ^= *s >> 27;
        (s.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    fn sample<'a>(&mut self, items: &'a [Candidate], weight: impl Fn(&Candidate) -> f32) -> Option<&'a Candidate> {
        let total: f32 = items.iter().map(&weight).sum();
        if items.is_empty() || total <= 0.0 {
            return items.first();
        }
        let mut r = self.random() * total;
        for c in items {
            r -= weight(c);
            if r <= 0.0 {
                return Some(c);
            }
        }
        items.last()
    }

    /// Choose a move in the last position of `history` (oldest first, as
    /// for Maia). `last_move` is the opponent's move that led there, if any.
    pub fn choose<E: Engine + ?Sized>(
        &mut self,
        history: &[Chess],
        last_move: Option<Move>,
        engine: &mut E,
        model: &HumanModel,
    ) -> Result<BotMove, EngineError> {
        let pos = history.last().ok_or_else(|| EngineError::BadPosition("no position".into()))?.clone();
        let legal = pos.legal_moves();
        if legal.is_empty() {
            return Err(EngineError::BadPosition("the game is over".into()));
        }
        if legal.len() == 1 {
            let m = legal[0];
            return Ok(self.made(&pos, m, BotMoveKind::Forced, 1.0, 0.0, None, false));
        }

        let limits = SearchLimits::depth(self.options.depth);
        let now = engine.analyse(&fen(&pos), &limits, 1)?;
        let mut best = now.best().map_or(0.0, |l| chances(l.score));

        // The likely moves and what each one gives away.
        let probs = model.move_probs(history, self.network);
        let mut candidates: Vec<Candidate> = Vec::new();
        let mut covered = 0.0;
        for &(m, p) in &probs {
            if candidates.len() >= self.options.max_candidates
                || (!candidates.is_empty() && (p < self.options.min_share || covered >= self.options.coverage))
            {
                break;
            }
            covered += p;
            let mut after = pos.clone();
            after.play_unchecked(m);
            let (score, lines) = score_after(&after, engine, &limits)?;
            candidates.push(Candidate { mv: m, share: p, chances: score, drop: 0.0, after_lines: lines });
        }
        // When it leans towards the engine (above Maia's range), the engine's
        // choice is always on the list, weighted as if Maia gave it at least
        // ENGINE_FLOOR: a strong player can find a move a 1900 player rarely
        // would. Its share stays Maia's, which is what the move reports.
        let mut engine_pick = None;
        if self.tilt > 0.0
            && let Some(best_move) = now.best().and_then(|l| l.pv.first()).and_then(|u| parse_uci(&pos, u))
        {
            engine_pick = Some(best_move);
            if !candidates.iter().any(|c| c.mv == best_move) {
                let p = probs.iter().find(|(m, _)| *m == best_move).map_or(0.0, |(_, p)| *p);
                let mut after = pos.clone();
                after.play_unchecked(best_move);
                let (score, lines) = score_after(&after, engine, &limits)?;
                candidates.push(Candidate { mv: best_move, share: p, chances: score, drop: 0.0, after_lines: lines });
            }
        }
        for c in &candidates {
            best = best.max(c.chances);
        }
        for c in &mut candidates {
            c.drop = (best - c.chances).max(0.0);
        }

        // Did the player just hand over a chance?
        let before_their_move = if history.len() >= 2 {
            let prev = &history[history.len() - 2];
            engine.analyse(&fen(prev), &limits, 1)?.best().map(|l| -chances(l.score))
        } else {
            None
        };
        let chance = before_their_move.filter(|b| best - b >= BLUNDER);

        self.state.moves += 1.0;
        let blunders: Vec<Candidate> = candidates.iter().filter(|c| c.drop >= BLUNDER).cloned().collect();
        let mistakes: Vec<Candidate> =
            candidates.iter().filter(|c| c.drop >= MISTAKE && c.drop < BLUNDER).cloned().collect();
        if !blunders.is_empty() {
            self.state.blunder_offers += 1.0;
        }
        if !mistakes.is_empty() {
            self.state.mistake_offers += 1.0;
        }

        // 1. Miss the chance, as often as real players at the level do.
        if let Some(before) = chance {
            let gain = best - before;
            let roll = self.random();
            if roll < self.rates.miss {
                let misses: Vec<Candidate> =
                    candidates.iter().filter(|c| c.chances - before < gain / 2.0).cloned().collect();
                if let Some(c) = self.sample(&misses, |c| c.share) {
                    let c = c.clone();
                    return Ok(self.made(&pos, c.mv, BotMoveKind::MissedChance, c.share, c.drop, None, false));
                }
            }
        }

        // 2. A slip, at the measured rate. The chance on a move where one is
        // on offer is the rate divided by how often one has been on offer.
        for (kind, slips, rate, offers) in [
            (BotMoveKind::Blunder, &blunders, self.rates.blunder, self.state.blunder_offers),
            (BotMoveKind::Mistake, &mistakes, self.rates.mistake, self.state.mistake_offers),
        ] {
            if slips.is_empty() {
                continue;
            }
            let mut tagged: Vec<(Candidate, Concept, bool)> = Vec::new();
            for c in slips.iter() {
                let mut after = pos.clone();
                after.play_unchecked(c.mv);
                let facts = find_facts(&MoveContext {
                    before: &pos,
                    played: c.mv,
                    after: &after,
                    last_move,
                    before_lines: &now.lines,
                    after_lines: &c.after_lines,
                });
                let k = punishment(&facts);
                let teaches = !self.teaching.is_empty() && self.teaching.matches(k, phase(&pos));
                tagged.push((c.clone(), k, teaches));
            }
            let any_teaching = tagged.iter().any(|t| t.2);
            let mut p = rate / (offers / self.state.moves).max(0.05);
            if !self.teaching.is_empty() {
                p *= if any_teaching { TEACH_BOOST } else { NO_TEACH };
            }
            if self.random() < p.min(MAX_SLIP_CHANCE) {
                let plain: Vec<Candidate> = tagged.iter().map(|t| t.0.clone()).collect();
                let picked = self
                    .sample(&plain, |c| {
                        let teaching = tagged.iter().any(|t| t.0.mv == c.mv && t.2);
                        c.share * if teaching { 3.0 } else { 1.0 }
                    })
                    .cloned();
                if let Some(c) = picked {
                    let (k, teaches) = tagged.iter().find(|t| t.0.mv == c.mv).map(|t| (t.1, t.2)).unwrap_or((Concept::Positional, false));
                    return Ok(self.made(&pos, c.mv, kind, c.share, c.drop, Some(k), teaches));
                }
            }
        }

        // 3. A sound move a person would play; the engine's when there is none.
        // Above Maia's range, leaning towards the ones the engine likes.
        let sound: Vec<Candidate> = candidates.iter().filter(|c| c.drop < MISTAKE).cloned().collect();
        let tilt = self.tilt;
        let weight = |c: &Candidate| {
            let share = if engine_pick == Some(c.mv) { c.share.max(ENGINE_FLOOR) } else { c.share };
            share * (-tilt * c.drop).exp()
        };
        if let Some(c) = self.sample(&sound, weight).cloned() {
            return Ok(self.made(&pos, c.mv, BotMoveKind::Natural, c.share, c.drop, None, false));
        }
        let engine_move = now.best().and_then(|l| l.pv.first()).and_then(|u| parse_uci(&pos, u)).unwrap_or(legal[0]);
        Ok(self.made(&pos, engine_move, BotMoveKind::EngineMove, 0.0, 0.0, None, false))
    }

    #[allow(clippy::too_many_arguments)]
    fn made(
        &self,
        pos: &Chess,
        mv: Move,
        kind: BotMoveKind,
        human_chance: f32,
        drop: f32,
        concept: Option<Concept>,
        teaches: bool,
    ) -> BotMove {
        BotMove {
            uci: UciMove::from_standard(mv).to_string(),
            san: San::from_move(pos, mv).to_string(),
            kind,
            human_chance,
            drop,
            concept,
            teaches,
        }
    }
}

#[derive(Clone, Debug)]
struct Candidate {
    mv: Move,
    share: f32,
    /// Winning chances after the move, for the mover, -1 to 1.
    chances: f32,
    drop: f32,
    after_lines: Vec<crate::engine::EngineLine>,
}

/// Winning chances on Lichess's -1 to 1 scale, for the side to move. A
/// forced mate counts as 1000 centipawns (about 0.95), the way the Lichess
/// rates were measured (scripts/lichess/mistake_rates.py), so going from a
/// mate to a big advantage isn't counted as a mistake.
pub fn chances(score: Score) -> f32 {
    let capped = match score {
        Score::Cp(cp) => Score::Cp(cp.clamp(-1000, 1000)),
        Score::Mate(m) if m > 0 => Score::Cp(1000),
        Score::Mate(_) => Score::Cp(-1000),
    };
    (capped.win_chance() * 2.0 - 1.0) as f32
}

/// [`chances`] for the side that has just been checkmated (negative) or the
/// side that mated (positive).
pub fn mated_chances() -> f32 {
    chances(Score::Mate(-1))
}

/// The mover's chances after a move (the position after it, the opponent
/// to move), and the engine's lines there.
fn score_after<E: Engine + ?Sized>(
    after: &Chess,
    engine: &mut E,
    limits: &SearchLimits,
) -> Result<(f32, Vec<crate::engine::EngineLine>), EngineError> {
    if after.is_checkmate() {
        return Ok((-mated_chances(), Vec::new()));
    }
    if after.is_game_over() {
        return Ok((0.0, Vec::new()));
    }
    let a: Analysis = engine.analyse(&fen(after), limits, 1)?;
    let s = a.best().map_or(0.0, |l| -chances(l.score));
    Ok((s, a.lines))
}

/// What a slip leaves the opponent: the concept of the facts about their
/// punishment (a mate, a hanging piece, a fork, material lost), not of what
/// the bot itself failed to do.
fn punishment(facts: &[crate::facts::Fact]) -> Concept {
    use crate::facts::Fact;
    let theirs: Vec<Fact> = facts
        .iter()
        .filter(|f| {
            matches!(
                f,
                Fact::AllowsMate { .. } | Fact::HangingPiece { .. } | Fact::AllowsFork { .. } | Fact::LosesMaterial { .. }
            )
        })
        .cloned()
        .collect();
    concept(&theirs)
}

// ---------- measuring mistakes ----------

/// Mistake counts for one player (or a group), the way [`MEASURED`] was
/// counted from Lichess, so the bot and real players are measured alike.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RateTally {
    pub games: u32,
    pub moves: u32,
    pub inaccuracies: u32,
    pub mistakes: u32,
    pub blunders: u32,
    /// Moves right after the opponent blundered.
    pub chances: u32,
    /// Of those, replies that took less than half of what was given.
    pub missed: u32,
    /// Winning chances given up, summed over the moves: divided by the
    /// moves, the average loss per move (how accurate the play is).
    #[serde(default)]
    pub loss: f32,
}

impl RateTally {
    /// Count one side's moves in a game. `white_chances[i]` is White's
    /// winning chances (-1 to 1) after ply `i`; `start` is before the first
    /// ply. `white` picks the side counted; `white_first` is false for a
    /// game set up with Black to move.
    pub fn add_game(&mut self, start: f32, white_chances: &[f32], white: bool, white_first: bool) {
        self.games += 1;
        let seq: Vec<f32> = std::iter::once(start).chain(white_chances.iter().copied()).collect();
        for ply in 0..white_chances.len() {
            let mover_white = (ply % 2 == 0) == white_first;
            if mover_white != white {
                continue;
            }
            let sign = if mover_white { 1.0 } else { -1.0 };
            let before = sign * seq[ply];
            let after = sign * seq[ply + 1];
            let drop = before - after;
            self.moves += 1;
            self.loss += drop.max(0.0);
            if drop >= BLUNDER {
                self.blunders += 1;
            } else if drop >= MISTAKE {
                self.mistakes += 1;
            } else if drop >= INACCURACY {
                self.inaccuracies += 1;
            }
            if ply >= 1 {
                let opp_before = sign * seq[ply - 1];
                let gain = before - opp_before;
                if gain >= BLUNDER {
                    self.chances += 1;
                    if after - opp_before < gain / 2.0 {
                        self.missed += 1;
                    }
                }
            }
        }
    }

    pub fn merge(&mut self, other: &RateTally) {
        self.games += other.games;
        self.moves += other.moves;
        self.inaccuracies += other.inaccuracies;
        self.mistakes += other.mistakes;
        self.blunders += other.blunders;
        self.chances += other.chances;
        self.missed += other.missed;
        self.loss += other.loss;
    }

    /// The rates: blunder and mistake per move, miss per chance.
    pub fn rates(&self) -> MistakeRates {
        let per = |n: u32, d: u32| if d == 0 { 0.0 } else { n as f32 / d as f32 };
        MistakeRates {
            blunder: per(self.blunders, self.moves),
            mistake: per(self.mistakes, self.moves),
            miss: per(self.missed, self.chances),
        }
    }

    /// Inaccuracies (0.1 to 0.2 lost) per move.
    pub fn inaccuracy_rate(&self) -> f32 {
        if self.moves == 0 {
            0.0
        } else {
            self.inaccuracies as f32 / self.moves as f32
        }
    }

    /// Average winning chances lost per move.
    pub fn mean_loss(&self) -> f32 {
        if self.moves == 0 {
            0.0
        } else {
            self.loss / self.moves as f32
        }
    }

    pub fn blunders_per_game(&self) -> f32 {
        if self.games == 0 { 0.0 } else { self.blunders as f32 / self.games as f32 }
    }
}

// ---------- keeping it just above the player ----------

/// The player's score the bot aims for: a bit under half.
pub const TARGET_SCORE: f32 = 0.45;
/// How far the bot moves per point of score above or below the target, over
/// the recent games against it.
pub const RESULT_STEP: f32 = 40.0;
/// Results against the bot that count toward the nudge.
pub const RECENT_GAMES: usize = 10;
/// Losses in a row before the bot eases off, and how much per loss from
/// there (at most [`MAX_EASE`]).
pub const EASE_AFTER: usize = 3;
pub const EASE_STEP: i32 = 50;
pub const MAX_EASE: i32 = 200;
/// The nudge never moves the bot further than this from the target.
pub const MAX_NUDGE: i32 = 250;

/// How far above the player the bot starts so the player is expected to
/// score [`TARGET_SCORE`] (about 35 points).
pub fn base_stretch() -> i32 {
    let mut d = 0;
    while expected_score(1000, (1000 + d) as u16) > TARGET_SCORE && d < 400 {
        d += 1;
    }
    d
}

/// Where the bot sits against the player, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Challenge {
    /// The level to play at.
    pub level: u16,
    /// The player's level it was worked out from.
    pub player: u16,
    /// Points above the player for a score of [`TARGET_SCORE`].
    pub stretch: i32,
    /// From recent results against the bot: up when the player has been
    /// winning more than the target, down when less.
    pub nudge: i32,
    /// Taken off after a run of losses (0 otherwise).
    pub ease: i32,
    /// Losses in a row against the bot, newest games.
    pub losing_streak: usize,
    /// Recent games against the bot counted, and the player's score in them.
    pub recent_games: usize,
    pub recent_score: f32,
}

/// The bot's level for this player: just above them, nudged by how recent
/// games against the bot went, and eased after [`EASE_AFTER`] losses in a
/// row until the player scores again. `games` are the profile's games,
/// oldest first; only those against the bot count.
pub fn challenge_level(player: u16, games: &[GameEvidence]) -> Challenge {
    let results: Vec<f32> =
        games.iter().filter_map(|g| g.result.as_ref().filter(|r| r.bot).map(|r| r.score)).collect();
    let recent: Vec<f32> = results.iter().rev().take(RECENT_GAMES).copied().collect();
    let recent_score: f32 = recent.iter().sum();
    let nudge = (recent.iter().map(|s| s - TARGET_SCORE).sum::<f32>() * RESULT_STEP).round() as i32;
    let nudge = nudge.clamp(-MAX_NUDGE, MAX_NUDGE);
    let losing_streak = results.iter().rev().take_while(|s| **s == 0.0).count();
    let ease = if losing_streak >= EASE_AFTER {
        (EASE_STEP * (losing_streak - EASE_AFTER + 2) as i32).min(MAX_EASE)
    } else {
        0
    };
    let stretch = base_stretch();
    let level = (i32::from(player) + stretch + nudge - ease).clamp(400, 3200) as u16;
    Challenge { level, player, stretch, nudge, ease, losing_streak, recent_games: recent.len(), recent_score }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::EngineLine;
    use crate::profile::ResultEvidence;
    use crate::game::{Side, parse_fen};
    use shakmaty::Color;

    #[test]
    fn rates_interpolate_and_hold_flat() {
        assert_eq!(measured_rates(300), measured_rates(500));
        assert_eq!(measured_rates(3000), measured_rates(2700));
        assert!(measured_rates(2400).blunder < measured_rates(1900).blunder);
        let r = measured_rates(800);
        assert!((r.blunder - (0.125 + 0.109) / 2.0).abs() < 1e-6);
        assert!(measured_rates(700).blunder > measured_rates(1500).blunder);
        assert!(measured_rates(700).miss > measured_rates(1500).miss);
    }

    #[test]
    fn tilt_is_zero_up_to_maia_and_grows_above() {
        assert_eq!(strong_tilt(700), 0.0);
        assert_eq!(strong_tilt(1900), 0.0);
        assert!(strong_tilt(2400) > 0.0);
        assert!(strong_tilt(2400) > strong_tilt(2200));
        assert_eq!(strong_tilt(BOT_HIGHEST), TILT[TILT.len() - 1].1);
        assert_eq!(strong_tilt(3000), TILT[TILT.len() - 1].1);
    }

    #[test]
    fn the_stretch_gives_a_bit_under_half() {
        let s = base_stretch();
        assert!((30..=40).contains(&s), "{s}");
        let e = expected_score(1000, (1000 + s) as u16);
        assert!(e <= TARGET_SCORE && e > TARGET_SCORE - 0.01);
    }

    fn bot_game(score: f32) -> GameEvidence {
        GameEvidence {
            label: "game".into(),
            side: Side::White,
            areas: Vec::new(),
            result: Some(ResultEvidence { opponent: 800, score, bot: true }),
            played: None,
            key: None,
        }
    }

    #[test]
    fn challenge_follows_results_and_eases_after_losses() {
        let start = challenge_level(750, &[]);
        assert_eq!(start.level, 750 + base_stretch() as u16);
        assert_eq!((start.nudge, start.ease), (0, 0));

        let winning: Vec<GameEvidence> = (0..4).map(|_| bot_game(1.0)).collect();
        let up = challenge_level(750, &winning);
        assert!(up.level > start.level, "{up:?}");

        let mut losing: Vec<GameEvidence> = vec![bot_game(1.0), bot_game(0.5)];
        losing.extend((0..2).map(|_| bot_game(0.0)));
        let two = challenge_level(750, &losing);
        assert_eq!(two.ease, 0, "two losses: no easing yet");
        losing.push(bot_game(0.0));
        let three = challenge_level(750, &losing);
        assert_eq!((three.losing_streak, three.ease), (3, 100));
        assert!(three.level < two.level);
        losing.extend((0..5).map(|_| bot_game(0.0)));
        assert_eq!(challenge_level(750, &losing).ease, MAX_EASE);
        losing.push(bot_game(0.5));
        let after_draw = challenge_level(750, &losing);
        assert_eq!(after_draw.ease, 0, "a draw ends the run");

        // Games not against the bot don't count.
        let mut other = bot_game(0.0);
        other.result.as_mut().unwrap().bot = false;
        assert_eq!(challenge_level(750, &[other.clone(), other.clone(), other]).ease, 0);
    }

    /// Scores positions by material, plus the best capture for the side to
    /// move (so a piece left hanging counts as lost), and plays that capture.
    struct MaterialEngine;

    impl Engine for MaterialEngine {
        fn name(&self) -> String {
            "material".into()
        }
        fn analyse(&mut self, fen: &str, _: &SearchLimits, _: u32) -> Result<Analysis, EngineError> {
            let pos = parse_fen(fen).ok_or_else(|| EngineError::BadPosition(fen.into()))?;
            let me = pos.turn();
            let base = crate::facts::material(&pos, me) - crate::facts::material(&pos, !me);
            let mut best_gain = 0;
            let mut best_move = pos.legal_moves().first().copied();
            for m in pos.legal_moves() {
                if let Some(victim) = m.capture() {
                    let mut after = pos.clone();
                    after.play_unchecked(m);
                    let value = crate::facts::kind_value(victim.into());
                    let attacker = crate::facts::kind_value(m.role().into());
                    let defended = after.legal_moves().iter().any(|r| r.to() == m.to() && r.is_capture());
                    let gain = if defended { value - attacker } else { value };
                    if gain > best_gain {
                        best_gain = gain;
                        best_move = Some(m);
                    }
                }
            }
            let pv = best_move.map(|m| vec![UciMove::from_standard(m).to_string()]).unwrap_or_default();
            Ok(Analysis {
                lines: vec![EngineLine { rank: 1, depth: 1, score: Score::Cp((base + best_gain) * 100), pv, wdl: None }],
            })
        }
    }

    fn history_of(sans: &[&str]) -> (Vec<Chess>, Option<Move>) {
        let mut history = vec![Chess::default()];
        let mut last = None;
        for s in sans {
            let pos = history.last().unwrap().clone();
            let m = s.parse::<San>().unwrap().to_move(&pos).unwrap();
            let mut next = pos;
            next.play_unchecked(m);
            history.push(next);
            last = Some(m);
        }
        (history, last)
    }

    fn model() -> Option<HumanModel> {
        crate::maia::tests::test_model(&[1100, 1500])
    }

    #[test]
    fn no_slips_means_only_sound_moves() {
        let Some(model) = model() else { return };
        let calm = MistakeRates { blunder: 0.0, mistake: 0.0, miss: 0.0 };
        for seed in 0..12 {
            let mut bot = HumanBot::new(700, &model, seed).unwrap().with_rates(calm);
            // 1.e4 e5 2.Nf3 Nc6 3.Bc4 Nd4?: White can't blunder the bishop or
            // queen to a material engine without a slip.
            let (history, last) = history_of(&["e4", "e5", "Nf3", "Nc6", "Bc4", "Nd4"]);
            let m = bot.choose(&history, last, &mut MaterialEngine, &model).unwrap();
            assert!(matches!(m.kind, BotMoveKind::Natural | BotMoveKind::EngineMove), "{m:?}");
            assert!(m.drop < MISTAKE, "{m:?}");
        }
    }

    #[test]
    fn misses_free_material_at_the_rate_given() {
        let Some(model) = model() else { return };
        // Black has just hung the queen to the knight: 1.e4 e5 2.Nf3 Qg5??
        let (history, last) = history_of(&["e4", "e5", "Nf3", "Qg5"]);
        let mut punished = [0; 2];
        for (i, miss) in [0.0, 1.0].into_iter().enumerate() {
            for seed in 0..10 {
                let rates = MistakeRates { blunder: 0.0, mistake: 0.0, miss };
                let mut bot = HumanBot::new(700, &model, seed).unwrap().with_rates(rates);
                let m = bot.choose(&history, last, &mut MaterialEngine, &model).unwrap();
                if m.san.starts_with("Nxg5") {
                    punished[i] += 1;
                } else if miss == 1.0 {
                    assert_eq!(m.kind, BotMoveKind::MissedChance, "{m:?}");
                }
            }
        }
        assert_eq!(punished[0], 10, "never misses at rate 0");
        assert_eq!(punished[1], 0, "always misses at rate 1");
    }

    #[test]
    fn slips_come_from_likely_moves_and_prefer_teaching_ones() {
        let Some(model) = model() else { return };
        let slippy = MistakeRates { blunder: 1.0, mistake: 1.0, miss: 0.0 };
        let (history, last) = history_of(&["e4", "e5", "Nf3", "Nc6", "Bc4", "Bc5"]);
        let probs = model.move_probs(&history, 1100);
        let mut slips = 0;
        for seed in 0..20 {
            let mut bot = HumanBot::new(700, &model, seed)
                .unwrap()
                .with_rates(slippy)
                .with_teaching(Teaching { areas: vec![Focus::BlunderCheck], topics: Vec::new() });
            let m = bot.choose(&history, last, &mut MaterialEngine, &model).unwrap();
            if matches!(m.kind, BotMoveKind::Blunder | BotMoveKind::Mistake) {
                slips += 1;
                let share = probs.iter().find(|(mv, _)| UciMove::from_standard(*mv).to_string() == m.uci).unwrap().1;
                assert!(share >= BotOptions::default().min_share, "{m:?} share {share}");
                assert!(m.concept.is_some());
            }
        }
        assert!(slips > 0, "with rate 1 and slips on offer, some are taken");
        assert_eq!(history.last().unwrap().turn(), Color::White);
    }

    #[test]
    fn tally_counts_like_lichess() {
        // White blunders on ply 2 (0.0 -> -0.5). Black gives most of it back
        // on ply 3 (to -0.1): a blunder and a missed chance. White then
        // blunders again on ply 4 (-0.1 -> -0.6), missing its own chance,
        // and Black keeps it on ply 5.
        let evals = [0.0, 0.0, -0.5, -0.1, -0.6, -0.6];
        let mut white = RateTally::default();
        white.add_game(0.0, &evals, true, true);
        assert_eq!((white.moves, white.blunders, white.chances, white.missed), (3, 2, 1, 1));
        let mut black = RateTally::default();
        black.add_game(0.0, &evals, false, true);
        assert_eq!((black.moves, black.blunders, black.chances, black.missed), (3, 1, 2, 1));
        assert!((black.rates().miss - 0.5).abs() < 1e-6);
        // Set up with Black to move, the same evals belong to the other side.
        let mut black_first = RateTally::default();
        black_first.add_game(0.0, &evals.map(|e| -e), false, false);
        assert_eq!(black_first, white);
    }

    fn piece() -> crate::facts::PieceOn {
        crate::facts::PieceOn { piece: crate::facts::PieceKind::Knight, square: "d5".into() }
    }

    #[test]
    fn mates_count_like_the_lichess_rates() {
        let mate = chances(Score::Mate(3));
        assert!((mate - chances(Score::Cp(1000))).abs() < 1e-6 && mate > 0.9 && mate < 0.96);
        assert_eq!(chances(Score::Cp(5000)), mate);
        assert_eq!(mated_chances(), -mate);
        // Going from a forced mate to +6 is not a mistake.
        assert!(mate - chances(Score::Cp(600)) < MISTAKE);
    }

    #[test]
    fn a_slips_concept_is_what_it_leaves_the_opponent() {
        use crate::facts::Fact;
        let missed = Fact::MissedFork { attacker: piece(), targets: vec![piece(), piece()], best_move: "Nc7".into() };
        assert_eq!(punishment(std::slice::from_ref(&missed)), Concept::Positional);
        let hangs = Fact::HangingPiece {
            piece: piece(),
            just_moved: true,
            already_attacked: false,
            defended: false,
            captured_by: crate::facts::PieceKind::Pawn,
            reply: "exd5".into(),
        };
        assert_eq!(punishment(&[missed, hangs]), Concept::HangingPiece);
    }

    #[test]
    fn teaching_matches_concepts_to_areas() {
        let t = Teaching { areas: vec![Focus::Tactics], topics: Vec::new() };
        assert!(t.matches(Concept::Fork, Phase::Middlegame));
        assert!(!t.matches(Concept::Positional, Phase::Middlegame));
        let fork_lesson = Teaching { areas: Vec::new(), topics: vec![Topic::Fork] };
        assert!(fork_lesson.matches(Concept::Fork, Phase::Opening));
        assert!(!fork_lesson.matches(Concept::HangingPiece, Phase::Opening));
        let endings = Teaching { areas: vec![Focus::Endgames], topics: Vec::new() };
        assert!(endings.matches(Concept::Positional, Phase::Endgame));
        assert!(!endings.matches(Concept::Fork, Phase::Middlegame));
    }

    #[test]
    fn no_bot_above_maia() {
        let Some(model) = model() else { return };
        if model.range().unwrap().1 == MAIA_HIGHEST {
            let strong = HumanBot::new(2200, &model, 1).unwrap();
            assert_eq!(strong.network, MAIA_HIGHEST);
            assert!(strong.tilt >= 0.0 && strong.options.depth == STRONG_DEPTH);
            assert!(HumanBot::new(2500, &model, 1).unwrap().tilt > 0.0);
            assert!(HumanBot::new(BOT_HIGHEST, &model, 1).is_some());
        } else {
            // Without the 1900 network there is no strong bot.
            assert!(HumanBot::new(2200, &model, 1).is_none());
        }
        assert!(HumanBot::new(BOT_HIGHEST + 1, &model, 1).is_none());
        let at_maia = HumanBot::new(1900, &model, 1).unwrap();
        assert_eq!((at_maia.tilt, at_maia.options.clone()), (0.0, BotOptions::default()));
        let low = HumanBot::new(600, &model, 1).unwrap();
        assert_eq!(low.network, 1100);
        assert_eq!(HumanBot::new(1450, &model, 1).unwrap().network, 1500);
    }
}
