// SPDX-License-Identifier: GPL-3.0-or-later
//! Practice and play-outs for Swift: the bundled practice positions, picking
//! one for the player, the history that keeps picks fresh, and a stretch of
//! a few moves against the bot, reviewed at the end. Lessons' `play_out`
//! steps use the same stretch with their goal. See `docs/PRACTICE.md`.

use std::sync::{Arc, Mutex};

use coach_core::facts as cf;
use coach_core::lesson as cl;
use coach_core::practice as cpr;
use coach_core::practice_pack as pp;
use coach_core::profile as cp;
use coach_core::report::Focus;
use coach_core::stretch as cs;
use shakmaty::uci::UciMove;

use crate::bot::BotMove;
use crate::profile::{SkillArea, SkillTracker, Standing};
use crate::types::{Explanation, GameReview, LineStep, MoveJudgement, Phase, ReviewOptions, Side};
use crate::{CoachEngine, CoachError, HumanPlayers, lock};

// ---------- small enums ----------

/// What the player asks for on the practice start card.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PracticeDifficulty {
    Easier,
    RightForYou,
    Harder,
}

impl From<PracticeDifficulty> for pp::Difficulty {
    fn from(d: PracticeDifficulty) -> Self {
        match d {
            PracticeDifficulty::Easier => pp::Difficulty::Easier,
            PracticeDifficulty::RightForYou => pp::Difficulty::RightForYou,
            PracticeDifficulty::Harder => pp::Difficulty::Harder,
        }
    }
}

impl From<pp::Difficulty> for PracticeDifficulty {
    fn from(d: pp::Difficulty) -> Self {
        match d {
            pp::Difficulty::Easier => PracticeDifficulty::Easier,
            pp::Difficulty::RightForYou => PracticeDifficulty::RightForYou,
            pp::Difficulty::Harder => PracticeDifficulty::Harder,
        }
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PracticeTier {
    Easy,
    Medium,
    Hard,
    Expert,
}

impl From<cpr::Tier> for PracticeTier {
    fn from(t: cpr::Tier) -> Self {
        match t {
            cpr::Tier::Easy => PracticeTier::Easy,
            cpr::Tier::Medium => PracticeTier::Medium,
            cpr::Tier::Hard => PracticeTier::Hard,
            cpr::Tier::Expert => PracticeTier::Expert,
        }
    }
}

impl From<PracticeTier> for cpr::Tier {
    fn from(t: PracticeTier) -> Self {
        match t {
            PracticeTier::Easy => cpr::Tier::Easy,
            PracticeTier::Medium => cpr::Tier::Medium,
            PracticeTier::Hard => cpr::Tier::Hard,
            PracticeTier::Expert => cpr::Tier::Expert,
        }
    }
}

/// What the position's best line does.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum PracticePayoff {
    Mate,
    Material,
    /// A won ending to finish.
    Convert,
    /// An edge to keep.
    Positional,
}

impl From<pp::PayoffKind> for PracticePayoff {
    fn from(p: pp::PayoffKind) -> Self {
        match p {
            pp::PayoffKind::Mate => PracticePayoff::Mate,
            pp::PayoffKind::Material => PracticePayoff::Material,
            pp::PayoffKind::Convert => PracticePayoff::Convert,
            pp::PayoffKind::Positional => PracticePayoff::Positional,
        }
    }
}

impl From<PracticePayoff> for pp::PayoffKind {
    fn from(p: PracticePayoff) -> Self {
        match p {
            PracticePayoff::Mate => pp::PayoffKind::Mate,
            PracticePayoff::Material => pp::PayoffKind::Material,
            PracticePayoff::Convert => pp::PayoffKind::Convert,
            PracticePayoff::Positional => pp::PayoffKind::Positional,
        }
    }
}

fn area_of(f: Focus) -> SkillArea {
    match f {
        Focus::BlunderCheck => SkillArea::BlunderCheck,
        Focus::OpeningPrinciples => SkillArea::Openings,
        Focus::Tactics => SkillArea::Tactics,
        Focus::Converting => SkillArea::Converting,
        Focus::Endgames => SkillArea::Endgames,
    }
}

fn standing_of(s: Standing) -> cp::Standing {
    match s {
        Standing::Strength => cp::Standing::Strength,
        Standing::AboutYourLevel => cp::Standing::AboutYourLevel,
        Standing::NeedsWork => cp::Standing::NeedsWork,
        Standing::NotEnoughYet => cp::Standing::NotEnoughYet,
    }
}

// ---------- the positions ----------

/// A practice position from a real Lichess game, the player to move.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PracticePosition {
    /// The Lichess game id and ply, such as "AbCd1234-31".
    pub id: String,
    pub fen: String,
    /// The position before the opponent's last move, and that move (SAN),
    /// to play on the board first.
    pub lead_in_fen: Option<String>,
    pub lead_in: Vec<String>,
    pub side: Side,
    pub phase: Phase,
    /// The players' average rating in the game, rounded down to 200.
    pub band: u16,
    /// About where the position is a fair challenge.
    pub rating: u16,
    /// How many of the player's moves to play.
    pub length: u8,
    pub tier: PracticeTier,
    pub payoff: PracticePayoff,
    pub area: SkillArea,
    /// The engine's move and every move that keeps the advantage (SAN).
    pub best: String,
    pub good_moves: Vec<String>,
    /// The move played here in the real game, when it lost a lot.
    pub pitfall: Option<String>,
    /// The game on Lichess, at this position.
    pub source: String,
}

