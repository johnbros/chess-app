//! Unit practice: a set of real positions at the end of each Learn unit,
//! where the unit's ideas come up, played out against the bot and judged
//! like Practice (docs/UNIT_PRACTICE.md).
//!
//! The positions come from the Lichess puzzle database and rated games (both
//! CC0) and a few made-up endings, filed by lesson at build time by
//! `coach unit-pack`: a position is kept only when the engine's best move
//! (or a move as good) is the lesson's idea, so the set teaches what the
//! unit taught. Some also hold a trap: a tempting move with another of the
//! unit's ideas that the engine shows going wrong, so the player has to
//! tell which idea fits.
//!
//! [`pick_set`] mixes the unit's lessons (and a little of the unit before),
//! favours lessons that are due for review, and brings back positions the
//! player missed once a day has passed. [`UnitProgress`] keeps that record
//! with a simple spaced repetition per lesson, and calls a lesson mastered
//! once its idea has been found in a few different positions.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::facts::Phase;
use crate::game::Side;
use crate::lesson::Goal;

/// The bundled positions, as JSON.
pub const BUNDLED_JSON: &str = include_str!("../../../data/unit_practice/positions.json");

/// The bundled pack, read once.
pub fn bundled() -> &'static UnitPack {
    static PACK: OnceLock<UnitPack> = OnceLock::new();
    PACK.get_or_init(|| serde_json::from_str(BUNDLED_JSON).unwrap_or_default())
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct UnitPack {
    pub version: u32,
    /// Where the positions came from, and their licence.
    pub source: String,
    /// How they were checked.
    pub engine: String,
    pub positions: Vec<UnitPosition>,
}

/// A tempting move with another idea that goes wrong here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trap {
    /// The tempting move (SAN).
    #[serde(rename = "move")]
    pub mv: String,
    /// The lesson whose idea it looks like (full id).
    pub lesson: String,
    /// The engine's answer to it (SAN).
    pub reply: String,
    /// How much winning chance it throws away, 0 to 1.
    pub loss: f32,
}

/// One position: a moment where a lesson's idea is the move, the player to
/// move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnitPosition {
    /// Where it came from: "p:" and the puzzle id, "g:" and the game id and
    /// ply, or "m:" and a number for a made-up ending.
    pub id: String,
    /// The position, the player to move.
    pub fen: String,
    /// The position before the opponent's last move, and that move (SAN).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lead_in_fen: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lead_in: Vec<String>,
    pub side: Side,
    pub phase: Phase,
    /// About where the position is a fair challenge.
    pub rating: u16,
    /// A first guess at how many of the player's moves it takes to settle.
    pub length: u8,
    /// The lesson it practises (full id, `unit/lesson`).
    pub lesson: String,
    /// The engine's best move and every move as good (SAN).
    pub best: String,
    pub good_moves: Vec<String>,
    /// The good moves that show the lesson's idea (the best move first).
    pub idea_moves: Vec<String>,
    /// The idea in a sentence, from the board: "Nc7+ forks the king and
    /// the rook."
    pub idea: String,
    /// What the stretch aims for, when it isn't simply "your move": a draw
    /// to save, or a mate to finish.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub goal: Option<Goal>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trap: Option<Trap>,
    /// Two ideas side by side, for a position with a trap: "Nc7+ forks the
    /// king and rook, but Qxc7 takes the knight. Bb5 pins the knight to
    /// the king instead."
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub note: String,
    /// The puzzle or game on Lichess, or empty for a made-up ending.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub source: String,
}

impl UnitPosition {
    /// The unit's id, from the lesson's full id.
    pub fn unit(&self) -> &str {
        self.lesson.split_once('/').map_or("", |(u, _)| u)
    }
}

/// The positions for one lesson.
pub fn for_lesson<'a>(pack: &'a UnitPack, lesson: &str) -> Vec<&'a UnitPosition> {
    pack.positions.iter().filter(|p| p.lesson == lesson).collect()
}

// ---------- how a position went ----------

