// SPDX-License-Identifier: GPL-3.0-or-later
//! The Learn path for Swift: the lessons built into the library, the path
//! ordered for the player from their skill profile, grading a move in a
//! lesson, and the player's progress (saved as JSON by the app).
//!
//! The lesson types mirror `coach_core::lesson` field for field and convert
//! by hand both ways, like `types.rs`. See `docs/LESSONS.md`.

use std::sync::{Arc, Mutex};

use coach_core::engine::SearchLimits as CoreLimits;
use coach_core::game as cg;
use coach_core::learn as cl;
use coach_core::lesson as ls;
use coach_core::profile as cp;
use coach_core::report::Focus;
use coach_core::review as cr;

use crate::profile::{SkillArea, SkillSummary, Standing};
use crate::types::{MissKind, MoveJudgement, ReviewOptions};
use crate::{CoachEngine, CoachError, lock, parse_move};

// ---------- the lessons ----------

/// One unit of the path: a handful of lessons on one part of the game.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LearnUnit {
    pub id: String,
    /// Place in the curriculum, 1 to 6.
    pub number: u32,
    pub title: String,
    /// What the unit is for, in a sentence or two.
    pub summary: String,
    /// The rating range it is written for.
    pub level_low: u16,
    pub level_high: u16,
    /// The skill area most of its lessons work on, when it maps to one.
    pub area: Option<SkillArea>,
    pub lessons: Vec<LessonInfo>,
}

/// One lesson: one idea, explained, shown and practised.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LessonInfo {
    /// The full id, `unit/lesson`, used for progress.
    pub id: String,
    pub unit_id: String,
    pub title: String,
    /// The one sentence to remember.
    pub key_idea: String,
    pub topics: Vec<LessonTopic>,
    pub steps: Vec<LessonStep>,
}

/// A lesson's words, in plain words and with moves in chess notation. The
/// app shows the one its "Show chess notation" switch asks for. The same
/// text twice when no move is named.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LessonText {
    pub plain: String,
    pub notation: String,
}

impl From<ls::Words> for LessonText {
    fn from(w: ls::Words) -> Self {
        LessonText { plain: w.plain, notation: w.notation }
    }
}

impl From<LessonText> for ls::Words {
    fn from(t: LessonText) -> Self {
        ls::Words { plain: t.plain, notation: t.notation }
    }
}

