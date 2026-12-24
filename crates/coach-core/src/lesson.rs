//! Lessons for the Learn path: the file format, loading, the engine checker
//! and grading a move in a lesson position.
//!
//! A unit is one TOML file (see `docs/LESSONS.md` and the files in
//! `lessons/`). Content is written ahead of time and checked here before it
//! ships: every position and move must be legal, the engine must agree that
//! the accepted moves are good and the wrong moves really lose, and when a
//! wrong move's feedback names a kind of miss (a hung piece, an ignored
//! threat) the engine's facts must find that same miss.
//!
//! At run time [`grade`] turns the engine's judgement of the player's move
//! into feedback: the lesson's own words when the move was anticipated, the
//! live explanation from engine facts when it wasn't.

use std::collections::HashSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use shakmaty::fen::Fen;
use shakmaty::san::{San, SanPlus};
use shakmaty::{CastlingMode, Chess, Move, Position, Role, Square};

use crate::engine::{Engine, EngineError, Score, SearchLimits};
use crate::facts::{parse_uci, san_line};
use crate::practice::{self, Payoff};
use crate::review::{self, MissKind, MoveJudgement, ReviewOptions, Verdict};
use crate::words;

/// The format version this code reads.
pub const FORMAT: u32 = 1;

/// Default: a move may lose at most this much winning chance (0 to 1) and
/// still be accepted. It matches the edge of the "good" verdict, so an
/// accepted move is never called an inaccuracy in review.
pub const ACCEPT_LOSS: f32 = 0.10;

/// A listed wrong move must lose at least this much (the inaccuracy band).
pub const WRONG_MIN_LOSS: f32 = 0.10;

/// The best listed answer must be within this much of the engine's best
/// move, or the lesson is teaching a second-best move.
pub const TOP_ANSWER_MARGIN: f32 = 0.03;

/// The largest `mate_slack` a position may set.
pub const MAX_MATE_SLACK: u8 = 10;

/// Positions with `mate_slack` are searched at least this deep. Mate lengths
/// from a shallow search wobble by a move or two, which is the whole margin
/// these positions grade on; the positions are small endgames, so the deeper
/// search stays cheap.
pub const MATE_CHECK_DEPTH: u32 = 22;

/// One unit of the curriculum, one file.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Unit {
    pub format: u32,
    pub id: String,
    /// Place in the path, 1 for the first unit. 0 for the extras, which
    /// aren't on it.
    pub number: u32,
    pub title: String,
    pub summary: String,
    /// Rating range the unit is written for, e.g. `[400, 1200]`.
    pub level: [u16; 2],
    #[serde(rename = "lesson", default)]
    pub lessons: Vec<Lesson>,
}

/// One idea, taught, shown and practised.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Lesson {
    /// Unique within the unit; the full id is `unit/lesson`.
    pub id: String,
    pub title: String,
    /// The one sentence to remember.
    pub key_idea: String,
    pub topics: Vec<Topic>,
    #[serde(rename = "step", default)]
    pub steps: Vec<Step>,
}

/// A lesson's words, both ways the app can show them: in plain words, and
/// with moves in chess notation for players who turned that on.
///
/// The lesson files write the two as one text, with the parts that differ as
/// `{notation|plain words}`: "Too slow. {Nxf7|The knight takes on f7 and}
/// forks your queen and rook." Either side may be empty.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Words {
    pub plain: String,
    pub notation: String,
}

impl Words {
    /// The text for the app's "Show chess notation" switch.
    pub fn shown(&self, notation: bool) -> &str {
        if notation { &self.notation } else { &self.plain }
    }
}

impl TryFrom<String> for Words {
    type Error = String;

    fn try_from(text: String) -> Result<Words, String> {
        let (mut plain, mut notation) = (String::new(), String::new());
        let mut rest = text.as_str();
        while let Some(open) = rest.find(['{', '|', '}']) {
            let (before, marked) = rest.split_at(open);
            let choice = marked.strip_prefix('{').and_then(|m| m.split_once('}'));
            let parts = choice.and_then(|(c, after)| Some((c.split_once('|')?, after)));
            let Some(((moves, words), after)) = parts else {
                return Err(format!("a choice of words should be {{notation|plain words}}: {text:?}"));
            };
            if moves == words || moves.contains('{') || words.contains(['{', '|']) {
                return Err(format!("{{{moves}|{words}}} isn't a choice between two texts: {text:?}"));
            }
            for t in [&mut plain, &mut notation] {
                t.push_str(before);
            }
            notation.push_str(moves);
            plain.push_str(words);
            rest = after;
        }
        plain.push_str(rest);
        notation.push_str(rest);
        Ok(Words { plain, notation })
    }
}

impl From<Words> for String {
    /// Back to one text. The parts the two share aren't found again, so
    /// words that differ come out as one choice.
    fn from(w: Words) -> String {
        if w.plain == w.notation { w.plain } else { format!("{{{}|{}}}", w.notation, w.plain) }
    }
}

/// One screen of a lesson.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    /// Text, optionally with a board to look at.
    Explain(Explain),
    /// A short line played out on the board with a note on each move.
    Example(Example),
    /// "How would you move here?"
    YourMove(YourMove),
    /// Play a few moves against the bot, then review them.
    PlayOut(PlayOut),
    /// "Play the move written here": reading notation, no engine needed.
    ReadMove(ReadMove),
}