impl From<pp::PackPosition> for PracticePosition {
    fn from(p: pp::PackPosition) -> Self {
        PracticePosition {
            id: p.id,
            fen: p.fen,
            lead_in_fen: p.lead_in_fen,
            lead_in: p.lead_in,
            side: p.side.into(),
            phase: p.phase.into(),
            band: p.band,
            rating: p.rating,
            length: p.length,
            tier: p.tier.into(),
            payoff: p.payoff.into(),
            area: area_of(p.area),
            best: p.best,
            good_moves: p.good_moves,
            pitfall: p.pitfall,
            source: p.source,
        }
    }
}

impl From<PracticePosition> for pp::PackPosition {
    fn from(p: PracticePosition) -> Self {
        pp::PackPosition {
            id: p.id,
            fen: p.fen,
            lead_in_fen: p.lead_in_fen,
            lead_in: p.lead_in,
            side: p.side.into(),
            phase: p.phase.into(),
            band: p.band,
            rating: p.rating,
            length: p.length,
            tier: p.tier.into(),
            payoff: p.payoff.into(),
            area: p.area.into(),
            best: p.best,
            good_moves: p.good_moves,
            pitfall: p.pitfall,
            source: p.source,
        }
    }
}

/// Every bundled practice position, easiest first.
#[uniffi::export]
pub fn practice_positions() -> Vec<PracticePosition> {
    pp::bundled()
        .positions
        .iter()
        .cloned()
        .map(Into::into)
        .collect()
}

/// Where the bundled positions came from (the Lichess database, CC0).
#[uniffi::export]
pub fn practice_positions_source() -> String {
    pp::bundled().source.clone()
}

/// A position picked for the player and the bot to play it against.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PracticePick {
    pub position: PracticePosition,
    pub bot_level: u16,
    /// The ratings it was drawn from.
    pub window_low: u16,
    pub window_high: u16,
}

/// Pick the next practice position for the player: inside their practice
/// window (moved by `difficulty`), the areas that need work first, phases
/// mixed, nothing they've played lately. `seed` makes it repeatable. Nil
/// only if no position fits at all.
#[uniffi::export]
pub fn pick_practice_position(
    tracker: Arc<SkillTracker>,
    history: Arc<PracticeHistory>,
    difficulty: PracticeDifficulty,
    seed: u64,
) -> Option<PracticePick> {
    pick_from(&pp::bundled().positions, tracker, history, difficulty, seed)
}

/// The same, from the positions that work on one area.
#[uniffi::export]
pub fn pick_practice_position_for(
    area: SkillArea,
    tracker: Arc<SkillTracker>,
    history: Arc<PracticeHistory>,
    difficulty: PracticeDifficulty,
    seed: u64,
) -> Option<PracticePick> {
    let area = Focus::from(area);
    let positions: Vec<pp::PackPosition> =
        pp::bundled().positions.iter().filter(|p| p.area == area).cloned().collect();
    pick_from(&positions, tracker, history, difficulty, seed)
}