/// One screen of a lesson.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum LessonStep {
    /// Text, with a board when there is one.
    Explain { step: ExplainStep },
    /// A short line played out with a note on the moves.
    Example { step: ExampleStep },
    /// "How would you move here?", graded by `judge_lesson_move`.
    YourMove { step: YourMoveStep },
    /// Play a few moves against the bot, then review them.
    PlayOut { step: PlayOutStep },
    /// Play the move written in notation, checked by `read_lesson_move`.
    ReadMove { step: ReadMoveStep },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ExplainStep {
    pub text: LessonText,
    pub fen: Option<String>,
    /// Squares to mark, such as "e5".
    pub highlight: Vec<String>,
    /// Arrows as from-to pairs, such as "f3e5".
    pub arrows: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ExampleStep {
    pub text: LessonText,
    pub fen: String,
    pub moves: Vec<ExampleMove>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ExampleMove {
    pub san: String,
    pub note: Option<LessonText>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct YourMoveStep {
    pub prompt: LessonText,
    /// The position before `lead_in`.
    pub fen: String,
    /// Moves animated before it's the player's turn (SAN), usually the
    /// opponent's last move.
    pub lead_in: Vec<String>,
    /// Shown on request before the player moves.
    pub hint: Option<LessonText>,
    /// How much winning chance an accepted move may lose; nil for the
    /// default (0.10).
    pub accept_loss: Option<f32>,
    /// In a forced mate: accepted moves keep a mate at most this many
    /// moves slower than the fastest.
    pub mate_slack: Option<u8>,
    /// Accepted moves, the best first.
    pub answers: Vec<LessonAnswer>,
    /// Tempting moves that go wrong.
    pub wrong: Vec<LessonWrong>,
    /// Not in the lesson file: the position the player moves in (after the
    /// lead-in), as FEN. Ignored when converting back.
    pub play_fen: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LessonAnswer {
    pub san: String,
    pub feedback: LessonText,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LessonWrong {
    pub san: String,
    pub feedback: LessonText,
    /// The kind of miss the feedback describes.
    pub miss: Option<MissKind>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct PlayOutStep {
    pub prompt: LessonText,
    /// The position before `lead_in`.
    pub fen: String,
    pub lead_in: Vec<String>,
    /// How many of the player's moves before the review.
    pub moves: u8,
    pub goal: PlayOutGoal,
    /// Rough strength of the bot, as a rating.
    pub bot: Option<u16>,
    /// Not in the lesson file: the position play starts from (after the
    /// lead-in), as FEN. Ignored when converting back.
    pub play_fen: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct ReadMoveStep {
    pub prompt: String,
    /// The position before `lead_in`.
    pub fen: String,
    pub lead_in: Vec<String>,
    /// The move to read, as written: "Rxe8+".
    pub san: String,
    /// Shown on request before the player moves.
    pub hint: Option<String>,
    /// Shown once they play it.
    pub feedback: String,
    /// Not in the lesson file: the position the player moves in (after the
    /// lead-in), as FEN. Ignored when converting back.
    pub play_fen: String,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum PlayOutGoal {
    Checkmate,
    WinMaterial,
    Convert,
    KeepAdvantage,
    Draw,
}

/// What a lesson is about. Mirrors `coach_core::lesson::Topic`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum LessonTopic {
    Threats,
    HangingPieces,
    PieceValues,
    Counting,
    ForcingMoves,
    SafetyCheck,
    Center,
    Development,
    KingSafety,
    Tempo,
    Gambits,
    OpeningTraps,
    OpenGames,
    ClosedGames,
    Counterattack,
    Fork,
    Pin,
    Skewer,
    DiscoveredAttack,
    RemovingTheDefender,
    Overloading,
    BackRank,
    PieceActivity,
    Trades,
    OpenFiles,
    PawnStructure,
    KingAttack,
    BasicMates,
    LadderMate,
    Stalemate,
    Conversion,
    Opposition,
    PassedPawns,
    PerpetualCheck,
    InsufficientMaterial,
    DrawnEndings,
    RookEndgames,
    Fortress,
    Notation,
}

macro_rules! mirror_topics {
    ($($v:ident),* $(,)?) => {
        impl From<ls::Topic> for LessonTopic {
            fn from(t: ls::Topic) -> Self {
                match t { $(ls::Topic::$v => LessonTopic::$v,)* }
            }
        }
        impl From<LessonTopic> for ls::Topic {
            fn from(t: LessonTopic) -> Self {
                match t { $(LessonTopic::$v => ls::Topic::$v,)* }
            }
        }
    };
}

mirror_topics!(
    Threats,
    HangingPieces,
    PieceValues,
    Counting,
    ForcingMoves,
    SafetyCheck,
    Center,
    Development,
    KingSafety,
    Tempo,
    Gambits,
    OpeningTraps,
    OpenGames,
    ClosedGames,
    Counterattack,
    Fork,
    Pin,
    Skewer,
    DiscoveredAttack,
    RemovingTheDefender,
    Overloading,
    BackRank,
    PieceActivity,
    Trades,
    OpenFiles,
    PawnStructure,
    KingAttack,
    BasicMates,
    LadderMate,
    Stalemate,
    Conversion,
    Opposition,
    PassedPawns,
    PerpetualCheck,
    InsufficientMaterial,
    DrawnEndings,
    RookEndgames,
    Fortress,
    Notation,
);

impl From<ls::Goal> for PlayOutGoal {
    fn from(g: ls::Goal) -> Self {
        match g {
            ls::Goal::Checkmate => PlayOutGoal::Checkmate,
            ls::Goal::WinMaterial => PlayOutGoal::WinMaterial,
            ls::Goal::Convert => PlayOutGoal::Convert,
            ls::Goal::KeepAdvantage => PlayOutGoal::KeepAdvantage,
            ls::Goal::Draw => PlayOutGoal::Draw,
        }
    }
}

impl From<PlayOutGoal> for ls::Goal {
    fn from(g: PlayOutGoal) -> Self {
        match g {
            PlayOutGoal::Checkmate => ls::Goal::Checkmate,
            PlayOutGoal::WinMaterial => ls::Goal::WinMaterial,
            PlayOutGoal::Convert => ls::Goal::Convert,
            PlayOutGoal::KeepAdvantage => ls::Goal::KeepAdvantage,
            PlayOutGoal::Draw => ls::Goal::Draw,
        }
    }
}

/// The FEN after `lead_in`, or the start FEN if the lead-in doesn't play
/// (the shipped lessons are checked, so it always does).
fn after_lead_in(fen: &str, lead_in: &[String]) -> String {
    ls::position(fen, lead_in).map_or_else(|_| fen.to_owned(), |p| cg::fen(&p))
}

impl From<ls::Explain> for ExplainStep {
    fn from(e: ls::Explain) -> Self {
        ExplainStep {
            text: e.text.into(),
            fen: e.fen,
            highlight: e.highlight,
            arrows: e.arrows,
        }
    }
}

impl From<ExplainStep> for ls::Explain {
    fn from(e: ExplainStep) -> Self {
        ls::Explain {
            text: e.text.into(),
            fen: e.fen,
            highlight: e.highlight,
            arrows: e.arrows,
        }
    }
}

impl From<ls::Example> for ExampleStep {
    fn from(e: ls::Example) -> Self {
        ExampleStep {
            text: e.text.into(),
            fen: e.fen,
            moves: e
                .moves
                .into_iter()
                .map(|m| ExampleMove {
                    san: m.san,
                    note: m.note.map(Into::into),
                })
                .collect(),
        }
    }
}

impl From<ExampleStep> for ls::Example {
    fn from(e: ExampleStep) -> Self {
        ls::Example {
            text: e.text.into(),
            fen: e.fen,
            moves: e
                .moves
                .into_iter()
                .map(|m| ls::LineMove {
                    san: m.san,
                    note: m.note.map(Into::into),
                })
                .collect(),
        }
    }
}

impl From<ls::YourMove> for YourMoveStep {
    fn from(y: ls::YourMove) -> Self {
        let play_fen = after_lead_in(&y.fen, &y.lead_in);
        YourMoveStep {
            prompt: y.prompt.into(),
            fen: y.fen,
            lead_in: y.lead_in,
            hint: y.hint.map(Into::into),
            accept_loss: y.accept_loss,
            mate_slack: y.mate_slack,
            answers: y
                .answers
                .into_iter()
                .map(|a| LessonAnswer {
                    san: a.mv,
                    feedback: a.feedback.into(),
                })
                .collect(),
            wrong: y
                .wrong
                .into_iter()
                .map(|w| LessonWrong {
                    san: w.mv,
                    feedback: w.feedback.into(),
                    miss: w.miss.map(Into::into),
                })
                .collect(),
            play_fen,
        }
    }
}

impl From<YourMoveStep> for ls::YourMove {
    fn from(y: YourMoveStep) -> Self {
        let YourMoveStep {
            prompt,
            fen,
            lead_in,
            hint,
            accept_loss,
            mate_slack,
            answers,
            wrong,
            play_fen: _,
        } = y;
        ls::YourMove {
            prompt: prompt.into(),
            fen,
            lead_in,
            hint: hint.map(Into::into),
            accept_loss,
            mate_slack,
            answers: answers
                .into_iter()
                .map(|a| ls::Answer {
                    mv: a.san,
                    feedback: a.feedback.into(),
                })
                .collect(),
            wrong: wrong
                .into_iter()
                .map(|w| ls::Wrong {
                    mv: w.san,
                    feedback: w.feedback.into(),
                    miss: w.miss.map(Into::into),
                })
                .collect(),
        }
    }
}

impl From<ls::PlayOut> for PlayOutStep {
    fn from(p: ls::PlayOut) -> Self {
        let play_fen = after_lead_in(&p.fen, &p.lead_in);
        PlayOutStep {
            prompt: p.prompt.into(),
            fen: p.fen,
            lead_in: p.lead_in,
            moves: p.moves,
            goal: p.goal.into(),
            bot: p.bot,
            play_fen,
        }
    }
}

impl From<PlayOutStep> for ls::PlayOut {
    fn from(p: PlayOutStep) -> Self {
        let PlayOutStep {
            prompt,
            fen,
            lead_in,
            moves,
            goal,
            bot,
            play_fen: _,
        } = p;
        ls::PlayOut {
            prompt: prompt.into(),
            fen,
            lead_in,
            moves,
            goal: goal.into(),
            bot,
        }
    }
}

impl From<ls::ReadMove> for ReadMoveStep {
    fn from(r: ls::ReadMove) -> Self {
        let play_fen = after_lead_in(&r.fen, &r.lead_in);
        ReadMoveStep {
            prompt: r.prompt,
            fen: r.fen,
            lead_in: r.lead_in,
            san: r.mv,
            hint: r.hint,
            feedback: r.feedback,
            play_fen,
        }
    }
}

impl From<ReadMoveStep> for ls::ReadMove {
    fn from(r: ReadMoveStep) -> Self {
        let ReadMoveStep {
            prompt,
            fen,
            lead_in,
            san,
            hint,
            feedback,
            play_fen: _,
        } = r;
        ls::ReadMove {
            prompt,
            fen,
            lead_in,
            mv: san,
            hint,
            feedback,
        }
    }
}

impl From<ls::Step> for LessonStep {
    fn from(s: ls::Step) -> Self {
        match s {
            ls::Step::Explain(step) => LessonStep::Explain { step: step.into() },
            ls::Step::Example(step) => LessonStep::Example { step: step.into() },
            ls::Step::YourMove(step) => LessonStep::YourMove { step: step.into() },
            ls::Step::PlayOut(step) => LessonStep::PlayOut { step: step.into() },
            ls::Step::ReadMove(step) => LessonStep::ReadMove { step: step.into() },
        }
    }
}

impl From<LessonStep> for ls::Step {
    fn from(s: LessonStep) -> Self {
        match s {
            LessonStep::Explain { step } => ls::Step::Explain(step.into()),
            LessonStep::Example { step } => ls::Step::Example(step.into()),
            LessonStep::YourMove { step } => ls::Step::YourMove(step.into()),
            LessonStep::PlayOut { step } => ls::Step::PlayOut(step.into()),
            LessonStep::ReadMove { step } => ls::Step::ReadMove(step.into()),
        }
    }
}

fn skill_area(f: Focus) -> SkillArea {
    match f {
        Focus::BlunderCheck => SkillArea::BlunderCheck,
        Focus::OpeningPrinciples => SkillArea::Openings,
        Focus::Tactics => SkillArea::Tactics,
        Focus::Converting => SkillArea::Converting,
        Focus::Endgames => SkillArea::Endgames,
    }
}

fn lesson_info(unit: &ls::Unit, lesson: &ls::Lesson) -> LessonInfo {
    LessonInfo {
        id: cl::lesson_id(unit, lesson),
        unit_id: unit.id.clone(),
        title: lesson.title.clone(),
        key_idea: lesson.key_idea.clone(),
        topics: lesson.topics.iter().map(|&t| t.into()).collect(),
        steps: lesson.steps.iter().cloned().map(Into::into).collect(),
    }
}

fn learn_unit(unit: &ls::Unit) -> LearnUnit {
    LearnUnit {
        id: unit.id.clone(),
        number: unit.number,
        title: unit.title.clone(),
        summary: unit.summary.clone(),
        level_low: unit.level[0],
        level_high: unit.level[1],
        area: cp::unit_area(unit).map(skill_area),
        lessons: unit.lessons.iter().map(|l| lesson_info(unit, l)).collect(),
    }
}

/// Every built-in unit with its lessons, in curriculum order. The lessons
/// are compiled into the library and parsed once.
#[uniffi::export]
pub fn learn_units() -> Vec<LearnUnit> {
    cl::units().iter().map(learn_unit).collect()
}

/// The optional lessons beside the path (reading notation). They open and
/// save progress like any other, and never count toward it.
#[uniffi::export]
pub fn learn_extras() -> Vec<LessonInfo> {
    cl::extras()
        .into_iter()
        .flat_map(|u| u.lessons.iter().map(move |l| lesson_info(u, l)))
        .collect()
}

/// One lesson by its full id (`unit/lesson`), an optional one included.
#[uniffi::export]
pub fn learn_lesson(id: String) -> Option<LessonInfo> {
    cl::find(&id).map(|(u, l)| lesson_info(u, l))
}

/// A topic's name in the lesson files ("fork", "back_rank"), as a
/// stretch's `teach_topics` takes it.
#[uniffi::export]
pub fn lesson_topic_name(topic: LessonTopic) -> String {
    match serde_json::to_value(ls::Topic::from(topic)) {
        Ok(serde_json::Value::String(name)) => name,
        _ => String::new(),
    }
}

// ---------- reading a move ----------

/// How the player did at playing the move a read-move step writes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReadMoveResult {
    pub correct: bool,
    /// How the move they played is written: "Nc3".
    pub played: String,
    /// What to say about it.
    pub text: String,
}

/// Compares the player's move (UCI or SAN) with the one written. Needs no
/// engine.
#[uniffi::export]
pub fn read_lesson_move(step: ReadMoveStep, played: String) -> Result<ReadMoveResult, CoachError> {
    let step: ls::ReadMove = step.into();
    let pos = ls::position(&step.fen, &step.lead_in)
        .map_err(|message| CoachError::BadPosition { message })?;
    let mv = parse_move(&pos, &played)?;
    let r = ls::read_move(&step, mv).ok_or_else(|| CoachError::IllegalMove {
        message: format!("{} isn't legal here", step.mv),
    })?;
    Ok(ReadMoveResult { correct: r.correct, played: r.played, text: r.text })
}

// ---------- grading ----------

/// Where a lesson's feedback on a move comes from.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum LessonFeedback {
    /// Written for this position in the lesson.
    Authored { text: LessonText },
    /// A move the lesson didn't list: explain it from the judgement, as a
    /// review would (`explain_request` and an explainer).
    Generated,
}

/// The result of the player's move in a your-move step.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct LessonGrade {
    pub accepted: bool,
    pub feedback: LessonFeedback,
    /// The engine's judgement: the refutation line, the better move.
    pub judgement: MoveJudgement,
}

impl From<ls::Grade> for LessonGrade {
    fn from(g: ls::Grade) -> Self {
        LessonGrade {
            accepted: g.accepted,
            feedback: match g.feedback {
                ls::Feedback::Authored(text) => LessonFeedback::Authored { text: text.into() },
                ls::Feedback::Generated => LessonFeedback::Generated,
            },
            judgement: g.judgement.into(),
        }
    }
}

impl From<LessonGrade> for ls::Grade {
    fn from(g: LessonGrade) -> Self {
        ls::Grade {
            accepted: g.accepted,
            feedback: match g.feedback {
                LessonFeedback::Authored { text } => ls::Feedback::Authored(text.into()),
                LessonFeedback::Generated => ls::Feedback::Generated,
            },
            judgement: g.judgement.into(),
        }
    }
}

fn step_position(step: &YourMoveStep) -> Result<shakmaty::Chess, CoachError> {
    ls::position(&step.fen, &step.lead_in).map_err(|message| CoachError::BadPosition { message })
}

/// Grade a judged move in a your-move step (`lesson::grade`): the lesson's
/// own words for a listed move, otherwise accepted when it loses no more
/// than the step allows (and, in a forced mate, keeps the mate quick).
/// `judgement` is the move judged in `step.play_fen`.
#[uniffi::export]
pub fn grade_lesson_move(
    step: YourMoveStep,
    judgement: MoveJudgement,
) -> Result<LessonGrade, CoachError> {
    let pos = step_position(&step)?;
    let core: ls::YourMove = step.into();
    Ok(ls::grade(&core, &pos, judgement.into()).into())
}

/// Judge and grade the player's move (UCI or SAN) in a your-move step.
/// Positions with a forced mate are searched at least as deep as the lesson
/// checker searched them (`lesson::MATE_CHECK_DEPTH`), from a clear hash,
/// since mate lengths are what they grade on. Blocks for the search.
#[uniffi::export]
pub fn judge_lesson_move(
    engine: Arc<CoachEngine>,
    step: YourMoveStep,
    played: String,
    options: ReviewOptions,
) -> Result<LessonGrade, CoachError> {
    let pos = step_position(&step)?;
    let m = parse_move(&pos, &played)?;
    let mut options: cr::ReviewOptions = options.into();
    let mate = step.mate_slack.is_some();
    if mate
        && options
            .limits
            .depth
            .is_some_and(|d| d < ls::MATE_CHECK_DEPTH)
    {
        options.limits = CoreLimits {
            depth: Some(ls::MATE_CHECK_DEPTH),
            ..options.limits.clone()
        };
    }
    let core: ls::YourMove = step.into();
    let grade = engine.with(|e| {
        if mate {
            e.new_game()?;
        }
        let j = cr::judge_move(e, &pos, m, &options)?;
        Ok(ls::grade(&core, &pos, j))
    })?;
    Ok(grade.into())
}

// ---------- the path ----------

/// Where a unit sits for the player's level.
#[derive(Copy, Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum UnitFit {
    /// At their level.
    Now,
    /// Below their level: a refresher.
    Review,
    /// Above their level: for later.
    Later,
}

impl From<cp::Fit> for UnitFit {
    fn from(f: cp::Fit) -> Self {
        match f {
            cp::Fit::Now => UnitFit::Now,
            cp::Fit::Review => UnitFit::Review,
            cp::Fit::Later => UnitFit::Later,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct PathUnit {
    pub unit_id: String,
    pub fit: UnitFit,
    pub area: Option<SkillArea>,
    /// The player's games say this unit's area needs work.
    pub needs_work: bool,
}

/// The lesson to take next.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct SuggestedLesson {
    pub lesson_id: String,
    /// The step to open it at (where they left off, or 0).
    pub step: u32,
    /// They started it before: "Continue" rather than "Start".
    pub resumes: bool,
    /// One plain line: "Suggested because your games show pieces left
    /// hanging and threats slipping past."
    pub reason: String,
}

/// The path, ordered for this player. It orders, never narrows: every unit
/// and lesson is in it.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LearnPath {
    /// Every unit, in the order to take them.
    pub units: Vec<PathUnit>,
    /// Every lesson id, in the order to take them.
    pub lessons: Vec<String>,
    /// Nil once every lesson is finished.
    pub suggested: Option<SuggestedLesson>,
    /// The level the path was ordered for; nil until the profile has a
    /// reviewed game or a rating the player gave.
    pub level: Option<u16>,
}

fn player_view(s: &SkillSummary) -> cl::PlayerView {
    let known = s.games > 0 || s.seed_rating.is_some();
    cl::PlayerView {
        level: known.then_some(s.overall.rating),
        areas: s
            .areas
            .iter()
            .map(|a| {
                let standing = match a.standing {
                    Standing::Strength => cp::Standing::Strength,
                    Standing::AboutYourLevel => cp::Standing::AboutYourLevel,
                    Standing::NeedsWork => cp::Standing::NeedsWork,
                    Standing::NotEnoughYet => cp::Standing::NotEnoughYet,
                };
                (Focus::from(a.area), standing)
            })
            .collect(),
    }
}

/// The path for the player with this skill profile (`SkillTracker.summary()`)
/// and progress: units at their level first, the areas their games say need
/// work leading, and the lesson to take next with a one-line reason.
#[uniffi::export]
pub fn learn_path(summary: SkillSummary, progress: Arc<LearnProgress>) -> LearnPath {
    let player = player_view(&summary);
    let p = cl::path(&player, cl::units(), &lock(&progress.inner));
    LearnPath {
        units: p
            .units
            .into_iter()
            .map(|u| PathUnit {
                unit_id: u.unit,
                fit: u.fit.into(),
                area: u.area.map(skill_area),
                needs_work: u.needs_work,
            })
            .collect(),
        lessons: p.lessons,
        suggested: p.suggested.map(|s| SuggestedLesson {
            lesson_id: s.lesson,
            step: s.step,
            resumes: s.why == cl::Why::Resume,
            reason: s.reason,
        }),
        level: player.level,
    }
}

// ---------- progress ----------

/// How far the player got in one lesson.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct LessonProgress {
    pub lesson_id: String,
    /// The step "Continue" opens (0-based).
    pub at_step: u32,
    /// Steps they have been through (0-based), lowest first.
    pub steps_done: Vec<u32>,
    /// Reached the end at least once.
    pub finished: bool,
    /// Started and not finished.
    pub in_progress: bool,
}

/// The player's progress through the lessons. Load it from the saved JSON
/// (or start a new one), change it as they go, and save `to_json` again.
#[derive(uniffi::Object)]
pub struct LearnProgress {
    inner: Mutex<cl::Progress>,
}

#[uniffi::export]
impl LearnProgress {
    /// Progress from saved JSON, or new when `json` is nil.
    #[uniffi::constructor]
    pub fn new(json: Option<String>) -> Result<Arc<Self>, CoachError> {
        let progress = match json {
            Some(j) => cl::Progress::from_json(&j).map_err(|e| CoachError::BadPgn {
                message: e.to_string(),
            })?,
            None => cl::Progress::new(),
        };
        Ok(Arc::new(LearnProgress {
            inner: Mutex::new(progress),
        }))
    }

    pub fn to_json(&self) -> String {
        lock(&self.inner).to_json()
    }

    /// One lesson's progress (empty when not started).
    pub fn lesson(&self, lesson_id: String) -> LessonProgress {
        let p = lock(&self.inner);
        let r = p.record(&lesson_id).cloned().unwrap_or_default();
        LessonProgress {
            in_progress: r.in_progress(),
            at_step: r.at_step,
            steps_done: r.steps_done.into_iter().collect(),
            finished: r.finished,
            lesson_id,
        }
    }

    /// The player is on `step` of the lesson.
    pub fn set_step(&self, lesson_id: String, step: u32) {
        lock(&self.inner).set_step(&lesson_id, step);
    }

    /// The player went through `step`; "Continue" opens the one after.
    pub fn step_done(&self, lesson_id: String, step: u32) {
        lock(&self.inner).step_done(&lesson_id, step);
    }

    /// The player reached the end of the lesson.
    pub fn finish(&self, lesson_id: String) {
        lock(&self.inner).finish(&lesson_id);
    }

    /// Forget one lesson's progress.
    pub fn restart(&self, lesson_id: String) {
        lock(&self.inner).restart(&lesson_id);
    }

    /// Lessons finished, of those built in.
    pub fn finished_count(&self) -> u32 {
        let p = lock(&self.inner);
        cl::units()
            .iter()
            .flat_map(|u| u.lessons.iter().map(move |l| cl::lesson_id(u, l)))
            .filter(|id| p.is_finished(id))
            .count() as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SkillTracker;
    use coach_core::Score as CoreScore;
    use coach_core::game::Ply;
    use coach_core::review::{analysis, judge};
    use shakmaty::Position;

    #[test]
    fn topic_names_are_the_lesson_files_names() {
        assert_eq!(lesson_topic_name(LessonTopic::BackRank), "back_rank");
        assert_eq!(lesson_topic_name(LessonTopic::Fork), "fork");
        // And a stretch takes them back.
        let name = serde_json::Value::String(lesson_topic_name(LessonTopic::RemovingTheDefender));
        assert_eq!(
            serde_json::from_value::<ls::Topic>(name).unwrap(),
            ls::Topic::RemovingTheDefender
        );
    }

    #[test]
    fn every_lesson_comes_through() {
        let units = learn_units();
        assert_eq!(units.len(), 6);
        let lessons: Vec<&LessonInfo> = units.iter().flat_map(|u| &u.lessons).collect();
        assert_eq!(lessons.len(), 38);
        for (u, unit) in units.iter().enumerate() {
            assert_eq!(unit.number as usize, u + 1);
            assert!(!unit.summary.is_empty());
        }
        assert_eq!(units[0].area, Some(SkillArea::BlunderCheck));
        assert_eq!(units[3].area, None);
        let mut kinds = [0; 4];
        for l in &lessons {
            assert!(l.id.starts_with(&format!("{}/", l.unit_id)));
            assert!(!l.key_idea.is_empty() && !l.topics.is_empty());
            assert_eq!(learn_lesson(l.id.clone()).as_ref(), Some(*l));
            for s in &l.steps {
                match s {
                    LessonStep::Explain { .. } => kinds[0] += 1,
                    LessonStep::Example { step } => {
                        kinds[1] += 1;
                        assert!(!step.moves.is_empty());
                    }
                    LessonStep::YourMove { step } => {
                        kinds[2] += 1;
                        // The play position is the one after the lead-in.
                        assert_eq!(
                            step.lead_in.is_empty(),
                            step.play_fen == cg::fen(&ls::position(&step.fen, &[]).unwrap())
                        );
                        assert!(!step.answers.is_empty());
                    }
                    LessonStep::PlayOut { .. } => kinds[3] += 1,
                    LessonStep::ReadMove { .. } => panic!("{}: reading moves is an extra", l.id),
                }
                // Back to the core's types without losing anything.
                let core: ls::Step = s.clone().into();
                assert_eq!(&LessonStep::from(core), s);
            }
        }
        assert_eq!(kinds, [43, 37, 109, 13]);
        assert!(learn_lesson("nope/nope".into()).is_none());
    }

    /// What the app shows with "Show chess notation" off: no lesson text
    /// names a move in notation. With it on, the lessons still do.
    #[test]
    fn with_notation_off_no_lesson_shows_notation() {
        use coach_core::words::moves_in_notation;
        let mut plain: Vec<(String, String)> = Vec::new();
        let mut written = 0;
        for unit in learn_units() {
            plain.push((unit.id.clone(), unit.title));
            plain.push((unit.id, unit.summary));
            for l in unit.lessons {
                plain.push((l.id.clone(), l.title));
                plain.push((l.id.clone(), l.key_idea));
                let texts: Vec<LessonText> = l
                    .steps
                    .into_iter()
                    .flat_map(|s| match s {
                        LessonStep::Explain { step } => vec![step.text],
                        LessonStep::Example { step } => {
                            std::iter::once(step.text).chain(step.moves.into_iter().filter_map(|m| m.note)).collect()
                        }
                        LessonStep::YourMove { step } => std::iter::once(step.prompt)
                            .chain(step.hint)
                            .chain(step.answers.into_iter().map(|a| a.feedback))
                            .chain(step.wrong.into_iter().map(|w| w.feedback))
                            .collect(),
                        LessonStep::PlayOut { step } => vec![step.prompt],
                        LessonStep::ReadMove { .. } => panic!("{}: reading moves is an extra", l.id),
                    })
                    .collect();
                for t in texts {
                    written += usize::from(!moves_in_notation(&t.notation).is_empty());
                    plain.push((l.id.clone(), t.plain));
                }
            }
        }
        assert!(plain.len() > 700, "{}", plain.len());
        for (lesson, text) in &plain {
            assert_eq!(moves_in_notation(text), Vec::<String>::new(), "{lesson}: {text}");
            assert!(!text.contains(['{', '|', '}']), "{lesson}: {text}");
        }
        assert!(written > 250, "{written}");
    }

    #[test]
    fn the_notation_lesson_is_beside_the_path() {
        let extras = learn_extras();
        let lesson = extras.iter().find(|l| l.id == "extras/reading-moves").unwrap();
        assert_eq!(lesson.topics, [LessonTopic::Notation]);
        assert_eq!(learn_lesson(lesson.id.clone()).as_ref(), Some(lesson));
        let progress = LearnProgress::new(None).unwrap();
        progress.finish(lesson.id.clone());
        assert!(progress.lesson(lesson.id.clone()).finished);
        assert_eq!(progress.finished_count(), 0);

        let mut read = 0;
        for s in &lesson.steps {
            let core: ls::Step = s.clone().into();
            assert_eq!(&LessonStep::from(core), s);
            let LessonStep::ReadMove { step } = s else { continue };
            read += 1;
            // Playing what's written is right; any other move says why not,
            // and how the move they made is written.
            for m in crate::legal_moves(step.play_fen.clone()).unwrap() {
                let r = read_lesson_move(step.clone(), m.uci.clone()).unwrap();
                assert_eq!(r.correct, m.san == step.san, "{} for {}", m.san, step.san);
                assert_eq!(r.played, m.san);
                assert_eq!(r.text == step.feedback, r.correct);
                // Never praise the wrong knight, rook or pawn.
                let wanted = crate::legal_moves(step.play_fen.clone()).unwrap();
                let wanted = wanted.iter().find(|w| w.san == step.san).unwrap();
                if !r.correct && (r.text.starts_with("Right piece") || r.text.starts_with("Right pawn")) {
                    assert_eq!(m.from, wanted.from, "{} for {}", m.san, step.san);
                }
            }
        }
        assert_eq!(read, 6);
        assert!(read_lesson_move(
            lesson.steps.iter().find_map(|s| match s {
                LessonStep::ReadMove { step } => Some(step.clone()),
                _ => None,
            }).unwrap(),
            "e2e5".into()
        ).is_err());
    }

    #[test]
    fn progress_is_saved_and_the_path_follows_it() {
        let progress = LearnProgress::new(None).unwrap();
        let summary = SkillTracker::new(None).unwrap().summary();
        let path = learn_path(summary.clone(), progress.clone());
        assert_eq!(path.lessons.len(), 38);
        assert_eq!(path.level, None);
        let s = path.suggested.unwrap();
        assert_eq!(s.lesson_id, "blunder-check/their-move");
        assert!(!s.resumes);

        progress.step_done("tactics/forks".into(), 0);
        progress.step_done("tactics/forks".into(), 1);
        let again = LearnProgress::new(Some(progress.to_json())).unwrap();
        let r = again.lesson("tactics/forks".into());
        assert_eq!(
            (r.at_step, r.steps_done.clone(), r.finished, r.in_progress),
            (2, vec![0, 1], false, true)
        );
        let s = learn_path(summary.clone(), again.clone())
            .suggested
            .unwrap();
        assert_eq!(
            (s.lesson_id.as_str(), s.step, s.resumes),
            ("tactics/forks", 2, true)
        );
        again.finish("tactics/forks".into());
        assert_eq!(again.finished_count(), 1);
        assert!(again.lesson("tactics/forks".into()).finished);
        assert!(LearnProgress::new(Some("{".into())).is_err());

        // A seeded profile orders for its level.
        let tracker = SkillTracker::new(None).unwrap();
        tracker.set_seed(Some(1500), "test".into());
        let p = learn_path(tracker.summary(), LearnProgress::new(None).unwrap());
        assert_eq!(p.level.map(|l| l > 1300), Some(true));
        let last = p.units.last().unwrap();
        assert_eq!(
            (last.unit_id.as_str(), last.fit),
            ("blunder-check", UnitFit::Review)
        );
    }

    /// The first your-move step of "What does their move do?": Black just
    /// played a6 against the bishop on b5.
    fn bishop_step() -> YourMoveStep {
        let lesson = learn_lesson("blunder-check/their-move".into()).unwrap();
        lesson
            .steps
            .into_iter()
            .find_map(|s| match s {
                LessonStep::YourMove { step } => Some(step),
                _ => None,
            })
            .unwrap()
    }

    fn judged(step: &YourMoveStep, san: &str, after: CoreScore, reply: &str) -> MoveJudgement {
        let before = ls::position(&step.fen, &step.lead_in).unwrap();
        let mv = parse_move(&before, san).unwrap();
        let mut pos = before.clone();
        pos.play_unchecked(mv);
        let ply = Ply {
            index: 6,
            before,
            mv,
            after: pos,
            last: None,
        };
        let before_lines = analysis(vec![(CoreScore::Cp(30), vec!["b5a4", "g8f6"])]);
        let after_lines = analysis(vec![(after, vec![reply])]);
        judge(&ply, &before_lines, &after_lines).into()
    }

    #[test]
    fn grading_uses_the_lessons_words_then_the_engine() {
        let step = bishop_step();
        assert_eq!(step.lead_in, vec!["a6"]);
        let g = grade_lesson_move(
            step.clone(),
            judged(&step, "Ba4", CoreScore::Cp(-30), "g8f6"),
        )
        .unwrap();
        assert!(g.accepted);
        assert!(
            matches!(g.feedback, LessonFeedback::Authored { ref text } if text.plain.starts_with("Right."))
        );
        let g = grade_lesson_move(
            step.clone(),
            judged(&step, "O-O", CoreScore::Cp(300), "a6b5"),
        )
        .unwrap();
        assert!(!g.accepted);
        assert!(matches!(g.feedback, LessonFeedback::Authored { .. }));
        // Not listed, and gives the bishop away: generated feedback, not accepted.
        let g = grade_lesson_move(
            step.clone(),
            judged(&step, "h3", CoreScore::Cp(300), "a6b5"),
        )
        .unwrap();
        assert!(!g.accepted);
        assert_eq!(g.feedback, LessonFeedback::Generated);
        // Back to the core's grade and out again.
        let core: ls::Grade = g.clone().into();
        assert_eq!(LessonGrade::from(core), g);
    }

    #[test]
    fn judges_lesson_moves_with_a_real_engine() {
        // The linked Stockfish, when its network is found ($CHESS_COACH_NET
        // or nets/); skipped otherwise.
        let Ok(engine) = CoachEngine::new(None) else {
            eprintln!("no network: skipping");
            return;
        };
        let options = ReviewOptions {
            limits: crate::SearchLimits {
                depth: Some(8),
                nodes: None,
                movetime_ms: None,
            },
            ..crate::default_review_options()
        };
        let step = bishop_step();
        let g = judge_lesson_move(engine.clone(), step.clone(), "b5a4".into(), options.clone())
            .unwrap();
        assert!(g.accepted, "{g:?}");
        assert_eq!(g.judgement.fen_before, step.play_fen);
        let g =
            judge_lesson_move(engine.clone(), step.clone(), "O-O".into(), options.clone()).unwrap();
        assert!(!g.accepted);
        assert!(matches!(
            judge_lesson_move(engine.clone(), step, "Ke3".into(), options.clone()),
            Err(CoachError::IllegalMove { .. })
        ));

        // A mating position: searched deep enough to grade the mate's length.
        let mate = learn_lesson("endgames-ahead/queen-mate".into())
            .unwrap()
            .steps
            .into_iter()
            .find_map(|s| match s {
                LessonStep::YourMove { step } if step.mate_slack.is_some() => Some(step),
                _ => None,
            })
            .unwrap();
        let best = mate.answers[0].san.clone();
        let g = judge_lesson_move(engine, mate, best, options).unwrap();
        assert!(g.accepted, "{g:?}");
    }
}
