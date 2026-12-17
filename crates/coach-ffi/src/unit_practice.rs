// SPDX-License-Identifier: GPL-3.0-or-later
//! Unit practice for Swift: the set of real positions at the end of each
//! Learn unit, the record of which lessons' ideas the player finds, and
//! when a missed one comes back. Each position is played out with the same
//! stretch as Practice (`StretchSetup` with `until_settled`). See
//! `docs/UNIT_PRACTICE.md`.

use std::sync::{Arc, Mutex};

use coach_core::learn;
use coach_core::unit_practice as up;

use crate::practice::StretchGoal;
use crate::types::{Phase, Side};
use crate::{CoachError, lock};

/// How the player's first move in a position went.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum UnitOutcome {
    /// They played the lesson's idea.
    FoundIdea,
    /// A move as strong that isn't the lesson's idea: good chess.
    OtherStrong,
    /// They went for the tempting idea that doesn't work here.
    FellForTrap,
    /// Not good enough.
    Missed,
}

impl From<up::Outcome> for UnitOutcome {
    fn from(o: up::Outcome) -> Self {
        match o {
            up::Outcome::FoundIdea => UnitOutcome::FoundIdea,
            up::Outcome::OtherStrong => UnitOutcome::OtherStrong,
            up::Outcome::FellForTrap => UnitOutcome::FellForTrap,
            up::Outcome::Missed => UnitOutcome::Missed,
        }
    }
}

/// A tempting move with another idea that goes wrong here.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct UnitTrap {
    /// The tempting move (SAN).
    pub tempting_move: String,
    /// The lesson whose idea it looks like (full id) and its title.
    pub lesson: String,
    pub lesson_title: String,
    /// The engine's answer to it (SAN), empty when it's stalemate.
    pub reply: String,
    /// How much winning chance it throws away, 0 to 1.
    pub loss: f32,
}

/// One position in a unit's set, the player to move.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct UnitPracticePosition {
    /// "p:" and a Lichess puzzle id, "g:" and a game id and ply, or "m:"
    /// for a made-up ending.
    pub id: String,
    pub fen: String,
    /// The position before the opponent's last move, and that move (SAN),
    /// to play on the board first.
    pub lead_in_fen: Option<String>,
    pub lead_in: Vec<String>,
    pub side: Side,
    pub phase: Phase,
    /// About where the position is a fair challenge.
    pub rating: u16,
    /// A first guess at how many of the player's moves it takes.
    pub length: u8,
    /// The lesson it practises (full id) and its title.
    pub lesson: String,
    pub lesson_title: String,
    /// The lesson's topics by their names in the lesson files ("fork"),
    /// for `StretchSetup.teach_topics`.
    pub topics: Vec<String>,
    /// The engine's best move and every move as good (SAN).
    pub best: String,
    pub good_moves: Vec<String>,
    /// The good moves that show the lesson's idea.
    pub idea_moves: Vec<String>,
    /// The idea in a sentence, to show after the first move.
    pub idea: String,
    /// What the stretch aims for, when it isn't simply "your move".
    pub goal: Option<StretchGoal>,
    pub trap: Option<UnitTrap>,
    /// Both ideas side by side, for a position with a trap.
    pub note: String,
    /// The puzzle or game on Lichess, or empty.
    pub source: String,
}

fn title(lesson: &str) -> String {
    learn::find(lesson).map(|(_, l)| l.title.clone()).unwrap_or_default()
}

fn topics(lesson: &str) -> Vec<String> {
    let Some((_, l)) = learn::find(lesson) else { return Vec::new() };
    l.topics
        .iter()
        .filter_map(|t| match serde_json::to_value(t) {
            Ok(serde_json::Value::String(name)) => Some(name),
            _ => None,
        })
        .collect()
}

impl From<&up::UnitPosition> for UnitPracticePosition {
    fn from(p: &up::UnitPosition) -> Self {
        UnitPracticePosition {
            id: p.id.clone(),
            fen: p.fen.clone(),
            lead_in_fen: p.lead_in_fen.clone(),
            lead_in: p.lead_in.clone(),
            side: p.side.into(),
            phase: p.phase.into(),
            rating: p.rating,
            length: p.length,
            lesson: p.lesson.clone(),
            lesson_title: title(&p.lesson),
            topics: topics(&p.lesson),
            best: p.best.clone(),
            good_moves: p.good_moves.clone(),
            idea_moves: p.idea_moves.clone(),
            idea: p.idea.clone(),
            goal: p.goal.map(Into::into),
            trap: p.trap.as_ref().map(|t| UnitTrap {
                tempting_move: t.mv.clone(),
                lesson: t.lesson.clone(),
                lesson_title: title(&t.lesson),
                reply: t.reply.clone(),
                loss: t.loss,
            }),
            note: p.note.clone(),
            source: p.source.clone(),
        }
    }
}

