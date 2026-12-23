//! The player's skill profile: how strong they are and where, learned from
//! their games and kept current.
//!
//! The rating comes from how the player's moves line up with Maia's: every
//! move is more likely under the network of some ratings than others (a
//! 700 player and a 1500 player choose differently in the same position),
//! so the moves of a game say which ratings fit. Results against opponents
//! of known strength (the bot, or a rated player on the app's scale) add to
//! that, and a rating the player gives (from chess.com, say) starts it off.
//!
//! The estimate is a belief over a grid of ratings, updated with every game
//! (Bayes' rule). Moves within a game are not independent and Maia is only
//! a model, so each move counts for about a third ([`MOVE_WEIGHT`]); older games
//! count less ([`HALF_LIFE_GAMES`]), so the profile follows the player as
//! they improve. The same estimate, run on the moves of one kind of
//! position, gives the strength in each area (openings, tactics, seeing
//! threats, endgames, converting a win).
//!
//! Everything else reads the summary: reviews judge "would you find this" at
//! the player's level and "would they punish it" at the opponent's, lessons
//! come in the order the weak areas suggest, practice positions sit just
//! above the player's level, the bot plays a little above it, and
//! explanations spell out more for newer players. See docs/SKILL.md.

use serde::{Deserialize, Serialize};
use shakmaty::{Chess, Color, Position, Role};

use crate::bot::{Challenge, HumanBot, MistakeRates, challenge_level, measured_rates};
use crate::facts::{self, Phase};
use crate::game::{Game, Side};
use crate::human::{Band, HumanModel};
use crate::lesson::{Topic, Unit};
use crate::practice::PracticePosition;
use crate::report::Focus;
use crate::review::{MoveJudgement, Verdict};
use crate::stretch::Stretch;

/// Ratings the belief covers, every [`GRID_STEP`].
pub const GRID_MIN: u16 = 400;
pub const GRID_MAX: u16 = 2600;
pub const GRID_STEP: u16 = 50;
/// How much one move's evidence counts (see the module docs).
pub const MOVE_WEIGHT: f32 = 0.35;
/// The networks are trained one by one, so neighbouring ones disagree a
/// little at random; the evidence is smoothed over this many rating points
/// (standard deviation) so no single network's quirks decide.
pub const SMOOTHING: f32 = 75.0;
/// A game counts half as much once this many newer games are in.
pub const HALF_LIFE_GAMES: f32 = 25.0;
/// Games kept; older ones hardly count any more.
pub const KEEP_GAMES: usize = 100;
/// A move in a practice stretch counts this much of a game move: practice
/// is a minor part of the rating, so doing it nudges the estimate along as
/// the player improves without outweighing their games.
pub const PRACTICE_WEIGHT: f32 = 0.5;
/// A stretch counts half as much once this many newer stretches are in.
pub const HALF_LIFE_PRACTICE: f32 = 40.0;
/// Practice stretches kept.
pub const KEEP_PRACTICE: usize = 150;
/// Without a seed: a broad guess centred in the app's audience.
pub const DEFAULT_PRIOR: (f32, f32) = (1000.0, 450.0);
/// How far a seed rating is trusted (standard deviation).
pub const SEED_SD: f32 = 250.0;
/// Each area starts from the overall rating, this sure.
pub const AREA_SD: f32 = 250.0;
/// Fewer moves than this in an area and it says "not enough games yet".
pub const MIN_AREA_MOVES: u32 = 25;
/// An area this far above or below the overall rating (and with the
/// overall rating outside its likely range) is a strength or a weakness.
pub const STANDING_GAP: i32 = 75;
/// Winning chance from which a position counts as one to convert.
pub const CONVERTING_CHANCE: f32 = 0.85;
/// Profile format version.
pub const VERSION: u32 = 1;

/// Every rating on the grid, lowest first.
pub fn grid() -> Vec<u16> {
    (GRID_MIN..=GRID_MAX).step_by(usize::from(GRID_STEP)).collect()
}

/// The five areas, in the order they're listed when nothing else orders
/// them.
pub const AREAS: [Focus; 5] =
    [Focus::BlunderCheck, Focus::OpeningPrinciples, Focus::Tactics, Focus::Converting, Focus::Endgames];

/// A rating the player gave, to start from, or set by hand later on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Seed {
    pub rating: u16,
    /// Where it came from, e.g. "chess.com rapid" or "my guess".
    pub source: String,
    /// Games and practice stretches already kept when it was set. A level
    /// set by hand is where the estimate starts again: these are read as if
    /// played at the level set (their evidence moved by `shift`), so they
    /// still say which areas are stronger or weaker, and what comes after
    /// moves the level on from there.
    #[serde(default)]
    pub earlier_games: u32,
    #[serde(default)]
    pub earlier_practice: u32,
    /// How far the level set is from the estimate it replaced, in grid
    /// steps ([`GRID_STEP`]).
    #[serde(default)]
    pub shift: i32,
}

impl Seed {
    pub fn new(rating: u16, source: impl Into<String>) -> Seed {
        Seed { rating, source: source.into(), earlier_games: 0, earlier_practice: 0, shift: 0 }
    }
}

/// A game's result against an opponent of known strength.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ResultEvidence {
    /// The opponent's rating on the app's scale (for the bot, its level).
    pub opponent: u16,
    /// 1 for a win, 0.5 for a draw, 0 for a loss.
    pub score: f32,
    /// True when the opponent was the app's bot.
    pub bot: bool,
}

/// What one game says about one area (or about the whole game).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaEvidence {
    /// None for the whole game.
    pub area: Option<Focus>,
    /// The player's moves scored.
    pub moves: u32,
    /// Of those, inaccuracies, mistakes and blunders.
    pub errors: u32,
    pub blunders: u32,
    /// Sum over the moves of the log chance of the move at each grid rating
    /// (see [`grid`]), rounded to hundredths.
    pub log_chances: Vec<f32>,
}

const DAY: i64 = 24 * 3600;

/// Days from 1970-01-01 to a date (Howard Hinnant's civil calendar formula).
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Everything one game adds to the profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GameEvidence {
    /// Players, date and length, enough to recognise the game.
    pub label: String,
    pub side: Side,
    /// The whole game first, then each area with at least one move.
    pub areas: Vec<AreaEvidence>,
    pub result: Option<ResultEvidence>,
    /// When the game (or stretch) was played, unix seconds. Games kept
    /// before this was noted have only the day in their label.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub played: Option<u64>,
    /// Names it, so it can be taken back whatever came after.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<String>,
}

impl GameEvidence {
    /// When it was played: noted, or the middle of the day its label names.
    pub fn when(&self) -> Option<u64> {
        self.played.or_else(|| {
            self.label.split(", ").find_map(|part| {
                let mut d = part.split('.').map(|x| x.parse::<i64>().ok());
                let (y, m, day) = (d.next()??, d.next()??, d.next()??);
                let valid = d.next().is_none() && (1970..3000).contains(&y) && (1..=12).contains(&m) && (1..=31).contains(&day);
                valid.then(|| (days_from_civil(y, m, day) * DAY + DAY / 2) as u64)
            })
        })
    }

    pub fn overall(&self) -> Option<&AreaEvidence> {
        self.areas.iter().find(|a| a.area.is_none())
    }

    fn area(&self, area: Focus) -> Option<&AreaEvidence> {
        self.areas.iter().find(|a| a.area == Some(area))
    }
}