fn pick_from(
    positions: &[pp::PackPosition],
    tracker: Arc<SkillTracker>,
    history: Arc<PracticeHistory>,
    difficulty: PracticeDifficulty,
    seed: u64,
) -> Option<PracticePick> {
    let summary = tracker.summary();
    let prefs = pp::PickPrefs {
        level: tracker.level(),
        challenge: tracker.challenge().level,
        areas: summary
            .areas
            .iter()
            .map(|a| (Focus::from(a.area), standing_of(a.standing)))
            .collect(),
        difficulty: difficulty.into(),
    };
    let h = lock(&history.inner);
    let pick = pp::pick(positions, &prefs, &h, seed)?;
    Some(PracticePick {
        position: pick.position.clone().into(),
        bot_level: pick.bot_level,
        window_low: pick.window.0,
        window_high: pick.window.1,
    })
}

/// The bot's level for a stretch at this difficulty: from the player's
/// level and the profile's challenge level (`SkillTracker.challenge()`).
#[uniffi::export]
pub fn practice_bot_level(level: u16, challenge: u16, difficulty: PracticeDifficulty) -> u16 {
    pp::bot_level(level, challenge, difficulty.into())
}

// ---------- history ----------

/// One finished practice stretch.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PracticeRecord {
    pub id: String,
    pub phase: Phase,
    pub area: SkillArea,
    pub difficulty: PracticeDifficulty,
    pub moves: u8,
    pub errors: u8,
    pub blunders: u8,
}

impl From<pp::PracticeRecord> for PracticeRecord {
    fn from(r: pp::PracticeRecord) -> Self {
        PracticeRecord {
            id: r.id,
            phase: r.phase.into(),
            area: area_of(r.area),
            difficulty: r.difficulty.into(),
            moves: r.moves,
            errors: r.errors,
            blunders: r.blunders,
        }
    }
}

impl From<PracticeRecord> for pp::PracticeRecord {
    fn from(r: PracticeRecord) -> Self {
        pp::PracticeRecord {
            id: r.id,
            phase: r.phase.into(),
            area: r.area.into(),
            difficulty: r.difficulty.into(),
            moves: r.moves,
            errors: r.errors,
            blunders: r.blunders,
        }
    }
}

/// The record of a finished stretch on a practice position.
#[uniffi::export]
pub fn practice_record(
    position: PracticePosition,
    report: StretchReport,
    difficulty: PracticeDifficulty,
) -> PracticeRecord {
    PracticeRecord {
        id: position.id,
        phase: position.phase,
        area: position.area,
        difficulty,
        moves: report.moves.len().min(255) as u8,
        errors: report.errors,
        blunders: report.blunders,
    }
}

/// The practice the player has done, so picks don't repeat. Keep it as JSON
/// (`to_json`) next to the skill profile.
#[derive(uniffi::Object)]
pub struct PracticeHistory {
    inner: Mutex<pp::PracticeHistory>,
}

#[uniffi::export]
impl PracticeHistory {
    /// From saved JSON, or a new empty history when `json` is nil.
    #[uniffi::constructor]
    pub fn new(json: Option<String>) -> Result<Arc<Self>, CoachError> {
        let h = match json {
            Some(j) => pp::PracticeHistory::from_json(&j).map_err(|e| CoachError::BadPgn {
                message: format!("couldn't read the practice history: {e}"),
            })?,
            None => pp::PracticeHistory::new(),
        };
        Ok(Arc::new(PracticeHistory {
            inner: Mutex::new(h),
        }))
    }

    pub fn to_json(&self) -> String {
        lock(&self.inner).to_json()
    }

    /// Add a finished stretch (the oldest go after 300).
    pub fn record(&self, record: PracticeRecord) {
        lock(&self.inner).record(record.into());
    }

    /// Every stretch kept, oldest first.
    pub fn records(&self) -> Vec<PracticeRecord> {
        lock(&self.inner)
            .done
            .iter()
            .cloned()
            .map(Into::into)
            .collect()
    }

    pub fn count(&self) -> u32 {
        lock(&self.inner).done.len() as u32
    }

    /// Stretches with no inaccuracy or worse among the last `n`.
    pub fn clean_recent(&self, n: u32) -> u32 {
        lock(&self.inner).clean_recent(n as usize) as u32
    }
}

// ---------- the stretch ----------

/// A lesson's goal for a play-out (`lesson.rs` `Goal`). Practice has none.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum StretchGoal {
    Checkmate,
    WinMaterial,
    Convert,
    KeepAdvantage,
    Draw,
}