/// Where one lesson stands in unit practice.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UnitLessonStanding {
    pub lesson: String,
    pub title: String,
    pub tries: u32,
    /// Different positions where the idea was found.
    pub found: u32,
    pub mastered: bool,
    /// Tried before and due for review now.
    pub due: bool,
}

/// Where a unit stands: one line per lesson.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct UnitPracticeSummary {
    pub unit: String,
    pub lessons: Vec<UnitLessonStanding>,
    pub mastered: u32,
    pub due: u32,
    /// Lessons that have positions to practise.
    pub with_positions: u32,
}

/// The player's unit practice record. Keep it as JSON (`to_json`) and pass
/// it back in when the app starts.
#[derive(uniffi::Object)]
pub struct UnitPracticeProgress {
    inner: Mutex<up::UnitProgress>,
}

#[uniffi::export]
impl UnitPracticeProgress {
    /// From saved JSON, or a new empty record when `json` is nil.
    #[uniffi::constructor]
    pub fn new(json: Option<String>) -> Result<Arc<Self>, CoachError> {
        let p = match json {
            Some(j) => up::UnitProgress::from_json(&j).map_err(|e| CoachError::BadPgn { message: e.to_string() })?,
            None => up::UnitProgress::new(),
        };
        Ok(Arc::new(UnitPracticeProgress { inner: Mutex::new(p) }))
    }

    pub fn to_json(&self) -> String {
        lock(&self.inner).to_json()
    }

    /// Record the player's first move in a position (SAN) and whether the
    /// stretch judged it best, excellent or good; returns how it counts.
    /// `now` is unix seconds.
    pub fn record(&self, position_id: String, first_move: String, strong: bool, now: i64) -> Option<UnitOutcome> {
        let pack = up::bundled();
        let pos = pack.positions.iter().find(|p| p.id == position_id)?;
        let outcome = up::outcome(pos, &first_move, strong);
        lock(&self.inner).record(pos, outcome, now);
        Some(outcome.into())
    }

    /// How a first move would count, without recording it.
    pub fn judge(&self, position_id: String, first_move: String, strong: bool) -> Option<UnitOutcome> {
        let pack = up::bundled();
        let pos = pack.positions.iter().find(|p| p.id == position_id)?;
        Some(up::outcome(pos, &first_move, strong).into())
    }

    pub fn standing(&self, lesson: String, now: i64) -> UnitLessonStanding {
        standing_of(&lock(&self.inner), &lesson, now)
    }

    /// Every lesson of a unit (its id), in order.
    pub fn summary(&self, unit: String, now: i64) -> UnitPracticeSummary {
        let progress = lock(&self.inner);
        let pack = up::bundled();
        let Some(u) = learn::units().iter().find(|u| u.id == unit) else {
            return UnitPracticeSummary { unit, lessons: Vec::new(), mastered: 0, due: 0, with_positions: 0 };
        };
        let lessons: Vec<UnitLessonStanding> = u
            .lessons
            .iter()
            .map(|l| standing_of(&progress, &learn::lesson_id(u, l), now))
            .collect();
        let with_positions = lessons.iter().filter(|s| !up::for_lesson(pack, &s.lesson).is_empty()).count() as u32;
        UnitPracticeSummary {
            mastered: lessons.iter().filter(|s| s.mastered).count() as u32,
            due: lessons.iter().filter(|s| s.due).count() as u32,
            with_positions,
            lessons,
            unit,
        }
    }

    /// Pick the set for the end of `unit` (its id) for a player at
    /// `level`: the unit's lessons mixed, a little of the unit before,
    /// lessons due for review first, missed positions back once their time
    /// has come. `seed` makes it repeatable.
    pub fn pick_set(&self, unit: String, level: u16, now: i64, seed: u64) -> Vec<UnitPracticePosition> {
        let progress = lock(&self.inner);
        up::pick_set(up::bundled(), learn::units(), &unit, level, &progress, now, up::SET_SIZE, seed)
            .into_iter()
            .map(Into::into)
            .collect()
    }
}

fn standing_of(p: &up::UnitProgress, lesson: &str, now: i64) -> UnitLessonStanding {
    let s = p.standing(lesson, now);
    UnitLessonStanding {
        title: title(lesson),
        lesson: s.lesson,
        tries: s.tries,
        found: s.found,
        mastered: s.mastered,
        due: s.due,
    }
}

/// How many bundled unit practice positions there are, and where from.
#[uniffi::export]
pub fn unit_practice_pack_info() -> String {
    let pack = up::bundled();
    format!("{} positions. {}", pack.positions.len(), pack.source)
}

/// How many positions a unit has, over all its lessons.
#[uniffi::export]
pub fn unit_practice_position_count(unit: String) -> u32 {
    up::bundled().positions.iter().filter(|p| p.unit() == unit).count() as u32
}