/// The stored profile: the seed and the evidence of recent games. The
/// estimate is worked out from these whenever it's asked for, so a change to
/// how it's worked out applies to old games too.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SkillProfile {
    pub version: u32,
    pub seed: Option<Seed>,
    /// Oldest first, at most [`KEEP_GAMES`].
    pub games: Vec<GameEvidence>,
    /// Practice stretches, oldest first, at most [`KEEP_PRACTICE`]: their
    /// moves only (a stretch has no result), each counting
    /// [`PRACTICE_WEIGHT`] of a game move.
    #[serde(default)]
    pub practice: Vec<GameEvidence>,
}

/// A rating estimate with its range.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RatingEstimate {
    /// The middle of the belief, to the nearest 10.
    pub rating: u16,
    /// 80% of the belief lies between `low` and `high`.
    pub low: u16,
    pub high: u16,
    /// The moves fit Maia's strongest network best, and Maia can't tell
    /// stronger players apart: the rating is "this or more" until results
    /// against stronger opponents (the bot) say how much more.
    #[serde(default)]
    pub at_least: bool,
}

/// The level as it stood after one day's games and practice.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LevelPoint {
    /// When the day's last game or practice was played (unix seconds).
    pub at: u64,
    pub estimate: RatingEstimate,
    /// Games counted by then.
    pub games: u32,
}

/// How the level moved between two points.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LevelChange {
    pub since: u64,
    pub from: u16,
    pub to: u16,
}

/// Games on both sides of a [`LevelChange`] before it says anything.
pub const CHANGE_MIN_GAMES: u32 = 5;
/// How far back a [`LevelChange`] looks, when there's that much.
pub const CHANGE_DAYS: i64 = 28;

/// How the level moved over about the last four weeks (or since there were
/// enough games to tell, if that's less). None until there are
/// [`CHANGE_MIN_GAMES`] games before and after.
pub fn level_change(points: &[LevelPoint]) -> Option<LevelChange> {
    let last = points.last()?;
    let known = |p: &&LevelPoint| p.games >= CHANGE_MIN_GAMES;
    let cutoff = last.at.saturating_sub((CHANGE_DAYS * DAY) as u64);
    let from = points.iter().filter(known).rfind(|p| p.at <= cutoff).or_else(|| points.iter().find(known))?;
    (last.games >= from.games + CHANGE_MIN_GAMES).then_some(LevelChange {
        since: from.at,
        from: from.estimate.rating,
        to: last.estimate.rating,
    })
}

/// How an area compares with the player's overall level.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Standing {
    Strength,
    AboutYourLevel,
    NeedsWork,
    /// Too few moves of this kind yet to say.
    NotEnoughYet,
}

impl Standing {
    pub fn name(self) -> &'static str {
        match self {
            Standing::Strength => "a strength",
            Standing::AboutYourLevel => "about your level",
            Standing::NeedsWork => "needs work",
            Standing::NotEnoughYet => "not enough games yet",
        }
    }
}

/// One area of the profile.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AreaSkill {
    pub area: Focus,
    /// None until the area has [`MIN_AREA_MOVES`] moves.
    pub estimate: Option<RatingEstimate>,
    pub standing: Standing,
    /// Moves of this kind scored, over all kept games.
    pub moves: u32,
    /// Share of those moves that were inaccuracies or worse.
    pub error_rate: f32,
    pub blunders: u32,
}

/// The profile as everything else reads it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SkillSummary {
    pub overall: RatingEstimate,
    /// Where the rating sits against Maia's range, which says how the
    /// estimate and the judging work there.
    pub band: Band,
    pub games: u32,
    pub moves: u32,
    /// Games with a result against an opponent of known strength.
    pub rated_results: u32,
    /// Practice stretches counted (a minor part of the estimate).
    #[serde(default)]
    pub practice: u32,
    pub seed: Option<Seed>,
    /// Change in the rating over the last 10 games, once there are 15.
    pub trend: Option<i32>,
    /// Every area, weakest first (areas without enough games last).
    pub areas: Vec<AreaSkill>,
}

impl SkillSummary {
    /// The player's level, for reviews, explanations and lessons.
    pub fn level(&self) -> u16 {
        self.overall.rating
    }

    pub fn area(&self, area: Focus) -> Option<&AreaSkill> {
        self.areas.iter().find(|a| a.area == area)
    }

    /// The areas to work on first: [`SkillSummary::areas`]' order.
    pub fn focus(&self) -> Vec<Focus> {
        self.areas.iter().map(|a| a.area).collect()
    }
}

/// Maia-1's range: the networks are trained on games of players rated 1100
/// to 1900 (Lichess ratings).
pub const MAIA_LOWEST: u16 = 1100;
pub const MAIA_HIGHEST: u16 = 1900;

fn band_of(rating: u16) -> Band {
    if rating < MAIA_LOWEST {
        Band::BelowMaia
    } else if rating > MAIA_HIGHEST {
        Band::AboveMaia
    } else {
        Band::Maia
    }
}

impl SkillProfile {
    pub fn new() -> SkillProfile {
        SkillProfile { version: VERSION, ..Default::default() }
    }

    pub fn with_seed(rating: u16, source: impl Into<String>) -> SkillProfile {
        SkillProfile { version: VERSION, seed: Some(Seed::new(rating, source)), ..Default::default() }
    }

    /// A rating to start from, or the player's level set by hand (nil
    /// clears it). With games or practice already kept, the level set is
    /// where the estimate starts again: those are read as if played at it
    /// (see [`Seed::shift`]), and what comes after moves it on.
    pub fn set_seed(&mut self, seed: Option<Seed>) {
        let Some(mut s) = seed else {
            self.seed = None;
            return;
        };
        s.earlier_games = self.games.len() as u32;
        s.earlier_practice = self.practice.len() as u32;
        s.shift = 0;
        if s.earlier_games + s.earlier_practice > 0 {
            // The estimate from the kept evidence alone, without the old seed.
            let mut without = self.clone();
            without.seed = None;
            let now = estimate(&without.belief(None, Some(DEFAULT_PRIOR))).rating;
            s.shift = ((f32::from(s.rating) - f32::from(now)) / f32::from(GRID_STEP)).round() as i32;
        }
        self.seed = Some(s);
    }

    /// The grid shift for the kept game (or stretch) at `index`: the
    /// level-set-by-hand's, for evidence from before it.
    fn shift_for(&self, index: usize, practice: bool) -> i32 {
        match &self.seed {
            Some(s) if (index as u32) < if practice { s.earlier_practice } else { s.earlier_games } => s.shift,
            _ => 0,
        }
    }

    /// Takes back a game by its key, e.g. when the player recorded it as the
    /// wrong side.
    pub fn remove_game(&mut self, key: &str) -> Option<GameEvidence> {
        let at = self.games.iter().position(|g| g.key.as_deref() == Some(key))?;
        if let Some(s) = &mut self.seed
            && at < s.earlier_games as usize
        {
            s.earlier_games -= 1;
        }
        Some(self.games.remove(at))
    }

    /// Add a game, in the order the games were played: looking back through
    /// older games must not make them count as the newest. (Games from
    /// before the player set their level by hand stay ahead of it.) The
    /// oldest is dropped past [`KEEP_GAMES`].
    pub fn add_game(&mut self, evidence: GameEvidence) {
        let first = self.seed.as_ref().map_or(0, |s| s.earlier_games as usize).min(self.games.len());
        insert_by_date(&mut self.games, first, evidence);
        if self.games.len() > KEEP_GAMES {
            let extra = self.games.len() - KEEP_GAMES;
            self.games.drain(..extra);
            if let Some(s) = &mut self.seed {
                s.earlier_games = s.earlier_games.saturating_sub(extra as u32);
            }
        }
    }