impl From<StretchGoal> for cl::Goal {
    fn from(g: StretchGoal) -> Self {
        match g {
            StretchGoal::Checkmate => cl::Goal::Checkmate,
            StretchGoal::WinMaterial => cl::Goal::WinMaterial,
            StretchGoal::Convert => cl::Goal::Convert,
            StretchGoal::KeepAdvantage => cl::Goal::KeepAdvantage,
            StretchGoal::Draw => cl::Goal::Draw,
        }
    }
}

impl From<cl::Goal> for StretchGoal {
    fn from(g: cl::Goal) -> Self {
        match g {
            cl::Goal::Checkmate => StretchGoal::Checkmate,
            cl::Goal::WinMaterial => StretchGoal::WinMaterial,
            cl::Goal::Convert => StretchGoal::Convert,
            cl::Goal::KeepAdvantage => StretchGoal::KeepAdvantage,
            cl::Goal::Draw => StretchGoal::Draw,
        }
    }
}

/// How to start a stretch: practice fills it from a `PracticePick`, a
/// lesson's play-out step from its `fen`, `lead_in`, `moves`, `goal` and
/// `bot`.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct StretchSetup {
    /// The start position, before `lead_in`.
    pub fen: String,
    /// Moves played first (SAN or UCI); the player takes the side to move
    /// after them.
    pub lead_in: Vec<String>,
    /// How many of the player's moves to play (1 to 20).
    pub moves: u8,
    /// The bot's level, 400 to 2600.
    pub bot_level: u16,
    pub goal: Option<StretchGoal>,
    pub seed: u64,
    /// Areas the bot's slips should leave chances in
    /// (`SkillTracker.teachingAreas()`).
    pub teach: Vec<SkillArea>,
    /// A lesson's topics, by their names in the lesson files ("fork",
    /// "back_rank"); unknown names are ignored.
    pub teach_topics: Vec<String>,
    /// How the moves are judged; set `level` to the player's level.
    pub options: ReviewOptions,
    /// End when something consequential happens instead of after `moves`
    /// (practice): `moves` is then only the first guess, and
    /// `StretchState.target` changes as the stretch goes. Don't show the
    /// player the length.
    #[uniffi(default = false)]
    pub until_settled: bool,
}

impl From<StretchSetup> for cs::StretchSetup {
    fn from(s: StretchSetup) -> Self {
        cs::StretchSetup {
            fen: s.fen,
            lead_in: s.lead_in,
            moves: s.moves,
            until_settled: s.until_settled,
            bot_level: s.bot_level,
            goal: s.goal.map(Into::into),
            seed: s.seed,
            teaching: coach_core::bot::Teaching {
                areas: s.teach.into_iter().map(Into::into).collect(),
                topics: s
                    .teach_topics
                    .into_iter()
                    .filter_map(|t| serde_json::from_value(serde_json::Value::String(t)).ok())
                    .collect(),
            },
            options: s.options.into(),
        }
    }
}

/// How a stretch ended.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum StretchEnd {
    /// The player made all their moves.
    MovesPlayed,
    /// Material changed hands for good and the position calmed down.
    Settled,
    Checkmate {
        winner: Side,
    },
    Stalemate,
    /// Too little left to mate.
    Draw,
    /// Finished before the moves were played.
    Stopped,
}

impl From<cs::StretchEnd> for StretchEnd {
    fn from(e: cs::StretchEnd) -> Self {
        match e {
            cs::StretchEnd::MovesPlayed => StretchEnd::MovesPlayed,
            cs::StretchEnd::Settled => StretchEnd::Settled,
            cs::StretchEnd::Checkmate { winner } => StretchEnd::Checkmate {
                winner: winner.into(),
            },
            cs::StretchEnd::Stalemate => StretchEnd::Stalemate,
            cs::StretchEnd::Draw => StretchEnd::Draw,
            cs::StretchEnd::Stopped => StretchEnd::Stopped,
        }
    }
}

impl From<StretchEnd> for cs::StretchEnd {
    fn from(e: StretchEnd) -> Self {
        match e {
            StretchEnd::MovesPlayed => cs::StretchEnd::MovesPlayed,
            StretchEnd::Settled => cs::StretchEnd::Settled,
            StretchEnd::Checkmate { winner } => cs::StretchEnd::Checkmate {
                winner: winner.into(),
            },
            StretchEnd::Stalemate => cs::StretchEnd::Stalemate,
            StretchEnd::Draw => cs::StretchEnd::Draw,
            StretchEnd::Stopped => cs::StretchEnd::Stopped,
        }
    }
}

