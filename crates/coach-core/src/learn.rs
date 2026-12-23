//! The Learn path as the apps use it: the lessons built into the library,
//! the order the path takes for one player, and how far they have got.
//!
//! The lesson files in `lessons/` are compiled in ([`units`]), so every
//! platform has them with no file plumbing. [`path`] orders the units for a
//! player from their skill profile: it orders the path but never narrows
//! it, so every lesson stays reachable. [`Progress`] records which lessons
//! and steps are done, as JSON the app saves (like the skill profile).
//! See `docs/LESSONS.md`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

use serde::{Deserialize, Serialize};

use crate::lesson::Unit;
use crate::profile::{Fit, SkillSummary, Standing, unit_area};
use crate::report::Focus;

/// The unit files, in path order, as compiled in.
pub const UNIT_FILES: [(&str, &str); 6] = [
    (
        "01-blunder-check",
        include_str!("../../../lessons/01-blunder-check.toml"),
    ),
    (
        "02-openings",
        include_str!("../../../lessons/02-openings.toml"),
    ),
    (
        "03-tactics",
        include_str!("../../../lessons/03-tactics.toml"),
    ),
    (
        "04-middlegame-plans",
        include_str!("../../../lessons/04-middlegame-plans.toml"),
    ),
    (
        "05-endgames-ahead",
        include_str!("../../../lessons/05-endgames-ahead.toml"),
    ),
    (
        "06-endgames-behind",
        include_str!("../../../lessons/06-endgames-behind.toml"),
    ),
];

/// Lessons beside the path, in the same format: optional, so they are never
/// in [`units`], the path, a unit's count or its practice set.
pub const EXTRAS_FILE: (&str, &str) = (
    "extras/reading-moves",
    include_str!("../../../lessons/extras/reading-moves.toml"),
);

/// The optional lessons, parsed once.
pub fn extras() -> Option<&'static Unit> {
    static EXTRAS: OnceLock<Option<Unit>> = OnceLock::new();
    EXTRAS
        .get_or_init(|| Unit::from_toml(EXTRAS_FILE.1).ok())
        .as_ref()
}

/// Every built-in unit, parsed once, in curriculum order. A file that fails
/// to parse is left out (the tests make sure none does).
pub fn units() -> &'static [Unit] {
    static UNITS: OnceLock<Vec<Unit>> = OnceLock::new();
    UNITS.get_or_init(|| {
        let mut units: Vec<Unit> = UNIT_FILES
            .iter()
            .filter_map(|(_, text)| Unit::from_toml(text).ok())
            .collect();
        units.sort_by_key(|u| u.number);
        units
    })
}

/// A lesson's full id: `unit/lesson`.
pub fn lesson_id(unit: &Unit, lesson: &crate::lesson::Lesson) -> String {
    format!("{}/{}", unit.id, lesson.id)
}

/// The unit and lesson for a full id, among the built-in units and the
/// extras.
pub fn find(id: &str) -> Option<(&'static Unit, &'static crate::lesson::Lesson)> {
    let (unit_id, lesson) = id.split_once('/')?;
    let unit = units()
        .iter()
        .chain(extras())
        .find(|u| u.id == unit_id)?;
    Some((unit, unit.lesson(lesson)?))
}

// ---------------------------------------------------------------------------
// Progress

/// The progress file's format version.
pub const PROGRESS_VERSION: u32 = 1;

/// How far the player got in one lesson.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LessonRecord {
    /// The step to show when they come back (0-based).
    pub at_step: u32,
    /// Steps they have been through (0-based).
    #[serde(default)]
    pub steps_done: BTreeSet<u32>,
    /// They reached the end of the lesson at least once.
    #[serde(default)]
    pub finished: bool,
    /// When it was last touched, as a counter: the most recent lesson in
    /// progress is the one to continue.
    #[serde(default)]
    pub touched: u64,
}

impl LessonRecord {
    /// Started and not finished.
    pub fn in_progress(&self) -> bool {
        !self.finished && (self.at_step > 0 || !self.steps_done.is_empty())
    }
}

#[derive(Debug, thiserror::Error)]
pub enum ProgressError {
    #[error("couldn't read the lesson progress: {0}")]
    Parse(String),
    #[error("lesson progress format {0} isn't supported (this build reads {PROGRESS_VERSION})")]
    Version(u32),
}

/// Which lessons and steps are done. Lessons are keyed by full id; records
/// for lessons this build doesn't have are kept as they are.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Progress {
    pub version: u32,
    #[serde(default)]
    pub lessons: BTreeMap<String, LessonRecord>,
    #[serde(default)]
    clock: u64,
}