    /// Add a practice stretch's moves (see [`practice_evidence`]). The
    /// oldest is dropped past [`KEEP_PRACTICE`].
    pub fn add_practice(&mut self, mut evidence: GameEvidence) {
        // Moves only: a stretch ends mid-game, so it has no result.
        evidence.result = None;
        self.practice.push(evidence);
        if self.practice.len() > KEEP_PRACTICE {
            let extra = self.practice.len() - KEEP_PRACTICE;
            self.practice.drain(..extra);
            if let Some(s) = &mut self.seed {
                s.earlier_practice = s.earlier_practice.saturating_sub(extra as u32);
            }
        }
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).expect("a profile always serializes")
    }

    /// A saved profile. A profile from a newer version of the app is refused
    /// rather than read wrongly.
    pub fn from_json(json: &str) -> Result<SkillProfile, serde_json::Error> {
        let mut profile: SkillProfile = serde_json::from_str(json)?;
        if profile.version > VERSION {
            return Err(serde::de::Error::custom(format!(
                "skill profile version {} is newer than this app reads ({VERSION})",
                profile.version
            )));
        }
        // Older versions kept games in the order they were looked at.
        let first = profile.seed.as_ref().map_or(0, |s| s.earlier_games as usize).min(profile.games.len());
        for g in profile.games.split_off(first) {
            insert_by_date(&mut profile.games, first, g);
        }
        Ok(profile)
    }

    /// The estimate and the areas, from the seed and the kept games.
    pub fn summary(&self) -> SkillSummary {
        let overall = estimate(&self.belief(None, None));
        let trend = (self.games.len() >= 15).then(|| {
            let games: Vec<usize> = (0..self.games.len() - 10).collect();
            let practice: Vec<usize> = (0..self.practice.len()).collect();
            let earlier = estimate(&self.belief_from(&games, &practice, None, None));
            i32::from(overall.rating) - i32::from(earlier.rating)
        });
        let mean = f32::from(overall.rating);

        let mut areas: Vec<AreaSkill> = AREAS
            .iter()
            .map(|&area| {
                let ev: Vec<&AreaEvidence> = self.games.iter().filter_map(|g| g.area(area)).collect();
                let moves: u32 = ev.iter().map(|a| a.moves).sum();
                let errors: u32 = ev.iter().map(|a| a.errors).sum();
                let blunders: u32 = ev.iter().map(|a| a.blunders).sum();
                let estimate = (moves >= MIN_AREA_MOVES)
                    .then(|| estimate(&self.belief(Some(area), Some((mean, AREA_SD)))));
                let standing = match &estimate {
                    None => Standing::NotEnoughYet,
                    // A strength or a weakness only when the gap is big and
                    // the player's overall rating is outside the area's
                    // likely range, so a few unlucky moves don't decide it.
                    Some(e) => {
                        let gap = i32::from(e.rating) - i32::from(overall.rating);
                        if gap >= STANDING_GAP && e.low > overall.rating {
                            Standing::Strength
                        } else if gap <= -STANDING_GAP && e.high < overall.rating {
                            Standing::NeedsWork
                        } else {
                            Standing::AboutYourLevel
                        }
                    }
                };
                AreaSkill {
                    area,
                    estimate,
                    standing,
                    moves,
                    error_rate: if moves == 0 { 0.0 } else { errors as f32 / moves as f32 },
                    blunders,
                }
            })
            .collect();
        // Weakest first: by the gap to the overall rating, then by how often
        // the area goes wrong; areas without enough moves go last.
        let key = |a: &AreaSkill| match &a.estimate {
            Some(e) => (0, i32::from(e.rating) - i32::from(overall.rating), -(a.error_rate * 1000.0) as i32),
            None => (1, 0, -(a.error_rate * 1000.0) as i32),
        };
        areas.sort_by_key(key);

        SkillSummary {
            band: if overall.at_least { Band::AboveMaia } else { band_of(overall.rating) },
            overall,
            games: self.games.len() as u32,
            moves: self.games.iter().filter_map(GameEvidence::overall).map(|a| a.moves).sum(),
            rated_results: self.games.iter().filter(|g| g.result.is_some()).count() as u32,
            practice: self.practice.len() as u32,
            seed: self.seed.clone(),
            trend,
            areas,
        }
    }

    /// The level after each day the player played or practised, oldest first:
    /// how today's estimate would have read then. It is worked out from the
    /// kept games by when they were played, so games brought in from
    /// chess.com fill in the past, and a level set by hand reads back over
    /// the games before it (see [`Seed::shift`]) instead of showing as a
    /// jump. The last point is today's level.
    pub fn level_history(&self) -> Vec<LevelPoint> {
        let games: Vec<Option<u64>> = self.games.iter().map(GameEvidence::when).collect();
        let practice: Vec<Option<u64>> = self.practice.iter().map(GameEvidence::when).collect();
        let mut times: Vec<u64> = games.iter().chain(&practice).flatten().copied().collect();
        times.sort_unstable();
        // The last moment of each day.
        let ends: Vec<u64> = times
            .iter()
            .enumerate()
            .filter(|&(i, t)| times.get(i + 1).is_none_or(|n| n / DAY as u64 != t / DAY as u64))
            .map(|(_, &t)| t)
            .collect();
        // Anything with no date at all counts from the start.
        let by = |when: &[Option<u64>], end: u64| -> Vec<usize> {
            (0..when.len()).filter(|&i| when[i].is_none_or(|t| t <= end)).collect()
        };
        ends.into_iter()
            .map(|at| {
                let g = by(&games, at);
                LevelPoint {
                    at,
                    games: g.len() as u32,
                    estimate: estimate(&self.belief_from(&g, &by(&practice, at), None, None)),
                }
            })
            .collect()
    }

    /// [`SkillProfile::belief_from`] everything kept.
    fn belief(&self, area: Option<Focus>, prior: Option<(f32, f32)>) -> (Vec<f32>, bool) {
        let games: Vec<usize> = (0..self.games.len()).collect();
        let practice: Vec<usize> = (0..self.practice.len()).collect();
        self.belief_from(&games, &practice, area, prior)
    }

    /// Log belief over the grid from the kept games and stretches at these
    /// indexes (oldest first): the prior, then
    /// each game's moves (all of them, or one area's) and result, newer
    /// games counting more. The flag says whether something other than the
    /// moves places the rating above Maia's range: a result against a known
    /// opponent, or a prior (the seed, or for an area the overall rating)
    /// above it.
    fn belief_from(
        &self,
        games: &[usize],
        practice: &[usize],
        area: Option<Focus>,
        prior: Option<(f32, f32)>,
    ) -> (Vec<f32>, bool) {
        let grid = grid();
        let (mean, sd) = prior.unwrap_or_else(|| match &self.seed {
            Some(s) => (f32::from(s.rating), SEED_SD),
            None => DEFAULT_PRIOR,
        });
        let mut moves = vec![0.0f32; grid.len()];
        let mut results = vec![0.0f32; grid.len()];
        let mut any_result = false;
        let n = games.len();
        for (nth, &i) in games.iter().enumerate() {
            let g = &self.games[i];
            let weight = 0.5f32.powf((n - 1 - nth) as f32 / HALF_LIFE_GAMES);
            let ev = match area {
                None => g.overall(),
                Some(a) => g.area(a),
            };
            if let Some(ev) = ev
                && ev.log_chances.len() == grid.len()
            {
                add_shifted(&mut moves, &ev.log_chances, weight * MOVE_WEIGHT, self.shift_for(i, false));
            }
            // A result says something about the whole player, not one area.
            if area.is_none()
                && let Some(res) = &g.result
            {
                any_result = true;
                for (l, &r) in results.iter_mut().zip(&grid) {
                    let expected = expected_score(r, res.opponent);
                    *l += weight * (res.score * expected.ln() + (1.0 - res.score) * (1.0 - expected).ln());
                }
            }
        }
        // Practice: moves only, each a fraction of a game move, newer
        // stretches counting more.
        let m = practice.len();
        for (nth, &i) in practice.iter().enumerate() {
            let g = &self.practice[i];
            let weight = PRACTICE_WEIGHT * 0.5f32.powf((m - 1 - nth) as f32 / HALF_LIFE_PRACTICE);
            let ev = match area {
                None => g.overall(),
                Some(a) => g.area(a),
            };
            if let Some(ev) = ev
                && ev.log_chances.len() == grid.len()
            {
                add_shifted(&mut moves, &ev.log_chances, weight * MOVE_WEIGHT, self.shift_for(i, true));
            }
        }
        let moves = smooth(&moves, SMOOTHING / f32::from(GRID_STEP));
        let anchored = any_result || mean > f32::from(MAIA_HIGHEST);
        let log = grid
            .iter()
            .enumerate()
            .map(|(i, &r)| -0.5 * ((f32::from(r) - mean) / sd).powi(2) + moves[i] + results[i])
            .collect();
        (log, anchored)
    }
}