/// Where a stretch stands.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct StretchState {
    pub fen: String,
    /// True when the player is to move (and the stretch isn't over).
    pub players_turn: bool,
    /// The player's moves made, and how many the stretch asks for.
    pub player_moves: u8,
    pub target: u8,
    /// Set once it's over.
    pub end: Option<StretchEnd>,
    /// The last move played (UCI), for highlighting.
    pub last_move: Option<String>,
    /// Positions the review still has to analyse.
    pub pending: u32,
}

/// One of the player's moves, judged.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct StretchMove {
    pub judgement: MoveJudgement,
    /// A few plain words: "The best move.", "Walks into a trick."
    pub note: String,
    /// The move explained by the templates. Every move has one; an app with
    /// a model explainer writes its own and keeps this as the fallback.
    pub explanation: Option<Explanation>,
    /// The bot's answer (SAN), if it had one.
    pub reply: Option<String>,
    /// For a mistake the bot didn't punish, a sentence saying so.
    pub let_off: Option<String>,
}

impl From<cs::StretchMove> for StretchMove {
    fn from(m: cs::StretchMove) -> Self {
        StretchMove {
            judgement: m.judgement.into(),
            note: m.note,
            explanation: m.explanation.map(Into::into),
            reply: m.reply,
            let_off: m.let_off,
        }
    }
}

impl From<StretchMove> for cs::StretchMove {
    fn from(m: StretchMove) -> Self {
        cs::StretchMove {
            judgement: m.judgement.into(),
            note: m.note,
            explanation: m.explanation.map(Into::into),
            reply: m.reply,
            let_off: m.let_off,
        }
    }
}

/// A move, by either side, that changed who was ahead.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct StretchSwing {
    /// The move, as an index into the review's moves.
    pub ply: u32,
    /// True for the player's own move, false for the bot's.
    pub mine: bool,
    /// The player's move number: their own, or the one the bot answered.
    pub number: u32,
    /// "Their reply to your move 3 let you back in".
    pub headline: String,
    /// The player's winning chances before and after it, 0 to 1.
    pub chance_before: f32,
    pub chance_after: f32,
    /// The bot's move explained by the templates, for when no model writes
    /// about it. Nil for the player's own moves (see `StretchMove`).
    pub explanation: Option<Explanation>,
}

impl From<coach_core::swings::Swing> for StretchSwing {
    fn from(w: coach_core::swings::Swing) -> Self {
        StretchSwing {
            ply: w.ply as u32,
            mine: w.mine,
            number: w.number as u32,
            headline: w.headline,
            chance_before: w.chance_before,
            chance_after: w.chance_after,
            explanation: w.explanation.map(Into::into),
        }
    }
}

/// How a stretch went: each of the player's moves with a short verdict and
/// its explanation, the key one picked out, and a headline and summary in plain words.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct StretchReport {
    pub start_fen: String,
    pub player: Side,
    pub ended: StretchEnd,
    pub moves: Vec<StretchMove>,
    /// Index into `moves` of the move to look at first: the worst mistake,
    /// else a great find, else the first move.
    pub key: Option<u32>,
    /// The key move explained by the templates (an app may explain it again
    /// with a model explainer).
    pub explanation: Option<Explanation>,
    pub headline: String,
    pub summary: String,
    /// The player's winning chances at the start and end, 0 to 1.
    pub chance_before: f32,
    pub chance_after: f32,
    /// Material the player gained (negative: lost), in pawns.
    pub material: i32,
    pub goal: Option<StretchGoal>,
    pub goal_met: Option<bool>,
    pub errors: u8,
    pub blunders: u8,
    /// The moves, from either side, that changed who was ahead, in order.
    pub swings: Vec<StretchSwing>,
    /// The whole review, the bot's moves too.
    pub review: GameReview,
}

impl From<cs::StretchReport> for StretchReport {
    fn from(r: cs::StretchReport) -> Self {
        StretchReport {
            start_fen: r.start_fen,
            player: r.player.into(),
            ended: r.ended.into(),
            moves: r.moves.into_iter().map(Into::into).collect(),
            key: r.key.map(|k| k as u32),
            explanation: r.explanation.map(Into::into),
            headline: r.headline,
            summary: r.summary,
            chance_before: r.chance_before,
            chance_after: r.chance_after,
            material: r.material,
            goal: r.goal.map(Into::into),
            goal_met: r.goal_met,
            errors: r.errors,
            blunders: r.blunders,
            swings: r.swings.into_iter().map(Into::into).collect(),
            review: r.review.into(),
        }
    }
}