impl Default for Progress {
    fn default() -> Self {
        Progress::new()
    }
}

impl Progress {
    pub fn new() -> Progress {
        Progress {
            version: PROGRESS_VERSION,
            lessons: BTreeMap::new(),
            clock: 0,
        }
    }

    pub fn from_json(json: &str) -> Result<Progress, ProgressError> {
        let p: Progress =
            serde_json::from_str(json).map_err(|e| ProgressError::Parse(e.to_string()))?;
        if p.version != PROGRESS_VERSION {
            return Err(ProgressError::Version(p.version));
        }
        Ok(p)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("progress serialises")
    }

    pub fn record(&self, lesson: &str) -> Option<&LessonRecord> {
        self.lessons.get(lesson)
    }

    pub fn is_finished(&self, lesson: &str) -> bool {
        self.record(lesson).is_some_and(|r| r.finished)
    }

    fn touch(&mut self, lesson: &str) -> &mut LessonRecord {
        self.clock += 1;
        let clock = self.clock;
        let r = self.lessons.entry(lesson.to_owned()).or_default();
        r.touched = clock;
        r
    }

    /// The player is on `step` (where "Continue" brings them back).
    pub fn set_step(&mut self, lesson: &str, step: u32) {
        self.touch(lesson).at_step = step;
    }

    /// The player went through `step`; they continue from the one after.
    pub fn step_done(&mut self, lesson: &str, step: u32) {
        let r = self.touch(lesson);
        r.steps_done.insert(step);
        r.at_step = step + 1;
    }

    /// The player reached the end. The next visit starts from the top.
    pub fn finish(&mut self, lesson: &str) {
        let r = self.touch(lesson);
        r.finished = true;
        r.at_step = 0;
    }

    /// Forget one lesson's progress.
    pub fn restart(&mut self, lesson: &str) {
        self.lessons.remove(lesson);
    }

    /// The lesson most recently started and not finished.
    pub fn latest_in_progress(&self) -> Option<(&str, &LessonRecord)> {
        self.latest_in_progress_where(|_| true)
    }

    /// The same, among the lessons whose id `wanted` accepts.
    pub fn latest_in_progress_where(
        &self,
        wanted: impl Fn(&str) -> bool,
    ) -> Option<(&str, &LessonRecord)> {
        self.lessons
            .iter()
            .filter(|(id, r)| r.in_progress() && wanted(id))
            .max_by_key(|(_, r)| r.touched)
            .map(|(id, r)| (id.as_str(), r))
    }
}

// ---------------------------------------------------------------------------
// The path

/// What the path needs from the skill profile.
#[derive(Clone, Debug, PartialEq)]
pub struct PlayerView {
    /// The player's level, once there is something to go on (a reviewed
    /// game or a rating they gave).
    pub level: Option<u16>,
    /// Every area with its standing, weakest first.
    pub areas: Vec<(Focus, Standing)>,
}

impl PlayerView {
    /// A player the app knows nothing about yet.
    pub fn unknown() -> PlayerView {
        PlayerView {
            level: None,
            areas: Vec::new(),
        }
    }
}

impl From<&SkillSummary> for PlayerView {
    fn from(s: &SkillSummary) -> Self {
        let known = s.games > 0 || s.seed.is_some();
        PlayerView {
            level: known.then(|| s.level()),
            areas: s.areas.iter().map(|a| (a.area, a.standing)).collect(),
        }
    }
}

/// Below this level the blunder check is the lesson that saves the most
/// games (CURRICULUM.md: most games under 1200 are decided by a piece left
/// hanging).
pub const BLUNDER_CHECK_BELOW: u16 = 1200;

/// Where a unit sits for a level: the same thresholds as
/// [`crate::profile::lesson_plan`], 100 points either side of the unit's
/// range.
pub fn fit(level: Option<u16>, unit: &Unit) -> Fit {
    match level {
        None => Fit::Now,
        Some(l) if l < unit.level[0].saturating_sub(100) => Fit::Later,
        Some(l) if l > unit.level[1] + 100 => Fit::Review,
        Some(_) => Fit::Now,
    }
}

/// One unit on the path.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PathUnit {
    pub unit: String,
    pub fit: Fit,
    /// The area the unit works on, when it maps to one.
    pub area: Option<Focus>,
    /// The profile says that area needs work.
    pub needs_work: bool,
}