impl Step {
    pub fn kind(&self) -> &'static str {
        match self {
            Step::Explain(_) => "explain",
            Step::Example(_) => "example",
            Step::YourMove(_) => "your_move",
            Step::PlayOut(_) => "play_out",
            Step::ReadMove(_) => "read_move",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Explain {
    pub text: Words,
    pub fen: Option<String>,
    /// Squares to highlight, e.g. `["e5", "f7"]`.
    #[serde(default)]
    pub highlight: Vec<String>,
    /// Arrows as from-to square pairs, e.g. `["f3e5"]`.
    #[serde(default)]
    pub arrows: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Example {
    pub text: Words,
    pub fen: String,
    #[serde(rename = "move")]
    pub moves: Vec<LineMove>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LineMove {
    pub san: String,
    pub note: Option<Words>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct YourMove {
    pub prompt: Words,
    pub fen: String,
    /// Moves played on the board (animated) before it's the player's turn,
    /// usually the opponent's last move. SAN.
    #[serde(default)]
    pub lead_in: Vec<String>,
    /// Shown on request before the player moves.
    pub hint: Option<Words>,
    /// Override [`ACCEPT_LOSS`] for this position.
    pub accept_loss: Option<f32>,
    /// For positions with a forced mate: an accepted move must keep a mate
    /// at most this many moves slower than the fastest one. A move that
    /// still wins but takes longer is not accepted, which is how endgame
    /// lessons grade converting quickly rather than only converting.
    pub mate_slack: Option<u8>,
    /// Accepted moves, the best first, each with its own feedback.
    #[serde(rename = "answer")]
    pub answers: Vec<Answer>,
    /// Tempting moves that go wrong, with feedback naming the idea.
    #[serde(rename = "wrong", default)]
    pub wrong: Vec<Wrong>,
}

impl YourMove {
    pub fn accept_loss(&self) -> f32 {
        self.accept_loss.unwrap_or(ACCEPT_LOSS)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Answer {
    #[serde(rename = "move")]
    pub mv: String,
    pub feedback: Words,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Wrong {
    #[serde(rename = "move")]
    pub mv: String,
    pub feedback: Words,
    /// The kind of miss the feedback describes. When set, the engine's facts
    /// must find the same kind.
    pub miss: Option<MissKind>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlayOut {
    pub prompt: Words,
    pub fen: String,
    #[serde(default)]
    pub lead_in: Vec<String>,
    /// How many of the player's moves before the review.
    pub moves: u8,
    pub goal: Goal,
    /// Rough strength of the bot, as a rating.
    pub bot: Option<u16>,
}

/// A move written in notation for the player to find and play. There is one
/// right move, the one written, whatever the engine would think of it. Its
/// words are about the notation, so they are the same whether or not the app
/// shows it elsewhere.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ReadMove {
    pub prompt: String,
    pub fen: String,
    /// Moves played on the board (animated) before it's the player's turn.
    #[serde(default)]
    pub lead_in: Vec<String>,
    /// The move to read, written in full: "Rxe8+", not "Re8".
    #[serde(rename = "move")]
    pub mv: String,
    /// Shown on request before the player moves.
    pub hint: Option<String>,
    /// Shown once they play it.
    pub feedback: String,
}

/// What a play-out asks for; the checker confirms the position offers it.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Goal {
    /// Force checkmate within the stretch.
    Checkmate,
    /// Come out at least two pawns up within the stretch.
    WinMaterial,
    /// Keep a winning position winning (endgames).
    Convert,
    /// Stay better: don't give the edge away.
    KeepAdvantage,
    /// Hold a worse position to a draw.
    Draw,
}

/// The idea a lesson is about. The full vocabulary for the curriculum in
/// `docs/CURRICULUM.md`; a tag outside it is a format error.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Topic {
    // Unit 1
    Threats,
    HangingPieces,
    PieceValues,
    Counting,
    ForcingMoves,
    SafetyCheck,
    // Unit 2
    Center,
    Development,
    KingSafety,
    Tempo,
    Gambits,
    OpeningTraps,
    OpenGames,
    ClosedGames,
    Counterattack,
    // Unit 3
    Fork,
    Pin,
    Skewer,
    DiscoveredAttack,
    RemovingTheDefender,
    Overloading,
    BackRank,
    // Unit 4
    PieceActivity,
    Trades,
    OpenFiles,
    PawnStructure,
    KingAttack,
    // Unit 5
    BasicMates,
    LadderMate,
    Stalemate,
    Conversion,
    Opposition,
    PassedPawns,
    // Unit 6
    PerpetualCheck,
    InsufficientMaterial,
    DrawnEndings,
    RookEndgames,
    Fortress,
    // Extras, beside the path
    Notation,
}

#[derive(Debug, thiserror::Error)]
pub enum LessonError {
    #[error("could not read the unit: {0}")]
    Parse(String),
    #[error("unit format {found} isn't supported (this build reads format {FORMAT})")]
    Format { found: u32 },
}

impl Unit {
    /// Parse a unit file. Only the TOML shape is checked here; run
    /// [`check_structure`] and [`check_unit`] for the rest.
    pub fn from_toml(text: &str) -> Result<Unit, LessonError> {
        let unit: Unit = toml::from_str(text).map_err(|e| LessonError::Parse(e.to_string()))?;
        if unit.format != FORMAT {
            return Err(LessonError::Format { found: unit.format });
        }
        Ok(unit)
    }

    pub fn lesson(&self, id: &str) -> Option<&Lesson> {
        self.lessons.iter().find(|l| l.id == id)
    }
}

/// The position after `fen` and the lead-in moves.
pub fn position(fen: &str, lead_in: &[String]) -> Result<Chess, String> {
    let mut pos: Chess = fen
        .parse::<Fen>()
        .map_err(|e| format!("bad FEN {fen:?}: {e}"))?
        .into_position(CastlingMode::Standard)
        .map_err(|e| format!("illegal position {fen:?}: {e}"))?;
    for san in lead_in {
        let m = parse_san(&pos, san).ok_or_else(|| format!("lead-in move {san} isn't legal"))?;
        pos.play_unchecked(m);
    }
    Ok(pos)
}

/// A move in SAN, or None if it isn't legal in `pos`.
pub fn parse_san(pos: &Chess, san: &str) -> Option<Move> {
    san.parse::<San>().ok()?.to_move(pos).ok()
}

fn san_of(pos: &Chess, m: Move) -> String {
    SanPlus::from_move(pos.clone(), m).to_string()
}

// ---------------------------------------------------------------------------
// Reading a move

/// How the player did at playing the move a [`ReadMove`] step writes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReadResult {
    pub correct: bool,
    /// How the move they played is written.
    pub played: String,
    /// The step's own words when it was right; otherwise what the part of
    /// the written move they missed means.
    pub text: String,
}

/// Compare the move the player made with the one written. None when the
/// step's position or move doesn't play (the checker makes sure it does).
pub fn read_move(step: &ReadMove, played: Move) -> Option<ReadResult> {
    let pos = position(&step.fen, &step.lead_in).ok()?;
    let wanted = parse_san(&pos, &step.mv)?;
    let correct = played == wanted;
    let text = if correct { step.feedback.clone() } else { misread(wanted, played) };
    Some(ReadResult { correct, played: san_of(&pos, played), text })
}

/// The first part of `wanted`, as written, that `played` doesn't match:
/// which piece, then where it lands, then which of two it is.
fn misread(wanted: Move, played: Move) -> String {
    use crate::facts::PieceKind;
    if wanted.is_castle() {
        return "The O's mean castling: move the king two squares toward the rook.".into();
    }
    let name = |m: Move| PieceKind::from(m.role()).name();
    // Castling is the king's move, and isn't written with a square.
    if wanted.role() != played.role() || played.is_castle() {
        return if wanted.role() == Role::Pawn {
            "There's no capital letter, so it's a pawn that moves.".into()
        } else {
            format!("The {} is the {}.", wanted.role().upper_char(), name(wanted))
        };
    }
    if wanted.to() != played.to() {
        let what = if wanted.role() == Role::Pawn { "pawn" } else { "piece" };
        // "Right" only for the very piece: another knight may not reach it.
        return if wanted.from() == played.from() {
            format!("Right {what}. It should land on {}.", wanted.to())
        } else {
            format!("A {}, yes, but one that lands on {}.", name(wanted), wanted.to())
        };
    }
    if wanted.promotion() != played.promotion()
        && let Some(p) = wanted.promotion()
    {
        return format!("The ={} means it becomes a {}.", p.upper_char(), PieceKind::from(p).name());
    }
    match wanted.from() {
        Some(from) => format!("Right square, but the other {}. You want the one on {from}.", name(wanted)),
        None => "Not that one.".into(),
    }
}

// ---------------------------------------------------------------------------
// Checking

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Warning,
    Error,
}

/// One problem found in a unit.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Issue {
    pub severity: Severity,
    /// Lesson id, when the issue is inside a lesson.
    pub lesson: Option<String>,
    /// 1-based step number within the lesson.
    pub step: Option<usize>,
    pub message: String,
}

impl fmt::Display for Issue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let level = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        write!(f, "{level}")?;
        match (&self.lesson, self.step) {
            (Some(l), Some(s)) => write!(f, " [{l} step {s}]")?,
            (Some(l), None) => write!(f, " [{l}]")?,
            _ => {}
        }
        write!(f, ": {}", self.message)
    }
}

/// What the engine said about one listed move.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MoveCheck {
    pub san: String,
    /// True for a listed answer, false for a listed wrong move.
    pub accepted: bool,
    pub loss: f32,
    pub verdict: Verdict,
    pub miss: Option<MissKind>,
    /// Moves to mate after this move, counting it, when it keeps a forced
    /// mate. Only filled in positions that set `mate_slack`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mate: Option<i32>,
    /// Their best reply and what follows, after this move.
    pub refutation: Vec<String>,
}