fn stretch_error(e: cs::StretchError) -> CoachError {
    match e {
        cs::StretchError::BadPosition(message) => CoachError::BadPosition { message },
        cs::StretchError::IllegalMove(message) => CoachError::IllegalMove { message },
        e @ (cs::StretchError::NotYourTurn
        | cs::StretchError::NotBotsTurn
        | cs::StretchError::Over) => CoachError::IllegalMove {
            message: e.to_string(),
        },
        cs::StretchError::NoBot(message) => CoachError::EngineNotReady { message },
        cs::StretchError::Engine(e) => e.into(),
    }
}

/// A few moves against the bot from a position, then a review: practice's
/// "your move" stretches and lessons' play-outs. Make one per stretch.
///
/// Call `play` with the player's move, then `bot_move` for the answer
/// (both from the engine queue: `bot_move` searches), `analyse_next` while
/// the player thinks, and `finish` once `state().end` is set (or to stop
/// early).
#[derive(uniffi::Object)]
pub struct PracticeStretch {
    inner: Mutex<cs::Stretch>,
    setup: cs::StretchSetup,
}

#[uniffi::export]
impl PracticeStretch {
    #[uniffi::constructor]
    pub fn new(setup: StretchSetup, players: Arc<HumanPlayers>) -> Result<Arc<Self>, CoachError> {
        let setup: cs::StretchSetup = setup.into();
        let stretch = cs::Stretch::new(&setup, players.inner.clone()).map_err(stretch_error)?;
        Ok(Arc::new(PracticeStretch {
            inner: Mutex::new(stretch),
            setup,
        }))
    }

    /// The position the player starts from, after the lead-in.
    pub fn start_fen(&self) -> String {
        coach_core::game::fen(lock(&self.inner).start())
    }

    /// The lead-in moves from the setup's `fen`, to animate before the
    /// player's turn. Empty without a lead-in.
    pub fn lead_in_steps(&self) -> Vec<LineStep> {
        if self.setup.lead_in.is_empty() {
            return Vec::new();
        }
        // Told from the player's side: the lead-in's moves are mostly the
        // opponent's, and "you" only ever means the player.
        let player = self.player();
        crate::play_line_for(self.setup.fen.clone(), self.setup.lead_in.clone(), player).unwrap_or_default()
    }

    pub fn player(&self) -> Side {
        lock(&self.inner).player().into()
    }

    pub fn bot_level(&self) -> u16 {
        lock(&self.inner).bot_level()
    }

    pub fn goal(&self) -> Option<StretchGoal> {
        lock(&self.inner).goal().map(Into::into)
    }

    pub fn state(&self) -> StretchState {
        state(&lock(&self.inner))
    }

    /// The moves since the start, both sides (UCI).
    pub fn moves(&self) -> Vec<String> {
        lock(&self.inner)
            .moves()
            .iter()
            .map(|&m| UciMove::from_standard(m).to_string())
            .collect()
    }

    /// Play the player's move (UCI or SAN).
    pub fn play(&self, played: String) -> Result<StretchState, CoachError> {
        let mut s = lock(&self.inner);
        s.play(&played).map_err(stretch_error)?;
        Ok(state(&s))
    }

    /// The bot's answer. Searches: call it off the main thread.
    pub fn bot_move(&self, engine: Arc<CoachEngine>) -> Result<BotMove, CoachError> {
        let mut s = lock(&self.inner);
        let mut result = None;
        engine.with(|e| {
            result = Some(s.bot_move(e));
            Ok(())
        })?;
        result.expect("ran").map(Into::into).map_err(stretch_error)
    }

    /// Analyse one more position for the review. Returns how many still
    /// wait. Searches: call it off the main thread.
    pub fn analyse_next(&self, engine: Arc<CoachEngine>) -> Result<u32, CoachError> {
        let mut s = lock(&self.inner);
        let mut result = None;
        engine.with(|e| {
            result = Some(s.analyse_next(e));
            Ok(())
        })?;
        result
            .expect("ran")
            .map(|n| n as u32)
            .map_err(stretch_error)
    }

    /// Review the stretch. Works before the end too (the player stopped).
    pub fn finish(&self, engine: Arc<CoachEngine>) -> Result<StretchReport, CoachError> {
        let s = lock(&self.inner).clone();
        let mut result = None;
        engine.with(|e| {
            result = Some(s.finish(e));
            Ok(())
        })?;
        result.expect("ran").map(Into::into).map_err(stretch_error)
    }
}