/// What the player's first move in a position was, against the lesson.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Outcome {
    /// They played the lesson's idea (or another move that shows it).
    FoundIdea,
    /// A move as strong that isn't the lesson's idea: good chess, and it
    /// doesn't count against them, but it isn't evidence of the idea.
    OtherStrong,
    /// They went for the trap, the idea that doesn't fit here.
    FellForTrap,
    /// Anything else that wasn't good enough.
    Missed,
}

impl Outcome {
    /// Counts as a miss for the review schedule.
    pub fn is_miss(self) -> bool {
        matches!(self, Outcome::FellForTrap | Outcome::Missed)
    }
}

/// How the player's first move went. `strong` is the stretch's verdict on
/// it: best, excellent or good. A move the lesson calls its idea counts
/// even if the stretch's quicker search rates it a shade lower.
pub fn outcome(position: &UnitPosition, first_move: &str, strong: bool) -> Outcome {
    let same = |a: &str, b: &str| a.trim_end_matches(['+', '#']) == b.trim_end_matches(['+', '#']);
    if position.idea_moves.iter().any(|m| same(m, first_move)) {
        Outcome::FoundIdea
    } else if position.trap.as_ref().is_some_and(|t| same(&t.mv, first_move)) {
        Outcome::FellForTrap
    } else if strong || position.good_moves.iter().any(|m| same(m, first_move)) {
        Outcome::OtherStrong
    } else {
        Outcome::Missed
    }
}

// ---------- progress ----------

/// Days between reviews of a lesson's idea, by how many times in a row it
/// has been found (the box). Box 0: due straight away, in the next set.
pub const REVIEW_DAYS: [i64; 6] = [0, 1, 3, 7, 16, 35];
/// A missed position comes back after this long, so it isn't in the set
/// right after.
pub const MISSED_BACK_AFTER: i64 = 20 * 3600;
/// A lesson is mastered once its idea has been found in this many
/// different positions, the last two tries both found.
pub const MASTERY_POSITIONS: usize = 3;
/// Positions played this recently aren't picked again (unless missed and
/// due).
pub const NO_REPEAT_SECONDS: i64 = 3 * 24 * 3600;
const DAY: i64 = 24 * 3600;

/// The record for one lesson's idea.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonPractice {
    /// Spaced-repetition box, 0 to 5.
    #[serde(default)]
    pub level: u8,
    /// When it is next due (unix seconds); 0 when never tried.
    #[serde(default)]
    pub due: i64,
    /// Positions where the idea was found (ids).
    #[serde(default)]
    pub found_in: BTreeSet<String>,
    #[serde(default)]
    pub misses: u32,
    /// The latest outcomes, newest last (at most 6).
    #[serde(default)]
    pub recent: Vec<Outcome>,
    #[serde(default)]
    pub mastered: bool,
}

impl LessonPractice {
    pub fn tries(&self) -> usize {
        self.found_in.len() + self.misses as usize
    }
}

/// One position played.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PositionPractice {
    /// When it was last played (unix seconds).
    pub played: i64,
    pub outcome: Outcome,
    /// Missed: when it comes back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub back: Option<i64>,
}

#[derive(Debug, thiserror::Error)]
pub enum UnitProgressError {
    #[error("couldn't read the unit practice record: {0}")]
    Parse(String),
    #[error("unit practice record format {0} isn't supported (this build reads 1)")]
    Version(u32),
}

/// The player's unit practice: per lesson and per position. The app keeps
/// it as JSON next to the lesson progress.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct UnitProgress {
    pub version: u32,
    #[serde(default)]
    pub lessons: BTreeMap<String, LessonPractice>,
    #[serde(default)]
    pub positions: BTreeMap<String, PositionPractice>,
}

impl Default for UnitProgress {
    fn default() -> Self {
        UnitProgress { version: 1, lessons: BTreeMap::new(), positions: BTreeMap::new() }
    }
}

/// Where a lesson stands in unit practice.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LessonStanding {
    pub lesson: String,
    pub tries: u32,
    pub found: u32,
    pub mastered: bool,
    /// Tried before and due for review now.
    pub due: bool,
}