/// Puts a game in by when it was played, never before index `first`.
fn insert_by_date(games: &mut Vec<GameEvidence>, first: usize, evidence: GameEvidence) {
    let mut at = games.len();
    if let Some(t) = evidence.when() {
        while at > first && games[at - 1].when().is_some_and(|x| x > t) {
            at -= 1;
        }
    }
    games.insert(at, evidence);
}

/// Adds `weight` times `curve` to `total`, moved `shift` grid steps up
/// (the value at each rating is the curve's `shift` steps lower); the ends
/// are held.
fn add_shifted(total: &mut [f32], curve: &[f32], weight: f32, shift: i32) {
    let n = curve.len() as i32;
    for (i, l) in total.iter_mut().enumerate() {
        let j = (i as i32 - shift).clamp(0, n - 1) as usize;
        *l += weight * curve[j];
    }
}

/// Gaussian smoothing of a curve, `sd` in grid steps; the ends are held.
fn smooth(curve: &[f32], sd: f32) -> Vec<f32> {
    if sd <= 0.0 {
        return curve.to_vec();
    }
    let reach = (3.0 * sd).ceil() as isize;
    let n = curve.len() as isize;
    (0..n)
        .map(|i| {
            let (mut sum, mut total) = (0.0, 0.0);
            for d in -reach..=reach {
                let j = (i + d).clamp(0, n - 1) as usize;
                let w = (-0.5 * (d as f32 / sd).powi(2)).exp();
                sum += w * curve[j];
                total += w;
            }
            sum / total
        })
        .collect()
}

/// The Elo expected score of a player rated `me` against `them`.
pub fn expected_score(me: u16, them: u16) -> f32 {
    let e = 1.0 / (1.0 + 10f32.powf((f32::from(them) - f32::from(me)) / 400.0));
    e.clamp(1e-4, 1.0 - 1e-4)
}

fn probabilities(log: &[f32]) -> Vec<f32> {
    let top = log.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let p: Vec<f32> = log.iter().map(|l| (l - top).exp()).collect();
    let sum: f32 = p.iter().sum();
    p.iter().map(|x| x / sum).collect()
}

fn mean_of(log: &[f32]) -> f32 {
    probabilities(log).iter().zip(grid()).map(|(p, r)| p * f32::from(r)).sum()
}

/// The estimate from a log belief. Maia's evidence is flat above its
/// strongest network, so unless something else places the rating there (see
/// [`SkillProfile::belief`]), a belief that goes past it reads as "that or
/// more" (see [`RatingEstimate::at_least`]).
fn estimate((log, anchored): &(Vec<f32>, bool)) -> RatingEstimate {
    let p = probabilities(log);
    let grid = grid();
    let quantile = |q: f32| -> u16 {
        let mut acc = 0.0;
        for (pi, &r) in p.iter().zip(&grid) {
            acc += pi;
            if acc >= q {
                return r;
            }
        }
        GRID_MAX
    };
    let mean = mean_of(log);
    let mut rating = ((mean / 10.0).round() * 10.0) as u16;
    let at_least = !anchored && rating > MAIA_HIGHEST;
    if at_least {
        rating = MAIA_HIGHEST;
    }
    RatingEstimate { rating, low: quantile(0.1).min(rating), high: quantile(0.9).max(rating), at_least }
}

/// Which areas a move of the player's belongs to. Decided from the
/// position and the engine's view of it, never from the move played, so a
/// bad move and a good one count the same way.
pub fn areas_of(j: &MoveJudgement, before: &Chess, previous_capture: bool) -> Vec<Focus> {
    let mut out = Vec::new();
    let me: Color = j.mover.into();
    if under_threat(before, me) {
        out.push(Focus::BlunderCheck);
    }
    if j.phase == Phase::Opening {
        out.push(Focus::OpeningPrinciples);
    }
    // A tactic for you: the engine's line wins two pawns' worth or more, or
    // mates, and it isn't just taking back what they took.
    let chance = j.best_story.as_ref().is_some_and(|b| b.value() >= 2);
    if chance && !previous_capture {
        out.push(Focus::Tactics);
    }
    let winning = j.win_chance_before >= CONVERTING_CHANCE;
    if winning && j.phase != Phase::Opening {
        out.push(Focus::Converting);
    }
    if j.phase == Phase::Endgame && !winning {
        out.push(Focus::Endgames);
    }
    out
}

/// One of `me`'s pieces (a knight or more) is attacked by something
/// cheaper, or attacked and undefended: a threat to see before moving.
pub fn under_threat(pos: &Chess, me: Color) -> bool {
    let board = pos.board();
    let occupied = board.occupied();
    for sq in board.by_color(me) {
        let Some(piece) = board.piece_at(sq) else { continue };
        if matches!(piece.role, Role::Pawn | Role::King) {
            continue;
        }
        let attackers = board.attacks_to(sq, !me, occupied);
        if !attackers.any() {
            continue;
        }
        let defended = board.attacks_to(sq, me, occupied).any();
        let cheaper =
            attackers.into_iter().filter_map(|a| board.piece_at(a)).any(|a| facts_value(a.role) < facts_value(piece.role));
        if cheaper || !defended {
            return true;
        }
    }
    false
}

fn facts_value(role: Role) -> i32 {
    facts::value(role)
}

/// A short label for a game: "White v Black, date, N moves".
fn label(game: &Game) -> String {
    let h = &game.headers;
    let mut out = format!("{} v {}", h.white.as_deref().unwrap_or("?"), h.black.as_deref().unwrap_or("?"));
    if let Some(d) = &h.date {
        out.push_str(&format!(", {d}"));
    }
    out.push_str(&format!(", {} moves", game.moves.len().div_ceil(2)));
    out
}

