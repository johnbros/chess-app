// SPDX-License-Identifier: GPL-3.0-or-later
//! The player's skill profile for Swift: a rating estimated from their
//! reviewed games, strengths by area, and what reads it (the review level,
//! the bot, the practice window).
//!
//! The app keeps the profile as JSON (`SkillTracker::to_json`) and loads it
//! back on start. See `docs/SKILL.md`.

use std::sync::{Arc, Mutex};

use coach_core::bot as cb;
use coach_core::game::Game;
use coach_core::human as ch;
use coach_core::profile as cp;
use coach_core::report::Focus;
use coach_core::review as cr;

use crate::{CoachError, HumanPlayers, lock};
use crate::practice::{PracticeStretch, StretchReport};
use crate::types::{Band, MoveJudgement, Side};

/// The five areas the profile tracks.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum SkillArea {
    /// Not leaving pieces hanging, seeing the opponent's threats.
    BlunderCheck,
    Openings,
    Tactics,
    /// Turning a winning position into a win.
    Converting,
    Endgames,
}

impl SkillArea {
    pub(crate) fn from_focus(f: Focus) -> SkillArea {
        match f {
            Focus::BlunderCheck => SkillArea::BlunderCheck,
            Focus::OpeningPrinciples => SkillArea::Openings,
            Focus::Tactics => SkillArea::Tactics,
            Focus::Converting => SkillArea::Converting,
            Focus::Endgames => SkillArea::Endgames,
        }
    }
}

impl From<SkillArea> for Focus {
    fn from(a: SkillArea) -> Focus {
        match a {
            SkillArea::BlunderCheck => Focus::BlunderCheck,
            SkillArea::Openings => Focus::OpeningPrinciples,
            SkillArea::Tactics => Focus::Tactics,
            SkillArea::Converting => Focus::Converting,
            SkillArea::Endgames => Focus::Endgames,
        }
    }
}

/// The area's name for people.
#[uniffi::export]
pub fn skill_area_name(area: SkillArea) -> String {
    match area {
        SkillArea::BlunderCheck => "Checking for blunders",
        SkillArea::Openings => "Openings",
        SkillArea::Tactics => "Tactics",
        SkillArea::Converting => "Winning won positions",
        SkillArea::Endgames => "Endgames",
    }
    .to_owned()
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum Standing {
    Strength,
    AboutYourLevel,
    NeedsWork,
    NotEnoughYet,
}

impl From<cp::Standing> for Standing {
    fn from(s: cp::Standing) -> Self {
        match s {
            cp::Standing::Strength => Standing::Strength,
            cp::Standing::AboutYourLevel => Standing::AboutYourLevel,
            cp::Standing::NeedsWork => Standing::NeedsWork,
            cp::Standing::NotEnoughYet => Standing::NotEnoughYet,
        }
    }
}

/// A rating with its range: 80% of the belief lies between `low` and `high`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct RatingEstimate {
    pub rating: u16,
    pub low: u16,
    pub high: u16,
    /// "This or more": the moves look like Maia's strongest network, and
    /// only results against a strong bot can say how much more.
    pub at_least: bool,
}

impl From<cp::RatingEstimate> for RatingEstimate {
    fn from(e: cp::RatingEstimate) -> Self {
        RatingEstimate { rating: e.rating, low: e.low, high: e.high, at_least: e.at_least }
    }
}

/// The level as it stood after one day's games and practice.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LevelPoint {
    /// In seconds since 1970.
    pub at: u64,
    pub estimate: RatingEstimate,
    /// Games counted by then.
    pub games: u32,
}

/// How the level moved since a day.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LevelChange {
    pub since: u64,
    pub from: u16,
    pub to: u16,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct AreaSkill {
    pub area: SkillArea,
    /// Nil until the area has enough moves.
    pub estimate: Option<RatingEstimate>,
    pub standing: Standing,
    pub moves: u32,
    /// Share of those moves that were inaccuracies or worse.
    pub error_rate: f32,
    pub blunders: u32,
}

/// The profile as the app reads it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct SkillSummary {
    pub overall: RatingEstimate,
    /// Where the rating sits against Maia's range (1100 to 1900).
    pub band: Band,
    pub games: u32,
    pub moves: u32,
    /// Games with a result against an opponent of known strength.
    pub rated_results: u32,
    /// Practice stretches counted (a minor part of the estimate).
    pub practice: u32,
    pub seed_rating: Option<u16>,
    pub seed_source: Option<String>,
    /// Change over the last 10 games, once there are 15.
    pub trend: Option<i32>,
    /// Weakest first; areas without enough games last.
    pub areas: Vec<AreaSkill>,
}