impl UnitProgress {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_json(json: &str) -> Result<Self, UnitProgressError> {
        let p: UnitProgress = serde_json::from_str(json).map_err(|e| UnitProgressError::Parse(e.to_string()))?;
        if p.version != 1 {
            return Err(UnitProgressError::Version(p.version));
        }
        Ok(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Record how a position went, at `now` (unix seconds).
    pub fn record(&mut self, position: &UnitPosition, outcome: Outcome, now: i64) {
        let back = outcome.is_miss().then_some(now + MISSED_BACK_AFTER);
        self.positions.insert(position.id.clone(), PositionPractice { played: now, outcome, back });
        let l = self.lessons.entry(position.lesson.clone()).or_default();
        l.recent.push(outcome);
        if l.recent.len() > 6 {
            l.recent.remove(0);
        }
        match outcome {
            Outcome::FoundIdea => {
                l.found_in.insert(position.id.clone());
                l.level = (l.level + 1).min(REVIEW_DAYS.len() as u8 - 1);
                l.due = now + REVIEW_DAYS[l.level as usize] * DAY;
            }
            Outcome::FellForTrap | Outcome::Missed => {
                l.misses += 1;
                l.level = 0;
                l.due = now;
            }
            // Good chess, but not the idea: the schedule stays; a lesson
            // never tried is due now.
            Outcome::OtherStrong => {
                if l.due == 0 {
                    l.due = now;
                }
            }
        }
        let last_two_ok = l
            .recent
            .iter()
            .rev()
            .filter(|o| **o != Outcome::OtherStrong)
            .take(2)
            .all(|o| *o == Outcome::FoundIdea);
        if l.found_in.len() >= MASTERY_POSITIONS && last_two_ok {
            l.mastered = true;
        }
    }

    pub fn standing(&self, lesson: &str, now: i64) -> LessonStanding {
        let l = self.lessons.get(lesson);
        LessonStanding {
            lesson: lesson.to_owned(),
            tries: l.map_or(0, |l| l.tries() as u32),
            found: l.map_or(0, |l| l.found_in.len() as u32),
            mastered: l.is_some_and(|l| l.mastered),
            due: l.is_some_and(|l| l.tries() > 0 && l.due <= now),
        }
    }
}

// ---------- picking a set ----------

/// How many positions a unit's set has.
pub const SET_SIZE: usize = 8;

/// Pick a set for the end of `unit` (its id). `units` is the path's units
/// in order (`learn::units()`), for the unit before. Positions come from
/// the player's window (a little below to a little above `level`), mixed
/// over the unit's lessons with lessons due for review first, one or two
/// from the unit before, at least one with a trap when there is one, and
/// missed positions back once their time has come. `seed` makes it
/// repeatable.
#[allow(clippy::too_many_arguments)]
pub fn pick_set<'a>(
    pack: &'a UnitPack,
    units: &[crate::lesson::Unit],
    unit: &str,
    level: u16,
    progress: &UnitProgress,
    now: i64,
    size: usize,
    seed: u64,
) -> Vec<&'a UnitPosition> {
    let mut rng = Rng(seed);
    let Some(index) = units.iter().position(|u| u.id == unit) else { return Vec::new() };
    let this = &units[index];
    let previous = index.checked_sub(1).map(|i| &units[i]);
    let ids = |u: &crate::lesson::Unit| -> Vec<String> {
        u.lessons.iter().map(|l| format!("{}/{}", u.id, l.id)).collect()
    };
    let has_positions = |l: &String| pack.positions.iter().any(|p| &p.lesson == l);
    let mine: Vec<String> = ids(this).into_iter().filter(has_positions).collect();
    if mine.is_empty() {
        return Vec::new();
    }
    let before: Vec<String> = previous.map(ids).unwrap_or_default().into_iter().filter(has_positions).collect();

    // How much each lesson wants a slot: due for review most, then never
    // tried, then the rest; mastered and not due least.
    let want = |l: &String| -> f32 {
        let s = progress.standing(l, now);
        if s.due {
            3.0
        } else if s.tries == 0 {
            2.0
        } else if s.mastered {
            0.5
        } else {
            1.2
        }
    };