/// What a reviewed game says about the player of `side`: the chance of each
/// of their moves at every grid rating, overall and by area, and the result
/// when `opponent` (the opponent's rating on the app's scale, or the bot's
/// level) is known.
///
/// Positions with only one legal move say nothing and are skipped. Ratings
/// in a game's headers are not used for the result: they may be on another
/// site's scale (chess.com's run lower than Lichess's, which Maia uses);
/// pass them as `opponent` when they're on this scale.
pub fn game_evidence(
    game: &Game,
    judgements: &[MoveJudgement],
    side: Side,
    model: &HumanModel,
    opponent: Option<(u16, bool)>,
) -> GameEvidence {
    game_evidence_with_hints(game, judgements, side, model, opponent, &[])
}

/// A practice stretch's moves, for [`SkillProfile::add_practice`]: the
/// player's moves from the stretch's start, `judgements` being its review's
/// moves (`StretchReport::review`). A stretch has no result.
pub fn practice_evidence(stretch: &Stretch, judgements: &[MoveJudgement], model: &HumanModel) -> GameEvidence {
    game_evidence(&stretch.game(), judgements, stretch.player(), model, None)
}

/// [`game_evidence`] for a game against the bot where the player asked for
/// hints before the moves in `hinted` (indexes into the game's moves).
/// Hints mustn't lift the rating: a move played straight after a hint
/// counts only when it went wrong (an inaccuracy or worse), so help can
/// only count against the player, never for them; and with any hint the
/// result counts half (a win as a draw, a draw as a quarter, a loss as a
/// loss). See docs/SKILL.md.
pub fn game_evidence_with_hints(
    game: &Game,
    judgements: &[MoveJudgement],
    side: Side,
    model: &HumanModel,
    opponent: Option<(u16, bool)>,
    hinted: &[usize],
) -> GameEvidence {
    let grid = grid();
    let positions = game.positions();
    let mut overall = AreaEvidence { area: None, moves: 0, errors: 0, blunders: 0, log_chances: vec![0.0; grid.len()] };
    let mut areas: Vec<AreaEvidence> = AREAS
        .iter()
        .map(|&a| AreaEvidence { area: Some(a), moves: 0, errors: 0, blunders: 0, log_chances: vec![0.0; grid.len()] })
        .collect();
    for j in judgements {
        if j.mover != side || j.ply >= game.moves.len() {
            continue;
        }
        let before = &positions[j.ply];
        if before.legal_moves().len() <= 1 {
            continue;
        }
        if hinted.contains(&j.ply) && !j.verdict.is_error() {
            continue;
        }
        let played = game.moves[j.ply];
        let chances = model.log_chances(&positions[..=j.ply], played, &grid);
        let previous_capture = j.ply > 0 && game.moves[j.ply - 1].is_capture();
        let add = |ev: &mut AreaEvidence| {
            ev.moves += 1;
            if j.verdict.is_error() {
                ev.errors += 1;
            }
            if j.verdict == Verdict::Blunder {
                ev.blunders += 1;
            }
            for (l, c) in ev.log_chances.iter_mut().zip(&chances) {
                *l += c;
            }
        };
        add(&mut overall);
        for area in areas_of(j, before, previous_capture) {
            if let Some(ev) = areas.iter_mut().find(|a| a.area == Some(area)) {
                add(ev);
            }
        }
    }
    let round = |ev: &mut AreaEvidence| {
        for l in &mut ev.log_chances {
            *l = (*l * 100.0).round() / 100.0;
        }
    };
    round(&mut overall);
    let mut out = vec![overall];
    for mut a in areas.into_iter().filter(|a| a.moves > 0) {
        round(&mut a);
        out.push(a);
    }
    let score = match game.headers.result.as_deref() {
        Some("1-0") => Some(if side == Side::White { 1.0 } else { 0.0 }),
        Some("0-1") => Some(if side == Side::Black { 1.0 } else { 0.0 }),
        Some("1/2-1/2") => Some(0.5),
        _ => None,
    };
    let result = match (opponent, score) {
        (Some((rating, bot)), Some(score)) => {
            let score = if hinted.is_empty() { score } else { score / 2.0 };
            Some(ResultEvidence { opponent: rating, score, bot })
        }
        _ => None,
    };
    GameEvidence { label: label(game), side, areas: out, result, played: None, key: None }
}

// ---------- what reads the profile ----------

/// How the app's bot plays at a rating.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BotPlayer {
    /// [`crate::bot::HumanBot`]: moves a person would play, from this Maia
    /// network's likely moves, with slips and missed chances at the rates
    /// real players at the level make them. `rates` are those real players'
    /// rates (measured on Lichess), what the bot's games come out at; the bot
    /// aims a little higher internally (see `HumanBot::new`), so don't feed
    /// them back in with `HumanBot::with_rates`.
    Human { network: u16, rates: MistakeRates },
    /// Stockfish, held to a rating with UCI_LimitStrength and UCI_Elo, or at
    /// full strength (`elo` None).
    Stockfish { elo: Option<u16> },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BotSettings {
    /// The level the bot plays at, on the app's scale.
    pub rating: u16,
    pub player: BotPlayer,
    /// What the review judges the bot's punishing replies with: the same
    /// rating, as [`crate::review::ReviewOptions::opponent_level`].
    pub band: Band,
}

/// Stockfish's UCI_Elo goes up to this; above it, full strength.
pub const STOCKFISH_MAX_ELO: u16 = 3190;

/// The bot for a rating: [`crate::bot::HumanBot`] up to
/// [`crate::bot::BOT_HIGHEST`] (below Maia's range with the lowest network's
/// moves and beginners' mistake rates, above it with the 1900 network's
/// moves leaning towards the engine's), Stockfish held to the rating above
/// that, Stockfish at full strength past what UCI_Elo allows.
pub fn bot_for(rating: u16, model: &HumanModel) -> Option<BotSettings> {
    let pick = model.pick(rating)?;
    let player = match HumanBot::new(rating, model, 0) {
        Some(bot) => BotPlayer::Human { network: bot.network, rates: measured_rates(rating) },
        None => BotPlayer::Stockfish { elo: (rating <= STOCKFISH_MAX_ELO).then_some(rating) },
    };
    Some(BotSettings { rating, player, band: pick.band })
}

/// Where the bot should play for this player: just above their level,
/// nudged by their recent results against it and eased after a run of
/// losses (see [`crate::bot::challenge_level`]).
pub fn bot_challenge(profile: &SkillProfile, summary: &SkillSummary) -> Challenge {
    challenge_level(summary.level(), &profile.games)
}

/// Where a unit sits for this player.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// At their level: take it now.
    Now,
    /// Below their level: worth a quick review.
    Review,
    /// Above their level: later.
    Later,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlannedUnit {
    pub id: String,
    pub number: u32,
    pub title: String,
    /// The area the unit works on, when it maps to one.
    pub area: Option<Focus>,
    pub fit: Fit,
}

/// The area a lesson topic works on, if any (middlegame plans and reading
/// notation don't map to one of the five).
pub fn topic_area(topic: Topic) -> Option<Focus> {
    use Topic::*;
    Some(match topic {
        Threats | HangingPieces | PieceValues | Counting | ForcingMoves | SafetyCheck => Focus::BlunderCheck,
        Center | Development | KingSafety | Tempo | Gambits | OpeningTraps | OpenGames | ClosedGames
        | Counterattack => Focus::OpeningPrinciples,
        Fork | Pin | Skewer | DiscoveredAttack | RemovingTheDefender | Overloading | BackRank => Focus::Tactics,
        BasicMates | LadderMate | Stalemate | Conversion | Opposition | PassedPawns => Focus::Converting,
        PerpetualCheck | InsufficientMaterial | DrawnEndings | RookEndgames | Fortress => Focus::Endgames,
        PieceActivity | Trades | OpenFiles | PawnStructure | KingAttack | Notation => return None,
    })
}