/// Why a lesson is suggested.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Why {
    /// They started it and didn't finish.
    Resume,
    /// The profile says this area needs work.
    NeedsWork(Focus),
    /// Low level: the blunder check saves the most games.
    BlunderCheck,
    /// The app knows nothing about them yet: the start of the path.
    Start,
    /// The next lesson in the unit they are working through.
    NextInUnit,
    /// The next unit at their level.
    AtYourLevel,
    /// Everything at their level is done: below their level, for review.
    Review,
    /// Everything else is done: written for stronger players.
    Later,
}

/// The lesson to take next, and why, in a line for the player.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Suggestion {
    pub lesson: String,
    /// The step to open it at.
    pub step: u32,
    pub why: Why,
    pub reason: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Path {
    /// Every unit, in the order to take them.
    pub units: Vec<PathUnit>,
    /// Every lesson, in the order to take them: the units' order, each
    /// unit's lessons in their own order (they build on each other).
    pub lessons: Vec<String>,
    /// None once every lesson is finished.
    pub suggested: Option<Suggestion>,
}

fn fit_rank(f: Fit) -> u8 {
    match f {
        Fit::Now => 0,
        Fit::Review => 1,
        Fit::Later => 2,
    }
}

/// The path for a player: units at their level first; among those, the
/// units for the areas their games say need work (weakest first), then the
/// rest in the curriculum's order (so the blunder check leads for anyone
/// whose games don't point elsewhere), and areas that are a strength last.
/// Then the units below their level, for review, and the ones above it.
/// Nothing is left out.
pub fn path(player: &PlayerView, units: &[Unit], progress: &Progress) -> Path {
    let needs: Vec<Focus> = player
        .areas
        .iter()
        .filter(|(_, s)| *s == Standing::NeedsWork)
        .map(|(a, _)| *a)
        .collect();
    let strong = |a: Focus| {
        player
            .areas
            .iter()
            .any(|(f, s)| *f == a && *s == Standing::Strength)
    };
    let mut planned: Vec<(&Unit, PathUnit)> = units
        .iter()
        .map(|u| {
            let area = unit_area(u);
            let needs_work = area.is_some_and(|a| needs.contains(&a));
            (
                u,
                PathUnit {
                    unit: u.id.clone(),
                    fit: fit(player.level, u),
                    area,
                    needs_work,
                },
            )
        })
        .collect();
    planned.sort_by_key(|(u, p)| {
        let area_rank = match p.area {
            Some(a) if p.needs_work => needs.iter().position(|n| *n == a).unwrap_or(0),
            Some(a) if strong(a) => 20,
            _ => 10,
        };
        (fit_rank(p.fit), area_rank, u.number)
    });

    let lessons: Vec<String> = planned
        .iter()
        .flat_map(|(u, _)| u.lessons.iter().map(|l| lesson_id(u, l)))
        .collect();
    let suggested = suggest(player, &planned, progress);
    Path {
        units: planned.into_iter().map(|(_, p)| p).collect(),
        lessons,
        suggested,
    }
}

fn suggest(
    player: &PlayerView,
    planned: &[(&Unit, PathUnit)],
    progress: &Progress,
) -> Option<Suggestion> {
    // A lesson they left halfway comes first. One that isn't on the path (an
    // extra, or from another build) doesn't hide one that is.
    let on_path = |id: &str| {
        planned
            .iter()
            .any(|(u, _)| u.lessons.iter().any(|l| lesson_id(u, l) == id))
    };
    if let Some((id, record)) = progress.latest_in_progress_where(on_path)
        && let Some((unit, lesson)) = planned.iter().find_map(|(u, _)| {
            u.lessons
                .iter()
                .find(|l| lesson_id(u, l) == id)
                .map(|l| (*u, l))
        })
    {
        let total = lesson.steps.len() as u32;
        let step = record.at_step.min(total.saturating_sub(1));
        return Some(Suggestion {
            lesson: lesson_id(unit, lesson),
            step,
            why: Why::Resume,
            reason: format!("Pick up where you left off: step {} of {total}.", step + 1),
        });
    }
    for (unit, plan) in planned {
        let Some(index) = unit
            .lessons
            .iter()
            .position(|l| !progress.is_finished(&lesson_id(unit, l)))
        else {
            continue;
        };
        let lesson = &unit.lessons[index];
        let started_unit = unit.lessons[..index]
            .iter()
            .any(|l| progress.is_finished(&lesson_id(unit, l)));
        let why = match (plan.fit, plan.area) {
            (Fit::Review, _) => Why::Review,
            (Fit::Later, _) => Why::Later,
            (Fit::Now, Some(a)) if plan.needs_work => Why::NeedsWork(a),
            _ if started_unit => Why::NextInUnit,
            (Fit::Now, Some(Focus::BlunderCheck)) if player.level.is_none() => Why::Start,
            (Fit::Now, Some(Focus::BlunderCheck))
                if player.level.is_some_and(|l| l < BLUNDER_CHECK_BELOW) =>
            {
                Why::BlunderCheck
            }
            _ if player.level.is_none() => Why::Start,
            _ => Why::AtYourLevel,
        };
        return Some(Suggestion {
            lesson: lesson_id(unit, lesson),
            step: 0,
            why,
            reason: reason(why, unit),
        });
    }
    None
}