    // Slots: one from the unit before (two if one of its lessons is due),
    // the rest over this unit, each of its lessons once before any twice,
    // the most wanted first.
    let mut slots: Vec<String> = Vec::new();
    if !before.is_empty() && size >= 5 {
        let due_before = before.iter().filter(|l| progress.standing(l, now).due).count();
        let n = if due_before > 0 && size >= 8 { 2 } else { 1 };
        let mut pool: Vec<(String, f32)> = before.iter().map(|l| (l.clone(), want(l))).collect();
        for _ in 0..n {
            if let Some(i) = rng.weighted(&pool.iter().map(|(_, w)| *w).collect::<Vec<_>>()) {
                slots.push(pool.remove(i).0);
            }
        }
    }
    let mut order: Vec<(String, f32)> = mine.iter().map(|l| (l.clone(), want(l) + rng.next() * 0.3)).collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    let mut round = 0;
    while slots.len() < size {
        let before_len = slots.len();
        for (l, w) in &order {
            if slots.len() >= size {
                break;
            }
            // Second and later rounds: only lessons that want more than
            // the minimum.
            if round == 0 || *w >= 1.0 || order.len() < 3 {
                slots.push(l.clone());
            }
        }
        round += 1;
        if slots.len() == before_len || round > 8 {
            break;
        }
    }
    // Lessons due for review take a second slot ahead of lessons that
    // aren't, so the extras go to them: the order already does that.

    // Fill each slot with a position.
    let target = f32::from(level) + 25.0;
    let mut chosen: Vec<&UnitPosition> = Vec::new();
    let mut used: BTreeSet<&str> = BTreeSet::new();
    for lesson in &slots {
        let candidates: Vec<&UnitPosition> =
            pack.positions.iter().filter(|p| &p.lesson == lesson && !used.contains(p.id.as_str())).collect();
        let weigh = |p: &UnitPosition| -> f32 {
            let fit = (-(f32::from(p.rating) - target).abs() / 220.0).exp();
            let trap = if p.trap.is_some() { 1.4 } else { 1.0 };
            let record = progress.positions.get(&p.id);
            let history = match record {
                // Missed and its time has come: bring it back.
                Some(r) if r.back.is_some_and(|b| b <= now) => 6.0,
                Some(r) if r.back.is_some() => 0.0,
                Some(r) if now - r.played < NO_REPEAT_SECONDS => 0.0,
                Some(_) => 0.25,
                None => 1.0,
            };
            fit * trap * history
        };
        let weights: Vec<f32> = candidates.iter().map(|p| weigh(p)).collect();
        // Only positions that fit reasonably: within a fifth of the best.
        let best = weights.iter().copied().fold(0.0f32, f32::max);
        let weights: Vec<f32> = weights.iter().map(|&w| if w >= best * 0.2 { w } else { 0.0 }).collect();
        if let Some(i) = rng.weighted(&weights) {
            used.insert(&candidates[i].id);
            chosen.push(candidates[i]);
        }
    }

    // At least one "which idea fits" position when the unit has any.
    if !chosen.iter().any(|p| p.trap.is_some()) {
        let traps: Vec<&UnitPosition> = pack
            .positions
            .iter()
            .filter(|p| p.trap.is_some() && mine.contains(&p.lesson) && !used.contains(p.id.as_str()))
            .filter(|p| progress.positions.get(&p.id).is_none_or(|r| now - r.played >= NO_REPEAT_SECONDS))
            .collect();
        let weights: Vec<f32> =
            traps.iter().map(|p| (-(f32::from(p.rating) - target).abs() / 220.0).exp()).collect();
        if let Some(i) = rng.weighted(&weights) {
            // Swap out a position of the same lesson if there is one, else
            // the last of this unit's.
            let t = traps[i];
            let at = chosen
                .iter()
                .position(|p| p.lesson == t.lesson)
                .or_else(|| chosen.iter().rposition(|p| mine.contains(&p.lesson)));
            if let Some(at) = at {
                chosen[at] = t;
            }
        }
    }