impl PracticeStretch {
    /// The player's moves so far as skill evidence (see
    /// `SkillTracker::record_practice`).
    pub(crate) fn evidence(
        &self,
        judgements: &[coach_core::review::MoveJudgement],
        model: &coach_core::human::HumanModel,
    ) -> coach_core::profile::GameEvidence {
        coach_core::profile::practice_evidence(&lock(&self.inner), judgements, model)
    }
}

fn state(s: &cs::Stretch) -> StretchState {
    let end = s.end();
    StretchState {
        fen: coach_core::game::fen(s.position()),
        players_turn: end.is_none() && s.players_turn(),
        player_moves: s.player_moves(),
        target: s.target(),
        end: end.map(Into::into),
        last_move: s
            .moves()
            .last()
            .map(|&m| UciMove::from_standard(m).to_string()),
        pending: s.pending() as u32,
    }
}

/// A few plain words on a judged move ("Walks into a trick."), as a
/// stretch's report gives them.
#[uniffi::export]
pub fn stretch_move_note(judgement: MoveJudgement) -> String {
    cs::move_note(&judgement.into())
}

/// The phase of a position, as practice and the review count it.
#[uniffi::export]
pub fn position_phase(fen: String) -> Result<Phase, CoachError> {
    Ok(cf::phase(&crate::position(&fen)?).into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_positions_cross_the_boundary_both_ways() {
        let all = practice_positions();
        assert!(!all.is_empty());
        let core: pp::PackPosition = all[0].clone().into();
        assert_eq!(PracticePosition::from(core), all[0]);
        assert!(practice_positions_source().contains("CC0"));
    }

    #[test]
    fn picks_follow_the_profile_and_the_history() {
        let tracker = SkillTracker::new(None).unwrap();
        tracker.set_seed(Some(750), "test".into());
        let history = PracticeHistory::new(None).unwrap();
        let pick = pick_practice_position(
            tracker.clone(),
            history.clone(),
            PracticeDifficulty::RightForYou,
            1,
        )
        .unwrap();
        assert!(pick.window_low < pick.window_high);
        assert!((400..=2600).contains(&pick.bot_level));
        let easier = pick_practice_position(
            tracker.clone(),
            history.clone(),
            PracticeDifficulty::Easier,
            1,
        )
        .unwrap();
        assert!(easier.window_high < pick.window_high);
        assert!(easier.bot_level < pick.bot_level);
        history.record(PracticeRecord {
            id: pick.position.id.clone(),
            phase: pick.position.phase,
            area: pick.position.area,
            difficulty: PracticeDifficulty::RightForYou,
            moves: 3,
            errors: 1,
            blunders: 0,
        });
        let again = PracticeHistory::new(Some(history.to_json())).unwrap();
        assert_eq!(again.records(), history.records());
        assert_eq!(again.clean_recent(10), 0);
        for seed in 0..20 {
            let next = pick_practice_position(
                tracker.clone(),
                again.clone(),
                PracticeDifficulty::RightForYou,
                seed,
            )
            .unwrap();
            assert_ne!(next.position.id, pick.position.id);
        }
        assert!(PracticeHistory::new(Some("nonsense".into())).is_err());
        for seed in 0..20 {
            let right = PracticeDifficulty::RightForYou;
            let p = pick_practice_position_for(SkillArea::Converting, tracker.clone(), again.clone(), right, seed);
            assert_eq!(p.unwrap().position.area, SkillArea::Converting);
        }
    }

    #[test]
    fn setups_map_topics_and_goals() {
        let s = StretchSetup {
            fen: "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1".into(),
            lead_in: vec![],
            moves: 3,
            bot_level: 800,
            goal: Some(StretchGoal::Checkmate),
            seed: 1,
            teach: vec![SkillArea::Tactics],
            teach_topics: vec!["fork".into(), "no_such_topic".into()],
            options: crate::default_review_options(),
            until_settled: false,
        };
        let core: cs::StretchSetup = s.into();
        assert_eq!(core.goal, Some(cl::Goal::Checkmate));
        assert_eq!(core.teaching.topics, vec![cl::Topic::Fork]);
        assert_eq!(core.teaching.areas, vec![Focus::Tactics]);
    }
}