/// What a player's games show when an area needs work, for "Suggested
/// because your games show ...".
pub fn area_symptom(area: Focus) -> &'static str {
    match area {
        Focus::BlunderCheck => "pieces left hanging and threats slipping past",
        Focus::OpeningPrinciples => "games going wrong in the first few moves",
        Focus::Tactics => "chances to win material going by",
        Focus::Converting => "winning positions that take a long time to finish",
        Focus::Endgames => "endgames getting away from you",
    }
}

/// The one-line reason shown with a suggestion.
pub fn reason(why: Why, unit: &Unit) -> String {
    match why {
        Why::Resume => "Pick up where you left off.".into(),
        Why::NeedsWork(area) => {
            format!("Suggested because your games show {}.", area_symptom(area))
        }
        Why::BlunderCheck => {
            "Suggested because most games at your level are decided by a piece left hanging.".into()
        }
        Why::Start => {
            if unit.number == 1 {
                "A good place to start: most games under 1200 are decided by a piece left hanging."
                    .into()
            } else {
                format!("Next on the path: {}.", unit.title.to_lowercase())
            }
        }
        Why::NextInUnit => format!("Next in {}.", unit.title.to_lowercase()),
        Why::AtYourLevel => format!(
            "Next on the path for your level: {}.",
            unit.title.to_lowercase()
        ),
        Why::Review => "Below your level, but a quick refresher never hurts.".into(),
        Why::Later => "Written for players a little stronger, so take it slowly.".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lesson::{Severity, check_structure};

    #[test]
    fn every_built_in_unit_parses_and_is_well_formed() {
        assert_eq!(units().len(), UNIT_FILES.len());
        for (i, unit) in units().iter().enumerate() {
            assert_eq!(unit.number as usize, i + 1);
            let errors: Vec<_> = check_structure(unit)
                .into_iter()
                .filter(|i| i.severity == Severity::Error)
                .collect();
            assert!(errors.is_empty(), "{}: {errors:?}", unit.id);
        }
        let count: usize = units().iter().map(|u| u.lessons.len()).sum();
        assert_eq!(count, 38);
        let (unit, lesson) = find("blunder-check/their-move").unwrap();
        assert_eq!(unit.number, 1);
        assert_eq!(lesson.title, "What does their move do?");
        assert!(find("blunder-check/nope").is_none());
        assert!(find("nope").is_none());
    }

    #[test]
    fn extras_are_well_formed_and_beside_the_path() {
        let extras = extras().expect("the extras parse");
        let issues = check_structure(extras);
        assert!(issues.is_empty(), "{issues:?}");
        let id = "extras/reading-moves";
        assert_eq!(find(id).unwrap().1.title, "Read chess notation");
        assert!(units().iter().all(|u| u.id != extras.id));

        // Left halfway after a path lesson, it doesn't take over "Continue".
        let mut progress = Progress::new();
        progress.step_done("tactics/pins", 0);
        progress.step_done(id, 0);
        let p = path(&PlayerView::unknown(), units(), &progress);
        assert!(!p.lessons.iter().any(|l| l == id));
        let s = p.suggested.unwrap();
        assert_eq!((s.lesson.as_str(), s.why), ("tactics/pins", Why::Resume));
        // On its own it leaves the path's suggestion as it was.
        let mut progress = Progress::new();
        progress.step_done(id, 0);
        let s = path(&PlayerView::unknown(), units(), &progress).suggested.unwrap();
        assert_eq!(s.why, Why::Start);
    }

    #[test]
    fn progress_round_trips_and_resumes() {
        let mut p = Progress::new();
        let id = "tactics/forks";
        p.set_step(id, 0);
        p.step_done(id, 0);
        p.step_done(id, 1);
        assert_eq!(p.record(id).unwrap().at_step, 2);
        assert!(p.record(id).unwrap().in_progress());
        let again = Progress::from_json(&p.to_json()).unwrap();
        assert_eq!(again, p);
        p.step_done("openings/tempo", 0);
        assert_eq!(p.latest_in_progress().unwrap().0, "openings/tempo");
        p.finish("openings/tempo");
        assert!(p.is_finished("openings/tempo"));
        assert_eq!(p.record("openings/tempo").unwrap().at_step, 0);
        assert_eq!(p.latest_in_progress().unwrap().0, id);
        p.restart(id);
        assert!(p.record(id).is_none());
        assert!(Progress::from_json("{\"version\": 9}").is_err());
        assert!(Progress::from_json("not json").is_err());
    }

    fn view(level: Option<u16>, areas: &[(Focus, Standing)]) -> PlayerView {
        PlayerView {
            level,
            areas: areas.to_vec(),
        }
    }

    #[test]
    fn a_new_player_starts_with_the_blunder_check() {
        let path = path(&PlayerView::unknown(), units(), &Progress::new());
        let order: Vec<&str> = path.units.iter().map(|u| u.unit.as_str()).collect();
        assert_eq!(
            order,
            [
                "blunder-check",
                "openings",
                "tactics",
                "middlegame-plans",
                "endgames-ahead",
                "endgames-behind"
            ]
        );
        assert_eq!(path.lessons.len(), 38);
        let s = path.suggested.unwrap();
        assert_eq!(s.lesson, "blunder-check/their-move");
        assert_eq!(s.why, Why::Start);
        assert!(s.reason.contains("hanging"), "{}", s.reason);
    }

    #[test]
    fn weak_areas_come_first_and_nothing_is_left_out() {
        use Standing::*;
        let player = view(
            Some(750),
            &[
                (Focus::Converting, NeedsWork),
                (Focus::Tactics, AboutYourLevel),
                (Focus::BlunderCheck, AboutYourLevel),
                (Focus::OpeningPrinciples, Strength),
                (Focus::Endgames, NotEnoughYet),
            ],
        );
        let path = path(&player, units(), &Progress::new());
        let order: Vec<&str> = path.units.iter().map(|u| u.unit.as_str()).collect();
        assert_eq!(order[0], "endgames-ahead");
        assert_eq!(
            order[1], "blunder-check",
            "blunder check early below 1200: {order:?}"
        );
        assert_eq!(
            *order.last().unwrap(),
            "openings",
            "a strength goes last: {order:?}"
        );
        assert_eq!(order.len(), 6);
        let s = path.suggested.unwrap();
        assert_eq!(s.lesson, "endgames-ahead/queen-mate");
        assert_eq!(
            s.reason,
            "Suggested because your games show winning positions that take a long time to finish."
        );
    }

    #[test]
    fn levels_move_units_to_review_or_later() {
        let low = path(&view(Some(450), &[]), units(), &Progress::new());
        let last = low.units.last().unwrap();
        assert_eq!(last.fit, Fit::Later);
        let strong = path(&view(Some(1500), &[]), units(), &Progress::new());
        assert_eq!(strong.units.last().unwrap().unit, "blunder-check");
        assert_eq!(strong.units.last().unwrap().fit, Fit::Review);
        assert_eq!(strong.suggested.unwrap().why, Why::AtYourLevel);
        let mid = path(&view(Some(900), &[]), units(), &Progress::new());
        assert_eq!(mid.suggested.unwrap().why, Why::BlunderCheck);
    }

    #[test]
    fn suggestions_follow_progress() {
        let mut progress = Progress::new();
        progress.step_done("tactics/pins", 0);
        progress.step_done("tactics/pins", 1);
        let p = path(&PlayerView::unknown(), units(), &progress);
        let s = p.suggested.unwrap();
        assert_eq!(
            (s.lesson.as_str(), s.step, s.why),
            ("tactics/pins", 2, Why::Resume)
        );
        assert!(
            s.reason
                .starts_with("Pick up where you left off: step 3 of"),
            "{}",
            s.reason
        );

        let mut progress = Progress::new();
        progress.finish("blunder-check/their-move");
        let s = path(&view(Some(1000), &[]), units(), &progress)
            .suggested
            .unwrap();
        assert_eq!(
            (s.lesson.as_str(), s.why),
            ("blunder-check/hanging-pieces", Why::NextInUnit)
        );
        assert_eq!(s.reason, "Next in blunder check.");

        let mut progress = Progress::new();
        for u in units() {
            for l in &u.lessons {
                progress.finish(&lesson_id(u, l));
            }
        }
        assert!(
            path(&PlayerView::unknown(), units(), &progress)
                .suggested
                .is_none()
        );
    }
}