    // Mix the order, keeping the same lesson apart where possible.
    let mut rest = chosen;
    let mut out: Vec<&UnitPosition> = Vec::new();
    while !rest.is_empty() {
        let last = out.last().map(|p| p.lesson.clone());
        let options: Vec<usize> =
            (0..rest.len()).filter(|&i| Some(&rest[i].lesson) != last.as_ref()).collect();
        let pick = if options.is_empty() {
            0
        } else {
            options[(rng.next() * options.len() as f32) as usize % options.len()]
        };
        out.push(rest.remove(pick));
    }
    out
}

/// splitmix64.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }

    /// An index drawn by weight; None when every weight is zero.
    fn weighted(&mut self, weights: &[f32]) -> Option<usize> {
        let total: f32 = weights.iter().sum();
        if total <= 0.0 {
            return None;
        }
        let mut r = self.next() * total;
        for (i, w) in weights.iter().enumerate() {
            if *w <= 0.0 {
                continue;
            }
            r -= w;
            if r <= 0.0 {
                return Some(i);
            }
        }
        weights.iter().rposition(|w| *w > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::learn::units;

    fn position(id: &str, lesson: &str, rating: u16, trap: bool) -> UnitPosition {
        UnitPosition {
            id: id.into(),
            fen: "6k1/5ppp/8/8/8/8/5PPP/R5K1 w - - 0 1".into(),
            lead_in_fen: None,
            lead_in: Vec::new(),
            side: Side::White,
            phase: Phase::Endgame,
            rating,
            length: 3,
            lesson: lesson.into(),
            best: "Ra8#".into(),
            good_moves: vec!["Ra8#".into()],
            idea_moves: vec!["Ra8#".into()],
            idea: "Ra8 is mate on the back rank.".into(),
            goal: None,
            trap: trap.then(|| Trap { mv: "h3".into(), lesson: "tactics/forks".into(), reply: "h6".into(), loss: 0.5 }),
            note: String::new(),
            source: String::new(),
        }
    }

    fn pack() -> UnitPack {
        let mut positions = Vec::new();
        for (u, unit) in units().iter().enumerate() {
            for l in &unit.lessons {
                for i in 0..12 {
                    let id = format!("{}-{}-{i}", unit.id, l.id);
                    positions.push(position(&id, &format!("{}/{}", unit.id, l.id), 500 + 100 * i, i == 5 && u > 0));
                }
            }
        }
        UnitPack { version: 1, source: String::new(), engine: String::new(), positions }
    }

    #[test]
    fn the_bundled_pack_reads_and_covers_every_lesson() {
        let pack = bundled();
        assert!(!pack.positions.is_empty(), "the bundled pack is empty or doesn't parse");
        for unit in units() {
            for l in &unit.lessons {
                let id = format!("{}/{}", unit.id, l.id);
                let n = for_lesson(pack, &id).len();
                assert!(n >= 8, "{id} has only {n} positions");
            }
        }
        for p in &pack.positions {
            assert!(crate::learn::find(&p.lesson).is_some(), "{} names an unknown lesson {}", p.id, p.lesson);
            assert!(p.idea_moves.first() == Some(&p.best) || p.good_moves.contains(&p.idea_moves[0]), "{}", p.id);
            if let Some(t) = &p.trap {
                assert!(!p.good_moves.contains(&t.mv), "{}: the trap is a good move", p.id);
                assert!(!p.note.is_empty(), "{}: a trap needs its note", p.id);
            }
        }
    }

    #[test]
    fn a_set_mixes_the_unit_with_a_little_of_the_one_before() {
        let pack = pack();
        let set = pick_set(&pack, units(), "tactics", 800, &UnitProgress::new(), 1_000_000, SET_SIZE, 7);
        assert_eq!(set.len(), SET_SIZE);
        let from_before = set.iter().filter(|p| p.unit() == "openings").count();
        assert!((1..=2).contains(&from_before), "{from_before} from the unit before");
        let lessons: BTreeSet<&str> = set.iter().filter(|p| p.unit() == "tactics").map(|p| p.lesson.as_str()).collect();
        assert_eq!(lessons.len(), units()[2].lessons.len(), "every tactics lesson once");
        assert!(set.iter().any(|p| p.trap.is_some()), "a which-idea position");
        for w in set.windows(2) {
            assert_ne!(w[0].lesson, w[1].lesson, "same lesson twice in a row");
        }
        // Near the level.
        let avg = set.iter().map(|p| f32::from(p.rating)).sum::<f32>() / set.len() as f32;
        assert!((550.0..=1150.0).contains(&avg), "{avg}");
        // The first unit has no unit before.
        let set = pick_set(&pack, units(), "blunder-check", 800, &UnitProgress::new(), 1_000_000, SET_SIZE, 7);
        assert!(set.iter().all(|p| p.unit() == "blunder-check"));
        assert_eq!(set.len(), SET_SIZE);
    }

    #[test]
    fn missed_positions_come_back_and_due_lessons_come_first() {
        let pack = pack();
        let mut progress = UnitProgress::new();
        let now = 10_000_000;
        let fork = pack.positions.iter().find(|p| p.lesson == "tactics/forks" && p.rating == 800).unwrap();
        progress.record(fork, Outcome::Missed, now);
        // Straight after: the missed position isn't back yet.
        for seed in 0..20 {
            let set = pick_set(&pack, units(), "tactics", 800, &progress, now + 60, SET_SIZE, seed);
            assert!(!set.iter().any(|p| p.id == fork.id));
        }
        // A day later it is, in most sets.
        let back = (0..20)
            .filter(|&seed| {
                pick_set(&pack, units(), "tactics", 800, &progress, now + DAY, SET_SIZE, seed)
                    .iter()
                    .any(|p| p.id == fork.id)
            })
            .count();
        assert!(back >= 12, "back in {back} of 20");
        // The missed lesson is due, so it gets a second slot more often than
        // the others.
        let forks: usize = (0..20)
            .map(|seed| {
                pick_set(&pack, units(), "tactics", 800, &progress, now + DAY, SET_SIZE, seed)
                    .iter()
                    .filter(|p| p.lesson == "tactics/forks")
                    .count()
            })
            .sum();
        assert!(forks >= 30, "{forks}");
    }

    #[test]
    fn mastery_needs_the_idea_found_in_three_positions() {
        let pack = pack();
        let mut progress = UnitProgress::new();
        let pins: Vec<&UnitPosition> = for_lesson(&pack, "tactics/pins");
        let now = 1_000_000;
        progress.record(pins[0], Outcome::FoundIdea, now);
        progress.record(pins[1], Outcome::OtherStrong, now);
        progress.record(pins[1], Outcome::FoundIdea, now);
        assert!(!progress.standing("tactics/pins", now).mastered);
        progress.record(pins[2], Outcome::Missed, now);
        progress.record(pins[3], Outcome::FoundIdea, now);
        assert!(!progress.standing("tactics/pins", now).mastered, "the last two weren't both found");
        progress.record(pins[4], Outcome::FoundIdea, now);
        let s = progress.standing("tactics/pins", now);
        assert!(s.mastered);
        assert_eq!(s.found, 4);
        assert_eq!(s.tries, 5);
        // Found: due again later, not now.
        assert!(!s.due);
        assert!(progress.standing("tactics/pins", now + 4 * DAY).due);
        // Round trip.
        let back = UnitProgress::from_json(&progress.to_json()).unwrap();
        assert_eq!(back, progress);
    }

    #[test]
    fn outcomes_tell_the_idea_from_other_good_moves_and_the_trap() {
        let mut p = position("x", "tactics/forks", 800, true);
        p.good_moves = vec!["Ra8#".into(), "Re1".into()];
        assert_eq!(outcome(&p, "Ra8", false), Outcome::FoundIdea);
        assert_eq!(outcome(&p, "Re1", false), Outcome::OtherStrong);
        assert_eq!(outcome(&p, "g4", true), Outcome::OtherStrong);
        assert_eq!(outcome(&p, "h3", false), Outcome::FellForTrap);
        assert_eq!(outcome(&p, "g4", false), Outcome::Missed);
    }
}