/// The area most of a unit's lessons work on.
pub fn unit_area(unit: &Unit) -> Option<Focus> {
    let mut counts: Vec<(Focus, usize)> = Vec::new();
    for t in unit.lessons.iter().flat_map(|l| l.topics.iter()) {
        if let Some(a) = topic_area(*t) {
            match counts.iter_mut().find(|(f, _)| *f == a) {
                Some((_, n)) => *n += 1,
                None => counts.push((a, 1)),
            }
        }
    }
    counts.into_iter().max_by_key(|(_, n)| *n).map(|(a, _)| a)
}

/// Units in the order to take them: the ones at the player's level first,
/// weakest area first (then the path's own order), then the ones below
/// their level to review, then the ones above it for later.
pub fn lesson_plan(summary: &SkillSummary, units: &[Unit]) -> Vec<PlannedUnit> {
    let level = summary.level();
    let rank = |area: Option<Focus>| -> usize {
        area.and_then(|a| summary.areas.iter().position(|s| s.area == a)).unwrap_or(summary.areas.len())
    };
    let mut planned: Vec<PlannedUnit> = units
        .iter()
        .map(|u| {
            let fit = if level < u.level[0].saturating_sub(100) {
                Fit::Later
            } else if level > u.level[1] + 100 {
                Fit::Review
            } else {
                Fit::Now
            };
            PlannedUnit { id: u.id.clone(), number: u.number, title: u.title.clone(), area: unit_area(u), fit }
        })
        .collect();
    let fit_order = |f: Fit| match f {
        Fit::Now => 0,
        Fit::Review => 1,
        Fit::Later => 2,
    };
    planned.sort_by_key(|p| (fit_order(p.fit), rank(p.area), p.number));
    planned
}

/// The practice ratings that fit: from a little below the player to a
/// little above (positions they'd find about half the time).
pub fn practice_window(summary: &SkillSummary) -> (u16, u16) {
    let r = summary.level();
    (r.saturating_sub(100).max(GRID_MIN), r + 200)
}

/// The area a practice position works on.
pub fn practice_area(p: &PracticePosition) -> Focus {
    use crate::practice::Payoff;
    match p.payoff {
        Payoff::Convert => Focus::Converting,
        _ if p.pitfall.is_some() => Focus::BlunderCheck,
        Payoff::Mate { .. } | Payoff::Material { .. } => Focus::Tactics,
        Payoff::Positional => Focus::OpeningPrinciples,
    }
}