/// What the engine said about one position, for the author to read.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PositionCheck {
    pub lesson: String,
    pub step: usize,
    pub kind: String,
    pub fen: String,
    /// Evaluation for the side to move.
    pub eval: Score,
    pub best_line: Vec<String>,
    /// Every move the engine found within the accepted margin (SAN).
    pub good_moves: Vec<String>,
    pub moves: Vec<MoveCheck>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckReport {
    pub unit: String,
    pub engine: String,
    pub lessons: usize,
    pub positions: Vec<PositionCheck>,
    pub issues: Vec<Issue>,
}

impl CheckReport {
    pub fn errors(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .count()
    }
    pub fn warnings(&self) -> usize {
        self.issues
            .iter()
            .filter(|i| i.severity == Severity::Warning)
            .count()
    }
    pub fn passed(&self) -> bool {
        self.errors() == 0
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CheckOptions {
    pub limits: SearchLimits,
    /// Lines per position, used to find good moves the lesson doesn't list.
    pub multipv: u32,
}

impl Default for CheckOptions {
    fn default() -> Self {
        CheckOptions {
            limits: SearchLimits::depth(18),
            multipv: 5,
        }
    }
}

struct Issues {
    list: Vec<Issue>,
    lesson: Option<String>,
    step: Option<usize>,
}

impl Issues {
    fn push(&mut self, severity: Severity, message: impl Into<String>) {
        self.list.push(Issue {
            severity,
            lesson: self.lesson.clone(),
            step: self.step,
            message: message.into(),
        });
    }
    fn error(&mut self, message: impl Into<String>) {
        self.push(Severity::Error, message);
    }
    fn warn(&mut self, message: impl Into<String>) {
        self.push(Severity::Warning, message);
    }
}

fn blank(s: &str) -> bool {
    s.trim().is_empty()
}

fn no_words(w: &Words) -> bool {
    blank(&w.plain) || blank(&w.notation)
}

impl Step {
    /// Every text of the step that comes in plain words and in notation,
    /// each with a name for it. A read-move step has none: it is about the
    /// notation itself.
    fn words(&self) -> Vec<(String, &Words)> {
        match self {
            Step::Explain(e) => vec![("the text".into(), &e.text)],
            Step::Example(e) => {
                let notes = e.moves.iter().enumerate();
                let notes = notes.filter_map(|(n, m)| Some((format!("the note on move {}", n + 1), m.note.as_ref()?)));
                std::iter::once(("the text".into(), &e.text)).chain(notes).collect()
            }
            Step::YourMove(y) => {
                let feedback = y.answers.iter().map(|a| (&a.mv, &a.feedback));
                let feedback = feedback.chain(y.wrong.iter().map(|w| (&w.mv, &w.feedback)));
                std::iter::once(("the prompt".into(), &y.prompt))
                    .chain(y.hint.iter().map(|h| ("the hint".into(), h)))
                    .chain(feedback.map(|(mv, f)| (format!("the feedback on {mv}"), f)))
                    .collect()
            }
            Step::PlayOut(p) => vec![("the prompt".into(), &p.prompt)],
            Step::ReadMove(_) => Vec::new(),
        }
    }
}

/// The app shows a lesson in plain words unless the player turned chess
/// notation on, so the plain words can't name a move in it. Titles, key
/// ideas and summaries are the same either way, so they never can. Lessons
/// about notation are the exception.
fn check_plain_words(issues: &mut Issues, what: &str, text: &str) {
    let moves = words::moves_in_notation(text);
    if !moves.is_empty() {
        issues.error(format!(
            "{what} shows chess notation with notation off ({}); write {{notation|plain words}}, or name a square \
             as a place (\"the pawn on e5\"): {text:?}",
            moves.join(", ")
        ));
    }
}

fn check_square(issues: &mut Issues, s: &str, what: &str) {
    if s.parse::<Square>().is_err() {
        issues.error(format!("{what} {s:?} isn't a square"));
    }
}

/// Everything that can be checked without an engine: ids, required text,
/// legal positions and moves, sensible thresholds.
pub fn check_structure(unit: &Unit) -> Vec<Issue> {
    let mut issues = Issues {
        list: Vec::new(),
        lesson: None,
        step: None,
    };
    if blank(&unit.id) || blank(&unit.title) || blank(&unit.summary) {
        issues.error("the unit needs an id, a title and a summary");
    }
    let about_notation = |l: &Lesson| l.topics.contains(&Topic::Notation);
    if !unit.lessons.iter().any(about_notation) {
        check_plain_words(&mut issues, "the title", &unit.title);
        check_plain_words(&mut issues, "the summary", &unit.summary);
    }
    if unit.level[0] >= unit.level[1] {
        issues.error("level should be [low, high]");
    }
    if unit.lessons.is_empty() {
        issues.error("the unit has no lessons");
    }
    let mut ids = HashSet::new();
    for lesson in &unit.lessons {
        issues.lesson = Some(lesson.id.clone());
        issues.step = None;
        if !ids.insert(lesson.id.as_str()) {
            issues.error("duplicate lesson id");
        }
        if blank(&lesson.id) || blank(&lesson.title) || blank(&lesson.key_idea) {
            issues.error("a lesson needs an id, a title and a key idea");
        }
        if lesson.topics.is_empty() {
            issues.error("a lesson needs at least one topic");
        }
        if !about_notation(lesson) {
            check_plain_words(&mut issues, "the title", &lesson.title);
            check_plain_words(&mut issues, "the key idea", &lesson.key_idea);
            for (i, step) in lesson.steps.iter().enumerate() {
                issues.step = Some(i + 1);
                for (what, w) in step.words() {
                    check_plain_words(&mut issues, &what, &w.plain);
                }
            }
            issues.step = None;
        }
        if !lesson.steps.iter().any(|s| matches!(s, Step::Explain(_))) {
            issues.error("a lesson starts by explaining the idea: add an explain step");
        }
        let your_moves = lesson
            .steps
            .iter()
            .filter(|s| matches!(s, Step::YourMove(_) | Step::ReadMove(_)))
            .count();
        match your_moves {
            0 => issues.error("a lesson needs at least one your_move (or read_move) position"),
            1 => issues.warn(
                "only one position for the player to move in; two to four give the idea a chance to stick",
            ),
            _ => {}
        }
        for (i, step) in lesson.steps.iter().enumerate() {
            issues.step = Some(i + 1);
            check_step_structure(&mut issues, step);
        }
    }
    issues.list
}

fn check_step_structure(issues: &mut Issues, step: &Step) {
    match step {
        Step::Explain(e) => {
            if no_words(&e.text) {
                issues.error("empty text");
            }
            if let Some(fen) = &e.fen
                && let Err(msg) = position(fen, &[])
            {
                issues.error(msg);
            }
            for s in &e.highlight {
                check_square(issues, s, "highlight");
            }
            for a in &e.arrows {
                let ok = a.len() == 4
                    && a[..2].parse::<Square>().is_ok()
                    && a[2..].parse::<Square>().is_ok();
                if !ok {
                    issues.error(format!("arrow {a:?} should be two squares, like \"f3e5\""));
                }
            }
            if (!e.highlight.is_empty() || !e.arrows.is_empty()) && e.fen.is_none() {
                issues.error("highlights and arrows need a board (fen)");
            }
        }
        Step::Example(e) => {
            if no_words(&e.text) {
                issues.error("empty text");
            }
            if e.moves.is_empty() {
                issues.error("an example needs at least one move");
            }
            match position(&e.fen, &[]) {
                Err(msg) => issues.error(msg),
                Ok(mut pos) => {
                    for (n, lm) in e.moves.iter().enumerate() {
                        match parse_san(&pos, &lm.san) {
                            Some(m) => pos.play_unchecked(m),
                            None => {
                                issues.error(format!(
                                    "example move {} ({}) isn't legal",
                                    n + 1,
                                    lm.san
                                ));
                                break;
                            }
                        }
                        if lm.note.as_ref().is_some_and(no_words) {
                            issues.error(format!("example move {} has an empty note", n + 1));
                        }
                    }
                }
            }
        }
        Step::YourMove(y) => {
            if no_words(&y.prompt) {
                issues.error("empty prompt");
            }
            if y.answers.is_empty() {
                issues.error("no accepted answers");
            }
            let accept = y.accept_loss();
            if !(0.0..=0.30).contains(&accept) {
                issues.error(format!("accept_loss {accept} is outside 0 to 0.30"));
            }
            if let Some(s) = y.mate_slack
                && s > MAX_MATE_SLACK
            {
                issues.error(format!("mate_slack {s} is above {MAX_MATE_SLACK}"));
            }
            let pos = match position(&y.fen, &y.lead_in) {
                Ok(p) => p,
                Err(msg) => return issues.error(msg),
            };
            if pos.is_game_over() {
                return issues.error("the position is already over: no move to make");
            }
            let mut seen = HashSet::new();
            let listed = y
                .answers
                .iter()
                .map(|a| (&a.mv, &a.feedback))
                .chain(y.wrong.iter().map(|w| (&w.mv, &w.feedback)));
            for (mv, feedback) in listed {
                match parse_san(&pos, mv) {
                    None => issues.error(format!("{mv} isn't legal in this position")),
                    Some(m) => {
                        if !seen.insert(m) {
                            issues.error(format!("{mv} is listed twice"));
                        }
                    }
                }
                if no_words(feedback) {
                    issues.error(format!("{mv} has no feedback"));
                }
            }
        }
        Step::PlayOut(p) => {
            if no_words(&p.prompt) {
                issues.error("empty prompt");
            }
            if !(1..=10).contains(&p.moves) {
                issues.error("moves should be 1 to 10");
            }
            match position(&p.fen, &p.lead_in) {
                Err(msg) => issues.error(msg),
                Ok(pos) if pos.is_game_over() => issues.error("the position is already over"),
                Ok(_) => {}
            }
        }
        Step::ReadMove(r) => {
            if blank(&r.prompt) {
                issues.error("empty prompt");
            }
            if blank(&r.feedback) {
                issues.error(format!("{} has no feedback", r.mv));
            }
            match position(&r.fen, &r.lead_in) {
                Err(msg) => issues.error(msg),
                Ok(pos) => match parse_san(&pos, &r.mv) {
                    None => issues.error(format!("{} isn't legal in this position", r.mv)),
                    // The lesson teaches the writing itself, so every x, +
                    // and # has to be there.
                    Some(m) => {
                        let full = san_of(&pos, m);
                        if full != r.mv {
                            issues.error(format!("{} should be written {full}", r.mv));
                        }
                    }
                },
            }
        }
    }
}

/// Check a unit against an engine: the structure first, then every
/// your_move and play_out position. Returns the issues and what the engine
/// saw in each position.
pub fn check_unit(
    unit: &Unit,
    engine: &mut dyn Engine,
    options: &CheckOptions,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<CheckReport, EngineError> {
    let structural = check_structure(unit);
    let broken: HashSet<(Option<String>, Option<usize>)> = structural
        .iter()
        .filter(|i| i.severity == Severity::Error)
        .map(|i| (i.lesson.clone(), i.step))
        .collect();
    let mut issues = Issues {
        list: structural,
        lesson: None,
        step: None,
    };
    let mut positions = Vec::new();

    let total = unit
        .lessons
        .iter()
        .flat_map(|l| &l.steps)
        .filter(|s| matches!(s, Step::YourMove(_) | Step::PlayOut(_)))
        .count();
    let mut done = 0;
    let review_options = ReviewOptions {
        limits: options.limits.clone(),
        multipv: options.multipv,
        ..Default::default()
    };

    for lesson in &unit.lessons {
        issues.lesson = Some(lesson.id.clone());
        for (i, step) in lesson.steps.iter().enumerate() {
            issues.step = Some(i + 1);
            if !matches!(step, Step::YourMove(_) | Step::PlayOut(_)) {
                continue;
            }
            done += 1;
            progress(done, total);
            // Structure errors already reported; the engine can't help.
            if broken.contains(&(issues.lesson.clone(), issues.step)) {
                continue;
            }
            engine.new_game()?;
            let check = match step {
                Step::YourMove(y) => check_your_move(&mut issues, engine, &review_options, y)?,
                Step::PlayOut(p) => check_play_out(&mut issues, engine, options, p)?,
                _ => unreachable!(),
            };
            if let Some(mut c) = check {
                c.lesson = lesson.id.clone();
                c.step = i + 1;
                c.kind = step.kind().into();
                positions.push(c);
            }
        }
    }

    Ok(CheckReport {
        unit: unit.id.clone(),
        engine: engine.name(),
        lessons: unit.lessons.len(),
        positions,
        issues: issues.list,
    })
}

fn check_your_move(
    issues: &mut Issues,
    engine: &mut dyn Engine,
    options: &ReviewOptions,
    y: &YourMove,
) -> Result<Option<PositionCheck>, EngineError> {
    let Ok(pos) = position(&y.fen, &y.lead_in) else {
        return Ok(None);
    };
    let deep;
    let options = match (y.mate_slack, options.limits.depth) {
        (Some(_), Some(d)) if d < MATE_CHECK_DEPTH => {
            deep = ReviewOptions {
                limits: SearchLimits { depth: Some(MATE_CHECK_DEPTH), ..options.limits.clone() },
                ..options.clone()
            };
            &deep
        }
        _ => options,
    };
    let fen = crate::game::fen(&pos);
    let analysis = engine.analyse(&fen, &options.limits, options.multipv.max(1))?;
    let Some(best) = analysis.best() else {
        issues.error("the engine found no move here");
        return Ok(None);
    };
    let best_chance = best.score.win_chance() as f32;
    let accept = y.accept_loss();
    // With mate_slack, the fastest mate and the slowest one still accepted.
    let mate_limit = match (y.mate_slack, best.score) {
        (Some(s), Score::Mate(n)) if n > 0 => Some((n, n + i32::from(s))),
        (Some(_), s) => {
            issues.error(format!(
                "mate_slack is set but the engine finds no forced mate here (eval {} for the mover)",
                s.display()
            ));
            None
        }
        (None, _) => None,
    };
    // Mate lengths read from a search that reuses the hash of earlier moves
    // come out longer than they are, so each move starts from a clear hash
    // when lengths matter.
    let judge = |engine: &mut dyn Engine, m: Move| {
        if mate_limit.is_some() {
            engine.new_game()?;
        }
        review::judge_move(engine, &pos, m, options)
    };
    let mate_of = |m: Move, j: &MoveJudgement| mate_limit.and(mate_length(&pos, m, j));
    let too_slow = |mate: Option<i32>| mate_limit.is_some_and(|(_, limit)| mate.is_none_or(|l| l > limit));

    let mut moves = Vec::new();
    let mut listed: HashSet<Move> = HashSet::new();
    let mut top_answer_loss = f32::MAX;

    for answer in &y.answers {
        let Some(m) = parse_san(&pos, &answer.mv) else {
            continue;
        };
        listed.insert(m);
        let j = judge(engine, m)?;
        // Measure against the multi-line search of this position, so all
        // moves are compared to the same best.
        let loss = loss_against(best_chance, &j);
        top_answer_loss = top_answer_loss.min(loss);
        let mate = mate_of(m, &j);
        if let Some((fastest, limit)) = mate_limit
            && too_slow(mate)
        {
            issues.error(format!(
                "answer {} {}; the fastest mate is in {fastest} and this position accepts up to {limit}. Engine line after it: {}",
                answer.mv,
                mate.map_or("gives up the forced mate".to_string(), |l| format!("mates in {l}")),
                j.refutation.join(" ")
            ));
        }
        if loss > accept {
            issues.error(format!(
                "answer {} loses {:.0}% winning chance ({}, eval {} for the mover); accepted moves may lose at most {:.0}%. Engine line after it: {}",
                answer.mv,
                loss * 100.0,
                j.verdict.name(),
                j.eval_after.display(),
                accept * 100.0,
                j.refutation.join(" ")
            ));
        }
        moves.push(MoveCheck {
            san: answer.mv.clone(),
            accepted: true,
            loss,
            verdict: j.verdict,
            miss: j.miss,
            mate,
            refutation: j.refutation,
        });
    }

    for wrong in &y.wrong {
        let Some(m) = parse_san(&pos, &wrong.mv) else {
            continue;
        };
        listed.insert(m);
        let j = judge(engine, m)?;
        let loss = loss_against(best_chance, &j);
        let mate = mate_of(m, &j);
        let slow = loss < WRONG_MIN_LOSS && too_slow(mate);
        if loss < WRONG_MIN_LOSS && !slow {
            issues.error(format!(
                "wrong move {} only loses {:.0}% winning chance (eval {} for the mover); the engine thinks it's fine",
                wrong.mv,
                loss * 100.0,
                j.eval_after.display()
            ));
        } else if slow {
            if wrong.miss.is_some() {
                issues.error(format!(
                    "wrong move {} still wins, only more slowly, so it has no kind of miss; leave miss out",
                    wrong.mv
                ));
            }
        } else if let Some(expected) = wrong.miss
            && j.miss != Some(expected)
        {
            issues.error(format!(
                "wrong move {}: the feedback says \"{}\" but the engine's facts say {}. Line: {}",
                wrong.mv,
                expected.name(),
                j.miss.map_or("no miss", MissKind::name),
                j.refutation.join(" ")
            ));
        }
        moves.push(MoveCheck {
            san: wrong.mv.clone(),
            accepted: false,
            loss,
            verdict: j.verdict,
            miss: j.miss,
            mate,
            refutation: j.refutation,
        });
    }

    if top_answer_loss > TOP_ANSWER_MARGIN && top_answer_loss != f32::MAX {
        let best_san = san_line(&pos, &best.pv, 1).pop().unwrap_or_default();
        issues.error(format!(
            "the engine's best move {best_san} is clearly better than every listed answer (the best listed loses {:.0}%)",
            top_answer_loss * 100.0
        ));
    }

    let mut good_moves = Vec::new();
    for line in &analysis.lines {
        let Some(m) = line.pv.first().and_then(|u| parse_uci(&pos, u)) else {
            continue;
        };
        let fast_enough = match (mate_limit, line.score) {
            (None, _) => true,
            (Some((_, limit)), Score::Mate(n)) => n > 0 && n <= limit,
            (Some(_), _) => false,
        };
        if fast_enough && best_chance - line.score.win_chance() as f32 <= accept {
            good_moves.push(san_of(&pos, m));
            if !listed.contains(&m) {
                issues.warn(format!(
                    "{} is also good here (eval {}) and isn't listed; it will get generated feedback",
                    san_of(&pos, m),
                    line.score.display()
                ));
            }
        }
    }
    let legal = pos.legal_moves().len();
    if good_moves.len() >= options.multipv as usize && legal > options.multipv as usize {
        issues.warn(format!(
            "at least {} moves keep the evaluation; the position may not test the idea",
            good_moves.len()
        ));
    }

    Ok(Some(PositionCheck {
        lesson: String::new(),
        step: 0,
        kind: String::new(),
        fen,
        eval: best.score,
        best_line: san_line(&pos, &best.pv, 8),
        good_moves,
        moves,
    }))
}

/// Moves the mover needs to mate after playing `m` in `pos`, counting `m`
/// itself, when the move keeps a forced mate according to the judgement.
pub fn mate_length(pos: &Chess, m: Move, j: &MoveJudgement) -> Option<i32> {
    let mut after = pos.clone();
    after.play_unchecked(m);
    if after.is_checkmate() {
        return Some(1);
    }
    match j.eval_after {
        Score::Mate(k) if k > 0 => Some(k + 1),
        _ => None,
    }
}

/// Winning chance a judged move gives up against the best line of the
/// position's own multi-line search. The best move loses nothing.
fn loss_against(best_chance: f32, j: &MoveJudgement) -> f32 {
    if j.verdict == Verdict::Best {
        0.0
    } else {
        (best_chance - j.win_chance_after).max(0.0)
    }
}

fn check_play_out(
    issues: &mut Issues,
    engine: &mut dyn Engine,
    options: &CheckOptions,
    p: &PlayOut,
) -> Result<Option<PositionCheck>, EngineError> {
    let Ok(pos) = position(&p.fen, &p.lead_in) else {
        return Ok(None);
    };
    let fen = crate::game::fen(&pos);
    // A mate in a few moves needs the same deeper search as mate_slack.
    let limits = match (p.goal, options.limits.depth) {
        (Goal::Checkmate, Some(d)) if d < MATE_CHECK_DEPTH => {
            SearchLimits { depth: Some(MATE_CHECK_DEPTH), ..options.limits.clone() }
        }
        _ => options.limits.clone(),
    };
    let analysis = engine.analyse(&fen, &limits, 1)?;
    let Some(best) = analysis.best() else {
        issues.error("the engine found no move here");
        return Ok(None);
    };
    let chance = best.score.win_chance();
    let plies = u32::from(p.moves) * 2;
    let ok = match p.goal {
        Goal::Checkmate => matches!(best.score, Score::Mate(n) if n > 0 && n <= i32::from(p.moves)),
        Goal::WinMaterial => match practice::payoff(&pos, &best.pv, best.score) {
            Payoff::Mate { plies: n } | Payoff::Material { plies: n, .. } => n <= plies,
            _ => false,
        },
        Goal::Convert => chance >= practice::WON,
        Goal::KeepAdvantage => chance >= 0.60,
        Goal::Draw => matches!(best.score, Score::Cp(cp) if cp.abs() <= 80),
    };
    if !ok {
        issues.error(format!(
            "goal {:?} doesn't fit the position: eval {} for the mover, line {}",
            p.goal,
            best.score.display(),
            san_line(&pos, &best.pv, 8).join(" ")
        ));
    }
    Ok(Some(PositionCheck {
        lesson: String::new(),
        step: 0,
        kind: String::new(),
        fen,
        eval: best.score,
        best_line: san_line(&pos, &best.pv, 8),
        good_moves: Vec::new(),
        moves: Vec::new(),
    }))
}

// ---------------------------------------------------------------------------
// Grading at run time

/// Where the words come from.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "source", content = "text", rename_all = "snake_case")]
pub enum Feedback {
    /// Written for this position in the lesson.
    Authored(Words),
    /// Not anticipated: explain from the engine's judgement (facts, line).
    Generated,
}

/// The result of the player's move in a your_move position.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grade {
    pub accepted: bool,
    pub feedback: Feedback,
    /// The engine's judgement, for the board (refutation line, best move).
    pub judgement: MoveJudgement,
}

/// Grade a move the player made in a your_move position, given the engine's
/// judgement of it ([`review::judge_move`] on the same position). Listed
/// answers are always accepted and listed wrong moves never are, since the
/// checker confirmed both; anything else is accepted when it loses no more
/// than the position's accept margin.
pub fn grade(step: &YourMove, pos: &Chess, judgement: MoveJudgement) -> Grade {
    let played = parse_san(pos, &judgement.played.san);
    let same = |mv: &str| played.is_some() && parse_san(pos, mv) == played;
    if let Some(a) = step.answers.iter().find(|a| same(&a.mv)) {
        return Grade {
            accepted: true,
            feedback: Feedback::Authored(a.feedback.clone()),
            judgement,
        };
    }
    if let Some(w) = step.wrong.iter().find(|w| same(&w.mv)) {
        return Grade {
            accepted: false,
            feedback: Feedback::Authored(w.feedback.clone()),
            judgement,
        };
    }
    let mut accepted = judgement.win_chance_loss <= step.accept_loss();
    // In a forced mate with mate_slack, winning slowly isn't enough.
    if let (Some(slack), Score::Mate(fastest), Some(m)) = (step.mate_slack, judgement.eval_before, played)
        && fastest > 0
    {
        let limit = fastest + i32::from(slack);
        accepted &= mate_length(pos, m, &judgement).is_some_and(|l| l <= limit);
    }
    Grade {
        accepted,
        feedback: Feedback::Generated,
        judgement,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{Analysis, EngineLine};
    use std::collections::HashMap;

    #[test]
    fn reading_a_move_says_which_part_was_missed() {
        let ask = |fen: &str, mv: &str| ReadMove {
            prompt: "Play it.".into(),
            fen: fen.into(),
            lead_in: Vec::new(),
            mv: mv.into(),
            hint: None,
            feedback: "Right.".into(),
        };
        let read = |step: &ReadMove, played: &str| {
            let pos = position(&step.fen, &[]).unwrap();
            read_move(step, parse_san(&pos, played).unwrap()).unwrap()
        };
        let rooks = ask("r4rk1/pp1q1ppp/2n1pn2/8/8/2N2N2/PP2QPPP/R4RK1 w - - 0 14", "Rfd1");
        assert_eq!(
            read(&rooks, "Rfd1"),
            ReadResult { correct: true, played: "Rfd1".into(), text: "Right.".into() }
        );
        let other = read(&rooks, "Rad1");
        assert!(!other.correct);
        assert_eq!(other.text, "Right square, but the other rook. You want the one on f1.");
        assert_eq!(read(&rooks, "Rfe1").text, "Right piece. It should land on d1.");
        assert_eq!(read(&rooks, "Rae1").text, "A rook, yes, but one that lands on d1.");
        assert_eq!(read(&rooks, "Nd4").text, "The R is the rook.");
        let pawn = ask("4k3/8/8/8/8/8/4P3/4K1N1 w - - 0 1", "e4");
        assert_eq!(read(&pawn, "e3").text, "Right pawn. It should land on e4.");
        assert_eq!(read(&pawn, "Nf3").text, "There's no capital letter, so it's a pawn that moves.");
        let queen = ask("8/4P1k1/8/8/8/8/8/4K3 w - - 0 1", "e8=Q");
        assert_eq!(read(&queen, "e8=N+").text, "The =Q means it becomes a queen.");
        let castle = ask("4k3/8/8/8/8/8/8/4K2R w K - 0 1", "O-O");
        assert!(read(&castle, "O-O").correct);
        assert!(read(&castle, "Rg1").text.contains("castling"));
        // Castling is the king's move, but it isn't written with a K.
        let king = ask("4k3/8/8/8/8/8/8/4K2R w K - 0 1", "Kf1");
        assert_eq!(read(&king, "O-O").text, "The K is the king.");
    }

    #[test]
    fn a_move_to_read_has_to_be_written_in_full() {
        let unit = |mv: &str| {
            Unit::from_toml(&format!(
                r#"
format = 1
id = "t"
number = 0
title = "T"
summary = "T."
level = [400, 1200]
[[lesson]]
id = "read"
title = "Read"
key_idea = "Read."
topics = ["notation"]
[[lesson.step]]
kind = "explain"
text = "Read."
[[lesson.step]]
kind = "read_move"
prompt = "Play it."
fen = "3qr1k1/pp3ppp/2p5/8/8/2P5/PP2RPPP/4Q1K1 w - - 0 20"
move = "{mv}"
feedback = "Right."
"#
            ))
            .unwrap()
        };
        let errors = |mv: &str| -> Vec<String> {
            check_structure(&unit(mv))
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .map(|i| i.message.clone())
                .collect()
        };
        assert!(errors("Rxe8+").is_empty());
        assert_eq!(errors("Rxe8"), ["Rxe8 should be written Rxe8+"]);
        assert_eq!(errors("Re8"), ["Re8 isn't legal in this position"], "a capture needs its x");
        assert_eq!(errors("Ra8"), ["Ra8 isn't legal in this position"]);
    }

    const UNIT: &str = r#"
format = 1
id = "test"
number = 1
title = "Test unit"
summary = "For tests."
level = [400, 1200]

[[lesson]]
id = "hanging"
title = "Hanging pieces"
key_idea = "Take what's free."
topics = ["hanging_pieces"]

[[lesson.step]]
kind = "explain"
text = "A piece nothing defends can be taken."
fen = "4k3/8/8/3n4/8/8/8/3QK3 w - - 0 1"
highlight = ["d5"]
arrows = ["d1d5"]

[[lesson.step]]
kind = "example"
text = "White takes the knight."
fen = "4k3/8/8/3n4/8/8/8/3QK3 w - - 0 1"
[[lesson.step.move]]
san = "Qxd5"
note = "Free."

[[lesson.step]]
kind = "your_move"
prompt = "Your move."
fen = "4k3/8/8/3n4/8/8/8/3QK3 w - - 0 1"
[[lesson.step.answer]]
move = "Qxd5"
feedback = "Free knight."
[[lesson.step.wrong]]
move = "Qd4"
feedback = "The knight was free."
miss = "missed_tactic"
"#;

    /// The shipped lessons parse and pass the structure checks; the engine
    /// checks run in CI through `coach lessons check`.
    #[test]
    fn shipped_lessons_are_well_formed() {
        const SHIPPED: &[(&str, &str)] = &[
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
        for (name, text) in SHIPPED {
            let unit = Unit::from_toml(text).unwrap_or_else(|e| panic!("{name}: {e}"));
            let errors: Vec<String> = check_structure(&unit)
                .into_iter()
                .filter(|i| i.severity == Severity::Error)
                .map(|i| i.to_string())
                .collect();
            assert!(errors.is_empty(), "{name}: {errors:?}");
        }
    }

    #[test]
    fn parses_and_structure_is_clean() {
        let unit = Unit::from_toml(UNIT).unwrap();
        assert_eq!(unit.lessons.len(), 1);
        assert_eq!(unit.lessons[0].steps.len(), 3);
        let issues = check_structure(&unit);
        assert!(
            issues.iter().all(|i| i.severity == Severity::Warning),
            "{issues:?}"
        );
    }

    #[test]
    fn words_come_plain_and_in_notation() {
        let words = |t: &str| Words::try_from(t.to_owned());
        let w = words("Too slow. {Nxf7|The knight takes on f7 and} forks them{ with check|}.").unwrap();
        assert_eq!(w.plain, "Too slow. The knight takes on f7 and forks them.");
        assert_eq!(w.notation, "Too slow. Nxf7 forks them with check.");
        assert_eq!((w.shown(false), w.shown(true)), (w.plain.as_str(), w.notation.as_str()));
        // And back to one text without losing either.
        assert_eq!(words(&String::from(w.clone())).unwrap(), w);
        let same = words("Take the pawn on e5.").unwrap();
        assert_eq!(same.plain, same.notation);
        assert_eq!(String::from(same), "Take the pawn on e5.");
        for bad in ["{Nxf7}", "{Nxf7|takes", "Nxf7|takes", "takes}", "{a|b|c}", "{a|a}", "{a{b|c}", "}{a|b}"] {
            assert!(words(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn plain_words_with_a_move_in_notation_are_an_error() {
        let errors = |unit: &str| -> Vec<String> {
            check_structure(&Unit::from_toml(unit).unwrap())
                .iter()
                .filter(|i| i.severity == Severity::Error)
                .map(|i| i.to_string())
                .collect()
        };
        assert!(errors(UNIT).is_empty());
        // Every text a learner reads is looked at.
        for (field, step) in [
            ("title = \"Test unit\"", None),
            ("summary = \"For tests.\"", None),
            ("title = \"Hanging pieces\"", None),
            ("key_idea = \"Take what's free.\"", None),
            ("text = \"A piece nothing defends can be taken.\"", Some(1)),
            ("text = \"White takes the knight.\"", Some(2)),
            ("note = \"Free.\"", Some(2)),
            ("prompt = \"Your move.\"", Some(3)),
            ("feedback = \"Free knight.\"", Some(3)),
            ("feedback = \"The knight was free.\"", Some(3)),
        ] {
            let key = field.split(" = ").next().unwrap();
            assert_eq!(UNIT.matches(field).count(), 1, "{field}");
            let found = errors(&UNIT.replace(field, &format!("{key} = \"Then Qxd5 wins it.\"")));
            assert_eq!(found.len(), 1, "{field}: {found:?}");
            assert!(found[0].contains("(Qxd5)"), "{found:?}");
            if let Some(step) = step {
                assert!(found[0].contains(&format!("step {step}")), "{found:?}");
            }
        }
        // Said both ways it's fine, and so is notation about notation.
        let both = UNIT.replace("\"Free knight.\"", "\"{Qxd5|Taking it} wins a knight.\"");
        assert!(errors(&both).is_empty(), "{:?}", errors(&both));
        let hint = UNIT.replace("prompt = \"Your move.\"", "prompt = \"Your move.\"\nhint = \"White played e4.\"");
        assert_eq!(errors(&hint).len(), 1);
        let about = UNIT
            .replace("\"hanging_pieces\"", "\"notation\"")
            .replace("\"Free knight.\"", "\"Qxd5 means the queen takes.\"");
        assert!(errors(&about).is_empty(), "{:?}", errors(&about));
    }

    #[test]
    fn unknown_fields_and_topics_are_rejected() {
        let bad = UNIT.replace("topics = [\"hanging_pieces\"]", "topics = [\"made_up\"]");
        assert!(Unit::from_toml(&bad).is_err());
        let bad = UNIT.replace("key_idea =", "colour = \"red\"\nkey_idea =");
        assert!(Unit::from_toml(&bad).is_err());
        let bad = UNIT.replace("format = 1", "format = 9");
        assert!(matches!(
            Unit::from_toml(&bad),
            Err(LessonError::Format { found: 9 })
        ));
    }

    #[test]
    fn illegal_moves_are_structure_errors() {
        let bad = UNIT.replace("move = \"Qd4\"", "move = \"Qh8\"");
        let unit = Unit::from_toml(&bad).unwrap();
        let issues = check_structure(&unit);
        assert!(
            issues
                .iter()
                .any(|i| i.severity == Severity::Error && i.message.contains("Qh8")),
            "{issues:?}"
        );
        let bad = UNIT.replace("san = \"Qxd5\"", "san = \"Nf3\"");
        let issues = check_structure(&Unit::from_toml(&bad).unwrap());
        assert!(
            issues.iter().any(|i| i.message.contains("isn't legal")),
            "{issues:?}"
        );
    }

    /// An engine that answers from a table of FEN -> lines.
    struct TableEngine(HashMap<String, Analysis>);
    impl Engine for TableEngine {
        fn name(&self) -> String {
            "table".into()
        }
        fn analyse(
            &mut self,
            fen: &str,
            _: &SearchLimits,
            _: u32,
        ) -> Result<Analysis, EngineError> {
            self.0
                .get(fen)
                .cloned()
                .ok_or_else(|| EngineError::BadPosition(fen.into()))
        }
    }

    fn lines(v: &[(Score, &[&str])]) -> Analysis {
        Analysis {
            lines: v
                .iter()
                .enumerate()
                .map(|(i, (s, pv))| EngineLine {
                    rank: i as u32 + 1,
                    depth: 18,
                    score: *s,
                    pv: pv.iter().map(|m| m.to_string()).collect(),
                    wdl: None,
                })
                .collect(),
        }
    }

    fn table() -> TableEngine {
        let start = "4k3/8/8/3n4/8/8/8/3QK3 w - - 0 1";
        let after_take = "4k3/8/8/3Q4/8/8/8/4K3 b - - 0 1";
        let after_qd4 = "4k3/8/8/3n4/3Q4/8/8/4K3 b - - 1 1";
        let mut t = HashMap::new();
        t.insert(
            start.into(),
            lines(&[
                (Score::Cp(900), &["d1d5", "e8f8"]),
                (Score::Cp(600), &["d1d4"]),
            ]),
        );
        t.insert(after_take.into(), lines(&[(Score::Cp(-900), &["e8f8"])]));
        t.insert(after_qd4.into(), lines(&[(Score::Cp(-50), &["d5f6"])]));
        TableEngine(t)
    }

    #[test]
    fn engine_check_passes_a_sound_position() {
        let unit = Unit::from_toml(UNIT).unwrap();
        let mut engine = table();
        let report =
            check_unit(&unit, &mut engine, &CheckOptions::default(), &mut |_, _| {}).unwrap();
        let errors: Vec<_> = report
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .collect();
        // The declared miss kind must match what the facts find; with this
        // table the facts call Qd4 a missed tactic (the free knight).
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(report.positions.len(), 1);
        let p = &report.positions[0];
        assert!(p.moves[0].accepted && p.moves[0].loss == 0.0);
        assert!(!p.moves[1].accepted && p.moves[1].loss > 0.3);
    }

    #[test]
    fn engine_check_flags_a_bad_answer() {
        let swapped = UNIT
            .replace(
                "move = \"Qxd5\"\nfeedback = \"Free knight.\"",
                "move = \"Qd4\"\nfeedback = \"Centralised.\"",
            )
            .replace(
                "move = \"Qd4\"\nfeedback = \"The knight was free.\"\nmiss = \"missed_tactic\"",
                "move = \"Qxd5\"\nfeedback = \"No.\"",
            );
        let unit = Unit::from_toml(&swapped).unwrap();
        let mut engine = table();
        let report =
            check_unit(&unit, &mut engine, &CheckOptions::default(), &mut |_, _| {}).unwrap();
        let text: Vec<String> = report.issues.iter().map(|i| i.to_string()).collect();
        assert!(
            text.iter().any(|t| t.contains("answer Qd4 loses")),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|t| t.contains("wrong move Qxd5 only loses")),
            "{text:?}"
        );
        assert!(
            text.iter()
                .any(|t| t.contains("clearly better than every listed answer")),
            "{text:?}"
        );
        assert!(!report.passed());
    }

    #[test]
    fn grading_uses_authored_feedback_first() {
        let unit = Unit::from_toml(UNIT).unwrap();
        let Step::YourMove(y) = &unit.lessons[0].steps[2] else {
            panic!()
        };
        let pos = position(&y.fen, &y.lead_in).unwrap();
        let mut engine = table();
        let opts = ReviewOptions::default();
        let take = parse_san(&pos, "Qxd5").unwrap();
        let g = grade(
            y,
            &pos,
            review::judge_move(&mut engine, &pos, take, &opts).unwrap(),
        );
        assert!(g.accepted);
        assert_eq!(g.feedback, Feedback::Authored(Words::try_from("Free knight.".to_owned()).unwrap()));
        let qd4 = parse_san(&pos, "Qd4").unwrap();
        let g = grade(
            y,
            &pos,
            review::judge_move(&mut engine, &pos, qd4, &opts).unwrap(),
        );
        assert!(!g.accepted);
    }

    /// A forced mate where the table says Qc1 mates in two and Qd4 still
    /// wins but needs five moves.
    #[test]
    fn mate_slack_rejects_slow_wins() {
        const MATE: &str = r#"
format = 1
id = "mates"
number = 5
title = "Mates"
summary = "For tests."
level = [400, 1200]

[[lesson]]
id = "queen"
title = "Queen mate"
key_idea = "Mate quickly."
topics = ["basic_mates"]

[[lesson.step]]
kind = "explain"
text = "Box the king."

[[lesson.step]]
kind = "your_move"
prompt = "Mate fast."
fen = "k7/8/1K6/8/8/8/8/6Q1 w - - 0 1"
mate_slack = 1
[[lesson.step.answer]]
move = "Qc1"
feedback = "Mate in two."
[[lesson.step.wrong]]
move = "Qd4"
feedback = "Still winning, but slower."
"#;
        let start = "k7/8/1K6/8/8/8/8/6Q1 w - - 0 1";
        let after_qh8 = "k7/8/1K6/8/8/8/8/2Q5 b - - 1 1";
        let after_qd5 = "k7/8/1K6/8/3Q4/8/8/8 b - - 1 1";
        let mut t = HashMap::new();
        t.insert(start.into(), lines(&[(Score::Mate(2), &["g1c1", "a8b8"]), (Score::Mate(5), &["g1d4"])]));
        t.insert(after_qh8.into(), lines(&[(Score::Mate(-1), &["a8a7"])]));
        t.insert(after_qd5.into(), lines(&[(Score::Mate(-4), &["a8b8"])]));
        let mut engine = TableEngine(t);
        let unit = Unit::from_toml(MATE).unwrap();
        let report =
            check_unit(&unit, &mut engine, &CheckOptions::default(), &mut |_, _| {}).unwrap();
        let errors: Vec<String> = report
            .issues
            .iter()
            .filter(|i| i.severity == Severity::Error)
            .map(|i| i.to_string())
            .collect();
        assert!(errors.is_empty(), "{errors:?}");
        let p = &report.positions[0];
        assert_eq!(p.moves[0].mate, Some(2));
        assert_eq!(p.moves[1].mate, Some(5));

        // At run time the slow win is not accepted, even unlisted.
        let Step::YourMove(y) = &unit.lessons[0].steps[1] else {
            panic!()
        };
        let mut y = y.clone();
        y.wrong.clear();
        let pos = position(&y.fen, &[]).unwrap();
        let qd5 = parse_san(&pos, "Qd4").unwrap();
        let j = review::judge_move(&mut engine, &pos, qd5, &ReviewOptions::default()).unwrap();
        assert!(j.win_chance_loss < 0.01);
        assert!(!grade(&y, &pos, j).accepted);

        // Listing the slow move as an answer is an error.
        let swapped = MATE.replace("move = \"Qc1\"", "move = \"Qd4\"").replace(
            "[[lesson.step.wrong]]\nmove = \"Qd4\"\nfeedback = \"Still winning, but slower.\"\n",
            "",
        );
        let unit = Unit::from_toml(&swapped).unwrap();
        let report =
            check_unit(&unit, &mut engine, &CheckOptions::default(), &mut |_, _| {}).unwrap();
        assert!(
            report.issues.iter().any(|i| i.to_string().contains("answer Qd4 mates in 5")),
            "{:?}",
            report.issues
        );
    }
}