impl From<cp::SkillSummary> for SkillSummary {
    fn from(s: cp::SkillSummary) -> Self {
        SkillSummary {
            overall: s.overall.into(),
            band: s.band.into(),
            games: s.games,
            moves: s.moves,
            rated_results: s.rated_results,
            practice: s.practice,
            seed_rating: s.seed.as_ref().map(|x| x.rating),
            seed_source: s.seed.map(|x| x.source),
            trend: s.trend,
            areas: s
                .areas
                .into_iter()
                .map(|a| AreaSkill {
                    area: SkillArea::from_focus(a.area),
                    estimate: a.estimate.map(Into::into),
                    standing: a.standing.into(),
                    moves: a.moves,
                    error_rate: a.error_rate,
                    blunders: a.blunders,
                })
                .collect(),
        }
    }
}

/// How often a person at a level goes wrong: blunders and mistakes per
/// move, missed chances per chance (the opponent's last move a blunder).
#[derive(Copy, Clone, Debug, PartialEq, uniffi::Record)]
pub struct MistakeRates {
    pub blunder: f32,
    pub mistake: f32,
    pub miss: f32,
}

impl From<cb::MistakeRates> for MistakeRates {
    fn from(r: cb::MistakeRates) -> Self {
        MistakeRates { blunder: r.blunder, mistake: r.mistake, miss: r.miss }
    }
}

/// How the bot plays at a level.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum BotPlayer {
    /// `BotOpponent`: moves a person would play (this Maia network's likely
    /// moves), slipping and missing chances at the rates real players at its
    /// level do (measured on Lichess).
    Human { network: u16, rates: MistakeRates },
    /// Stockfish held to `elo` (UCI_LimitStrength), or at full strength.
    Stockfish { elo: Option<u16> },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BotSettings {
    /// The level the bot plays at; pass it as `ReviewOptions.opponent_level`
    /// when reviewing a game against it.
    pub rating: u16,
    pub player: BotPlayer,
    pub band: Band,
}

impl From<cp::BotSettings> for BotSettings {
    fn from(b: cp::BotSettings) -> Self {
        BotSettings {
            rating: b.rating,
            player: match b.player {
                cp::BotPlayer::Human { network, rates } => BotPlayer::Human { network, rates: rates.into() },
                cp::BotPlayer::Stockfish { elo } => BotPlayer::Stockfish { elo },
            },
            band: b.band.into(),
        }
    }
}

/// Where the bot sits against the player, and why: `stretch` above them for
/// a score of a bit under half, `nudge` from recent results against it, less
/// `ease` after a run of losses.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct Challenge {
    pub level: u16,
    pub player: u16,
    pub stretch: i32,
    pub nudge: i32,
    pub ease: i32,
    pub losing_streak: u32,
    pub recent_games: u32,
    pub recent_score: f32,
}

impl From<cb::Challenge> for Challenge {
    fn from(c: cb::Challenge) -> Self {
        Challenge {
            level: c.level,
            player: c.player,
            stretch: c.stretch,
            nudge: c.nudge,
            ease: c.ease,
            losing_streak: c.losing_streak as u32,
            recent_games: c.recent_games as u32,
            recent_score: c.recent_score,
        }
    }
}

/// The player's skill profile. Load it from the saved JSON (or start a new
/// one), record each reviewed game, and save it again.
#[derive(uniffi::Object)]
pub struct SkillTracker {
    inner: Mutex<cp::SkillProfile>,
}

#[uniffi::export]
impl SkillTracker {
    /// A profile from saved JSON, or a new empty one when `json` is nil.
    #[uniffi::constructor]
    pub fn new(json: Option<String>) -> Result<Arc<Self>, CoachError> {
        let profile = match json {
            Some(j) => cp::SkillProfile::from_json(&j).map_err(|e| CoachError::BadPgn {
                message: format!("couldn't read the skill profile: {e}"),
            })?,
            None => cp::SkillProfile::new(),
        };
        Ok(Arc::new(SkillTracker { inner: Mutex::new(profile) }))
    }

    pub fn to_json(&self) -> String {
        lock(&self.inner).to_json()
    }

    /// A rating the player gives to start from (say their chess.com rapid
    /// rating), or nil to clear it. Games count more as they come in.
    pub fn set_seed(&self, rating: Option<u16>, source: String) {
        lock(&self.inner).set_seed(rating.map(|rating| cp::Seed::new(rating, source)));
    }