/// Practice positions in the order to offer them: those inside the
/// practice window first, nearest to just above the player's level, the
/// weak areas' positions earlier.
pub fn rank_practice<'a>(summary: &SkillSummary, positions: &'a [PracticePosition]) -> Vec<&'a PracticePosition> {
    let (low, high) = practice_window(summary);
    let target = i32::from(summary.level()) + 50;
    let rank = |a: Focus| summary.areas.iter().position(|s| s.area == a).unwrap_or(summary.areas.len());
    let mut out: Vec<&PracticePosition> = positions.iter().collect();
    out.sort_by_key(|p| {
        let inside = (low..=high).contains(&p.rating_estimate);
        let distance = (i32::from(p.rating_estimate) - target).abs() / 100;
        (!inside, distance, rank(practice_area(p)))
    });
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn evidence(curve: impl Fn(u16) -> f32, moves: u32, result: Option<ResultEvidence>) -> GameEvidence {
        let log_chances: Vec<f32> = grid().into_iter().map(curve).collect();
        GameEvidence {
            label: "test".into(),
            side: Side::White,
            areas: vec![
                AreaEvidence { area: None, moves, errors: 0, blunders: 0, log_chances: log_chances.clone() },
                AreaEvidence { area: Some(Focus::Tactics), moves, errors: moves / 4, blunders: 0, log_chances },
            ],
            result,
            played: None,
            key: None,
        }
    }

    /// A game whose moves fit `rating` best: log chances falling away from
    /// it, the way Maia's do (about 0.4 nats per 100 points per 30 moves).
    fn game_at(rating: u16) -> GameEvidence {
        evidence(move |r| -0.004 * ((f32::from(r) - f32::from(rating)) / 10.0).powi(2) / 10.0 * 30.0 / 3.0, 30, None)
    }

    #[test]
    fn grid_covers_the_range() {
        let g = grid();
        assert_eq!((g[0], *g.last().unwrap(), g.len()), (400, 2600, 45));
    }

    #[test]
    fn prior_alone_and_with_seed() {
        let s = SkillProfile::new().summary();
        assert!((950..=1100).contains(&s.overall.rating), "{:?}", s.overall);
        assert!(s.overall.high - s.overall.low > 800, "wide without games");
        assert!(s.areas.iter().all(|a| a.standing == Standing::NotEnoughYet));
        let seeded = SkillProfile::with_seed(750, "chess.com rapid").summary();
        assert!((700..=800).contains(&seeded.overall.rating));
        assert_eq!(seeded.band, Band::BelowMaia);
    }

    #[test]
    fn games_pull_the_estimate_and_narrow_it() {
        let mut p = SkillProfile::with_seed(800, "guess");
        for _ in 0..20 {
            p.add_game(game_at(1400));
        }
        let s = p.summary();
        assert!(s.overall.rating >= 1300, "{:?}", s.overall);
        assert!(s.overall.high - s.overall.low < 300, "{:?}", s.overall);
        assert_eq!(s.games, 20);
    }

    #[test]
    fn newer_games_count_more() {
        let mut p = SkillProfile::new();
        for _ in 0..30 {
            p.add_game(game_at(900));
        }
        for _ in 0..30 {
            p.add_game(game_at(1300));
        }
        let s = p.summary();
        assert!(s.overall.rating > 1100, "follows the improvement: {:?}", s.overall);
        assert!(s.trend.unwrap() >= 0);
    }

    #[test]
    fn results_against_the_bot_count() {
        let mut win = SkillProfile::with_seed(1000, "guess");
        let mut lose = win.clone();
        for _ in 0..10 {
            let flat = |_| 0.0;
            win.add_game(evidence(flat, 30, Some(ResultEvidence { opponent: 1200, score: 1.0, bot: true })));
            lose.add_game(evidence(flat, 30, Some(ResultEvidence { opponent: 1200, score: 0.0, bot: true })));
        }
        let (w, l) = (win.summary(), lose.summary());
        assert!(w.overall.rating > 1150 && l.overall.rating < 900, "{:?} {:?}", w.overall, l.overall);
        assert_eq!(w.rated_results, 10);
    }

    #[test]
    fn areas_need_moves_and_compare_with_overall() {
        let mut p = SkillProfile::new();
        for _ in 0..10 {
            let mut g = game_at(1300);
            // Tactics fit 900 instead.
            g.areas[1] = game_at(900).areas.remove(1);
            p.add_game(g);
        }
        let s = p.summary();
        let tactics = s.area(Focus::Tactics).unwrap();
        assert_eq!(tactics.standing, Standing::NeedsWork, "{tactics:?} vs {:?}", s.overall);
        assert_eq!(s.areas[0].area, Focus::Tactics, "weakest first");
        assert!((tactics.error_rate - 0.233).abs() < 0.01);
        assert_eq!(s.area(Focus::Endgames).unwrap().standing, Standing::NotEnoughYet);
    }

    #[test]
    fn past_maia_it_reads_this_or_more_until_results_say() {
        // Moves that fit better and better up to 1900, then can't tell.
        let rising = |r: u16| -((1900u16.saturating_sub(r)) as f32) / 100.0 * 3.0;
        let mut p = SkillProfile::new();
        for _ in 0..10 {
            p.add_game(evidence(rising, 30, None));
        }
        let s = p.summary();
        assert!(s.overall.at_least && s.overall.rating == 1900, "{:?}", s.overall);
        assert_eq!(s.band, Band::AboveMaia);
        // Wins against a 2300 bot settle it higher.
        for _ in 0..10 {
            p.add_game(evidence(rising, 30, Some(ResultEvidence { opponent: 2300, score: 1.0, bot: true })));
        }
        let s = p.summary();
        assert!(!s.overall.at_least && s.overall.rating > 2200, "{:?}", s.overall);
        // The areas follow the overall rating up, instead of stopping at 1900.
        let tactics = s.area(Focus::Tactics).unwrap().estimate.clone().unwrap();
        assert!(!tactics.at_least && tactics.rating > 2100, "{tactics:?}");
    }

    #[test]
    fn a_strong_seed_is_taken_as_given() {
        let s = SkillProfile::with_seed(2200, "lichess").summary();
        assert!(!s.overall.at_least && (2150..=2250).contains(&s.overall.rating), "{:?}", s.overall);
        assert_eq!(s.band, Band::AboveMaia);
    }

    #[test]
    fn newer_profiles_are_refused_and_a_game_can_be_taken_back() {
        let mut p = SkillProfile::new();
        p.add_game(GameEvidence { key: Some("mine".into()), ..game_at(1000) });
        p.set_seed(Some(Seed::new(1200, "set by hand")));
        p.add_game(game_at(1500));
        assert!(p.remove_game("other").is_none());
        assert!(p.remove_game("mine").is_some(), "though another came after");
        assert_eq!(p.games, [game_at(1500)]);
        assert_eq!(p.seed.as_ref().unwrap().earlier_games, 0);
        let newer = p.to_json().replacen(&format!("\"version\":{VERSION}"), "\"version\":99", 1);
        assert!(SkillProfile::from_json(&newer).is_err());
    }

    /// A practice stretch of `moves` moves that fit `rating`.
    fn stretch_at(rating: u16, moves: u32) -> GameEvidence {
        let per_move = move |r: u16| -0.004 * ((f32::from(r) - f32::from(rating)) / 10.0).powi(2) / 10.0 / 3.0;
        evidence(move |r| per_move(r) * moves as f32, moves, None)
    }

    #[test]
    fn practice_nudges_the_rating_a_little() {
        let mut p = SkillProfile::with_seed(1000, "guess");
        for _ in 0..20 {
            p.add_game(game_at(1000));
        }
        let before = p.summary().overall.rating;
        let mut as_games = p.clone();
        for _ in 0..40 {
            p.add_practice(stretch_at(1300, 5));
            as_games.add_game(stretch_at(1300, 5));
        }
        let (after, full) = (p.summary(), as_games.summary());
        assert!(after.overall.rating > before, "practice moves it up: {before} -> {:?}", after.overall);
        assert!(
            after.overall.rating < full.overall.rating,
            "less than the same moves in games: {:?} vs {:?}",
            after.overall,
            full.overall
        );
        assert_eq!((after.practice, after.games), (40, 20));
        // No result is kept from practice, and old profiles without practice read.
        let mut with_result = stretch_at(1300, 5);
        with_result.result = Some(ResultEvidence { opponent: 1200, score: 1.0, bot: true });
        p.add_practice(with_result);
        assert!(p.practice.last().unwrap().result.is_none());
        let old = r#"{"version":1,"seed":null,"games":[]}"#;
        assert!(SkillProfile::from_json(old).unwrap().practice.is_empty());
        for _ in 0..KEEP_PRACTICE {
            p.add_practice(stretch_at(1300, 5));
        }
        assert_eq!(p.practice.len(), KEEP_PRACTICE);
    }

    #[test]
    fn a_level_set_by_hand_starts_again_and_play_moves_it() {
        let mut p = SkillProfile::new();
        for _ in 0..20 {
            p.add_game(game_at(800));
        }
        assert!(p.summary().overall.rating < 900);
        // The player bumps their level up: the estimate starts there.
        p.set_seed(Some(Seed::new(1100, "set by hand")));
        let set = p.summary().overall.rating;
        assert!((1000..=1150).contains(&set), "{set}");
        // And their games from then on move it.
        let mut down = p.clone();
        for _ in 0..15 {
            down.add_game(game_at(800));
        }
        let after = down.summary().overall.rating;
        assert!(after < 950, "games after it move it: {set} -> {after}");
        // Old profiles' seeds read, counting nothing as earlier.
        let old = r#"{"version":1,"seed":{"rating":900,"source":"guess"},"games":[]}"#;
        assert_eq!(SkillProfile::from_json(old).unwrap().seed.unwrap().earlier_games, 0);
    }

    #[test]
    fn keeps_the_last_hundred_games_and_round_trips() {
        let mut p = SkillProfile::with_seed(900, "guess");
        for _ in 0..KEEP_GAMES + 5 {
            p.add_game(game_at(1000));
        }
        assert_eq!(p.games.len(), KEEP_GAMES);
        let back = SkillProfile::from_json(&p.to_json()).unwrap();
        assert_eq!(back, p);
    }

    /// `game_at`, played on day `day`.
    fn game_on(day: u64, rating: u16) -> GameEvidence {
        GameEvidence { played: Some(day * DAY as u64 + 1000), ..game_at(rating) }
    }

    #[test]
    fn games_are_kept_in_the_order_they_were_played() {
        // The newest games first, as they're looked through, comes out the
        // same as in the order they were played.
        let mut looked_back = SkillProfile::with_seed(1000, "guess");
        let mut in_order = looked_back.clone();
        for day in (0..40).rev() {
            looked_back.add_game(game_on(day, 800 + 10 * day as u16));
        }
        for day in 0..40 {
            in_order.add_game(game_on(day, 800 + 10 * day as u16));
        }
        assert_eq!(looked_back, in_order);
        // A profile saved in the order games were looked at reads in order.
        let mut mixed = in_order.clone();
        mixed.games.reverse();
        assert_eq!(SkillProfile::from_json(&mixed.to_json()).unwrap(), in_order);
        // An old game added late never goes ahead of a level set by hand.
        in_order.set_seed(Some(Seed::new(1300, "set by hand")));
        in_order.add_game(game_on(3, 900));
        assert_eq!(in_order.games.last().unwrap().played, Some(3 * DAY as u64 + 1000));
    }

    #[test]
    fn a_label_gives_the_day_of_an_older_game() {
        let mut g = game_at(900);
        assert_eq!(g.when(), None);
        g.label = "You v Bot (about 800), 2026.12.17, 34 moves".into();
        assert_eq!(g.when(), Some(1_797_508_800));
        g.label = "a.b v c, ????.??.??, 3 moves".into();
        assert_eq!(g.when(), None);
        g.played = Some(5);
        assert_eq!(g.when(), Some(5));
    }

    #[test]
    fn the_level_over_time_ends_at_todays() {
        let mut p = SkillProfile::with_seed(800, "guess");
        assert!(p.level_history().is_empty());
        for day in 0..30u64 {
            for _ in 0..2 {
                p.add_game(game_on(day, 800 + 20 * day as u16));
            }
        }
        let mut stretch = stretch_at(1300, 5);
        stretch.played = Some(31 * DAY as u64);
        p.add_practice(stretch);
        let points = p.level_history();
        assert_eq!(points.len(), 31, "one a day");
        assert_eq!(points.last().unwrap().estimate, p.summary().overall);
        assert_eq!(points.last().unwrap().games, 60);
        assert!(points.windows(2).all(|w| w[0].at < w[1].at));
        let change = level_change(&points).unwrap();
        assert!(change.to > change.from + 150, "{change:?}");
        assert_eq!(change.since / DAY as u64, 2, "four weeks back");
        // Too few games to say.
        assert_eq!(level_change(&points[..4]), None);
        assert_eq!(level_change(&[]), None);
        // A level set by hand reads back over the past, not as a jump.
        p.set_seed(Some(Seed::new(1800, "set by hand")));
        let points = p.level_history();
        assert!(points[10].estimate.rating > 1300, "{:?}", points[10]);
        assert_eq!(points.last().unwrap().estimate, p.summary().overall);
    }

    #[test]
    fn threats_are_seen_from_the_position() {
        use shakmaty::CastlingMode;
        use shakmaty::fen::Fen;
        let pos = |f: &str| -> Chess { f.parse::<Fen>().unwrap().into_position(CastlingMode::Standard).unwrap() };
        // White's knight on e5 attacked by a pawn: a threat.
        assert!(under_threat(&pos("4k3/8/3p4/4N3/8/8/8/4K3 w - - 0 1"), Color::White));
        // Defended knight attacked by a rook: no threat.
        assert!(!under_threat(&pos("4k3/8/8/r3N3/3P4/8/8/4K3 w - - 0 1"), Color::White));
        // Undefended knight attacked by a rook: a threat.
        assert!(under_threat(&pos("4k3/8/8/r3N3/8/8/8/4K3 w - - 0 1"), Color::White));
    }

    /// Every position even, the first legal move best: a review with no
    /// engine.
    struct Even;
    impl crate::Engine for Even {
        fn name(&self) -> String {
            "even".into()
        }
        fn analyse(
            &mut self,
            fen: &str,
            _: &crate::SearchLimits,
            _: u32,
        ) -> Result<crate::Analysis, crate::EngineError> {
            let pos = crate::game::parse_fen(fen).unwrap();
            let Some(m) = pos.legal_moves().first().copied() else { return Ok(crate::Analysis::default()) };
            let uci = shakmaty::uci::UciMove::from_standard(m).to_string();
            Ok(crate::review::analysis(vec![(crate::Score::Cp(0), vec![uci.as_str()])]))
        }
    }

    #[test]
    fn hinted_moves_count_only_against_and_a_hinted_win_counts_half() {
        let Some(model) = crate::maia::tests::test_model(&[1100]) else { return };
        let pgn = "[White \"You\"]\n[Black \"Bot\"]\n[Result \"1-0\"]\n\n1. e4 e5 2. Qh5 Nc6 3. Bc4 Nf6 4. Qxf7# 1-0\n";
        let game = Game::from_pgn(pgn).unwrap();
        let review = crate::review::review_game(&mut Even, &game, &crate::ReviewOptions::default(), &mut |_, _| {}).unwrap();
        let mut moves = review.moves.clone();
        let plain = game_evidence(&game, &moves, Side::White, &model, Some((800, true)));
        assert_eq!(plain.overall().unwrap().moves, 4);
        assert_eq!(plain.result.as_ref().unwrap().score, 1.0);

        // Hints before White's second and third moves (plies 2 and 4), and
        // the third went wrong.
        let third = moves.iter_mut().find(|j| j.ply == 4).unwrap();
        third.verdict = Verdict::Mistake;
        let helped = game_evidence_with_hints(&game, &moves, Side::White, &model, Some((800, true)), &[2, 4]);
        let overall = helped.overall().unwrap();
        assert_eq!(overall.moves, 3, "the good hinted move is left out, the mistake still counts");
        assert_eq!(overall.errors, 1);
        assert_eq!(helped.result.as_ref().unwrap().score, 0.5, "a win with hints counts as a draw");

        // The estimate from a hinted game is never higher than without the
        // hints, all else equal.
        let mut with = SkillProfile::with_seed(750, "test");
        let mut without = with.clone();
        for _ in 0..5 {
            with.add_game(helped.clone());
            without.add_game(game_evidence(&game, &moves, Side::White, &model, Some((800, true))));
        }
        assert!(with.summary().overall.rating <= without.summary().overall.rating);

        // A loss with hints stays a loss; no hints, nothing changes.
        let lost = Game::from_pgn(&pgn.replace("1-0", "0-1")).unwrap();
        let ev = game_evidence_with_hints(&lost, &moves, Side::White, &model, Some((800, true)), &[2]);
        assert_eq!(ev.result.unwrap().score, 0.0);
        assert_eq!(game_evidence_with_hints(&game, &moves, Side::White, &model, Some((800, true)), &[]), game_evidence(&game, &moves, Side::White, &model, Some((800, true))));
    }

    #[test]
    fn bots_by_band() {
        let Some(model) = crate::maia::tests::test_model(&[1100, 1900]) else { return };
        let low = bot_for(800, &model).unwrap();
        assert!(matches!(low.player, BotPlayer::Human { network: 1100, .. }));
        let BotPlayer::Human { rates, .. } = low.player else { unreachable!() };
        assert!(rates.blunder > measured_rates(1500).blunder);
        assert_eq!(low.band, Band::BelowMaia);
        let mid = bot_for(1500, &model).unwrap();
        assert_eq!(mid.band, Band::Maia);
        let strong = bot_for(2200, &model).unwrap();
        assert!(matches!(strong.player, BotPlayer::Human { network: 1900, .. }));
        assert_eq!(strong.band, Band::AboveMaia);
        assert!(matches!(bot_for(2600, &model).unwrap().player, BotPlayer::Human { .. }));
        assert_eq!(bot_for(2700, &model).unwrap().player, BotPlayer::Stockfish { elo: Some(2700) });
        assert_eq!(bot_for(3300, &model).unwrap().player, BotPlayer::Stockfish { elo: None });
    }

    #[test]
    fn lesson_plan_puts_weak_areas_at_level_first() {
        let units: Vec<Unit> = ["01-blunder-check", "03-tactics", "04-middlegame-plans", "05-endgames-ahead"]
            .iter()
            .map(|f| {
                let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("../../lessons/{f}.toml"));
                Unit::from_toml(&std::fs::read_to_string(path).unwrap()).unwrap()
            })
            .collect();
        assert_eq!(unit_area(&units[0]), Some(Focus::BlunderCheck));
        assert_eq!(unit_area(&units[2]), None);
        let mut p = SkillProfile::with_seed(650, "guess");
        for _ in 0..10 {
            let mut g = game_at(650);
            g.areas[1] = game_at(400).areas.remove(1);
            p.add_game(g);
        }
        let s = p.summary();
        let plan = lesson_plan(&s, &units);
        assert_eq!(plan[0].number, 3, "tactics is the weak area: {plan:?}");
        assert_eq!(plan.last().unwrap().fit, Fit::Later, "middlegame plans start at 800");
    }
}