    /// Record a reviewed game: `pgn` is the game, `judgements` the review's
    /// moves (`GameReview.moves`), `side` the side the player played.
    /// `opponent_rating` is the opponent's rating on the app's scale, or the
    /// bot's level with `against_bot`; nil when unknown (ratings from another
    /// site may be on another scale, so only pass those the player confirms).
    /// `hinted_plies` are the moves played after a hint (`PlayGame.hinted_plies`,
    /// `SavedGameSummary.hinted_plies`): they count only when they went
    /// wrong, and with any hint the result counts half (docs/SKILL.md).
    /// `played` is when the game was played (unix seconds; nil for the day
    /// the PGN gives, else now): games count in the order they were played,
    /// whenever they're looked at. `key` names it for `remove_game`.
    #[allow(clippy::too_many_arguments)]
    pub fn record_game(
        &self,
        pgn: String,
        judgements: Vec<MoveJudgement>,
        side: Side,
        players: Arc<HumanPlayers>,
        opponent_rating: Option<u16>,
        against_bot: bool,
        hinted_plies: Vec<u32>,
        played: Option<u64>,
        key: Option<String>,
    ) -> Result<(), CoachError> {
        let game = Game::from_pgn(&pgn)?;
        let moves: Vec<cr::MoveJudgement> = judgements.into_iter().map(Into::into).collect();
        let hinted: Vec<usize> = hinted_plies.into_iter().map(|p| p as usize).collect();
        let mut ev = cp::game_evidence_with_hints(
            &game,
            &moves,
            side.into(),
            &players.inner,
            opponent_rating.map(|r| (r, against_bot)),
            &hinted,
        );
        let now = coach_core::games::now();
        ev.played = Some(played.or(ev.when()).unwrap_or(now).min(now));
        ev.key = key;
        lock(&self.inner).add_game(ev);
        Ok(())
    }

    /// Record a finished practice stretch: its moves count a little toward
    /// the rating (half a game move each, no result; docs/SKILL.md).
    /// `report` is the stretch's `finish` result.
    pub fn record_practice(&self, stretch: Arc<PracticeStretch>, report: StretchReport, players: Arc<HumanPlayers>) {
        let moves: Vec<cr::MoveJudgement> = report.review.moves.into_iter().map(Into::into).collect();
        let mut ev = stretch.evidence(&moves, &players.inner);
        ev.played = Some(coach_core::games::now());
        lock(&self.inner).add_practice(ev);
    }

    /// Takes back the game recorded with this key (as the wrong side, say).
    /// Returns false when it isn't there.
    pub fn remove_game(&self, key: String) -> bool {
        lock(&self.inner).remove_game(&key).is_some()
    }

    /// Games recorded (the newest 100 are kept).
    pub fn game_count(&self) -> u32 {
        lock(&self.inner).games.len() as u32
    }

    pub fn summary(&self) -> SkillSummary {
        lock(&self.inner).summary().into()
    }

    /// The level after each day of games and practice, oldest first, by when
    /// the games were played. The last is today's level.
    pub fn level_history(&self) -> Vec<LevelPoint> {
        lock(&self.inner)
            .level_history()
            .into_iter()
            .map(|p| LevelPoint { at: p.at, estimate: p.estimate.into(), games: p.games })
            .collect()
    }

    /// How the level moved over about the last four weeks; nil until there
    /// are enough games to tell.
    pub fn level_change(&self) -> Option<LevelChange> {
        let points = lock(&self.inner).level_history();
        cp::level_change(&points).map(|c| LevelChange { since: c.since, from: c.from, to: c.to })
    }

    /// The level reviews and explanations are pitched at.
    pub fn level(&self) -> u16 {
        lock(&self.inner).summary().level()
    }

    /// Where the bot should play for this player: just above them, nudged
    /// by recent results against it, eased after a run of losses.
    pub fn challenge(&self) -> Challenge {
        let profile = lock(&self.inner);
        cp::bot_challenge(&profile, &profile.summary()).into()
    }

    /// The bot to play against, at `challenge().level`.
    pub fn bot(&self, players: Arc<HumanPlayers>) -> Option<BotSettings> {
        let level = self.challenge().level;
        cp::bot_for(level, &players.inner).map(Into::into)
    }

    /// What the bot's slips should leave chances in: the areas that need
    /// work (or the weakest one).
    pub fn teaching_areas(&self) -> Vec<SkillArea> {
        cb::Teaching::from_summary(&lock(&self.inner).summary()).areas.into_iter().map(SkillArea::from_focus).collect()
    }

    /// The rating range practice positions are drawn from (a little below to
    /// a little above the player's level), as [low, high].
    pub fn practice_window(&self) -> Vec<u16> {
        let (lo, hi) = cp::practice_window(&lock(&self.inner).summary());
        vec![lo, hi]
    }
}

/// The bot for a chosen level (to let the player pick one).
#[uniffi::export]
pub fn bot_for_level(level: u16, players: Arc<HumanPlayers>) -> Option<BotSettings> {
    cp::bot_for(level, &players.inner).map(Into::into)
}

/// Which band a level is in, and so what judges it there.
#[uniffi::export]
pub fn band_for_level(level: u16, players: Arc<HumanPlayers>) -> Option<Band> {
    players.inner.pick(level).map(|p: ch::HumanPick| p.band.into())
}
